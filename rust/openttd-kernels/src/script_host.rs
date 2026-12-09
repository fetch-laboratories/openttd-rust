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
    /// `ScriptError::StringToError`.
    pub string_to_error: extern "C" fn(StringID) -> ScriptErrorType,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptHostServices" ["script"] => Services {
        command,
        string_to_error,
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
                costs: 0,
                last_cost: 0,
                suspend: 0,
                ticks: 0,
                delay: 1,
                last_error: ScriptErrorType::ERR_NONE,
                company: CompanyID::INVALID,
                root_company: CompanyID::INVALID,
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

/// Process-wide active-instance context, read in place natively.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_context() -> *mut Context {
    CONTEXT.get()
}

/// `ScriptObject::GetStorage`: the host of the active instance.
#[allow(unsafe_code, reason = "the process-wide active-instance context")]
fn get_storage() -> *mut Host {
    // SAFETY: the context is process-wide state serialized by the game-state mutex.
    unsafe { (*CONTEXT.get()).active }
}

/// `ScriptObject::SetLastError`: store the latest result of a command.
#[allow(unsafe_code, reason = "the active instance's host")]
pub(crate) fn set_last_error(last_error: ScriptErrorType) {
    // SAFETY: the module's active-instance contract.
    unsafe { (*get_storage()).last_error = last_error };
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

/// `ScriptStorage::ScriptStorage` for `instance`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_host_new(instance: *mut ScriptInstance) -> *mut Host {
    Box::into_raw(Owner::new(instance)).cast::<Host>()
}

/// Free the owner `ScriptStorage::~ScriptStorage` leaves. The native deleter has popped
/// every queued event first and releases them in its own `std::queue`'s order.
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

/// `ScriptInstance::GameLoop` from the pause check to its callback or VM step.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_loop(host: *mut Host, s: &Services) -> Step {
    // SAFETY: caller contract; the borrow ends before the native setter.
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

    let company = h.company;
    let pending = !h.callback.is_null();
    let pop = pending && h.is_save_data_on_stack;
    (s.command.finance.set_current_company)(company.0);

    /* If there is a callback to call, call that first */
    if pending {
        return if pop {
            Step::PopCallback
        } else {
            Step::Callback
        };
    }
    // SAFETY: caller contract; no other borrow is live.
    game_loop_after_callback(unsafe { &mut owner(host).host })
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

/// `ScriptInstance::GameLoop` after its callback returned.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_callback_done(host: *mut Host) -> Step {
    // SAFETY: caller contract.
    game_loop_after_callback(unsafe { &mut owner(host).host })
}

/// A caught `Script_Suspend`: suspend for `time` ticks, then call `callback`.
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
    let h = unsafe { &mut owner(host).host };
    h.suspend = time;
    h.callback = callback;
}

/// `ScriptInstance::Continue`: a script in multiplayer waits for the server to handle its
/// `DoCommand`; this resumes it.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_continue(host: *mut Host) {
    // SAFETY: caller contract; the borrow ends before the assertion.
    let suspend = unsafe { owner(host).host.suspend };
    crate::services_assert::native_check(suspend < 0);
    // SAFETY: caller contract.
    unsafe { owner(host).host.suspend = suspend.wrapping_neg().wrapping_sub(1) };
}

/// `ScriptObject::SetCompany`: set the current company to execute commands for or request
/// information about.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_company(
    host: *mut Host,
    s: &Services,
    company: CompanyID,
) {
    // SAFETY: caller contract; the borrow ends before the native setter.
    let h = unsafe { &mut owner(host).host };
    if h.root_company == CompanyID::INVALID {
        h.root_company = company;
    }
    h.company = company;

    (s.command.finance.set_current_company)(company.0);
}

/// `ScriptObject::SetCallbackVariable`: set the value of one of the callback variables.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::cast_sign_loss,
    reason = "ScriptObject::SetCallbackVariable's static_cast<size_t>(index) and resize(index + 1)"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_callback_value(
    host: *mut Host,
    index: i32,
    value: i32,
) {
    // SAFETY: caller contract.
    let o = unsafe { owner(host) };
    if index as usize >= o.callback_value.len() {
        o.callback_value.resize(index.wrapping_add(1) as usize, 0);
    }
    o.callback_value[index as usize] = value;
    o.host.callback_value = o.callback_value.as_mut_ptr();
    o.host.callback_value_size = o.callback_value.len();
}

/// `ScriptObject::SetLastCommand`: store the latest command executed by the script.
fn set_last_command(o: &mut Owner, data: &[u8], cmd: Commands) {
    o.last_data.clear();
    o.last_data.extend_from_slice(data);
    o.last_cmd = cmd;
}

/// `ScriptObject::CheckLastCommand`: check if it's the latest command executed by the
/// script.
fn check_last_command(o: &Owner, data: &[u8], cmd: Commands) -> bool {
    if o.last_cmd != cmd {
        return false;
    }
    if o.last_data.as_slice() != data {
        return false;
    }
    true
}

/// `ScriptObject::SetLastCommandResData`: store the extra data returned by the last command.
fn set_last_command_res_data(o: &mut Owner, data: &[u8]) {
    o.last_cmd_ret.clear();
    o.last_cmd_ret.extend_from_slice(data);
    o.host.last_cmd_ret = o.last_cmd_ret.as_ptr();
    o.host.last_cmd_ret_size = o.last_cmd_ret.len();
}

/// `ScriptObject::SetLastCommand`, after its debug line.
/// # Safety
/// `host` is live; `data` is a readable span of `size` bytes.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_last_command(
    host: *mut Host,
    data: *const u8,
    size: usize,
    cmd: Commands,
) {
    // SAFETY: caller contract.
    let (o, data) = unsafe { (owner(host), crate::byte_strings::borrowed(data, size)) };
    set_last_command(o, data, cmd);
}

/// `ScriptObject::SetLastCommandResData`.
/// # Safety
/// `host` is live; `data` is a readable span of `size` bytes.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_set_result(
    host: *mut Host,
    data: *const u8,
    size: usize,
) {
    // SAFETY: caller contract.
    let (o, data) = unsafe { (owner(host), crate::byte_strings::borrowed(data, size)) };
    set_last_command_res_data(o, data);
}

/// `ScriptObject::DoCommandPrep` after its `CanSuspend` check, written to `prep`.
/// # Safety
/// `host` is the active instance's live host; `prep` is writable.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_prep(
    host: *mut Host,
    s: &Services,
    prep: *mut Prep,
) {
    // SAFETY: caller contract; copies end the borrow.
    let (mode, async_mode) = unsafe {
        let h = &owner(host).host;
        (h.mode, h.async_mode)
    };

    /* Are we only interested in the estimate costs? */
    let estimate_only = mode == MODE_TEST;

    /* Should the command be executed asynchronously? */
    let asynchronous = async_mode == MODE_EXEC;

    let networking = (s.command.finance.networking)() && !crate::genworld::generating();

    let rejected =
        !script_companymode::is_deity() && !script_companymode::is_valid(s.command.shared);
    if rejected {
        set_last_error(ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY);
    }

    // SAFETY: caller contract.
    unsafe {
        prep.write(Prep {
            rejected,
            estimate_only,
            asynchronous,
            networking,
        });
    }
}

/// `ScriptObject::DoCommandProcessResult` up to its callback and throws, written to
/// `processed`.
/// # Safety
/// `host` is live; `result` is a live native result; `processed` is writable.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_result(
    host: *mut Host,
    s: &Services,
    result: *const CommandCost,
    estimate_only: bool,
    asynchronous: bool,
    processed: *mut Processed,
) {
    // SAFETY: caller contract; no native call while borrowed.
    let outcome =
        unsafe { do_command_process_result(host, s, result, estimate_only, asynchronous) };
    // SAFETY: caller contract.
    unsafe { processed.write(outcome) };
}

/// `ScriptObject::DoCommandProcessResult`'s accounting and decision.
/// # Safety
/// As [`openttd_rust_script_command_result`].
#[allow(unsafe_code, reason = "the native host pointer's owner")]
unsafe fn do_command_process_result(
    host: *mut Host,
    s: &Services,
    res: *const CommandCost,
    estimate_only: bool,
    asynchronous: bool,
) -> Processed {
    let c = s.command.cost;
    let done = |outcome, suspend| Processed { outcome, suspend };

    /* We failed; set the error and bail out */
    if !(c.success)(res) {
        let error = (s.string_to_error)(StringID((c.error_message)(res)));
        // SAFETY: caller contract.
        unsafe { owner(host).host.last_error = error };
        return done(Outcome::FAILED, 0);
    }

    let cost = (c.money)(res);
    let generating = crate::genworld::generating();
    let networking = (s.command.finance.networking)();
    // SAFETY: caller contract; no native call while borrowed.
    let h = unsafe { &mut owner(host).host };

    /* No error, then clear it. */
    h.last_error = ScriptErrorType::ERR_NONE;

    /* Estimates, update the cost for the estimate and be done */
    if estimate_only {
        crate::overflowsafe_type::add_i64(&mut h.costs, cost);
        return done(Outcome::DONE, 0);
    }

    /* Costs of this operation. */
    h.last_cost = cost;
    h.last_command_res = true;

    if generating || asynchronous {
        crate::overflowsafe_type::add_i64(&mut h.costs, cost);
        /* Charge a nominal fee for asynchronously executed commands, when not generating.
         * Then insert the return value into the stack and throw a control code that the
         * return value in the stack should be used. */
        let outcome = if generating {
            Outcome::CALLBACK
        } else {
            Outcome::CHARGED_CALLBACK
        };
        return done(outcome, 0);
    }
    if networking {
        /* Suspend the script till the command is really executed. */
        return done(Outcome::SUSPEND, h.delay.cast_signed().wrapping_neg());
    }
    crate::overflowsafe_type::add_i64(&mut h.costs, cost);

    /* Suspend the script player for 1+ ticks, so it simulates multiplayer. This
     *  both avoids confusion when a developer launched the script in a
     *  multiplayer game, but also gives time for the GUI and human player
     *  to interact with the game. */
    done(Outcome::SUSPEND, h.delay.cast_signed())
}

/// `ScriptInstance::DoCommandCallback` after its active-instance scope: check the pending
/// command, store the result and clear the pending command. Returns 0 when the command
/// differs and the script must terminate.
/// # Safety
/// `host` is live; `result` is a live native result; `args` and both its spans are
/// readable for the call.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_command_done(
    host: *mut Host,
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
    // SAFETY: caller contract; the borrow ends before native leaves.
    if !check_last_command(unsafe { owner(host) }, data, args.cmd) {
        return 0;
    }

    let c = s.command.cost;
    let succeeded = (c.success)(result);
    // SAFETY: caller contract; the borrow ends before native leaves.
    unsafe {
        let o = owner(host);
        o.host.last_command_res = succeeded;
        set_last_command_res_data(o, result_data);
    }

    if succeeded {
        let cost = (c.money)(result);
        // SAFETY: caller contract.
        let h = unsafe { &mut owner(host).host };
        crate::overflowsafe_type::add_i64(&mut h.costs, cost);
        h.last_cost = cost;
    } else {
        let error = (s.string_to_error)(StringID((c.error_message)(result)));
        // SAFETY: caller contract.
        unsafe { owner(host).host.last_error = error };
    }

    // SAFETY: caller contract.
    set_last_command(unsafe { owner(host) }, &[], Commands::CMD_END);

    1
}

/// `ScriptEventController::InsertEvent`: queue `event`, whose reference the caller added.
/// # Safety
/// `host` is live; `event` holds one native reference transferred to the queue.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_push(host: *mut Host, event: *mut ScriptEvent) {
    // SAFETY: caller contract.
    unsafe { owner(host).event_queue.push_back(event) };
}

/// `ScriptEventController::GetNextEvent`: the oldest event and its reference, or null.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_pop(host: *mut Host) -> *mut ScriptEvent {
    // SAFETY: caller contract.
    unsafe { owner(host).event_queue.pop_front() }.unwrap_or(std::ptr::null_mut())
}

/// `ScriptEventController::IsEventWaiting`.
/// # Safety
/// `host` is live.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_waiting(host: *mut Host) -> u8 {
    // SAFETY: caller contract.
    u8::from(!unsafe { owner(host) }.event_queue.is_empty())
}

/// Raw adapter of [`get_company`] for the files no pass has finished yet.
pub(crate) fn get_company_raw() -> u8 {
    get_company().0
}

/// Raw adapter of [`get_rail_type`] for the files no pass has finished yet.
pub(crate) fn get_rail_type_raw() -> u8 {
    get_rail_type().0
}

/// Raw adapter of [`set_rail_type`] for the files no pass has finished yet.
pub(crate) fn set_rail_type_raw(rail_type: u8) {
    set_rail_type(RailType(rail_type));
}

/// Raw adapter of [`get_road_type`] for the files no pass has finished yet.
pub(crate) fn get_road_type_raw() -> u8 {
    get_road_type().0
}

/// Raw adapter of [`set_road_type`] for the files no pass has finished yet.
pub(crate) fn set_road_type_raw(road_type: u8) {
    set_road_type(RoadType(road_type));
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
