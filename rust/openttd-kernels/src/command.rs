/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Handling of commands (`command.cpp`, and the invocation lifecycle of `command_func.h`):
//! `RecursiveCommandCounter`, `IsCommandAllowedWhilePaused`, the steps of
//! `CommandHelperBase`, and the templates `CommandHelper::Do` ([`command_do`]),
//! `InternalPost` ([`internal_post`]) and `Execute` ([`execute`]).
//!
//! A command is its argument struct, which implements [`PostedCommand`] next to its procedure.
//! Every post runs through [`internal_post`]: that of a Rust caller ([`PostedCommand::post`]),
//! that of the native `Command<cmd>::Post` ([`openttd_rust_command_post`]) and that of the
//! network's queue ([`post_from_net`]). The native `Command<cmd>::Do` still runs its procedure
//! itself, between the steps exported here.
//!
//! Contract of every entry: it holds the game-state mutex; a result pointer is a live native
//! `CommandCost` exclusive to the call; and no borrow of Rust state spans a procedure, which
//! may reenter [`command_do`]. Exported predicates return `u8` 0 or 1.
use crate::backup_type::CompanyBackup;
use crate::command_func::{cmd_error, command_flags_to_dc_flags};
use crate::command_type::{
    CommandFlag, CommandFlags, CommandPauseLevel, CommandType, Commands, DoCommandFlag,
    DoCommandFlags,
};
use crate::company::{check_company_has_money, is_local_company, subtract_money_from_company_cost};
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{
    CommandResults, Destination, EndianBufferWriter, PackCommand, packed, set_client_id,
};
use crate::game_state::GameState;
use crate::gfx_func::screen::shift_pressed;
use crate::network_command::{CommandCallback, Reply};
use crate::network_type::ClientID;
use crate::newgrf_storage::{PersistentStorageMode, switch_mode};
use crate::openttd::{GameMode, PauseMode};
use crate::script_instance::{Raised, ScriptUnwind, Unwound};
use crate::services::{ByteSpan, CommandCost, CommandCostServices, CommandServices, Cost};
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::string_type::StringValidationSettings;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_NOT_ALLOWED_WHILE_PAUSED, STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
};
use crate::tile_type::{TILE_SIZE, TileIndex};

/// The context the steps of one `Execute` share.
struct Execution {
    /// Backup of current company at start of command execution.
    cur_company: CompanyBackup,
    /// The command.
    cmd: Commands,
    /// Its command flags.
    cmd_flags: CommandFlags,
    /// Tile of command execution.
    tile: TileIndex,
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
            subtract_money_from_company_cost(s.finance, res);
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
            <= command_pause_level()
}

/// `_settings_game.construction.command_pause_level`.
fn command_pause_level() -> CommandPauseLevel {
    settings_game().construction.command_pause_level.get()
}

/// The spectator rule of `InternalExecuteValidateTestAndPrepExec` and
/// `InternalExecuteProcessResult`: "Make sure we're not messing things up here."
fn company_unchanged(execution: &Execution) -> bool {
    if execution.cmd_flags.any(server_or_spectator()) {
        current_company() == CompanyID::COMPANY_SPECTATOR
    } else {
        execution.cur_company.verify()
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
    let current_company = current_company();
    if crate::session::game_mode() == GameMode::GM_NORMAL
        && !exec_as_spectator
        && !crate::company_base::is_valid_id(s.shared, current_company)
        && (current_company != Owner::OWNER_DEITY || !execution.cmd_flags.test(CommandFlag::Deity))
    {
        return false;
    }

    if exec_as_spectator {
        execution.cur_company.change(CompanyID::COMPANY_SPECTATOR);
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
    native_assert!(company_unchanged(execution));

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
    crate::signal::Signals::new(s.shared).update_signals_in_buffer();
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
    mut execution: Execution,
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
        set_current_company(CompanyID::from_base((s.shared.local_company)()));
    } else {
        /* Make sure nothing bad happened, like changing the current company. */
        native_assert!(company_unchanged(&execution));
        execution.cur_company.restore();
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
        let current = current_company();
        if let Some(c) = crate::company::CompanyRef::get_if_valid(identity, current) {
            c.set_last_build_coordinate(execution.tile);
        }
    }

    subtract_money_from_company_cost(s.finance, res_exec);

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
    let estimate_only = shift_pressed()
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
        crate::texteff::show_cost_or_income_animation(x, y, z, res.get_cost());
    }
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
        current_company().base(),
        cmd.to_underlying(),
        err_message.base(),
        crate::debug::Bytes(&crate::byte_strings::array_as_hex(args)),
        // SAFETY: `GetCommandName` views the static command table.
        crate::debug::Bytes(unsafe { (s.command_name)(cmd.to_underlying()).bytes() })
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

/// [`with_cost`] of `N` results, constructed in order and destroyed in reverse: the scratch
/// results a procedure takes from its caller.
#[expect(unsafe_code, reason = "the native results live on this stack frame")]
pub(crate) fn with_costs<const N: usize, T>(
    s: &CommandCostServices,
    body: impl for<'a> FnOnce([Cost<'a>; N]) -> T,
) -> T {
    /// The results constructed so far.
    struct Constructed<'a, const N: usize>([*mut CommandCost; N], usize, &'a CommandCostServices);
    impl<const N: usize> Drop for Constructed<'_, N> {
        fn drop(&mut self) {
            for &cost in self.0[..self.1].iter().rev() {
                // SAFETY: Native construction returned the pointer, and its storage lives.
                unsafe { (self.2.destroy)(cost) };
            }
        }
    }
    let mut storage =
        [const { std::mem::MaybeUninit::<crate::services::CommandCostStorage>::uninit() }; N];
    let mut costs = Constructed([std::ptr::null_mut(); N], 0, s);
    for slot in &mut storage {
        // SAFETY: Aligned stack storage that stays in place until `costs` is dropped.
        costs.0[costs.1] = unsafe { (s.construct)(slot.as_mut_ptr()) };
        costs.1 += 1;
    }
    body(costs.0.map(|cost| Cost(cost, s)))
}

/// A command as Rust posts and runs it: its argument struct, whose fields follow the
/// command's parameters (`CommandTraits<cmd>::Args`), with its procedure. The provided methods
/// are `Command<cmd>`'s.
///
/// ```text
/// CmdBuildBridge { tile_end, tile_start, transport_type, bridge_type, road_rail_type }
///     .post(STR_ERROR_CAN_T_BUILD_BRIDGE_HERE, CommandCallback::CcBuildBridge);
/// ```
///
/// Without an error message, as in the original's shortcuts, `err_message` is
/// `StringID::from_base(0)`, and without a callback `callback` is [`CommandCallback::NONE`].
pub(crate) trait PostedCommand: PackCommand {
    /// `CommandTraits<cmd>::proc`: the procedure, over the process's tables. Its `CommandCost`
    /// goes to `out`, which is `CommandCost()` at the start.
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results;

    /// [`PostedCommand::proc`] for a caller with an exception slot, which a procedure that can
    /// raise fills. `CmdCompanyCtrl` alone can, when it starts an AI.
    fn proc_unwinding(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        _unwind: *mut ScriptUnwind,
    ) -> Result<Self::Results, Raised> {
        Ok(self.proc(out, flags))
    }

    /// `Post(err_message, callback, args...)`: top-level network safe command execution for
    /// the current company. Must not be called recursively. The callback is called when the
    /// command succeeded or failed. `err_message`: message prefix to show on error;
    /// `callback`: a callback function to call after the command is finished. Returns `true`
    /// if the command succeeded, else `false`.
    ///
    /// A command with `CommandFlag::Location` has [`PostedCommand::post_at`] in its place.
    fn post(self, err_message: StringID, callback: CommandCallback) -> bool
    where
        Self: Sized,
    {
        const {
            assert!(
                !Self::LOCATION,
                "a command with a location is posted with post_at"
            );
        };
        /* Where to show the message? */
        let tile = self.tile();
        internal_post_local(&mut Posting::new(self), tile, err_message, callback)
    }

    /// `Post(err_message, callback, location, args...)`: [`PostedCommand::post`] of a command
    /// that doesn't take a `TileIndex` by itself, with the `location` for the error window and
    /// the text effects.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "#1501: the first ported window with such a command"
        )
    )]
    fn post_at(self, location: TileIndex, err_message: StringID, callback: CommandCallback) -> bool
    where
        Self: Sized,
    {
        const {
            assert!(
                Self::LOCATION,
                "a command without a location is posted with post"
            );
        };
        internal_post_local(&mut Posting::new(self), location, err_message, callback)
    }

    /// `Do(flags, args...)`: [`command_do`] of this command. `take` gets its `CommandCost` and
    /// the results after it.
    #[expect(unsafe_code, reason = "the call-local native result")]
    fn run<T>(&self, flags: DoCommandFlags, take: impl FnOnce(Cost<'_>, Self::Results) -> T) -> T {
        let s = (crate::command_post::services().command)();
        // SAFETY: The result stays native and live for the synchronous command.
        unsafe {
            with_cost(s.cost, |out| {
                let results = command_do(s, out, self.tile(), flags, |flags| {
                    /* The test run and the execution each start with `CommandCost()`. */
                    out.zero();
                    Some(self.proc(out, flags))
                });
                /* A rejected tile gives `Tret{}` with the error. */
                take(out, results.unwrap_or_else(Self::Results::empty))
            })
        }
    }

    /// `SendNet(err_message, company, args...)`: prepare a command to be send over the
    /// network. `err_message`: message prefix to show on error; `company`: the company that
    /// wants to send the command.
    fn send_net(&self, err_message: StringID, company: CompanyID)
    where
        Self: Sized,
    {
        crate::network_command::send_command(
            (crate::command_post::services().network)(),
            Self::CMD,
            err_message,
            CommandCallback::NONE,
            company,
            &packed(self),
        );
    }
}

/// The most bytes a command's results pack to: those of `CMD_BUILD_VEHICLE`.
pub(crate) const COMMAND_RESULTS_CAPACITY: usize = 266;

crate::abi::shared_records! {
    fn abi_record;
    /// The packed values a command returned after its `CommandCost`.
    "OpenTTDCommandResults" ["command"] => pub struct PackedResults {
        /// The bytes; the first `size` count.
        pub data: [u8; 266],
        /// The number of bytes.
        pub size: usize,
    }
    /// What the native `Command<cmd>` posts or executes.
    "OpenTTDCommandPosting" ["command"] => pub struct NativePosting {
        /// The packed arguments.
        pub args: ByteSpan => "OpenTTDByteSpan",
        /// Message prefix to show on error.
        pub err_message: StringID,
        /// Tile location for user feedback, where the command does not start with a tile.
        pub location: TileIndex,
        /// The command.
        pub cmd: Commands,
        /// A callback function to call after the command is finished.
        pub callback: CommandCallback,
    }
}

impl PackedResults {
    /// No values.
    pub(crate) const EMPTY: Self = Self {
        data: [0; COMMAND_RESULTS_CAPACITY],
        size: 0,
    };

    /// The packed values.
    pub(crate) fn as_slice(&self) -> &[u8] {
        &self.data[..self.size]
    }
}

impl Destination for &mut PackedResults {
    fn append(&mut self, bytes: &[u8]) {
        let end = self.size + bytes.len();
        self.data[self.size..end].copy_from_slice(bytes);
        self.size = end;
    }
}

/// One command that is posted or executed, whichever it is: what [`internal_post`] and
/// [`execute`] need of the template instance for it.
pub(crate) trait CommandPosting {
    /// The command.
    fn cmd(&self) -> Commands;
    /// The arguments' tile, as [`PackCommand::tile`].
    fn tile(&self) -> TileIndex;
    /// `SetClientIds`: `edit` each `ClientID` argument.
    fn edit_client_ids(&mut self, edit: &dyn Fn(&mut ClientID));
    /// `AllClientIdsSet`.
    fn all_client_ids_set(&self) -> bool;
    /// The arguments' bytes.
    fn args(&self) -> Vec<u8>;
    /// The arguments' bytes, with each `std::string` validated.
    fn sanitized_args(&self, settings: StringValidationSettings) -> Vec<u8>;
    /// The bytes of the results the last run of the procedure gave.
    fn write_results(&self, out: &mut PackedResults);
    /// `ExtractAdditionalMoney` of those results.
    fn additional_money(&self) -> i64;
    /// Set the results to those of `Tret{}`.
    fn clear_results(&mut self);
    /// Run the procedure and keep its results.
    fn run_proc(
        &mut self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        unwind: *mut ScriptUnwind,
    ) -> Unwound;
}

/// [`CommandPosting`] of one command.
pub(crate) struct Posting<C: PostedCommand> {
    /// The arguments.
    args: C,
    /// The results after the `CommandCost`.
    results: C::Results,
}

impl<C: PostedCommand> Posting<C> {
    /// The command with `args` and no results yet.
    pub(crate) fn new(args: C) -> Self {
        const { assert!(C::Results::SIZE <= COMMAND_RESULTS_CAPACITY) };
        Self {
            args,
            results: C::Results::empty(),
        }
    }
}

impl<C: PostedCommand> CommandPosting for Posting<C> {
    fn cmd(&self) -> Commands {
        C::CMD
    }
    fn tile(&self) -> TileIndex {
        self.args.tile()
    }
    fn edit_client_ids(&mut self, edit: &dyn Fn(&mut ClientID)) {
        self.args.edit_client_ids(&edit);
    }
    fn all_client_ids_set(&self) -> bool {
        self.args.all_client_ids_set()
    }
    fn args(&self) -> Vec<u8> {
        packed(&self.args)
    }
    fn sanitized_args(&self, settings: StringValidationSettings) -> Vec<u8> {
        EndianBufferWriter::from_value(|w| self.args.pack_sanitized(w, settings))
    }
    fn write_results(&self, out: &mut PackedResults) {
        out.size = 0;
        self.results.write(&mut EndianBufferWriter::new(out));
    }
    fn additional_money(&self) -> i64 {
        self.results.additional_money()
    }
    fn clear_results(&mut self) {
        self.results = C::Results::empty();
    }
    fn run_proc(
        &mut self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        unwind: *mut ScriptUnwind,
    ) -> Unwound {
        self.results = self.args.proc_unwinding(out, flags, unwind)?;
        Ok(())
    }
}

/// How a command is posted: the parameters `InternalPost` and `Execute` share.
#[derive(Clone, Copy)]
struct Post {
    /// Message prefix to show on error.
    err_message: StringID,
    /// A callback function to call after the command is finished.
    callback: CommandCallback,
    /// Indicator if the command is from a company or server (to display error messages for a
    /// user).
    my_cmd: bool,
    /// Does this command come from the network?
    network_command: bool,
    /// Tile location for user feedback.
    tile: TileIndex,
    /// The caller's exception slot, or null where the command may not raise.
    unwind: *mut ScriptUnwind,
}

/// `Post`'s `InternalPost(err_message, callback, true, false, tile, args)` for a Rust caller.
/// A Rust caller starts no AI, so it passes no exception slot.
fn internal_post_local(
    posting: &mut dyn CommandPosting,
    tile: TileIndex,
    err_message: StringID,
    callback: CommandCallback,
) -> bool {
    let post = Post {
        err_message,
        callback,
        my_cmd: true,
        network_command: false,
        tile,
        unwind: std::ptr::null_mut(),
    };
    internal_post(posting, post).unwrap_or(false)
}

/// `PostFromNet`: execute the queued command `cp` coming from the network. The packet is the
/// caller's copy, as the original unpacks one, so no borrow of the queue spans the command.
pub(crate) fn post_from_net(cp: &crate::network_command::CommandPacket) {
    crate::command_table::entry(cp.cmd).unpack(cp.data.as_slice(), |posting| {
        let post = Post {
            err_message: cp.err_msg,
            callback: cp.callback,
            my_cmd: cp.my_cmd,
            network_command: true,
            tile: posting.tile(),
            /* An exception ends the game here, as it cannot leave the network's queue. */
            unwind: std::ptr::null_mut(),
        };
        let _ = internal_post(posting, post);
    });
}

/// `InternalPost`: post `posting`, and call the callback when the command was executed here.
/// Returns `true` if the command succeeded, else `false`; `Err` when it raised.
#[expect(unsafe_code, reason = "the call-local native result")]
fn internal_post(posting: &mut dyn CommandPosting, post: Post) -> Result<bool, Raised> {
    let Post {
        err_message, tile, ..
    } = post;
    let s = (crate::command_post::services().command)();
    let cmd = posting.cmd();
    let flags = CommandFlags::from_base((s.command_flags)(cmd.to_underlying()));

    /* Do not even think about executing out-of-bounds tile-commands. */
    if tile_rejected(s.shared, tile, flags.test(CommandFlag::AllTiles)) {
        return Ok(false);
    }

    let (err, estimate_only, only_sending) =
        internal_post_before(s, cmd, flags, tile, err_message, post.network_command);
    if err {
        return Ok(false);
    }

    /* Only set client IDs when the command does not come from the network. */
    if !post.network_command && flags.test(CommandFlag::ClientID) {
        posting.edit_client_ids(&set_client_id);
    }

    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost(s.cost, |res| {
            execute(posting, post, estimate_only, res)?;
            internal_post_result(
                s,
                res,
                tile,
                estimate_only,
                only_sending,
                err_message,
                post.my_cmd,
            );

            if !estimate_only && !only_sending {
                let reply = Reply {
                    cmd,
                    result: res,
                    tile,
                    posting,
                };
                post.callback.call(&reply);
            }

            Ok(res.succeeded())
        })
    }
}

/// `Command<cmd>::Unsafe(STR_NULL, nullptr, true, false, location, args)`: [`execute`] without
/// the admission and estimate steps of [`internal_post`], its result discarded.
#[expect(unsafe_code, reason = "the call-local native result")]
pub(crate) fn execute_unsafe<C: PostedCommand>(location: TileIndex, args: C) {
    let post = Post {
        err_message: crate::table::strings::STR_NULL,
        callback: CommandCallback::NONE,
        my_cmd: true,
        network_command: false,
        tile: location,
        unwind: std::ptr::null_mut(),
    };
    let s = (crate::command_post::services().command)();
    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost(s.cost, |res| {
            let _ = execute(&mut Posting::new(args), post, false, res);
        });
    }
}

/// `Execute`: top-level network safe command execution without safety checks, its `CommandCost`
/// in `res` and its other results in `posting`. `estimate_only`: whether to give only the
/// estimate or also execute the command. `Err` when the procedure raised: the nesting level
/// and the company are restored, and the storage mode stays, as while an exception unwinds.
#[expect(unsafe_code, reason = "the call-local native result")]
fn execute(
    posting: &mut dyn CommandPosting,
    post: Post,
    estimate_only: bool,
    res: Cost<'_>,
) -> Unwound {
    let tables = crate::command_post::services();
    let s = (tables.command)();
    let cmd = posting.cmd();
    let Post { err_message, .. } = post;

    /* Prevent recursion; it gives a mess over the network */
    let _counter = RecursiveCommandCounter::new();
    native_assert!(is_top_level());

    /* Command flags are used internally */
    let cmd_flags = CommandFlags::from_base((s.command_flags)(cmd.to_underlying()));

    if cmd_flags.test(CommandFlag::ClientID) {
        /* Make sure arguments are properly set to a ClientID also when processing external commands. */
        native_assert!(posting.all_client_ids_set());
    }

    let mut execution = Execution {
        cur_company: CompanyBackup::new(),
        cmd,
        cmd_flags,
        tile: post.tile,
    };
    if !internal_execute_prep_test(s, &execution) {
        execution.cur_company.trash();
        cmd_error(res);
        return Ok(());
    }

    /* Test the command. */
    let flags = command_flags_to_dc_flags(cmd_flags);
    posting.run_proc(res, flags, post.unwind)?;

    let (exit_test, desync_log, send_net) = internal_execute_validate_test_and_prep_exec(
        s,
        &execution,
        res,
        estimate_only,
        post.network_command,
    );
    if exit_test {
        if desync_log {
            log_command_execution(s, cmd, err_message, &posting.args(), true);
        }
        execution.cur_company.restore();
        return Ok(());
    }

    /* If we are in network, and the command is not from the network
     * send it to the command-queue and abort execution. */
    if send_net {
        crate::network_command::send_command(
            (tables.network)(),
            cmd,
            err_message,
            post.callback,
            current_company(),
            &posting.args(),
        );
        execution.cur_company.restore();

        /* Don't return anything special here; no error, no costs.
         * This way it's not handled by DoCommand and only the
         * actual execution of the command causes messages. Also
         * reset the storages as we've not executed the command. */
        res.zero();
        posting.clear_results();
        return Ok(());
    }

    if desync_log {
        log_command_execution(s, cmd, err_message, &posting.args(), false);
    }

    /* Actually try and execute the command. */
    // SAFETY: The result stays native and live for the synchronous procedure and steps.
    unsafe {
        with_cost(s.cost, |res2| {
            posting.run_proc(res2, flags.set(DoCommandFlag::Execute), post.unwind)?;

            /* Convention: If the second result element is of type Money,
             * this is the additional cash required for the command. */
            let additional_money = posting.additional_money();

            internal_execute_process_result(s, execution, res, res2, additional_money);
            res.take(res2);
            Ok(())
        })
    }
}

/// `Command<cmd>::Post` of a native caller. Returns whether the command succeeded; an
/// exception goes to `unwind`.
///
/// # Safety
/// `posting` holds a valid command with its packed arguments, live for the call; `unwind` is
/// null or a live empty exception slot.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the native export over the caller's arguments")]
pub unsafe extern "C" fn openttd_rust_command_post(
    posting: &NativePosting,
    unwind: *mut ScriptUnwind,
) -> u8 {
    // SAFETY: The caller's contract.
    let args = unsafe { posting.args.bytes() };
    let entry = crate::command_table::entry(posting.cmd);
    let mut succeeded = false;
    entry.unpack(args, |command| {
        let post = Post {
            err_message: posting.err_message,
            callback: posting.callback,
            my_cmd: true,
            network_command: false,
            /* Where to show the message? */
            tile: if entry.location {
                posting.location
            } else {
                command.tile()
            },
            unwind,
        };
        succeeded = internal_post(command, post).unwrap_or(false);
    });
    u8::from(succeeded)
}

/// `Command<cmd>::Unsafe` of a native caller, whose `CommandCost` is `out`: top-level network
/// safe command execution without safety checks. `estimate_only`: whether to give only the
/// estimate or also execute the command. An exception goes to `unwind`.
///
/// # Safety
/// As [`openttd_rust_command_post`]; `out` is a live `CommandCost()` and `results` an initialized
/// record, each exclusive to the call.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the native export over the caller's arguments and result"
)]
pub unsafe extern "C" fn openttd_rust_command_unsafe(
    posting: &NativePosting,
    estimate_only: bool,
    out: *mut CommandCost,
    results: &mut PackedResults,
    unwind: *mut ScriptUnwind,
) {
    // SAFETY: The caller's contract.
    let args = unsafe { posting.args.bytes() };
    let s = (crate::command_post::services().command)();
    crate::command_table::entry(posting.cmd).unpack(args, |command| {
        let post = Post {
            err_message: posting.err_message,
            callback: posting.callback,
            my_cmd: true,
            network_command: false,
            tile: posting.location,
            unwind,
        };
        let _ = execute(command, post, estimate_only, Cost(out, s.cost));
        command.write_results(results);
    });
}

/// `CommandTraits<cmd>::proc(flags, args...)` for the native facade of a command whose body has
/// no export of its own. The command's `CommandCost` is `out`.
///
/// # Safety
/// As [`openttd_rust_command_unsafe`].
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the native export over the caller's arguments and result"
)]
pub unsafe extern "C" fn openttd_rust_command_proc(
    cmd: u8,
    args: ByteSpan,
    flags: u16,
    out: *mut CommandCost,
) {
    // SAFETY: The caller's contract.
    let args = unsafe { args.bytes() };
    let out = Cost(out, crate::command_post::command().cost);
    let flags = DoCommandFlags::from_base(flags);
    crate::command_table::entry(Commands::from_underlying(cmd)).unpack(args, |command| {
        /* Such a command starts no AI, so nothing raises. */
        let _ = command.run_proc(out, flags, std::ptr::null_mut());
    });
}

#[cfg(test)]
mod post_tests;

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
    /// The shared table with the `infinite_money` setting at `value`, whose current company is the fixture's and whose local company is another.
    fn with_infinite_money(value: bool) -> &'static crate::services::Services {
        settings_game().difficulty.infinite_money.set(value);
        leak(crate::services::Services {
            local_company,
            ..crate::test_tables::SHARED
        })
    }

    thread_local! {
        static OWNER: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
        static CASH_ERROR: Cell<Option<u32>> = const { Cell::new(None) };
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
        set_current_company(CompanyID::from_base(0));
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
        subtract_money_from_company_cost(command.finance, Cost(cost(&mut zero), &no_expense));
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
        set_current_company(CompanyID::from_base(18));
        subtract_money_from_company_cost(command.finance, Cost(cost(&mut huge), &no_expense));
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

    extern "C" fn invalid(_: u8) -> bool {
        false
    }

    /// `LogCommandExecution` at desync level 2 writes the original's line, written out from
    /// its format string `"{}: {:08x}; {:02x}; {:02x}; {:08x}; {:08x}; {} ({})"`: `cmd` or
    /// `cmdf`, the economy date and fraction, `_current_company`, the command, the error
    /// message, the arguments as uppercase hexadecimal and the command's name.
    #[test]
    fn log_command_execution_writes_the_original_line() {
        crate::debug::tests::take();
        let saved = (
            crate::timer_game_common::economy_date(),
            crate::timer_game_common::economy_date_fract(),
        );
        crate::timer_game_common::set_economy_date(
            crate::timer_game_economy::EconomyDate::from_base(0x1234),
        );
        crate::timer_game_common::set_economy_date_fract(0x1A);
        set_current_company(CompanyID::from_base(3));
        let s = crate::test_tables::COMMANDS;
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
        crate::services_assert::isolate_test!(isolate_test_exit);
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
