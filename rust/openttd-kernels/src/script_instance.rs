/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_instance.cpp`'s native frames, as the AI and Game cores (`ai.rs`, `game.rs`)
//! call them, and the script save stream's loading: `ScriptInstance::Load`, `LoadEmpty`,
//! `LoadObjects(ScriptData *)` and `SaveEmpty`.
//!
//! The instance shells stay native: `AIInstance` and `GameInstance` own their
//! [`Host`], and each running instance's slot holds that host, whose `instance` names the
//! shell. Each leaf is the original's own statement over the Squirrel VM, which no Rust port
//! has; the VM's leaves retire with the VM in phase 6.
//!
//! A loaded [`ScriptData`] list is a Rust record its configuration owns until the script
//! starts; the native `LoadOnStack` frame reads its items in place, taking the item at the
//! list's `front` and storing the index plus one, and pushes them onto the VM.
//!
//! A leaf that runs or allocates in a VM catches what it raises into the caller's
//! [`ScriptUnwind`] slot and reports it. Rust then returns at once with [`Raised`], as the
//! original's unwinding does: the statements after the frame do not run, a company backup
//! restores, and a measurer drops. The frame that owns the slot rethrows.
//!
//! The table is bound once for the process. Every entry runs under the game-state mutex; no
//! Rust borrow of a core, a configuration or a registry is live across a leaf, since the
//! VM and the shells' destructors reenter Rust.

use crate::game_state::ServiceSlot;
use crate::industrytype::NativeVec;
use crate::saveload::descriptor::{SaveLoad, sleg_var};
use crate::saveload::object::sl_object;
use crate::saveload::{
    OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt,
    version_before,
};
use crate::script_host::{Host, ScriptInstance};
use crate::script_info::{Info, ScriptInfo};
use crate::settings_type::settings_game;

/// Opaque native `std::exception_ptr`: the exception slot of the frame that called Rust.
#[derive(Debug)]
pub struct ScriptUnwind {
    _private: [u8; 0],
}

/// A VM frame raised; its exception is in the caller's [`ScriptUnwind`] slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raised;

impl std::fmt::Display for Raised {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a script frame raised; its exception is in the caller's slot")
    }
}

impl std::error::Error for Raised {}

/// The result of a body that reaches a VM frame.
pub(crate) type Unwound<T = ()> = Result<T, Raised>;

/// A leaf's success as an [`Unwound`].
pub(crate) fn completed(success: bool) -> Unwound {
    if success { Ok(()) } else { Err(Raised) }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The native frames of the instances.
    "OpenTTDScriptInstanceServices" ["script_instance"] => pub struct Services {
        /// `AIInstance::Initialize(info)` of an AI instance, for an AI info.
        pub ai_initialize:
            extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance, *mut ScriptInfo) -> bool,
        /// `std::make_unique<AIInstance>()`: the new instance's host, or null when it raised.
        pub ai_new: extern "C" fn(*mut ScriptUnwind) -> *mut Host,
        /// `ScriptInstance::CollectGarbage`'s collection: the VM's, under `ActiveInstance`.
        pub collect_garbage: extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance) -> bool,
        /// `Squirrel::DecreaseOps(vm, ops)`, `Pause`'s suspension by
        /// `script_max_opcode_till_suspend`.
        pub decrease_ops: extern "C" fn(*mut ScriptInstance, u32),
        /// `GameInstance::Initialize(info)` of a Game Script instance, for a Game Script info.
        pub game_initialize:
            extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance, *mut ScriptInfo) -> bool,
        /// `ScriptInstance::GameLoop`.
        pub game_loop: extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance) -> bool,
        /// `std::make_unique<GameInstance>()`: the new instance's host, or null when it raised.
        pub game_new: extern "C" fn(*mut ScriptUnwind) -> *mut Host,
        /// `ScriptInstance::GetAllocatedMemory()`.
        pub get_allocated_memory: extern "C" fn(*const ScriptInstance) -> usize,
        /// `delete` of an instance, the owning pointer's reset.
        pub instance_delete: extern "C" fn(*mut ScriptInstance),
        /// `ScriptInstance::LoadOnStack(data)`.
        pub load_on_stack:
            extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance, *mut ScriptData) -> bool,
        /// `ScriptInstance::Save`.
        pub save: extern "C" fn(*mut ScriptUnwind, *mut ScriptInstance) -> bool,
        /// The script scanner table, resolved at the call. Its shared table's command post also
        /// leads to the company table, through the command table, and to the world generation
        /// table's `_network_dedicated`, through the session table.
        pub scanner: extern "C" fn() -> &'static crate::script_scanner::Services,
    }
}

/// `ScriptInstance::SQSaveLoadType : uint8_t`: the type of the data that follows in the
/// savegame.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SQSaveLoadType(u8);
crate::strong_typedef_type::impl_base!(SQSaveLoadType, u8; #[cfg(test)] base);
impl SQSaveLoadType {
    /// The following data is an integer.
    pub const SQSL_INT: Self = Self(0x00);
    /// The following data is an string.
    pub const SQSL_STRING: Self = Self(0x01);
    /// The following data is an array.
    pub const SQSL_ARRAY: Self = Self(0x02);
    /// The following data is an table.
    pub const SQSL_TABLE: Self = Self(0x03);
    /// The following data is a boolean.
    pub const SQSL_BOOL: Self = Self(0x04);
    /// A null variable.
    pub const SQSL_NULL: Self = Self(0x05);
    /// The following data is an instance.
    pub const SQSL_INSTANCE: Self = Self(0x06);
    /// Marks the end of an array or table, no data follows.
    pub const SQSL_ARRAY_TABLE_END: Self = Self(0xFF);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ScriptInstance::ScriptDataVariant`: one loaded item of a script's saved data. The
    /// original's alternative is told by `kind`, the save stream's own type byte: `SQSL_INT`
    /// for an `SQInteger` and `SQSL_STRING` for a `std::string`, `SQSL_BOOL` for an `SQBool`,
    /// and any other type for that `SQSaveLoadType` itself.
    #[derive(Debug)]
    "OpenTTDScriptDataItem" ["script_info"] => pub struct ScriptDataItem {
        /// The item's type.
        pub kind: SQSaveLoadType,
        /// The `SQInteger` or the `SQBool`.
        pub value: i64,
        /// The string.
        pub string: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `ScriptInstance::ScriptData`: the loaded items of a script's saved data, read from
    /// the front.
    #[derive(Debug)]
    "OpenTTDScriptData" ["script_info"] => pub struct ScriptData {
        /// The items in the order they were loaded.
        pub items: NativeVec<ScriptDataItem> => "RustVector<OpenTTDScriptDataItem>",
        /// The index of the front item; the items before it were popped.
        pub front: usize,
    }
}

impl ScriptDataItem {
    /// An item of `kind` holding `value`, or no value for a type alone.
    const fn new(kind: SQSaveLoadType, value: i64) -> Self {
        Self {
            kind,
            value,
            string: NativeVec::new(),
        }
    }
}

#[cfg(test)]
impl Drop for ScriptData {
    /// Record the freed list's version, its first item, for the tests of its owner.
    fn drop(&mut self) {
        let version = self.items.first().map_or(-1, |item| item.value);
        tests::FREED.with(|f| f.borrow_mut().push(version));
    }
}

/// `_script_byte`, over `script_sl_byte`: used as source/target by the script saveload code
/// to store/load a single byte.
fn script_byte(script_sl_byte: *mut u8) -> [SaveLoad; 1] {
    [sleg_var(
        b"type",
        script_sl_byte.cast(),
        VarTypes::SLE_UINT8,
    )]
}

/// `SlObject(nullptr, _script_byte)` when loading: the byte read.
fn load_script_byte(services: &OpenTTDSaveLoadServices) -> Result<u8, OpenTTDRustSaveLoadStatus> {
    let mut script_sl_byte = 0;
    sl_object(
        services,
        std::ptr::null_mut(),
        &script_byte(&raw mut script_sl_byte),
    )?;
    Ok(script_sl_byte)
}

/// `SlObject(nullptr, _script_byte)` when saving `script_sl_byte`. Under `NL_CALCLENGTH` it
/// counts the byte.
fn save_byte(services: &OpenTTDSaveLoadServices, mut script_sl_byte: u8) -> Status {
    sl_object(
        services,
        std::ptr::null_mut(),
        &script_byte(&raw mut script_sl_byte),
    )
}

/// `ScriptInstance::SaveEmpty`: store a value as an empty savegame.
pub(crate) fn save_empty(services: &OpenTTDSaveLoadServices) -> Status {
    save_byte(services, 0)
}

/// `SlCopy(&value, 1, SLE_INT64)` of `SQSL_INT`'s value when saving.
#[expect(unsafe_code, reason = "the codec's copy of the local integer")]
fn save_integer(services: &OpenTTDSaveLoadServices, mut value: i64) -> Status {
    // SAFETY: `value` is one `SLE_VAR_I64` value, and no other reference reaches it.
    unsafe {
        crate::saveload::copy(
            services,
            (&raw mut value).cast(),
            1,
            crate::saveload::VarType::from(VarTypes::SLE_INT64),
        )
    }
}

/// `SQSL_STRING`'s value when saving: the length with the terminating zero, which the caller
/// has checked to be below 255, then `SlCopy(view.data(), len, SLE_CHAR)`.
#[expect(unsafe_code, reason = "the codec's copy of the borrowed text")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`(uint8_t)len` of `ScriptInstance::SaveObject`"
)]
fn save_string(services: &OpenTTDSaveLoadServices, view: &[u8]) -> Status {
    save_byte(services, (view.len() + 1) as u8)?;
    // SAFETY: `view` holds its length in values of `SLE_VAR_CHAR`'s one byte, which a save
    // only reads.
    unsafe {
        crate::saveload::copy(
            services,
            view.as_ptr().cast_mut().cast(),
            view.len(),
            crate::saveload::VarType::from(VarTypes::SLE_CHAR),
        )?;
    }
    save_byte(services, 0)
}

/// `SlCopy(&value, 1, ...)` of `SQSL_INT`'s value: a 32-bit integer widened before
/// `SLV_SCRIPT_INT64`, 64 bits after.
#[expect(unsafe_code, reason = "the codec's copy into the local integer")]
fn load_integer(services: &OpenTTDSaveLoadServices) -> Result<i64, OpenTTDRustSaveLoadStatus> {
    let mut value: i64 = 0;
    let conv = if version_before(SaveLoadVersion::SLV_SCRIPT_INT64) {
        VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64)
    } else {
        VarTypes::SLE_INT64
    };
    // SAFETY: Both conversions store one `SLE_VAR_I64` value, which `value` holds, and no
    // other reference reaches it during the copy.
    unsafe {
        crate::saveload::copy(
            services,
            (&raw mut value).cast(),
            1,
            crate::saveload::VarType::from(conv),
        )?;
    }
    Ok(value)
}

/// `SlCopy(buf, length, SLE_CHAR)` of `SQSL_STRING`'s bytes into `buf`.
#[expect(unsafe_code, reason = "the codec's copy into the local buffer")]
fn load_chars(
    services: &OpenTTDSaveLoadServices,
    buf: &mut [u8; u8::MAX as usize],
    length: u8,
) -> Status {
    // SAFETY: `buf` holds `u8::MAX >= length` values of `SLE_VAR_CHAR`'s one byte, and no
    // other reference reaches it during the copy.
    unsafe {
        crate::saveload::copy(
            services,
            buf.as_mut_ptr().cast(),
            usize::from(length),
            crate::saveload::VarType::from(VarTypes::SLE_CHAR),
        )
    }
}

/// `ScriptInstance::LoadObjects(ScriptData *data)`: load all objects from a savegame, into
/// `data` when it is given. Returns true if the loading was successful.
fn load_objects(
    services: &OpenTTDSaveLoadServices,
    mut data: Option<&mut Vec<ScriptDataItem>>,
) -> Result<bool, OpenTTDRustSaveLoadStatus> {
    let script_sl_byte = SQSaveLoadType(load_script_byte(services)?);
    match script_sl_byte {
        SQSaveLoadType::SQSL_INT => {
            let value = load_integer(services)?;
            if let Some(data) = data {
                data.push(ScriptDataItem::new(script_sl_byte, value));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_STRING => {
            let length = load_script_byte(services)?;
            let mut buf = [0u8; u8::MAX as usize];
            load_chars(services, &mut buf, length)?;
            if let Some(data) = data {
                data.push(ScriptDataItem {
                    kind: script_sl_byte,
                    value: 0,
                    string: NativeVec::from_vec(crate::string_validation::str_make_valid(
                        &buf[..usize::from(length)],
                    )),
                });
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_ARRAY | SQSaveLoadType::SQSL_TABLE => {
            if let Some(data) = data.as_deref_mut() {
                data.push(ScriptDataItem::new(script_sl_byte, 0));
            }
            while load_objects(services, data.as_deref_mut())? {}
            Ok(true)
        }

        SQSaveLoadType::SQSL_BOOL => {
            let value = load_script_byte(services)?;
            if let Some(data) = data {
                data.push(ScriptDataItem::new(script_sl_byte, i64::from(value != 0)));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_NULL | SQSaveLoadType::SQSL_INSTANCE => {
            if let Some(data) = data {
                data.push(ScriptDataItem::new(script_sl_byte, 0));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_ARRAY_TABLE_END => {
            if let Some(data) = data {
                data.push(ScriptDataItem::new(script_sl_byte, 0));
            }
            Ok(false)
        }

        _ => Err(corrupt("Invalid script data type")),
    }
}

/// `ScriptInstance::LoadEmpty`: load and discard data from a savegame.
pub(crate) fn load_empty(services: &OpenTTDSaveLoadServices) -> Status {
    let script_sl_byte = load_script_byte(services)?;
    /* Check if there was anything saved at all. */
    if script_sl_byte == 0 {
        return Ok(());
    }

    load_objects(services, None)?;
    Ok(())
}

/// `ScriptInstance::Load`: load data from a savegame. `version` is the version of the script
/// when saving, or -1 if this was not the original script saving the game. Returns the
/// loaded data, or `None` when there is none. A list the load had built when it failed is
/// dropped.
pub(crate) fn load(
    services: &OpenTTDSaveLoadServices,
    version: i32,
) -> Result<Option<ScriptData>, OpenTTDRustSaveLoadStatus> {
    if version == -1 {
        load_empty(services)?;
        return Ok(None);
    }

    let script_sl_byte = load_script_byte(services)?;
    /* Check if there was anything saved at all. */
    if script_sl_byte == 0 {
        return Ok(None);
    }

    let mut items = vec![ScriptDataItem::new(
        SQSaveLoadType::SQSL_INT,
        i64::from(version),
    )];
    load_objects(services, Some(&mut items))?;
    Ok(Some(ScriptData {
        items: NativeVec::from_vec(items),
        front: 0,
    }))
}

/// Why the byte calls below have no status: they write to the dumper's memory.
const WRITING_CANNOT_FAIL: &str = "a script's data is written to memory";

/// One byte of a script's data, for `ScriptInstance::SaveObject` and `Save`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_instance_save_byte(
    services: &OpenTTDSaveLoadServices,
    script_sl_byte: u8,
) {
    save_byte(services, script_sl_byte).expect(WRITING_CANNOT_FAIL);
}

/// An integer's value, for `ScriptInstance::SaveObject`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_instance_save_integer(
    services: &OpenTTDSaveLoadServices,
    value: i64,
) {
    save_integer(services, value).expect(WRITING_CANNOT_FAIL);
}

/// A string's length and text, for `ScriptInstance::SaveObject`.
///
/// # Safety
/// `data` holds `length` live bytes; `length` is at most 253.
#[expect(unsafe_code, reason = "the exported symbol and its borrowed text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_instance_save_string(
    services: &OpenTTDSaveLoadServices,
    data: *const u8,
    length: usize,
) {
    // SAFETY: The caller's contract; the borrow ends with the save.
    let view = unsafe { crate::game_state::ffi_slice(data, length) };
    save_string(services, view).expect(WRITING_CANNOT_FAIL);
}

/// `ScriptInstance::SaveEmpty` for its native caller, `ScriptInstance::Save`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_instance_save_empty(services: &OpenTTDSaveLoadServices) {
    save_empty(services).expect(WRITING_CANNOT_FAIL);
}

/// The bound table.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_instance_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// The bound table.
#[expect(unsafe_code, reason = "the process-lifetime table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The native table binds during static initialization, before any entry, and
    // lives for the process; a test installs its table for the test's duration.
    unsafe { SERVICES.table() }
}

#[cfg(test)]
/// The slot, for the tests' recording tables.
pub(crate) const fn slot() -> &'static ServiceSlot<Services> {
    &SERVICES
}

impl Services {
    /// The script scanner table.
    pub(crate) fn scanner(&self) -> &'static crate::script_scanner::Services {
        (self.scanner)()
    }
}

/// The native instance that owns `host`, a running instance's live host.
#[expect(unsafe_code, reason = "reads the live host's field")]
pub(crate) fn shell(host: *mut Host) -> *mut ScriptInstance {
    // SAFETY: The caller's live host; a field-sized read.
    unsafe { (*host).instance }
}

/// The native info that holds `info`, a live record of a scanner.
#[expect(unsafe_code, reason = "reads the live record's field")]
pub(crate) fn info_shell(info: *mut Info) -> *mut ScriptInfo {
    // SAFETY: The caller's live record; a field-sized read.
    unsafe { (*info).shell }
}

/// `ScriptInstance::CollectGarbage` of the instance of `host`.
#[expect(unsafe_code, reason = "reads the live host's fields")]
pub(crate) fn collect_garbage(l: &Services, unwind: *mut ScriptUnwind, host: *mut Host) -> Unwound {
    // SAFETY: `host` is a running instance's live host; field-sized reads.
    if unsafe { (*host).is_started && !(*host).is_dead } {
        completed((l.collect_garbage)(unwind, shell(host)))
    } else {
        Ok(())
    }
}

/// `ScriptInstance::Pause` of the instance of `host`: suspend the script, then pause it.
#[expect(unsafe_code, reason = "writes the live host's field")]
pub(crate) fn pause(l: &Services, host: *mut Host) {
    /* Suspend script. */
    (l.decrease_ops)(
        shell(host),
        settings_game().script.script_max_opcode_till_suspend.get(),
    );

    // SAFETY: `host` is a running instance's live host; a field-sized write.
    unsafe { (*host).is_paused = true };
}

/// `ScriptInstance::Unpause` of the instance of `host`.
#[expect(unsafe_code, reason = "writes the live host's field")]
pub(crate) fn unpause(host: *mut Host) {
    // SAFETY: `host` is a running instance's live host; a field-sized write.
    unsafe { (*host).is_paused = false };
}

/// `ScriptInstance::IsPaused` of the instance of `host`.
#[expect(unsafe_code, reason = "reads the live host's field")]
pub(crate) fn is_paused(host: *mut Host) -> bool {
    // SAFETY: `host` is a running instance's live host; a field-sized read.
    unsafe { (*host).is_paused }
}

/// `ScriptInstance::IsSleeping` of the instance of `host`.
#[expect(unsafe_code, reason = "reads the live host's field")]
pub(crate) fn is_sleeping(host: *mut Host) -> bool {
    // SAFETY: `host` is a running instance's live host; a field-sized read.
    unsafe { (*host).suspend != 0 }
}

/// `ScriptInstance::GetAllocatedMemory` of the instance of `host`.
pub(crate) fn get_allocated_memory(l: &Services, host: *mut Host) -> usize {
    (l.get_allocated_memory)(shell(host))
}

#[cfg(test)]
pub(crate) mod tests {
    //! Recording leaves for the cores' tests: each instance is a boxed host the table
    //! creates and deletes, and each leaf records its call. A leaf raises when the test arms
    //! it.

    use super::*;
    use std::cell::RefCell;

    /// One recorded leaf call: its name and the host or company it named.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Call(pub(crate) &'static str, pub(crate) usize);

    thread_local! {
        /// The calls of this test's leaves, in order.
        pub(crate) static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
        /// The leaf that raises next, by name.
        pub(crate) static RAISE: RefCell<Option<&'static str>> = const { RefCell::new(None) };
        /// The company table the leaves resolve.
        pub(crate) static COMPANIES: RefCell<*const crate::company::Services> = const { RefCell::new(std::ptr::null()) };
    }

    thread_local! {
        /// Called at each recorded leaf with its name, to read state at the call.
        static ON_CALL: std::cell::Cell<Option<fn(&'static str)>> = const { std::cell::Cell::new(None) };
    }
    /// Call `observe` with the name of each recorded leaf as it runs.
    pub(crate) fn on_call(observe: Option<fn(&'static str)>) {
        ON_CALL.set(observe);
    }

    /// Record `name` for `instance`, whose address is its test host's, and whether it is
    /// armed to raise.
    fn record(name: &'static str, instance: *mut ScriptInstance) -> bool {
        CALLS.with(|c| c.borrow_mut().push(Call(name, instance as usize)));
        if let Some(observe) = ON_CALL.get() {
            observe(name);
        }
        RAISE.with(|r| {
            let mut armed = r.borrow_mut();
            if *armed == Some(name) {
                *armed = None;
                false
            } else {
                true
            }
        })
    }

    /// A running instance's host for a test: its own stand-in shell, so a leaf's instance
    /// has the host's address and `instance_delete` frees it.
    #[expect(unsafe_code, reason = "sets the new host's field")]
    pub(crate) fn test_host() -> *mut Host {
        let host = crate::script_host::openttd_rust_script_host_new(std::ptr::null_mut());
        // SAFETY: The new live host; a field-sized write.
        unsafe { (*host).instance = host.cast() };
        host
    }

    /// The host of a new boxed instance, as `make_unique` and `GetStorage` give it.
    fn new_host(name: &'static str) -> *mut Host {
        let host = test_host();
        record(name, host.cast());
        host
    }

    thread_local! {
        /// The company table of a test that sets none: a network client with an empty
        /// company pool, so the cores' entries and `AI::KillAll` return before any leaf.
        static CLIENT: &'static crate::company::Services = Box::leak(Box::new(crate::company::Services {
            finance: &crate::test_tables::FINANCE,
            shared: &crate::services::Services {
                company_identity: crate::test_kit::no_companies,
                ..crate::test_tables::SHARED
            },
            ..crate::test_tables::COMPANY
        }));
    }
    #[expect(unsafe_code, reason = "the test's leaked table")]
    extern "C" fn companies() -> &'static crate::company::Services {
        let table = COMPANIES.with(|c| *c.borrow());
        if table.is_null() {
            crate::network::set_networking(true);
            CLIENT.with(|c| *c)
        } else {
            // SAFETY: The tests install leaked tables only.
            unsafe { &*table }
        }
    }
    thread_local! {
        /// The thread's scanner table, and the command and session tables of the command post.
        static TABLES: (
            &'static crate::script_scanner::Services,
            &'static crate::services::CommandServices,
            &'static crate::session::Services,
        ) = {
            let scanner: &'static _ = Box::leak(Box::new(crate::script_scanner::Services {
                shared: &crate::test_tables::SHARED,
                ..crate::script_scanner::Services::TEST_TABLE
            }));
            let command: &'static _ = Box::leak(Box::new(crate::services::CommandServices {
                company: company_table,
                ..crate::test_tables::COMMANDS
            }));
            let session: &'static _ = Box::leak(Box::new(crate::session::Services {
                world: world_table,
                ..crate::test_tables::SESSION
            }));
            (scanner, command, session)
        };
    }
    static POST: crate::command_post::Services = crate::command_post::Services {
        command,
        session,
        ..crate::test_tables::COMMAND_POST
    };
    extern "C" fn scanner() -> &'static crate::script_scanner::Services {
        TABLES.with(|t| t.0)
    }
    /// The command table, whose company table is the one a test sets.
    pub(crate) extern "C" fn command() -> &'static crate::services::CommandServices {
        TABLES.with(|t| t.1)
    }
    extern "C" fn session() -> &'static crate::session::Services {
        TABLES.with(|t| t.2)
    }
    extern "C" fn company_table() -> *const crate::company::Services {
        companies()
    }
    extern "C" fn world_table() -> *const crate::genworld::WorldServices {
        WORLD.with(|w| *w.borrow())
    }
    thread_local! {
        /// The world generation table a test sets: `_network_dedicated`.
        pub(crate) static WORLD: RefCell<*const crate::genworld::WorldServices> = const { RefCell::new(std::ptr::null()) };
    }
    extern "C" fn ai_initialize(
        _: *mut ScriptUnwind,
        instance: *mut ScriptInstance,
        _: *mut ScriptInfo,
    ) -> bool {
        record("ai_initialize", instance)
    }
    extern "C" fn ai_new(_: *mut ScriptUnwind) -> *mut Host {
        new_host("ai_new")
    }
    extern "C" fn collect_garbage(_: *mut ScriptUnwind, instance: *mut ScriptInstance) -> bool {
        record("collect_garbage", instance)
    }
    extern "C" fn decrease_ops(instance: *mut ScriptInstance, _: u32) {
        record("decrease_ops", instance);
    }
    extern "C" fn game_initialize(
        _: *mut ScriptUnwind,
        instance: *mut ScriptInstance,
        _: *mut ScriptInfo,
    ) -> bool {
        record("game_initialize", instance)
    }
    extern "C" fn game_loop(_: *mut ScriptUnwind, instance: *mut ScriptInstance) -> bool {
        record("game_loop", instance)
    }
    extern "C" fn game_new(_: *mut ScriptUnwind) -> *mut Host {
        new_host("game_new")
    }
    thread_local! {
        /// Called at each `instance_delete`, before the host goes.
        static ON_DELETE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
    }
    /// Call `observe` at each `instance_delete`, to read state at its observation point.
    pub(crate) fn on_delete(observe: Option<fn()>) {
        ON_DELETE.set(observe);
    }
    #[expect(unsafe_code, reason = "frees the host `test_host` allocated")]
    extern "C" fn instance_delete(instance: *mut ScriptInstance) {
        record("instance_delete", instance);
        if let Some(observe) = ON_DELETE.get() {
            observe();
        }
        // SAFETY: `test_host` allocated it as its own shell, and nothing else frees it.
        unsafe { crate::script_host::openttd_rust_script_host_free(instance.cast()) };
    }
    extern "C" fn load_on_stack(
        _: *mut ScriptUnwind,
        instance: *mut ScriptInstance,
        _: *mut ScriptData,
    ) -> bool {
        record("load_on_stack", instance)
    }
    extern "C" fn save(_: *mut ScriptUnwind, instance: *mut ScriptInstance) -> bool {
        record("save", instance)
    }

    /// The recording table.
    pub(crate) static RECORDING: Services = {
        let mut table = Services::TEST_TABLE;
        table.ai_initialize = ai_initialize;
        table.ai_new = ai_new;
        table.collect_garbage = collect_garbage;
        table.decrease_ops = decrease_ops;
        table.game_initialize = game_initialize;
        table.game_loop = game_loop;
        table.game_new = game_new;
        table.instance_delete = instance_delete;
        table.load_on_stack = load_on_stack;
        table.save = save;
        table.scanner = scanner;
        table
    };

    thread_local! {
        /// The versions of the lists `ScriptData`'s drop freed, in order.
        pub(crate) static FREED: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    }

    /// A list holding only `version`, as `Load` starts one.
    pub(crate) fn script_data(version: i64) -> ScriptData {
        ScriptData {
            items: NativeVec::from_vec(vec![ScriptDataItem::new(
                SQSaveLoadType::SQSL_INT,
                version,
            )]),
            front: 0,
        }
    }

    /// Install the recording table for the process, once; each test configures its thread.
    pub(crate) fn bind() {
        static BIND: std::sync::Once = std::sync::Once::new();
        BIND.call_once(|| {
            slot().exchange(&raw const RECORDING);
            crate::command_post::bind_if_unbound(&POST);
        });
    }

    /// The names of the calls recorded since the last take.
    pub(crate) fn take() -> Vec<&'static str> {
        CALLS.with(|c| c.borrow_mut().drain(..).map(|call| call.0).collect())
    }

    /// Arm `name` to raise at its next call.
    pub(crate) fn raise(name: &'static str) {
        RAISE.with(|r| *r.borrow_mut() = Some(name));
    }
}

#[cfg(test)]
mod stream_tests;
