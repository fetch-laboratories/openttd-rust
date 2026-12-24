/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Script host owner (`script_instance.cpp`, `script_storage.hpp`, `script_object.cpp`,
//! `script_event.cpp`): lifecycle, suspension and callback state, the active instance,
//! company and command-mode context, pending command bytes, result, cost and error, and
//! the event FIFO. The Squirrel VM, its exceptions and object handles stay native: each
//! entry decides one step and returns, and the native frame runs VM calls, callbacks and
//! throws between steps, so no VM exception crosses Rust and no Rust access spans one.
//!
//! Every entry is serialized by the game-state mutex. A `Host` is the first field of its
//! boxed `Owner`; native code holds the `Host` pointer from `openttd_rust_script_host_new`
//! until `openttd_rust_script_host_free` and reads or writes its fields in place. While a
//! script API call runs, `Context::active` is the live host of the calling instance
//! (`ScriptObject::ActiveInstance`), and no other reference to it is live during a Rust
//! entry. Exported predicates return `u8` 0 or 1 (see `command.rs`).

use std::collections::VecDeque;

use crate::command_type::Commands;
use crate::company_type::CompanyID;
use crate::game_state::GameState;
use crate::map_func::World;
use crate::rail_type::RailType;
use crate::road_type::RoadType;
use crate::script_companymode;
use crate::script_types::ScriptErrorType;
use crate::services::{CommandCost, CommandServices};
use crate::services_assert::native_check;
use crate::strings_type::StringID;

/// Opaque native `ScriptInstance`.
pub struct ScriptInstance {
    _private: [u8; 0],
}
/// Opaque native `ScriptObject` owning a command mode.
pub struct ScriptObject {
    _private: [u8; 0],
}
/// Opaque native `Script_SuspendCallbackProc`; stored here and called only natively.
pub struct ScriptCallback {
    _private: [u8; 0],
}
/// Opaque reference-counted native `ScriptEvent`.
pub struct ScriptEvent {
    _private: [u8; 0],
}

/// No mode object: `ScriptStorage::mode` or `async_mode` is null.
const MODE_NONE: u8 = 0;
/// A mode procedure returning true: `ScriptExecMode` or `ScriptAsyncMode(true)`.
const MODE_EXEC: u8 = 1;
/// A mode procedure returning false: `ScriptTestMode` or `ScriptAsyncMode(false)`.
const MODE_TEST: u8 = 2;

/// The maximum recursive depth for items stored in the savegame (`script_instance.hpp`).
pub(crate) const SQUIRREL_MAX_DEPTH: u32 = 25;

/// What `ScriptObject::DoCommandProcessResult` does after its accounting; the native
/// `OpenTTDScriptOutcome` (`script_host_ffi.h`) mirrors these values.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Outcome(pub u8);
impl Outcome {
    /// Return false.
    pub const FAILED: Self = Self(0);
    /// Return true.
    pub const DONE: Self = Self(1);
    /// Call the callback and throw its stack result.
    pub const CALLBACK: Self = Self(2);
    /// Charge the nominal asynchronous fee, then call the callback and throw.
    pub const CHARGED_CALLBACK: Self = Self(3);
    /// Throw `Script_Suspend(suspend, callback)`.
    pub const SUSPEND: Self = Self(4);
}

crate::abi::shared_records! {
    fn abi_record;
    /// Per-instance host state (`ScriptInstance` lifecycle fields and `ScriptStorage`).
    "OpenTTDScriptHost" ["script"] => pub struct Host {
        /// Native instance owning this host.
        pub instance: *mut ScriptInstance => class,
        /// Callback to call in the next tick the script runs.
        pub callback: *mut ScriptCallback,
        /// Object owning the current build mode.
        pub mode_instance: *mut ScriptObject => class,
        /// Object owning the current asynchronous mode.
        pub async_mode_instance: *mut ScriptObject => class,
        /// Extra data returned by the last command.
        pub last_cmd_ret: *const u8,
        /// Byte count of `last_cmd_ret`.
        pub last_cmd_ret_size: usize,
        /// Values that survive a callback; `callback_value_size` are initialized.
        pub callback_value: *mut i32,
        /// Element count of `callback_value`.
        pub callback_value_size: usize,
        /// Log data storage: the instance's log lines, oldest first.
        pub log_data: *mut crate::script_log::LogLine,
        /// Line count of `log_data`.
        pub log_data_size: usize,
        /// Costs the script is tracking (`OverflowSafeInt64`).
        pub costs: i64,
        /// Cost of the last command.
        pub last_cost: i64,
        /// Ticks to suspend; negative values wait for a network command.
        pub suspend: i32,
        /// `ScriptController::ticks`.
        pub ticks: u32,
        /// Ticks of delay each command has.
        pub delay: u32,
        /// The last error of the command.
        pub last_error: ScriptErrorType,
        /// The current company.
        pub company: CompanyID,
        /// The root company, the company that the script really belongs to.
        pub root_company: CompanyID,
        /// The current roadtype we build.
        pub road_type: RoadType,
        /// The current railtype we build.
        pub rail_type: RailType,
        /// `MODE_*` build mode (`script_host_ffi.h`).
        pub mode: u8,
        /// `MODE_*` asynchronous mode.
        pub async_mode: u8,
        /// Whether commands may suspend the script.
        pub allow_do_command: bool,
        /// Result of the last command.
        pub last_command_res: bool,
        /// Whether the script constructor ran.
        pub is_started: bool,
        /// Whether the script stopped.
        pub is_dead: bool,
        /// Whether the script is paused.
        pub is_paused: bool,
        /// Whether the instance is being destructed.
        pub in_shutdown: bool,
        /// Whether save data is on the Squirrel stack.
        pub is_save_data_on_stack: bool,
    }
    /// Process-wide `ScriptObject::ActiveInstance::active`.
    "OpenTTDScriptContext" ["script"] => pub struct Context {
        /// Host of the active instance, or null.
        pub active: *mut Host,
    }
    /// `ScriptInstance::DoCommandCallback`'s parameters after its result. The native caller
    /// keeps both spans alive for the call; Rust keeps no pointer into them.
    "OpenTTDScriptCommandCallback" ["script"] => pub struct CommandCallback {
        /// The data that was sent to the command.
        pub data: *const u8,
        /// Byte count of `data`.
        pub data_size: usize,
        /// The extra data the command returned.
        pub result_data: *const u8,
        /// Byte count of `result_data`.
        pub result_data_size: usize,
        /// The command that was executed.
        pub cmd: Commands,
    }
    /// `ScriptObject::DoCommandPrep`'s decisions after its `CanSuspend` check.
    "OpenTTDScriptPrep" ["script"] => pub struct Prep {
        /// The company precondition failed.
        pub rejected: bool,
        /// Only the estimate costs are of interest.
        pub estimate_only: bool,
        /// The command is executed asynchronously.
        pub asynchronous: bool,
        /// The game is networked and not generating the world.
        pub networking: bool,
    }
    /// `ScriptObject::DoCommandProcessResult`'s decision with its suspension time.
    "OpenTTDScriptProcessed" ["script"] => pub struct Processed {
        /// What the native caller does next.
        pub outcome: Outcome,
        /// Ticks to suspend for `Outcome::SUSPEND`.
        pub suspend: i32,
    }
}

/// Native leaves of the host.
#[repr(C)]
pub struct Services {
    /// Shared command, company and result services.
    pub command: &'static CommandServices,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptHostServices" ["script"] => Services {
        command,
    };
}

/// The boxed owner whose first field native code holds as the `Host`.
#[repr(C)]
struct Owner {
    host: Host,
    /// The last data passed to a command.
    last_data: Vec<u8>,
    /// The last cmd passed to a command.
    last_cmd: Commands,
    /// The extra data returned by the last command, published as `host.last_cmd_ret`.
    last_cmd_ret: Vec<u8>,
    /// The values which need to survive a callback, published as `host.callback_value`.
    callback_value: Vec<i32>,
    /// Event queue for this script.
    event_queue: VecDeque<*mut ScriptEvent>,
    /// Log data storage, published as `host.log_data`.
    log_data: Vec<crate::script_log::LogLine>,
}

impl Owner {
    /// `ScriptStorage::ScriptStorage` and `ScriptInstance`'s lifecycle defaults for
    /// `instance`.
    fn new(instance: *mut ScriptInstance) -> Box<Self> {
        Box::new(Self {
            host: Host {
                instance,
                callback: std::ptr::null_mut(),
                mode_instance: std::ptr::null_mut(),
                async_mode_instance: std::ptr::null_mut(),
                last_cmd_ret: std::ptr::null(),
                last_cmd_ret_size: 0,
                callback_value: std::ptr::null_mut(),
                callback_value_size: 0,
                log_data: std::ptr::null_mut(),
                log_data_size: 0,
                costs: 0,
                last_cost: 0,
                suspend: 0,
                ticks: 0,
                delay: 1,
                last_error: ScriptErrorType::ERR_NONE,
                company: crate::company_type::Owner::INVALID_OWNER,
                root_company: crate::company_type::Owner::INVALID_OWNER,
                road_type: RoadType::INVALID_ROADTYPE,
                rail_type: RailType::INVALID_RAILTYPE,
                mode: MODE_NONE,
                async_mode: MODE_NONE,
                allow_do_command: true,
                last_command_res: true,
                is_started: false,
                is_dead: false,
                is_paused: false,
                in_shutdown: false,
                is_save_data_on_stack: false,
            },
            last_data: Vec::new(),
            last_cmd: Commands::CMD_END,
            last_cmd_ret: Vec::new(),
            callback_value: Vec::new(),
            event_queue: VecDeque::new(),
            log_data: Vec::new(),
        })
    }
}

static CONTEXT: GameState<Context> = GameState::new(Context {
    active: std::ptr::null_mut(),
});

/// # Safety
/// `host` came from `openttd_rust_script_host_new` and is not yet freed; no other
/// reference to its owner is live.
#[allow(unsafe_code, reason = "the native host pointer's owner")]
unsafe fn owner<'a>(host: *mut Host) -> &'a mut Owner {
    // SAFETY: `Host` is the first field of the `repr(C)` boxed `Owner`.
    unsafe { &mut *host.cast::<Owner>() }
}

/// The entry's `World`, built once from the host table's shared services.
pub(crate) fn world(s: &Services) -> World<'_> {
    World::new(s.command.shared)
}

/// The company table: `_networking`, `_network_server` and the company pool.
#[expect(unsafe_code, reason = "the company table the command table returns")]
pub(crate) fn company_services(s: &Services) -> &'static crate::company::Services {
    // SAFETY: The command table names the process-lifetime company table.
    unsafe { &*(s.command.company)() }
}

/// The engine table: the engine pool, its queries and the type availability.
#[expect(unsafe_code, reason = "the engine table the company table returns")]
pub(crate) fn engines(s: &Services) -> &'static crate::engine::Services {
    // SAFETY: The company table names the process-lifetime engine table.
    unsafe { &*(company_services(s).engines)() }
}

/// The base vehicle table: the vehicle operations, the orders table and the visit table.
pub(crate) fn vehicles(s: &Services) -> &'static crate::vehicle::VehicleServices {
    engines(s).capabilities.vehicles
}

/// The objectives table: the goal, story page and league pools.
pub(crate) fn objectives(s: &Services) -> &'static crate::objectives::Services {
    (company_services(s).objectives)()
}

/// Process-wide active-instance context, read in place natively.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_context() -> *mut Context {
    CONTEXT.get()
}

/// `ScriptObject::GetStorage`: get the storage of the active instance, through
/// `ScriptObject::GetActiveInstance`, which asserts that an instance is active.
#[allow(unsafe_code, reason = "the process-wide active-instance context")]
fn get_storage() -> *mut Host {
    // SAFETY: the context is process-wide state serialized by the game-state mutex.
    let active = unsafe { (*CONTEXT.get()).active };
    native_check!(!active.is_null());
    active
}

/// The owner of the active instance's storage, for the `ScriptObject` statics that reach
/// its Rust-only members.
/// # Safety
/// The module's active-instance contract: an instance is active and no other reference to
/// its owner is live while the returned borrow is.
#[allow(unsafe_code, reason = "the active instance's host owner")]
unsafe fn get_storage_owner<'a>() -> &'a mut Owner {
    // SAFETY: caller contract.
    unsafe { owner(get_storage()) }
}

/// `ScriptObject::SetLastError`: store the latest result of a command.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn set_last_error(last_error: ScriptErrorType) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).last_error = last_error };
}

/// `ScriptLog::Log`'s update of `ScriptObject::GetLogData` of the active instance: drop the
/// first line when the log holds `max_lines`, append `line`, and publish the lines; returns
/// the instance's root company.
#[expect(unsafe_code, reason = "the active instance's host owner")]
pub(crate) fn append_log_line(line: crate::script_log::LogLine, max_lines: usize) -> CompanyID {
    // SAFETY: the module's active-instance contract; the borrow ends with this entry.
    let o = unsafe { get_storage_owner() };
    if o.log_data.len() >= max_lines {
        o.log_data.remove(0);
    }
    o.log_data.push(line);
    o.host.log_data = o.log_data.as_mut_ptr();
    o.host.log_data_size = o.log_data.len();
    o.host.root_company
}

/// A copy of the active instance's log lines, for tests: each line's text, type and width.
#[cfg(test)]
#[expect(unsafe_code, reason = "the active instance's host owner")]
pub(crate) fn log_data_snapshot() -> Vec<(Vec<u8>, crate::script_log::ScriptLogType, u32)> {
    // SAFETY: the module's active-instance contract; the borrow ends with the copy.
    let o = unsafe { get_storage_owner() };
    o.log_data
        .iter()
        .map(|line| (line.text.to_vec(), line.r#type, line.width))
        .collect()
}

/// The first member destruction of `ScriptStorage::~ScriptStorage`: `log_data`, declared after
/// `event_queue`, goes before the queue releases its events.
///
/// # Safety
/// `host` is live, and its owner reached by no other borrow during the call.
#[expect(unsafe_code, reason = "the exported symbol and the host's owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_host_release_log(host: *mut Host) {
    // SAFETY: The caller's contract.
    let o = unsafe { owner(host) };
    o.log_data = Vec::new();
    o.host.log_data = o.log_data.as_mut_ptr();
    o.host.log_data_size = 0;
}

/// `ScriptObject::GetLastError`: get the latest stored result of a command.
#[expect(unsafe_code, reason = "the active instance's host")]
pub(crate) fn get_last_error() -> ScriptErrorType {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).last_error }
}

/// `ScriptObject::SetLastCost`: set the cost of the last command.
#[allow(unsafe_code, reason = "the active instance's host")]
fn set_last_cost(last_cost: i64) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).last_cost = last_cost };
}

/// `ScriptObject::IncreaseDoCommandCosts`: increase the current value of the `DoCommand` costs
/// counter (`OverflowSafeInt64`).
#[allow(unsafe_code, reason = "the active instance's host")]
fn increase_do_command_costs(value: i64) {
    // SAFETY: the module's active-instance contract; the borrow ends at the statement.
    crate::overflowsafe_type::add_i64(unsafe { &mut (*get_storage()).costs }, value);
}

/// `ScriptObject::SetLastCommandRes`: store the result of the last command.
#[allow(unsafe_code, reason = "the active instance's host")]
fn set_last_command_res(res: bool) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).last_command_res = res };
}

/// `ScriptObject::GetDoCommandDelay`: get the delay of each command.
#[allow(unsafe_code, reason = "the active instance's host")]
fn get_do_command_delay() -> u32 {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).delay }
}

/// `ScriptObject::GetDoCommandMode`: the current build mode, as its `MODE_*` value.
#[allow(unsafe_code, reason = "the active instance's host")]
fn get_do_command_mode() -> u8 {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).mode }
}

/// `ScriptObject::GetDoCommandAsyncMode`: the current asynchronous mode, as its `MODE_*`
/// value.
#[allow(unsafe_code, reason = "the active instance's host")]
fn get_do_command_async_mode() -> u8 {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).async_mode }
}

/// `ScriptObject::SetRoadType`: store the current roadtype.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn set_road_type(road_type: RoadType) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).road_type = road_type };
}

/// `ScriptObject::GetRoadType`: get the current roadtype.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn get_road_type() -> RoadType {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).road_type }
}

/// `ScriptObject::SetRailType`: store the current railtype.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn set_rail_type(rail_type: RailType) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).rail_type = rail_type };
}

/// `ScriptObject::GetRailType`: get the current railtype.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn get_rail_type() -> RailType {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).rail_type }
}

/// `ScriptObject::GetCompany`: get the current company we are executing commands for.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn get_company() -> CompanyID {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).company }
}

/// `ScriptObject::GetRootCompany`: get the root company, the company that the script is really
/// running under / for.
#[expect(unsafe_code, reason = "the active instance's host")]
pub(crate) fn get_root_company() -> CompanyID {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).root_company }
}

/// `ScriptObject::SetLastCommand`: store the latest command executed by the script, in the
/// storage `s` its caller resolved.
fn set_last_command(s: &mut Owner, data: &[u8], cmd: Commands) {
    s.last_data.clear();
    s.last_data.extend_from_slice(data);
    s.last_cmd = cmd;
}

/// `ScriptObject::CheckLastCommand`: check if it's the latest command executed by the
/// script.
#[allow(unsafe_code, reason = "the active instance's host owner")]
fn check_last_command(data: &[u8], cmd: Commands) -> bool {
    // SAFETY: the module's active-instance contract; the borrow ends here.
    let s = unsafe { get_storage_owner() };
    if s.last_cmd != cmd {
        return false;
    }
    if s.last_data.as_slice() != data {
        return false;
    }
    true
}

/// `ScriptObject::SetLastCommandResData`: store the extra data returned by the last command.
#[allow(unsafe_code, reason = "the active instance's host owner")]
fn set_last_command_res_data(data: &[u8]) {
    // SAFETY: the module's active-instance contract; the borrow ends here.
    let s = unsafe { get_storage_owner() };
    s.last_cmd_ret.clear();
    s.last_cmd_ret.extend_from_slice(data);
    s.host.last_cmd_ret = s.last_cmd_ret.as_ptr();
    s.host.last_cmd_ret_size = s.last_cmd_ret.len();
}

/// `ScriptStorage::ScriptStorage` for `instance`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_host_new(instance: *mut ScriptInstance) -> *mut Host {
    Box::into_raw(Owner::new(instance)).cast::<Host>()
}

/// Free the owner `ScriptStorage::~ScriptStorage` leaves. The native deleter has released
/// every queued event first, in its own `std::queue`'s order.
/// # Safety
/// `host` is live and unused afterwards.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_host_free(host: *mut Host) {
    // SAFETY: the caller transfers the box back.
    drop(unsafe { Box::from_raw(host.cast::<Owner>()) });
}

/// Next step of `ScriptInstance::GameLoop` after its dead and crash checks.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Return; the script is paused or suspended.
    Idle = 0,
    /// Call the stored callback.
    Callback = 1,
    /// Pop the save data, then call the stored callback.
    PopCallback = 2,
    /// Run the constructor, `Load` and `Start`, then mark the script started.
    Start = 3,
    /// Resume the VM.
    Resume = 4,
    /// Pop the save data, then resume the VM.
    PopResume = 5,
}

/// `ScriptInstance::GameLoop` from the pause check to its callback or VM step; the native
/// frame runs the callback, the constructor, `Load`, `Start` and the VM.
/// # Safety
/// `host` is the live host of the active instance.
#[allow(unsafe_code, reason = "the native host pointer's owner")]
unsafe fn game_loop(host: *mut Host, s: &Services) -> Step {
    {
        // SAFETY: caller contract; the borrow ends before `GetCompany` and the native setter.
        let h = unsafe { &mut owner(host).host };
        if h.is_paused {
            return Step::Idle;
        }
        h.ticks = h.ticks.wrapping_add(1);

        if h.suspend < -1 {
            h.suspend += 1; // Multiplayer suspend, increase up to -1.
        }
        if h.suspend < 0 {
            return Step::Idle; // Multiplayer suspend, wait for Continue().
        }
        h.suspend -= 1;
        if h.suspend > 0 {
            return Step::Idle; // Singleplayer suspend, decrease to 0.
        }
    }

    (s.command.finance.set_current_company)(get_company().base());

    // SAFETY: caller contract; no other borrow is live.
    let h = unsafe { &mut owner(host).host };
    /* If there is a callback to call, call that first */
    if !h.callback.is_null() {
        return if h.is_save_data_on_stack {
            Step::PopCallback
        } else {
            Step::Callback
        };
    }
    game_loop_after_callback(h)
}

/// `ScriptInstance::GameLoop` after its callback step: clear the suspension and choose
/// between starting and resuming.
fn game_loop_after_callback(h: &mut Host) -> Step {
    h.suspend = 0;
    h.callback = std::ptr::null_mut();

    if !h.is_started {
        Step::Start
    } else if h.is_save_data_on_stack {
        Step::PopResume
    } else {
        Step::Resume
    }
}

/// `ScriptInstance::GameLoop`'s `catch (Script_Suspend &e)`: suspend for `time` ticks, then
/// call `callback`.
fn suspend(h: &mut Host, time: i32, callback: *mut ScriptCallback) {
    h.suspend = time;
    h.callback = callback;
}

/// `ScriptInstance::Continue`: a script in multiplayer waits for the server to handle its
/// `DoCommand`; this resumes it.
fn continue_(h: &mut Host) {
    native_check!(h.suspend < 0);
    h.suspend = h.suspend.wrapping_neg().wrapping_sub(1);
}

/// `ScriptObject::SetCompany`: set the current company to execute commands for or request
/// information about.
fn set_company(h: &mut Host, s: &Services, company: CompanyID) {
    if h.root_company == crate::company_type::Owner::INVALID_OWNER {
        h.root_company = company;
    }
    h.company = company;

    (s.command.finance.set_current_company)(company.base());
}

/// `ScriptObject::SetCallbackVariable`: set the value of one of the callback variables, in the
/// active instance's storage.
#[expect(unsafe_code, reason = "the active instance's host owner")]
pub(crate) fn set_callback_variable(index: i32, value: i32) {
    // SAFETY: the module's active-instance contract; the borrow ends here.
    store_callback_variable(unsafe { get_storage_owner() }, index, value);
}

/// `ScriptObject::GetCallbackVariable`: get the variable that is used by callback functions to
/// pass information. The index is unchecked, as `std::vector::operator[]` is; callers read an
/// index they set before suspending.
#[expect(
    unsafe_code,
    reason = "the active instance's published callback values"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "ScriptObject::GetCallbackVariable's callback_value[index]"
)]
pub(crate) fn get_callback_variable(index: i32) -> i32 {
    // SAFETY: the module's active-instance contract; `callback_value` is the owner's vector,
    // published by its setter, and the read ends here.
    unsafe { *(*get_storage()).callback_value.add(index as usize) }
}

/// The body of `ScriptObject::SetCallbackVariable`, on the storage `o` its caller resolved.
#[allow(
    clippy::cast_sign_loss,
    reason = "ScriptObject::SetCallbackVariable's static_cast<size_t>(index) and resize(index + 1)"
)]
fn store_callback_variable(o: &mut Owner, index: i32, value: i32) {
    if index as usize >= o.callback_value.len() {
        o.callback_value.resize(index.wrapping_add(1) as usize, 0);
    }
    o.callback_value[index as usize] = value;
    o.host.callback_value = o.callback_value.as_mut_ptr();
    o.host.callback_value_size = o.callback_value.len();
}

/// `ScriptObject::DoCommandPrep` after its `CanSuspend` check.
fn do_command_prep(s: &Services) -> Prep {
    /* Are we only interested in the estimate costs? */
    let estimate_only = get_do_command_mode() == MODE_TEST;

    /* Should the command be executed asynchronously? */
    let asynchronous = get_do_command_async_mode() == MODE_EXEC;

    let networking = (s.command.finance.networking)() && !crate::genworld::generating();

    if !script_companymode::is_deity() && !script_companymode::is_valid(s.command.shared) {
        set_last_error(ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY);
        return Prep {
            rejected: true,
            estimate_only,
            asynchronous,
            networking,
        };
    }

    Prep {
        rejected: false,
        estimate_only,
        asynchronous,
        networking,
    }
}

/// `ScriptObject::DoCommandProcessResult` up to its callback and throws, which the native
/// caller runs on the returned decision.
fn do_command_process_result(
    s: &Services,
    res: *const CommandCost,
    estimate_only: bool,
    asynchronous: bool,
) -> Processed {
    let c = s.command.cost;
    let done = |outcome, suspend| Processed { outcome, suspend };

    /* We failed; set the error and bail out */
    if !(c.success)(res) {
        set_last_error(crate::script_error::string_to_error(StringID::from_base(
            (c.error_message)(res),
        )));
        return done(Outcome::FAILED, 0);
    }

    /* No error, then clear it. */
    set_last_error(ScriptErrorType::ERR_NONE);

    /* Estimates, update the cost for the estimate and be done */
    if estimate_only {
        increase_do_command_costs((c.money)(res));
        return done(Outcome::DONE, 0);
    }

    /* Costs of this operation. */
    set_last_cost((c.money)(res));
    set_last_command_res(true);

    if crate::genworld::generating() || asynchronous {
        increase_do_command_costs((c.money)(res));
        /* Charge a nominal fee for asynchronously executed commands, when not generating.
         * Then insert the return value into the stack and throw a control code that the
         * return value in the stack should be used. */
        let outcome = if crate::genworld::generating() {
            Outcome::CALLBACK
        } else {
            Outcome::CHARGED_CALLBACK
        };
        return done(outcome, 0);
    }
    if (s.command.finance.networking)() {
        /* Suspend the script till the command is really executed. */
        return done(
            Outcome::SUSPEND,
            get_do_command_delay().cast_signed().wrapping_neg(),
        );
    }
    increase_do_command_costs((c.money)(res));

    /* Suspend the script player for 1+ ticks, so it simulates multiplayer. This
     *  both avoids confusion when a developer launched the script in a
     *  multiplayer game, but also gives time for the GUI and human player
     *  to interact with the game. */
    done(Outcome::SUSPEND, get_do_command_delay().cast_signed())
}

/// `ScriptInstance::DoCommandCallback` after its active-instance scope and debug line.
/// Returns false when the command differs and the script must terminate.
#[allow(unsafe_code, reason = "the active instance's host owner")]
fn do_command_callback(
    s: &Services,
    result: *const CommandCost,
    data: &[u8],
    result_data: &[u8],
    cmd: Commands,
) -> bool {
    if !check_last_command(data, cmd) {
        return false;
    }

    let c = s.command.cost;
    set_last_command_res((c.success)(result));
    set_last_command_res_data(result_data);

    /* The original tests `result.Failed()` first; the branches are its two. */
    if (c.success)(result) {
        increase_do_command_costs((c.money)(result));
        set_last_cost((c.money)(result));
    } else {
        set_last_error(crate::script_error::string_to_error(StringID::from_base(
            (c.error_message)(result),
        )));
    }

    // SAFETY: the module's active-instance contract; the borrow ends at the statement.
    set_last_command(unsafe { get_storage_owner() }, &[], Commands::CMD_END);

    true
}

/// `ScriptEventController::GetNextEvent`: get the next event, or null.
fn get_next_event(o: &mut Owner) -> *mut ScriptEvent {
    o.event_queue.pop_front().unwrap_or(std::ptr::null_mut())
}

/// `ScriptEventController::IsEventWaiting`: check if there is an event waiting.
fn is_event_waiting(o: &Owner) -> bool {
    !o.event_queue.is_empty()
}

// The exports below are the native facade's shims: each dereferences the host the facade
// passes, or reads the active instance, and calls the body.

/// `ScriptInstance::GameLoop`'s Rust steps.
/// # Safety
/// `host` is the live host of the active instance.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_loop(host: *mut Host, s: &Services) -> Step {
    // SAFETY: caller contract.
    unsafe { game_loop(host, s) }
}

/// `ScriptInstance::GameLoop` after its callback returned.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_callback_done(host: *mut Host) -> Step {
    // SAFETY: caller contract.
    game_loop_after_callback(unsafe { &mut owner(host).host })
}

/// A caught `Script_Suspend`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_suspend(
    host: *mut Host,
    time: i32,
    callback: *mut ScriptCallback,
) {
    // SAFETY: caller contract.
    suspend(unsafe { &mut owner(host).host }, time, callback);
}

/// `ScriptInstance::Continue`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_continue(host: *mut Host) {
    // SAFETY: caller contract; the assertion leaf does not reach the host.
    continue_(unsafe { &mut owner(host).host });
}

/// `ScriptObject::SetCompany`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_company(
    host: *mut Host,
    s: &Services,
    company: CompanyID,
) {
    // SAFETY: caller contract; the company setter leaf does not reach the host.
    set_company(unsafe { &mut owner(host).host }, s, company);
}

/// `ScriptObject::SetCallbackVariable`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_callback_value(
    host: *mut Host,
    index: i32,
    value: i32,
) {
    // SAFETY: caller contract.
    store_callback_variable(unsafe { owner(host) }, index, value);
}

/// `ScriptObject::SetLastCommand`, after its debug line, on the storage it resolved.
/// # Safety
/// `host` is the active instance's live host; `data` is a readable span of `size` bytes.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_last_command(
    host: *mut Host,
    data: *const u8,
    size: usize,
    cmd: Commands,
) {
    // SAFETY: caller contract.
    let (s, data) = unsafe { (owner(host), crate::byte_strings::borrowed(data, size)) };
    set_last_command(s, data, cmd);
}

/// `ScriptObject::SetLastCommandResData`.
/// # Safety
/// An instance is active; `data` is a readable span of `size` bytes.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_result(data: *const u8, size: usize) {
    // SAFETY: caller contract.
    set_last_command_res_data(unsafe { crate::byte_strings::borrowed(data, size) });
}

/// `ScriptObject::DoCommandPrep` after its `CanSuspend` check, written to `prep`.
/// # Safety
/// An instance is active; `prep` is writable.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_prep(s: &Services, prep: *mut Prep) {
    let decided = do_command_prep(s);
    // SAFETY: caller contract.
    unsafe { prep.write(decided) };
}

/// `ScriptObject::DoCommandProcessResult` up to its callback and throws, written to
/// `processed`.
/// # Safety
/// An instance is active; `result` is a live native result; `processed` is writable.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_result(
    s: &Services,
    result: *const CommandCost,
    estimate_only: bool,
    asynchronous: bool,
    processed: *mut Processed,
) {
    let decided = do_command_process_result(s, result, estimate_only, asynchronous);
    // SAFETY: caller contract.
    unsafe { processed.write(decided) };
}

/// `ScriptInstance::DoCommandCallback` after its active-instance scope. Returns 0 when the
/// command differs and the script must terminate.
/// # Safety
/// The instance is active; `result` is a live native result; `args` and both its spans are
/// readable for the call.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_done(
    s: &Services,
    result: *const CommandCost,
    args: *const CommandCallback,
) -> u8 {
    // SAFETY: caller contract; the spans live for the call.
    let (args, data, result_data) = unsafe {
        let args = &*args;
        (
            args,
            crate::byte_strings::borrowed(args.data, args.data_size),
            crate::byte_strings::borrowed(args.result_data, args.result_data_size),
        )
    };
    u8::from(do_command_callback(s, result, data, result_data, args.cmd))
}

/// `ScriptEventController::InsertEvent`'s push on the queue of `host`; the caller added the
/// reference the queue holds. `ScriptInstance::InsertEvent`'s `ActiveInstance` scope is not
/// needed: the push names its host and allocates nothing in the VM.
#[allow(unsafe_code, reason = "the live host's owner")]
pub(crate) fn insert_event(host: *mut Host, event: *mut ScriptEvent) {
    // SAFETY: `host` is a running instance's live host; the borrow ends with the push.
    unsafe { owner(host) }.event_queue.push_back(event);
}

/// `ScriptEventController::GetNextEvent`, with the queue's reference.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_pop(host: *mut Host) -> *mut ScriptEvent {
    // SAFETY: caller contract.
    get_next_event(unsafe { owner(host) })
}

/// `ScriptEventController::IsEventWaiting`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_waiting(host: *mut Host) -> u8 {
    // SAFETY: caller contract.
    u8::from(is_event_waiting(unsafe { owner(host) }))
}

/// Test-only: an active script instance, as `ScriptObject::ActiveInstance` makes one.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// Run `f` with a fresh host executing as `company` active, with the default road and rail
    /// types, and free the host after. The context is process-wide: callers hold
    /// `town::tests::GLOBAL_LOCK`.
    #[expect(unsafe_code, reason = "the process-wide active-instance context")]
    pub(crate) fn with_active_host<R>(company: CompanyID, f: impl FnOnce() -> R) -> R {
        let mut owner = Owner::new(std::ptr::null_mut());
        owner.host.company = company;
        owner.host.road_type = RoadType::ROADTYPE_ROAD;
        owner.host.rail_type = RailType::RAILTYPE_RAIL;
        let host = Box::into_raw(owner).cast::<Host>();
        // SAFETY: The caller serializes the context.
        let saved = unsafe { std::mem::replace(&mut (*CONTEXT.get()).active, host) };
        let result = f();
        // SAFETY: As above.
        unsafe { (*CONTEXT.get()).active = saved };
        // SAFETY: `host` came from `Box::into_raw` and nothing else holds it.
        drop(unsafe { Box::from_raw(host.cast::<Owner>()) });
        result
    }

    /// The active instance's callback variables.
    #[expect(unsafe_code, reason = "the active instance's host owner")]
    pub(crate) fn callback_values() -> Vec<i32> {
        // SAFETY: The module's active-instance contract; the borrow ends here.
        unsafe { get_storage_owner() }.callback_value.clone()
    }

    /// `ScriptObject::GetLastError` of the active instance.
    #[expect(unsafe_code, reason = "the active instance's host")]
    pub(crate) fn last_error() -> ScriptErrorType {
        // SAFETY: The module's active-instance contract.
        unsafe { (*get_storage()).last_error }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_data_stays_marked_until_native_pop() {
        let mut o = Owner::new(std::ptr::null_mut());
        o.host.is_started = true;
        o.host.is_save_data_on_stack = true;
        assert_eq!(game_loop_after_callback(&mut o.host), Step::PopResume);
        // ScriptInstance::GameLoop clears this only after sq_poptop returns.
        assert!(o.host.is_save_data_on_stack);
    }
}
