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

use std::panic::Location;

use crate::company::FinanceServices;
use crate::company_type::CompanyID;
use crate::debug::debug;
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
use crate::services_assert::native_assert;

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
        /// `Company::GetPoolSize()`: the company pool's first unused index.
        pub company_pool_size: extern "C" fn() -> usize,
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

/// Which alternative of the original's `ScriptDataVariant` (`std::variant<SQInteger,
/// std::string, SQBool, SQSaveLoadType>`) an item holds: its index in that order, which
/// `script_instance.hpp`'s `ScriptDataKind` repeats.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptDataKind(u8);
impl ScriptDataKind {
    /// An `SQInteger`, in `value`.
    pub const SQ_INTEGER: Self = Self(0);
    /// A `std::string`, in `string`.
    pub const STRING: Self = Self(1);
    /// An `SQBool`, in `value`.
    pub const SQ_BOOL: Self = Self(2);
    /// An `SQSaveLoadType`, in `value`.
    pub const SQ_SAVE_LOAD_TYPE: Self = Self(3);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ScriptInstance::ScriptDataVariant`: one loaded item of a script's saved data.
    #[derive(Debug)]
    "OpenTTDScriptDataItem" ["script_info"] => pub struct ScriptDataItem {
        /// The alternative the item holds.
        pub kind: ScriptDataKind,
        /// The `SQInteger`, the `SQBool` or the `SQSaveLoadType`.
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
    /// An item of `kind` holding `value`.
    const fn scalar(kind: ScriptDataKind, value: i64) -> Self {
        Self {
            kind,
            value,
            string: NativeVec::new(),
        }
    }

    /// An item holding `type`.
    const fn save_load_type(r#type: SQSaveLoadType) -> Self {
        Self::scalar(ScriptDataKind::SQ_SAVE_LOAD_TYPE, r#type.0 as i64)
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

/// `ScriptInstance::SaveEmpty`: store a value as an empty savegame. Under `NL_CALCLENGTH` it
/// counts the byte, as `SlObject` does.
pub(crate) fn save_empty(services: &OpenTTDSaveLoadServices) -> Status {
    let mut script_sl_byte = 0;
    sl_object(
        services,
        std::ptr::null_mut(),
        &script_byte(&raw mut script_sl_byte),
    )
}

/// `SlCopy(object, length, conv)` into a local of the stream, which holds at least `length`
/// values of the memory type of `conv`.
#[expect(unsafe_code, reason = "the codec's copy into the caller's local")]
fn copy<T>(
    services: &OpenTTDSaveLoadServices,
    object: &mut [T],
    length: usize,
    conv: VarTypes,
) -> Status {
    // SAFETY: The caller's local holds `length` values of the memory type of `conv`, and no
    // other reference reaches it during the copy.
    unsafe {
        crate::saveload::copy(
            services,
            object.as_mut_ptr().cast(),
            length,
            crate::saveload::VarType::from(conv),
        )
    }
}

/// `ScriptInstance::LoadObjects(ScriptData *data)`: load all objects from a savegame, into
/// `data` when it is given. Returns true if the loading was successful.
fn load_objects(
    services: &OpenTTDSaveLoadServices,
    mut data: Option<&mut Vec<ScriptDataItem>>,
) -> Result<bool, OpenTTDRustSaveLoadStatus> {
    let script_sl_byte = load_script_byte(services)?;
    match SQSaveLoadType(script_sl_byte) {
        SQSaveLoadType::SQSL_INT => {
            let mut value = [0i64];
            let conv = if version_before(SaveLoadVersion::SLV_SCRIPT_INT64) {
                VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64)
            } else {
                VarTypes::SLE_INT64
            };
            copy(services, &mut value, 1, conv)?;
            if let Some(data) = data {
                data.push(ScriptDataItem::scalar(ScriptDataKind::SQ_INTEGER, value[0]));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_STRING => {
            let length = load_script_byte(services)?;
            let mut buf = [0u8; u8::MAX as usize];
            // `SLE_CHAR`: each byte is stored as read, as `SLE_INT8` stores it.
            copy(services, &mut buf, usize::from(length), VarTypes::SLE_INT8)?;
            if let Some(data) = data {
                data.push(ScriptDataItem {
                    kind: ScriptDataKind::STRING,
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
                data.push(ScriptDataItem::save_load_type(SQSaveLoadType(
                    script_sl_byte,
                )));
            }
            while load_objects(services, data.as_deref_mut())? {}
            Ok(true)
        }

        SQSaveLoadType::SQSL_BOOL => {
            let value = load_script_byte(services)?;
            if let Some(data) = data {
                data.push(ScriptDataItem::scalar(
                    ScriptDataKind::SQ_BOOL,
                    i64::from(value != 0),
                ));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_NULL | SQSaveLoadType::SQSL_INSTANCE => {
            if let Some(data) = data {
                data.push(ScriptDataItem::save_load_type(SQSaveLoadType(
                    script_sl_byte,
                )));
            }
            Ok(true)
        }

        SQSaveLoadType::SQSL_ARRAY_TABLE_END => {
            if let Some(data) = data {
                data.push(ScriptDataItem::save_load_type(SQSaveLoadType(
                    script_sl_byte,
                )));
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

    let mut items = vec![ScriptDataItem::scalar(
        ScriptDataKind::SQ_INTEGER,
        i64::from(version),
    )];
    load_objects(services, Some(&mut items))?;
    Ok(Some(ScriptData {
        items: NativeVec::from_vec(items),
        front: 0,
    }))
}

/// `ScriptInstance::SaveEmpty` for its native caller, `ScriptInstance::Save`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_instance_save_empty(
    services: &OpenTTDSaveLoadServices,
) -> OpenTTDRustSaveLoadStatus {
    crate::saveload::status(save_empty(services))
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
    /// The command post, through the scanner table's shared table.
    fn command_post(&self) -> &'static crate::command_post::Services {
        ((self.scanner)().shared().command_post)()
    }

    /// The company table, through the command post's command table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn companies(&self) -> &'static crate::company::Services {
        // SAFETY: The command table's company table lives for the process.
        unsafe { &*(((self.command_post().command)()).company)() }
    }

    /// The script scanner table.
    pub(crate) fn scanner(&self) -> &'static crate::script_scanner::Services {
        (self.scanner)()
    }

    /// The world generation table, through the command post's session table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn world(&self) -> &'static crate::genworld::WorldServices {
        // SAFETY: The world generation table lives for the process.
        unsafe { &*(((self.command_post().session)()).world)() }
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
        l.companies()
            .shared
            .settings()
            .script_max_opcode_till_suspend(),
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

/// `Backup<CompanyID> cur_company(_current_company, ...)` (`core/backup_type.hpp`) at the
/// cores' sites. Dropped while still valid, as on a raise, it prints the original's line at
/// `Debug(misc, 0)` with its own site, then restores.
pub(crate) struct CompanyBackup {
    /// The table that writes `_current_company`.
    finance: &'static FinanceServices,
    /// The backed-up value.
    original_value: CompanyID,
    /// The construction's source location.
    location: &'static Location<'static>,
    /// Whether the backup still restores.
    valid: bool,
}

impl CompanyBackup {
    /// `Backup(original)`: backup variable.
    #[track_caller]
    pub(crate) fn new(s: &'static crate::company::Services) -> Self {
        Self {
            finance: s.finance,
            original_value: CompanyID::from_base((s.shared.current_company)()),
            location: Location::caller(),
            valid: true,
        }
    }

    /// `Backup(original, new_value)`: backup variable and switch to new value.
    #[track_caller]
    pub(crate) fn with(s: &'static crate::company::Services, new_value: CompanyID) -> Self {
        let backup = Self::new(s);
        (backup.finance.set_current_company)(new_value.base());
        backup
    }

    /// `Change`: change the value of the variable while it is backed up.
    pub(crate) fn change(&self, new_value: CompanyID) {
        native_assert!(self.valid);
        (self.finance.set_current_company)(new_value.base());
    }

    /// `Revert`: revert the variable to its original value, but do not mark it restored.
    fn revert(&self) {
        native_assert!(self.valid);
        (self.finance.set_current_company)(self.original_value.base());
    }

    /// `Trash`: trash the backup; the variable is no longer restored.
    fn trash(&mut self) {
        native_assert!(self.valid);
        self.valid = false;
    }

    /// `Restore`: restore the variable.
    pub(crate) fn restore(mut self) {
        self.restore_in_place();
    }

    /// `Restore` on a borrowed backup, for [`Drop`].
    fn restore_in_place(&mut self) {
        self.revert();
        self.trash();
    }
}

impl Drop for CompanyBackup {
    /// `~Backup`: check whether the variable was restored on object destruction.
    fn drop(&mut self) {
        /* Check whether restoration was done */
        if self.valid {
            /* We cannot assert here, as missing restoration is 'normal' when exceptions are
             * thrown. Exceptions are especially used to abort world generation. */
            debug!(
                misc,
                0,
                "{}:{}: Backed-up value was not restored!",
                self.location.file(),
                self.location.line()
            );
            self.restore_in_place();
        }
    }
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
        /// `Company::GetPoolSize()` of the test's company pool.
        pub(crate) static POOL_SIZE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    /// Every company is valid, for `AI::StartNew`'s assertion.
    extern "C" fn valid_company(_: u8) -> bool {
        true
    }
    extern "C" fn company_pool_size() -> usize {
        POOL_SIZE.get()
    }
    thread_local! {
        /// The company table of a test that sets none: a network client with an empty
        /// company pool, so the cores' entries and `AI::KillAll` return before any leaf.
        static CLIENT: &'static crate::company::Services = Box::leak(Box::new(crate::company::Services {
            finance: &crate::company::FinanceServices {
                networking: crate::test_tables::const_true0,
                ..crate::test_tables::FINANCE
            },
            shared: &crate::services::Services {
                company_valid: valid_company,
                ..crate::test_tables::SHARED
            },
            network_server: crate::test_tables::const_false0,
            ..crate::test_tables::COMPANY
        }));
    }
    #[expect(unsafe_code, reason = "the test's leaked table")]
    extern "C" fn companies() -> &'static crate::company::Services {
        let table = COMPANIES.with(|c| *c.borrow());
        if table.is_null() {
            CLIENT.with(|c| *c)
        } else {
            // SAFETY: The tests install leaked tables only.
            unsafe { &*table }
        }
    }
    thread_local! {
        /// The thread's scanner table, whose only route is the shared table's command post,
        /// and the command and session tables that post leads to.
        static TABLES: (
            &'static crate::script_scanner::Services,
            &'static crate::services::CommandServices,
            &'static crate::session::Services,
        ) = {
            use crate::test_tables::{unreachable1, unreachable2, unreachable4};
            let scanner: &'static _ = Box::leak(Box::new(crate::script_scanner::Services {
                shared: Box::leak(Box::new(crate::services::Services {
                    command_post: post,
                    ..crate::test_tables::SHARED
                })),
                ai_scanner_info_new: unreachable2,
                ai_scanner_library_new: unreachable2,
                game_scanner_info_new: unreachable2,
                game_scanner_library_new: unreachable2,
                info_delete: unreachable1,
                rescan_dir: unreachable2,
                scanner_delete: unreachable1,
                script_checksum: unreachable4,
                tar_scan: unreachable1,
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
    extern "C" fn post() -> &'static crate::command_post::Services {
        static POST: crate::command_post::Services = crate::command_post::Services {
            command,
            session,
            ..crate::test_tables::COMMAND_POST
        };
        &POST
    }
    extern "C" fn scanner() -> &'static crate::script_scanner::Services {
        TABLES.with(|t| t.0)
    }
    extern "C" fn command() -> &'static crate::services::CommandServices {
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
        table.company_pool_size = company_pool_size;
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
            items: NativeVec::from_vec(vec![ScriptDataItem::scalar(
                ScriptDataKind::SQ_INTEGER,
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
