/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Handling of commands (`command.cpp`, and the invocation lifecycle of `command_func.h`):
//! `RecursiveCommandCounter`, `IsCommandAllowedWhilePaused`, the steps of
//! `CommandHelperBase`, and the templates `CommandHelper::Do` ([`command_do`]),
//! `InternalPost` ([`internal_post`]) and `Execute` ([`execute`]) for the commands whose
//! procedure is Rust. The native templates run every command whose procedure is C++ and
//! call the steps through the exports here, so a procedure's exception unwinds native
//! frames only.
//!
//! Contract of every entry: it holds the game-state mutex; a result pointer is a live native
//! `CommandCost` exclusive to the call; an `Execution` pointer is the live record of the one
//! `Execute` that passes it; and no borrow of Rust state spans a procedure, which may reenter
//! [`command_do`]. Exported predicates return `u8` 0 or 1.
use crate::command_func::{cmd_error, command_flags_to_dc_flags};
use crate::command_type::{
    CommandFlag, CommandFlags, CommandPauseLevel, CommandType, Commands, DoCommandFlag,
    DoCommandFlags,
};
use crate::company::{check_company_has_money, is_local_company, subtract_money_from_company_cost};
use crate::company_type::{CompanyID, Owner};
use crate::game_state::GameState;
use crate::newgrf_storage::{PersistentStorageMode, switch_mode};
use crate::openttd::{GameMode, PauseMode};
use crate::services::{ByteSpan, CommandCost, CommandCostServices, CommandServices, Cost};
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_NOT_ALLOWED_WHILE_PAUSED, STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
};
use crate::tile_type::{TILE_SIZE, TileIndex};

crate::abi::shared_records! {
    fn abi_record;
    /// `Backup<CompanyID>` of `_current_company` (`core/backup_type.hpp`), one for each
    /// `Execute`.
    "OpenTTDCompanyBackup" ["command"] => pub struct CompanyBackup {
        /// The backed-up value.
        pub original_value: CompanyID,
        /// Whether the backup still restores: 1 until `Trash` or `Restore`.
        pub valid: u8,
    }
    /// The context the steps of one `Execute` share.
    "OpenTTDCommandExecution" ["command"] => pub struct Execution {
        /// Backup of current company at start of command execution.
        pub cur_company: CompanyBackup,
        /// The command.
        pub cmd: Commands,
        /// Its command flags.
        pub cmd_flags: CommandFlags,
        /// Tile of command execution.
        pub tile: TileIndex,
    }
    /// `InternalPostBefore`'s result: error state, do only cost estimation, send to network
    /// only.
    "OpenTTDCommandAdmission" ["command"] => pub struct Admission {
        /// The command is rejected.
        pub err: u8,
        /// Only estimate the cost.
        pub estimate_only: u8,
        /// Only send the command to the network.
        pub only_sending: u8,
    }
    /// `InternalExecuteValidateTestAndPrepExec`'s result.
    "OpenTTDCommandValidation" ["command"] => pub struct Validation {
        /// Leave `Execute` with the test result.
        pub exit_test: u8,
        /// Write the desync log line.
        pub desync_log: u8,
        /// Send the command to the network.
        pub send_net: u8,
    }
}

/// `RecursiveCommandCounter::_counter`.
static COUNTER: GameState<i32> = GameState::new(0);

/// `RecursiveCommandCounter`: helper class to keep track of command nesting level.
pub(crate) struct RecursiveCommandCounter(());
impl RecursiveCommandCounter {
    #[allow(unsafe_code, reason = "a serialised store of the game-state counter")]
    fn new() -> Self {
        // SAFETY: The module contract: the game-state mutex is held.
        unsafe {
            *COUNTER.get() = (*COUNTER.get()).wrapping_add(1);
        }
        Self(())
    }
}
impl Drop for RecursiveCommandCounter {
    #[allow(unsafe_code, reason = "a serialised store of the game-state counter")]
    fn drop(&mut self) {
        // SAFETY: The module contract: the game-state mutex is held.
        unsafe {
            *COUNTER.get() = (*COUNTER.get()).wrapping_sub(1);
        }
    }
}

/// `RecursiveCommandCounter::IsTopLevel`: are we in the top-level command execution?
#[allow(unsafe_code, reason = "a serialised load of the game-state counter")]
fn is_top_level() -> bool {
    // SAFETY: The module contract: the game-state mutex is held.
    unsafe { *COUNTER.get() == 1 }
}

/// `RecursiveCommandCounter` construction in a native template, which holds the counter until
/// [`openttd_rust_command_leave`]; returns `IsTopLevel()`.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export.
pub extern "C" fn openttd_rust_command_enter() -> u8 {
    std::mem::forget(RecursiveCommandCounter::new());
    u8::from(is_top_level())
}

/// `RecursiveCommandCounter` destruction in a native template, also while an exception
/// unwinds: the end of the counter [`openttd_rust_command_enter`] began.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export.
pub extern "C" fn openttd_rust_command_leave() {
    drop(RecursiveCommandCounter(()));
}

/// Do not even think about executing out-of-bounds tile-commands: the test of `Do` and
/// `InternalPost` before any nesting.
fn tile_rejected(shared: &crate::services::Services, tile: TileIndex, all_tiles: bool) -> bool {
    if tile == 0 {
        return false;
    }
    tile >= shared.map_size()
        || (!crate::map_func::World::new(shared).is_valid_tile(tile) && !all_tiles)
}

/// [`tile_rejected`] for the native templates.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export.
pub extern "C" fn openttd_rust_command_tile_rejected(
    s: &CommandServices,
    tile: u32,
    all_tiles: bool,
) -> u8 {
    u8::from(tile_rejected(
        s.shared,
        TileIndex::from_base(tile),
        all_tiles,
    ))
}

/// `CommandHelperBase::InternalDoBefore`: prepare for calling a command proc. `top_level`:
/// top level of command execution, i.e. command from a command; `test`: test run of command?
pub(crate) fn internal_do_before(s: &CommandServices, top_level: bool, test: bool) {
    if top_level {
        crate::objects::clear_areas();
    }
    if test {
        crate::town::set_town_rating_test_mode(s.shared, true);
    }
}

/// `CommandHelperBase::InternalDoAfter`: process result after calling a command proc.
/// `res`: command result, may be modified; `flags`: command flags; `top_level`: top level of
/// command execution, i.e. command from a command; `test`: test run of command?
pub(crate) fn internal_do_after(
    s: &CommandServices,
    res: Cost<'_>,
    flags: DoCommandFlags,
    top_level: bool,
    test: bool,
) {
    if test {
        crate::town::set_town_rating_test_mode(s.shared, false);

        if res.succeeded()
            && top_level
            && !flags.test(DoCommandFlag::QueryCost)
            && !flags.test(DoCommandFlag::Bankrupt)
        {
            check_company_has_money(s.shared, s.finance, res); // CheckCompanyHasMoney() modifies 'res' to an error if it fails.
        }
    } else {
        /* If top-level, subtract the money. */
        if res.succeeded() && top_level && !flags.test(DoCommandFlag::Bankrupt) {
            subtract_money_from_company_cost(s.shared, s.finance, res);
        }
    }
}

/// `Command<cmd>::Do(flags, args)` around the Rust procedure `body`, its result in `out`.
///
/// This function executes a given command with the parameters from the `CommandProc`
/// parameter list. Depending on the flags parameter it executes or tests a command.
///
/// This function is to be called from the `StateGameLoop` or from within the execution of a
/// Command. This function must not be called from the context of a "player" (real person, AI,
/// game script). Use `Post` for commands directly triggered by "players".
///
/// `tile` is the command's first argument where it is a `TileIndex`, and `TileIndex(0)` for a
/// command without one, which the test skips as the original's `if constexpr` does.
pub(crate) fn command_do<T: Default>(
    s: &CommandServices,
    out: Cost<'_>,
    tile: TileIndex,
    flags: DoCommandFlags,
    mut body: impl FnMut(DoCommandFlags) -> T,
) -> T {
    /* Do not even think about executing out-of-bounds tile-commands. */
    if tile_rejected(s.shared, tile, flags.test(DoCommandFlag::AllTiles)) {
        cmd_error(out);
        return T::default();
    }

    let _counter = RecursiveCommandCounter::new();

    /* Only execute the test call if it's toplevel, or we're not execing. */
    // The two `IsTopLevel()` reads have no call between them, so they share one load.
    let top_level = is_top_level();
    if top_level || !flags.test(DoCommandFlag::Execute) {
        internal_do_before(s, top_level, true);
        let res = body(flags.reset(DoCommandFlag::Execute));
        internal_do_after(s, out, flags, is_top_level(), true); // Can modify res.

        if out.failed() || !flags.test(DoCommandFlag::Execute) {
            return res;
        }
    }

    /* Execute the command here. All cost-relevant functions set the expenses type
     * themselves to the cost object at some point. */
    internal_do_before(s, is_top_level(), false);
    let res = body(flags);
    internal_do_after(s, out, flags, is_top_level(), false);

    res
}

/// `Command<cmd>::Do(flags, args)` around the Rust procedure `body` of a command with no tile
/// argument, whose result each caller discards. The shared table's `station_commands` getter
/// gives the command and cost tables.
#[allow(
    unsafe_code,
    reason = "the process-lifetime tables and the call-local native result"
)]
pub(crate) fn command_do_discard(
    shared: &crate::services::Services,
    flags: DoCommandFlags,
    mut body: impl FnMut(Cost<'_>, DoCommandFlags),
) {
    // SAFETY: The getter returns the process-lifetime station command table, which names the
    // process-lifetime command and cost tables; `with_cost` constructs and destroys the
    // native result around the call.
    unsafe {
        let table = &*(shared.station_commands)();
        with_cost(&*table.cost, |out| {
            command_do(
                &*table.command,
                out,
                TileIndex::from_base(0),
                flags,
                |flags| {
                    body(out, flags);
                },
            );
        });
    }
}

/// `Do` in a native template: [`internal_do_before`] of the test call when it runs, else of
/// the execution. Returns whether the test call runs.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export.
pub extern "C" fn openttd_rust_command_do_test(s: &CommandServices, top: bool, flags: u16) -> u8 {
    /* Only execute the test call if it's toplevel, or we're not execing. */
    let test = top || !DoCommandFlags::from_base(flags).test(DoCommandFlag::Execute);
    internal_do_before(s, top, test);
    u8::from(test)
}

/// `Do` in a native template after its test call: [`internal_do_after`], then
/// [`internal_do_before`] of the execution when it follows. Returns 0 to return the test
/// result.
///
/// # Safety
/// `result` is the live exclusive test result.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's result.
pub unsafe extern "C" fn openttd_rust_command_do_tested(
    s: &CommandServices,
    result: *mut CommandCost,
    flags: u16,
    top: bool,
) -> u8 {
    let (res, flags) = (Cost(result, s.cost), DoCommandFlags::from_base(flags));
    internal_do_after(s, res, flags, top, true); // Can modify res.
    if res.failed() || !flags.test(DoCommandFlag::Execute) {
        return 0;
    }
    internal_do_before(s, top, false);
    1
}

/// `Do` in a native template after its execution: [`internal_do_after`].
///
/// # Safety
/// `result` is the live exclusive execution result.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's result.
pub unsafe extern "C" fn openttd_rust_command_do_executed(
    s: &CommandServices,
    result: *mut CommandCost,
    flags: u16,
    top: bool,
) {
    internal_do_after(
        s,
        Cost(result, s.cost),
        DoCommandFlags::from_base(flags),
        top,
        false,
    );
}

/// `IsCommandAllowedWhilePaused`: returns whether the command is allowed while the game is
/// paused.
pub(crate) fn is_command_allowed_while_paused(s: &CommandServices, cmd: Commands) -> bool {
    /* Lookup table for the command types that are allowed for a given pause level setting. */
    const COMMAND_TYPE_LOOKUP: [CommandPauseLevel; CommandType::End.to_underlying() as usize] = [
        CommandPauseLevel::AllActions,     // CommandType::LandscapeConstruction
        CommandPauseLevel::NoLandscaping,  // CommandType::VehicleConstruction
        CommandPauseLevel::NoLandscaping,  // CommandType::MoneyManagement
        CommandPauseLevel::NoConstruction, // CommandType::VehicleManagement
        CommandPauseLevel::NoConstruction, // CommandType::RouteManagement
        CommandPauseLevel::NoConstruction, // CommandType::OtherManagement
        CommandPauseLevel::NoActions,      // CommandType::CompanySetting
        CommandPauseLevel::NoActions,      // CommandType::ServerSetting
        CommandPauseLevel::NoActions,      // CommandType::Cheat
    ];

    native_assert!((s.command_valid)(cmd.to_underlying()));
    crate::session::game_mode() == GameMode::GM_EDITOR
        || COMMAND_TYPE_LOOKUP[usize::from((s.command_type)(cmd.to_underlying()))]
            <= command_pause_level(s.shared)
}

/// `_settings_game.construction.command_pause_level`.
#[allow(unsafe_code, reason = "a field-sized load of a live setting")]
fn command_pause_level(shared: &crate::services::Services) -> CommandPauseLevel {
    // SAFETY: The catalog's address of a live setting.
    CommandPauseLevel::from_underlying(unsafe { shared.settings().command_pause_level.read() })
}

impl CompanyBackup {
    /// `Backup(T &original)`: backup variable.
    fn new(s: &CommandServices) -> Self {
        Self {
            original_value: CompanyID::from_base((s.shared.current_company)()),
            valid: 1,
        }
    }
    /// `Change`: change the value of the variable. While this does not touch the backup at
    /// all, it ensures that the variable is only modified while backupped.
    fn change(&self, s: &CommandServices, new_value: CompanyID) {
        native_assert!(self.valid != 0);
        (s.finance.set_current_company)(new_value.base());
    }
    /// `Revert`: revert the variable to its original value, but do not mark it as restored.
    fn revert(&self, s: &CommandServices) {
        native_assert!(self.valid != 0);
        (s.finance.set_current_company)(self.original_value.base());
    }
    /// `Trash`: trash the backup. The variable shall not be restored anymore.
    fn trash(&mut self) {
        native_assert!(self.valid != 0);
        self.valid = 0;
    }
    /// `Restore`: restore the variable.
    fn restore(&mut self, s: &CommandServices) {
        self.revert(s);
        self.trash();
    }
    /// `Verify`: check whether the variable is currently equals the backup.
    fn verify(&self, s: &CommandServices) -> bool {
        native_assert!(self.valid != 0);
        self.original_value == CompanyID::from_base((s.shared.current_company)())
    }
}

/// The spectator rule of `InternalExecuteValidateTestAndPrepExec` and
/// `InternalExecuteProcessResult`: "Make sure we're not messing things up here."
fn company_unchanged(s: &CommandServices, execution: &Execution) -> bool {
    if execution.cmd_flags.any(server_or_spectator()) {
        CompanyID::from_base((s.shared.current_company)()) == CompanyID::COMPANY_SPECTATOR
    } else {
        execution.cur_company.verify(s)
    }
}

/// `{CommandFlag::Spectator, CommandFlag::Server}`.
const fn server_or_spectator() -> CommandFlags {
    CommandFlags::from_element(CommandFlag::Spectator)
        .with(CommandFlags::from_element(CommandFlag::Server))
}

/// `CommandHelperBase::InternalExecutePrepTest`: prepare for the test run of a command proc
/// call. Returns whether the test run can go ahead, false on error.
fn internal_execute_prep_test(s: &CommandServices, execution: &Execution) -> bool {
    /* Always execute server and spectator commands as spectator */
    let exec_as_spectator = execution.cmd_flags.any(server_or_spectator());

    /* If the company isn't valid it may only do server command or start a new company!
     * The server will ditch any server commands a client sends to it, so effectively
     * this guards the server from executing functions for an invalid company. */
    let current_company = CompanyID::from_base((s.shared.current_company)());
    if crate::session::game_mode() == GameMode::GM_NORMAL
        && !exec_as_spectator
        && !crate::company_base::is_valid_id(s.shared, current_company)
        && (current_company != Owner::OWNER_DEITY || !execution.cmd_flags.test(CommandFlag::Deity))
    {
        return false;
    }

    if exec_as_spectator {
        execution
            .cur_company
            .change(s, CompanyID::COMPANY_SPECTATOR);
    }

    /* Enter test mode. */
    crate::objects::clear_areas();
    crate::town::set_town_rating_test_mode(s.shared, true);
    switch_mode(PersistentStorageMode::PSM_ENTER_TESTMODE, false);
    true
}

/// `CommandHelperBase::InternalExecuteValidateTestAndPrepExec`: validate result of test run
/// and prepare for real execution. `res`: command result of test run, may be modified;
/// `estimate_only`: is this just cost estimation?; `network_command`: does this command come
/// from the network?
fn internal_execute_validate_test_and_prep_exec(
    s: &CommandServices,
    execution: &Execution,
    res: Cost<'_>,
    estimate_only: bool,
    network_command: bool,
) -> (bool, bool, bool) {
    switch_mode(PersistentStorageMode::PSM_LEAVE_TESTMODE, false);
    crate::town::set_town_rating_test_mode(s.shared, false);

    /* Make sure we're not messing things up here. */
    native_assert!(company_unchanged(s, execution));

    /* If the command fails, we're doing an estimate
     * or the player does not have enough money
     * (unless it's a command where the test and
     * execution phase might return different costs)
     * we bail out here. */
    let test_and_exec_can_differ = execution.cmd_flags.test(CommandFlag::NoTest);
    if res.failed()
        || estimate_only
        || (!test_and_exec_can_differ && !check_company_has_money(s.shared, s.finance, res))
    {
        return (
            true,
            !(s.finance.networking)() || crate::genworld::generating() || network_command,
            false,
        );
    }

    let send_net = (s.finance.networking)() && !crate::genworld::generating() && !network_command;

    if !send_net {
        /* Prepare for command execution. */
        crate::objects::clear_areas();
        switch_mode(PersistentStorageMode::PSM_ENTER_COMMAND, false);
    }

    (false, crate::debug::level(|d| d.desync) >= 1, send_net)
}

/// `UpdateSignalsInBuffer()`.
fn update_signals_in_buffer(s: &CommandServices) {
    crate::signal::Context {
        shared: s.shared,
        rail: s.rail_map,
        native: s.signals,
    }
    .update_signals_in_buffer();
}

/// `CommandHelperBase::InternalExecuteProcessResult`: process the result of a command test
/// run and execution run. `res_test`: command result of test run; `res_exec`: command result
/// of real run, which becomes the final command result in place; `extra_cash`: additional
/// cash required for successful command execution.
#[allow(
    clippy::cast_sign_loss,
    reason = "`CommandCostWithParam(.., extra_cash)` takes the `Money` as `uint64_t`"
)]
#[allow(unsafe_code, reason = "the process-lifetime company table")]
fn internal_execute_process_result(
    s: &CommandServices,
    execution: &mut Execution,
    res_test: Cost<'_>,
    res_exec: Cost<'_>,
    extra_cash: i64,
) {
    switch_mode(PersistentStorageMode::PSM_LEAVE_COMMAND, false);

    if execution.cmd == Commands::CMD_COMPANY_CTRL {
        execution.cur_company.trash();
        /* We are a new company                  -> Switch to new local company.
         * We were closed down                   -> Switch to spectator
         * Some other company opened/closed down -> The outside function will switch back */
        (s.finance.set_current_company)((s.shared.local_company)());
    } else {
        /* Make sure nothing bad happened, like changing the current company. */
        native_assert!(company_unchanged(s, execution));
        execution.cur_company.restore(s);
    }

    /* If the test and execution can differ we have to check the
     * return of the command. Otherwise we can check whether the
     * test and execution have yielded the same result,
     * i.e. cost and error state are the same. */
    let test_and_exec_can_differ = execution.cmd_flags.test(CommandFlag::NoTest);
    if !test_and_exec_can_differ {
        native_assert!(
            res_test.get_cost() == res_exec.get_cost()
                && res_test.succeeded() == res_exec.succeeded()
        ); // sanity check
    } else if res_exec.failed() {
        return;
    }

    /* If we're needing more money and we haven't done
     * anything yet, ask for the money! */
    if extra_cash != 0 && res_exec.get_cost() == 0 {
        /* It could happen we removed rail, thus gained money, and deleted something else.
         * So make sure the signal buffer is empty even in this case */
        update_signals_in_buffer(s);
        command_cost_with_param(
            s.shared,
            res_exec,
            STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
            extra_cash as u64,
        );
        return;
    }

    /* update last build coordinate of company. */
    if execution.tile != 0 {
        // SAFETY: The getter returns the process-lifetime company table.
        let identity = unsafe { &*(s.company)() }.identity;
        let current = CompanyID::from_base((s.shared.current_company)());
        if let Some(c) = crate::company::CompanyRef::get_if_valid(identity, current) {
            c.set_last_build_coordinate(execution.tile);
        }
    }

    subtract_money_from_company_cost(s.shared, s.finance, res_exec);

    /* Record if there was a command issues during pause; ignore pause/other setting related changes. */
    let mut pause_mode = crate::session::pause_mode();
    if pause_mode.any()
        && CommandType::from_underlying((s.command_type)(execution.cmd.to_underlying()))
            != CommandType::ServerSetting
    {
        pause_mode.set(PauseMode::CommandDuringPause);
        crate::session::set_pause_mode(pause_mode);
    }

    /* update signals if needed */
    update_signals_in_buffer(s);
}

/// `CommandCostWithParam`: return an error status, with string and parameter. `str` is the
/// `StringID` of the error and `value` the single parameter for the error; the
/// `CommandCost` representing the error is written to `out`.
pub(crate) fn command_cost_with_param(
    shared: &crate::services::Services,
    out: Cost<'_>,
    str: StringID,
    value: u64,
) {
    out.error(str);
    if is_local_company(shared) {
        let message = crate::strings_func::get_encoded_string(
            str,
            &[crate::strings_type::StringParameterData::Integer(value)],
        );
        let message = message.as_bytes();
        (out.1.set_encoded_message)(
            out.0,
            ByteSpan {
                data: message.as_ptr(),
                size: message.len(),
            },
        );
    }
}

/// `Execute` in a native template up to its test call: `Backup<CompanyID>
/// cur_company(_current_company)`, then [`internal_execute_prep_test`], trashing the backup
/// when it fails. Returns 0 to return `CMD_ERROR`.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's record.
pub extern "C" fn openttd_rust_command_prepare(
    s: &CommandServices,
    execution: &mut Execution,
) -> u8 {
    execution.cur_company = CompanyBackup::new(s);
    if !internal_execute_prep_test(s, execution) {
        execution.cur_company.trash();
        return 0;
    }
    1
}

/// [`internal_execute_validate_test_and_prep_exec`] for a native template.
///
/// # Safety
/// `result` is the live exclusive test result.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's record and result.
pub unsafe extern "C" fn openttd_rust_command_tested(
    s: &CommandServices,
    execution: &Execution,
    result: *mut CommandCost,
    estimate_only: bool,
    network_command: bool,
) -> Validation {
    let (exit_test, desync_log, send_net) = internal_execute_validate_test_and_prep_exec(
        s,
        execution,
        Cost(result, s.cost),
        estimate_only,
        network_command,
    );
    Validation {
        exit_test: u8::from(exit_test),
        desync_log: u8::from(desync_log),
        send_net: u8::from(send_net),
    }
}

/// `cur_company.Restore()` of a native template's `Execute`, after its test call or while its
/// scope ends unrestored.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's record.
pub extern "C" fn openttd_rust_command_restore(s: &CommandServices, execution: &mut Execution) {
    execution.cur_company.restore(s);
}

/// [`internal_execute_process_result`] for a native template, on the execution result in
/// place.
///
/// # Safety
/// `res_test` and `res_exec` are the live test and exclusive execution results.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's record and results.
pub unsafe extern "C" fn openttd_rust_command_finish(
    s: &CommandServices,
    execution: &mut Execution,
    res_test: *const CommandCost,
    res_exec: *mut CommandCost,
    extra_cash: i64,
) {
    internal_execute_process_result(
        s,
        execution,
        Cost(res_test.cast_mut(), s.cost),
        Cost(res_exec, s.cost),
        extra_cash,
    );
}

/// `CommandHelperBase::InternalPostBefore`: decide what to do with the command depending on
/// current game state. `flags`: command flags; `tile`: tile of command execution;
/// `err_message`: message prefix to show on error; `network_command`: does this command come
/// from the network? Returns error state + do only cost estimation? + send to network only?
fn internal_post_before(
    s: &CommandServices,
    cmd: Commands,
    flags: CommandFlags,
    tile: TileIndex,
    err_message: StringID,
    network_command: bool,
) -> (bool, bool, bool) {
    /* Cost estimation is generally only done when the
     * local user presses shift while doing something.
     * However, in case of incoming network commands,
     * map generation or the pause button we do want
     * to execute. */
    let estimate_only = (s.shift_pressed)()
        && is_local_company(s.shared)
        && !crate::genworld::generating()
        && !network_command
        && !flags.test(CommandFlag::NoEst);

    /* We're only sending the command, so don't do
     * fancy things for 'success'. */
    let only_sending = (s.finance.networking)() && !network_command;

    if crate::session::pause_mode().any()
        && !is_command_allowed_while_paused(s, cmd)
        && !estimate_only
    {
        let map = s.shared.map();
        crate::error::show_error_message(
            &crate::strings_func::get_encoded_string(err_message, &[]),
            &crate::strings_func::get_encoded_string(STR_ERROR_NOT_ALLOWED_WHILE_PAUSED, &[]),
            crate::error::WarningLevel::WL_INFO,
            tile_pixel(map.tile_x(tile)),
            tile_pixel(map.tile_y(tile)),
            &crate::strings_type::EncodedString::default(),
            CompanyID::Invalid,
        );
        (true, estimate_only, only_sending)
    } else {
        (false, estimate_only, only_sending)
    }
}

/// `TileX(tile) * TILE_SIZE` or `TileY(tile) * TILE_SIZE` as an `int`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "the original converts the `uint` product to `int`"
)]
const fn tile_pixel(coordinate: u32) -> i32 {
    coordinate.wrapping_mul(TILE_SIZE) as i32
}

/// [`internal_post_before`] for a native template.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export.
pub extern "C" fn openttd_rust_command_admit(
    s: &CommandServices,
    cmd: u8,
    cmd_flags: u16,
    tile: u32,
    err_message: u32,
    network_command: bool,
) -> Admission {
    let (err, estimate_only, only_sending) = internal_post_before(
        s,
        Commands::from_underlying(cmd),
        CommandFlags::from_base(cmd_flags),
        TileIndex::from_base(tile),
        StringID::from_base(err_message),
        network_command,
    );
    Admission {
        err: u8::from(err),
        estimate_only: u8::from(estimate_only),
        only_sending: u8::from(only_sending),
    }
}

/// `CommandHelperBase::InternalPostResult`: process result of executing a command, possibly
/// displaying any error to the player. `res`: command result; `tile`: tile of command
/// execution; `estimate_only`: is this just cost estimation?; `only_sending`: was the command
/// only sent to network?; `err_message`: message prefix to show on error; `my_cmd`: is the
/// command from this client?
fn internal_post_result(
    s: &CommandServices,
    res: Cost<'_>,
    tile: TileIndex,
    estimate_only: bool,
    only_sending: bool,
    err_message: StringID,
    my_cmd: bool,
) {
    let map = s.shared.map();
    let x = tile_pixel(map.tile_x(tile));
    let y = tile_pixel(map.tile_y(tile));

    if res.failed() {
        /* Only show the error when it's for us. */
        if estimate_only || (is_local_company(s.shared) && err_message.base() != 0 && my_cmd) {
            let summary = crate::strings_func::get_encoded_string(err_message, &[]);
            let summary = summary.as_bytes();
            (s.error_message)(
                ByteSpan {
                    data: summary.as_ptr(),
                    size: summary.len(),
                },
                x,
                y,
                res.0,
            );
        }
    } else if estimate_only {
        (s.estimate)(res.get_cost(), x, y);
    } else if !only_sending
        && tile != 0
        && is_local_company(s.shared)
        && crate::session::game_mode() != GameMode::GM_EDITOR
    {
        /* Only show the cost animation when we did actually
         * execute the command, i.e. we're not sending it to
         * the server, when it has cost the local company
         * something. Furthermore in the editor there is no
         * concept of cost, so don't show it there either. */
        let z = crate::movement::get_slope_pixel_z(s.shared, x, y, false);
        (s.shared.cost_animation)(x, y, z, res.get_cost());
    }
}

/// [`internal_post_result`] for a native template.
///
/// # Safety
/// `result` is the live final result.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the template's result.
pub unsafe extern "C" fn openttd_rust_command_posted(
    s: &CommandServices,
    result: *const CommandCost,
    tile: u32,
    estimate_only: bool,
    only_sending: bool,
    err_message: u32,
    my_cmd: bool,
) {
    internal_post_result(
        s,
        Cost(result.cast_mut(), s.cost),
        TileIndex::from_base(tile),
        estimate_only,
        only_sending,
        StringID::from_base(err_message),
        my_cmd,
    );
}

/// `CommandHelperBase::LogCommandExecution`: helper to make a desync log for a command.
#[allow(unsafe_code, reason = "the native command name, live for the process")]
pub(crate) fn log_command_execution(
    s: &CommandServices,
    cmd: Commands,
    err_message: StringID,
    args: &[u8],
    failed: bool,
) {
    crate::debug::debug!(
        desync,
        1,
        "{}: {:08x}; {:02x}; {:02x}; {:08x}; {:08x}; {} ({})",
        if failed { "cmdf" } else { "cmd" },
        crate::timer_game_common::economy_date()
            .base()
            .cast_unsigned(),
        crate::timer_game_common::economy_date_fract(),
        (s.shared.current_company)(),
        cmd.to_underlying(),
        err_message.base(),
        crate::debug::Bytes(&format_array_as_hex(args)),
        // SAFETY: `GetCommandName` views the static command table.
        crate::debug::Bytes(unsafe { (s.command_name)(cmd.to_underlying()).bytes() })
    );
}

/// `FormatArrayAsHex(data)`: the bytes as uppercase hexadecimal.
fn format_array_as_hex(data: &[u8]) -> Vec<u8> {
    let mut hex = vec![0; data.len() * 2];
    crate::byte_strings::format_array_as_hex(data, &mut hex);
    hex
}

/// [`log_command_execution`] for `CommandHelperBase::LogCommandExecution`.
///
/// # Safety
/// `args` views live bytes for the call.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // The native export over the caller's bytes.
pub unsafe extern "C" fn openttd_rust_command_log_execution(
    s: &CommandServices,
    cmd: u8,
    err_message: u32,
    args: ByteSpan,
    failed: bool,
) {
    // SAFETY: The caller's contract.
    let args = unsafe { args.bytes() };
    log_command_execution(
        s,
        Commands::from_underlying(cmd),
        StringID::from_base(err_message),
        args,
        failed,
    );
}

/// Own one independently constructed native result for a synchronous nested call.
/// The storage never moves while its native object is alive. No native layout is
/// inspected, and construction/destruction are the only lifetime operations.
/// # Safety
/// The callback must not retain or return either the cost or its pointer, rebuild
/// a Cost from that pointer outside the callback, destroy it, or send it elsewhere.
/// Native callbacks may use the pointer only until they return synchronously.
#[allow(unsafe_code, reason = "the native result lives on this stack frame")]
pub(crate) unsafe fn with_cost<T>(
    s: &CommandCostServices,
    body: impl for<'a> FnOnce(Cost<'a>) -> T,
) -> T {
    struct Guard<'a>(*mut CommandCost, &'a CommandCostServices);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            // SAFETY: the guard is dropped before its storage, exactly once,
            // and uses the actual pointer returned by native construction.
            unsafe {
                (self.1.destroy)(self.0);
            }
        }
    }
    let mut storage = std::mem::MaybeUninit::<crate::services::CommandCostStorage>::uninit();
    // SAFETY: aligned stack capacity stays at this fixed address until the guard
    // ends its native lifetime. Native static assertions prove the capacity.
    let p = unsafe { (s.construct)(storage.as_mut_ptr()) };
    let guard = Guard(p, s);
    let result = body(Cost(p, s));
    drop(guard);
    result
}

/// A command a Rust caller posts: its argument struct, whose fields follow the command's
/// parameters (`CommandTraits<cmd>::Args`).
pub(crate) trait PostedCommand: Sized {
    /// The tables the procedure reads.
    type Context: ?Sized;
    /// The command.
    const CMD: Commands;
    /// `CommandTraits<cmd>::proc`: the procedure, its result in `out`.
    fn proc(&self, context: &Self::Context, out: Cost<'_>, flags: DoCommandFlags);
    /// The first argument, where it is a `TileIndex`.
    fn tile(&self) -> TileIndex {
        TileIndex::from_base(0)
    }
    /// `SetClientIds`: set all invalid `ClientID`s to the proper value.
    fn set_client_ids(&mut self) {}
    /// `AllClientIdsSet`: check if all `ClientID` arguments are set to valid values.
    fn all_client_ids_set(&self) -> bool {
        true
    }
    /// `EndianBufferWriter::FromValue(args)`.
    fn pack(&self) -> Vec<u8>;
}

/// One posted command with the tables of its procedure, as the template instance for the
/// command holds them.
struct Posting<'a, C: PostedCommand> {
    /// The post table.
    p: &'a crate::command_post::Services,
    /// The procedure's tables.
    context: &'a C::Context,
    /// The arguments.
    args: C,
}

/// `Command<cmd>::Post(args)`: top-level network safe command execution for the current
/// company, with no error message and no callback. Returns `true` if the command succeeded,
/// else `false`.
#[allow(unsafe_code, reason = "the call-local native result")]
pub(crate) fn internal_post<C: PostedCommand>(
    p: &crate::command_post::Services,
    context: &C::Context,
    mut args: C,
) -> bool {
    /* `Post(args)` is `InternalPost(0, nullptr, true, false, args)`. */
    let (err_message, my_cmd, network_command) = (StringID::from_base(0), true, false);
    let s = (p.command)();
    let flags = CommandFlags::from_base((s.command_flags)(C::CMD.to_underlying()));

    /* Where to show the message? */
    let tile = args.tile();

    /* Do not even think about executing out-of-bounds tile-commands. */
    if tile_rejected(s.shared, tile, flags.test(CommandFlag::AllTiles)) {
        return false;
    }

    let (err, estimate_only, only_sending) =
        internal_post_before(s, C::CMD, flags, tile, err_message, network_command);
    if err {
        return false;
    }

    /* Only set client IDs when the command does not come from the network. */
    if !network_command && flags.test(CommandFlag::ClientID) {
        args.set_client_ids();
    }

    let posting = Posting { p, context, args };
    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost(s.cost, |res| {
            execute(
                &posting,
                err_message,
                estimate_only,
                network_command,
                tile,
                res,
            );
            internal_post_result(
                s,
                res,
                tile,
                estimate_only,
                only_sending,
                err_message,
                my_cmd,
            );
            /* A Rust post has no callback. */
            res.succeeded()
        })
    }
}

/// `Command<cmd>::Unsafe(STR_NULL, nullptr, true, false, location, args)`: [`execute`] without
/// the admission and estimate steps of [`internal_post`], its result discarded.
#[expect(unsafe_code, reason = "the call-local native result")]
pub(crate) fn execute_unsafe<C: PostedCommand>(
    p: &crate::command_post::Services,
    context: &C::Context,
    location: TileIndex,
    args: C,
) {
    let posting = Posting { p, context, args };
    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost((p.command)().cost, |res| {
            execute(
                &posting,
                crate::table::strings::STR_NULL,
                false,
                false,
                location,
                res,
            );
        });
    }
}

/// `Execute`: top-level network safe command execution without safety checks, its result in
/// `res`. `err_message`: message prefix to show on error; `estimate_only`: whether to give
/// only the estimate or also execute the command; `tile`: tile location for user feedback.
#[allow(unsafe_code, reason = "the call-local native result")]
fn execute<C: PostedCommand>(
    posting: &Posting<'_, C>,
    err_message: StringID,
    estimate_only: bool,
    network_command: bool,
    tile: TileIndex,
    res: Cost<'_>,
) {
    let s = (posting.p.command)();

    /* Prevent recursion; it gives a mess over the network */
    let _counter = RecursiveCommandCounter::new();
    native_assert!(is_top_level());

    /* Command flags are used internally */
    let cmd_flags = CommandFlags::from_base((s.command_flags)(C::CMD.to_underlying()));

    if cmd_flags.test(CommandFlag::ClientID) {
        /* Make sure arguments are properly set to a ClientID also when processing external commands. */
        native_assert!(posting.args.all_client_ids_set());
    }

    let mut execution = Execution {
        cur_company: CompanyBackup::new(s),
        cmd: C::CMD,
        cmd_flags,
        tile,
    };
    if !internal_execute_prep_test(s, &execution) {
        execution.cur_company.trash();
        cmd_error(res);
        return;
    }

    /* Test the command. */
    let flags = command_flags_to_dc_flags(cmd_flags);
    posting.args.proc(posting.context, res, flags);

    let (exit_test, desync_log, send_net) = internal_execute_validate_test_and_prep_exec(
        s,
        &execution,
        res,
        estimate_only,
        network_command,
    );
    if exit_test {
        if desync_log {
            log_command_execution(s, C::CMD, err_message, &posting.args.pack(), true);
        }
        execution.cur_company.restore(s);
        return;
    }

    /* If we are in network, and the command is not from the network
     * send it to the command-queue and abort execution. */
    if send_net {
        let args = posting.args.pack();
        crate::network_command::send_command(
            (posting.p.network)(),
            C::CMD,
            err_message,
            std::ptr::null(),
            CompanyID::from_base((s.shared.current_company)()),
            ByteSpan {
                data: args.as_ptr(),
                size: args.len(),
            },
        );
        drop(args);
        execution.cur_company.restore(s);

        /* Don't return anything special here; no error, no costs.
         * This way it's not handled by DoCommand and only the
         * actual execution of the command causes messages. Also
         * reset the storages as we've not executed the command. */
        res.zero();
        return;
    }

    if desync_log {
        log_command_execution(s, C::CMD, err_message, &posting.args.pack(), false);
    }

    /* Actually try and execute the command. */
    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost(s.cost, |res2| {
            posting
                .args
                .proc(posting.context, res2, flags.set(DoCommandFlag::Execute));
            /* The procedures Rust posts return a plain `CommandCost`: no additional cash. */
            internal_execute_process_result(s, &mut execution, res, res2, 0);
            res.take(res2);
        });
    }
}

/// Command money short circuits, the cash error and executed subtraction through `Do`'s steps.
/// Unread finance and money entries stay unreachable, so a skipped read fails.
#[cfg(test)]
mod money_tests {
    use super::*;
    use crate::company::Finances;
    use crate::economy_type::ExpensesType;
    use crate::test_tables::{COMMAND_COSTS, COMMANDS, FINANCE};
    use std::cell::Cell;

    /// The fixture's `CommandCost`: success, money and expense type.
    #[derive(Clone, Copy)]
    struct Result {
        ok: bool,
        money: i64,
        expense: ExpensesType,
    }
    fn cost(result: &mut Result) -> *mut CommandCost {
        std::ptr::from_mut(result).cast()
    }
    #[allow(unsafe_code, reason = "a load of the fixture's own result")]
    fn of(cost: *const CommandCost) -> Result {
        // SAFETY: Every fixture cost is a live `Result` of the test.
        unsafe { cost.cast::<Result>().read() }
    }
    extern "C" fn success(cost: *const CommandCost) -> bool {
        of(cost).ok
    }
    extern "C" fn money(cost: *const CommandCost) -> i64 {
        of(cost).money
    }
    extern "C" fn expense(cost: *const CommandCost) -> ExpensesType {
        of(cost).expense
    }
    #[allow(unsafe_code, reason = "a store to the fixture's own result")]
    extern "C" fn make_error(cost: *mut CommandCost, message: u32) {
        CASH_ERROR.set(Some(message));
        // SAFETY: Every fixture cost is a live `Result` of the test.
        unsafe { (&raw mut (*cost.cast::<Result>()).ok).write(false) };
    }
    static FINITE: bool = false;
    static INFINITE: bool = true;
    /// The shared table whose settings catalog holds `infinite_money` at `value`, whose
    /// current company is the fixture's and whose local company is another.
    fn with_infinite_money(value: bool) -> &'static crate::services::Services {
        leak(crate::services::Services {
            settings: leak(crate::settings_type::SettingAddresses {
                infinite_money: if value {
                    &raw const INFINITE
                } else {
                    &raw const FINITE
                },
                ..crate::settings_type::SettingAddresses::NULL
            }),
            current_company,
            local_company,
            ..crate::test_tables::SHARED
        })
    }

    thread_local! {
        static CURRENT: Cell<u8> = const { Cell::new(0) };
        static OWNER: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
        static CASH_ERROR: Cell<Option<u32>> = const { Cell::new(None) };
    }
    extern "C" fn current_company() -> u8 {
        CURRENT.get()
    }
    extern "C" fn local_company() -> u8 {
        1
    }
    extern "C" fn invalidate(_: u8) {}

    use crate::test_kit::leak;
    /// Commands whose finance and infinite-money entries are never read.
    fn unread(costs: &'static CommandCostServices) -> CommandServices {
        let mut command = COMMANDS;
        command.cost = costs;
        command
    }
    /// `Do`'s steps around a procedure that wrote `result`: `InternalDoBefore`, then
    /// `InternalDoAfter`'s reconciliation of that result.
    fn run(
        command: &CommandServices,
        result: &mut Result,
        flags: DoCommandFlags,
        top: bool,
        test: bool,
    ) {
        internal_do_before(command, false, test);
        internal_do_after(command, Cost(cost(result), command.cost), flags, top, test);
    }

    /// A failed result, a nested call, bankruptcy and a cost query read no money.
    fn check_short_circuits(costs: &CommandCostServices) {
        let mut skipped = *costs;
        skipped.money = crate::test_tables::unreachable1;
        let command = unread(leak(skipped));
        for test in [false, true] {
            let mut failed = Result {
                ok: false,
                money: 0,
                expense: ExpensesType::EXPENSES_CONSTRUCTION,
            };
            run(&command, &mut failed, DoCommandFlags::EMPTY, true, test);
            assert!(!failed.ok);
            for flags in [
                DoCommandFlags::EMPTY,
                DoCommandFlags::from_element(DoCommandFlag::Bankrupt),
                DoCommandFlags::from_element(DoCommandFlag::QueryCost),
            ] {
                if !test && flags.test(DoCommandFlag::QueryCost) {
                    continue;
                }
                let mut result = Result {
                    ok: true,
                    money: 50,
                    expense: ExpensesType::EXPENSES_CONSTRUCTION,
                };
                run(&command, &mut result, flags, flags.base() != 0, test);
                assert!(result.ok, "flags {:#x} test {test}", flags.base());
            }
        }
    }

    /// Non-positive amounts pass before any finance read; infinite money passes.
    fn check_passes(costs: &'static CommandCostServices) {
        let mut command = unread(costs);
        for amount in [-5, 0] {
            let mut result = Result {
                ok: true,
                money: amount,
                expense: ExpensesType::EXPENSES_CONSTRUCTION,
            };
            assert!(check_company_has_money(
                command.shared,
                command.finance,
                Cost(cost(&mut result), costs)
            ));
        }
        command.shared = with_infinite_money(true);
        let mut huge = Result {
            ok: true,
            money: i64::MAX,
            expense: ExpensesType::EXPENSES_CONSTRUCTION,
        };
        assert!(check_company_has_money(
            command.shared,
            command.finance,
            Cost(cost(&mut huge), costs)
        ));
    }

    #[test]
    #[allow(unsafe_code, reason = "the zeroed finance record")]
    fn money_short_circuits_and_cash_error() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let mut costs_table = COMMAND_COSTS;
        costs_table.success = success;
        costs_table.money = money;
        costs_table.expense = expense;
        costs_table.make_error = make_error;
        let costs = leak(costs_table);
        check_short_circuits(costs);
        check_passes(costs);

        let mut command = unread(costs);
        let mut huge = Result {
            ok: true,
            money: i64::MAX,
            expense: ExpensesType::EXPENSES_CONSTRUCTION,
        };

        // Company 0 holds 20: a cost of 21 fails once through the cash error, unchanged, and
        // the company, which is not the local company, gets no encoded message.
        command.shared = with_infinite_money(false);
        let mut finance = FINANCE;
        let companies = crate::test_kit::TestCompanies::new().leak();
        let company = companies.add(CompanyID::from_base(0), |c| c.finances.money = 20);
        finance.pool = companies.slot();
        finance.invalidate_company_windows = invalidate;
        command.finance = leak(finance);
        OWNER.set(company.finances());
        CURRENT.set(0);
        CASH_ERROR.set(None);
        let mut short = Result {
            ok: true,
            money: 21,
            expense: ExpensesType::EXPENSES_CONSTRUCTION,
        };
        assert!(!check_company_has_money(
            command.shared,
            command.finance,
            Cost(cost(&mut short), costs)
        ));
        assert_eq!(
            (short.ok, short.money, CASH_ERROR.get()),
            (
                false,
                21,
                Some(STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY.base())
            )
        );

        // A zero cost subtracts nothing and reads no expense type.
        let mut no_expense = *costs;
        no_expense.expense = crate::test_tables::unreachable1;
        let mut zero = Result {
            ok: true,
            money: 0,
            expense: ExpensesType::EXPENSES_CONSTRUCTION,
        };
        subtract_money_from_company_cost(
            command.shared,
            command.finance,
            Cost(cost(&mut zero), &no_expense),
        );
        // Executed top-level commands subtract construction, revenue and running costs.
        for (amount, kind) in [
            (5, ExpensesType::EXPENSES_CONSTRUCTION),
            (-3, ExpensesType::EXPENSES_ROADVEH_REVENUE),
            (2, ExpensesType::EXPENSES_ROADVEH_RUN),
        ] {
            let mut result = Result {
                ok: true,
                money: amount,
                expense: kind,
            };
            run(&command, &mut result, DoCommandFlags::EMPTY, true, false);
        }
        // SAFETY: The company's live record; no call runs while the borrow lasts.
        let owner = unsafe { &*OWNER.get() };
        assert_eq!(owner.money, 16);
        assert_eq!(
            owner.yearly_expenses[0]
                [usize::from(ExpensesType::EXPENSES_CONSTRUCTION.to_underlying())],
            5
        );
        assert_eq!(
            (owner.cur_economy.income, owner.cur_economy.expenses),
            (3, -2)
        );
        // An invalid current company subtracts nothing.
        CURRENT.set(18);
        subtract_money_from_company_cost(
            command.shared,
            command.finance,
            Cost(cost(&mut huge), &no_expense),
        );
        // SAFETY: As above.
        let owner = unsafe { &*OWNER.get() };
        assert_eq!(owner.money, 16);
        OWNER.set(std::ptr::null_mut());
    }
}

/// The desync log line and the pause test's assertion, which no scenario observes.
#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    extern "C" fn company_three() -> u8 {
        3
    }
    extern "C" fn invalid(_: u8) -> bool {
        false
    }

    /// `LogCommandExecution` at desync level 2 writes the original's line, written out from
    /// its format string `"{}: {:08x}; {:02x}; {:02x}; {:08x}; {:08x}; {} ({})"`: `cmd` or
    /// `cmdf`, the economy date and fraction, `_current_company`, the command, the error
    /// message, the arguments as uppercase hexadecimal and the command's name.
    #[test]
    fn log_command_execution_writes_the_original_line() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        crate::debug::tests::take();
        let saved = (
            crate::timer_game_common::economy_date(),
            crate::timer_game_common::economy_date_fract(),
        );
        crate::timer_game_common::set_economy_date(
            crate::timer_game_economy::EconomyDate::from_base(0x1234),
        );
        crate::timer_game_common::set_economy_date_fract(0x1A);
        let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
            current_company: company_three,
            ..crate::test_tables::SHARED
        }));
        let s = CommandServices {
            shared,
            ..crate::test_tables::COMMANDS
        };
        log_command_execution(
            &s,
            Commands::CMD_PAUSE,
            StringID::from_base(0xBEEF),
            &[0x01, 0xAB],
            false,
        );
        log_command_execution(&s, Commands::CMD_PAUSE, StringID::from_base(0), &[], true);
        crate::timer_game_common::set_economy_date(saved.0);
        crate::timer_game_common::set_economy_date_fract(saved.1);
        let line = |text: &str| ("desync".to_owned(), 1, text.as_bytes().to_vec());
        assert_eq!(
            crate::debug::tests::take(),
            [
                line("cmd: 00001234; 1a; 03; 00000047; 0000beef; 01AB (CmdFixture)"),
                line("cmdf: 00001234; 1a; 03; 00000047; 00000000;  (CmdFixture)"),
            ]
        );
    }

    /// `IsCommandAllowedWhilePaused` asserts `IsValidCommand(cmd)` before it reads the game
    /// mode: the child ends at that assertion.
    #[test]
    fn allowed_while_paused_asserts_a_valid_command() {
        if crate::services_assert::isolate_test_exit(
            "command::lifecycle_tests::allowed_while_paused_asserts_a_valid_command",
        ) {
            return;
        }
        // In the editor the mode test alone would allow the command: the assertion comes first.
        crate::session::set_game_mode(GameMode::GM_EDITOR);
        let s = CommandServices {
            command_valid: invalid,
            ..crate::test_tables::COMMANDS
        };
        is_command_allowed_while_paused(&s, Commands::CMD_END);
        unreachable!("CMD_END is not a valid command");
    }
}
