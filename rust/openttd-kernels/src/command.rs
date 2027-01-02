/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Handling of commands (`command.cpp`, and the invocation lifecycle of `command_func.h`):
//! `RecursiveCommandCounter`, `IsCommandAllowedWhilePaused`, the steps of
//! `CommandHelperBase`, and the templates `CommandHelper::Do` ([`command_do`]),
//! `InternalPost` ([`internal_post`]) and `Execute` ([`execute`]).
//!
//! A command is its argument struct, which implements [`PostedCommand`] next to its procedure.
//! Every post runs through [`internal_post`]: that of a Rust caller ([`PostedCommand::post`]),
//! that of the native `Command<cmd>::Post` ([`openttd_rust_command_post`]) and that of the
//! network's queue ([`post_from_net`]). `Do` runs in [`command_do`], for a Rust caller
//! ([`PostedCommand::run`]) and for the native `Command<cmd>::Do` ([`openttd_rust_command_do`]).
//!
//! Contract of every entry: it holds the game-state mutex; a result pointer is a live native
//! `CommandCost` exclusive to the call; and no borrow of Rust state spans a procedure, which
//! may reenter [`command_do`].
use crate::backup_type::CompanyBackup;
use crate::command_func::{cmd_error, command_flags_to_dc_flags};
use crate::command_type::{
    CommandCost, CommandFlag, CommandFlags, CommandPauseLevel, CommandType, Commands,
    DoCommandFlag, DoCommandFlags,
};
use crate::company::{check_company_has_money, is_local_company, subtract_money_from_company_cost};
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::{
    CommandResults, Destination, EndianBufferWriter, PackCommand, packed, set_client_id,
};
use crate::game_state::GameState;
use crate::gfx_func::screen::shift_pressed;
use crate::network::networking;
use crate::network_command::{CommandCallback, Reply};
use crate::network_type::ClientID;
use crate::newgrf_storage::{PersistentStorageMode, switch_mode};
use crate::openttd::{GameMode, PauseMode};
use crate::script_instance::{Raised, ScriptUnwind, Unwound};
use crate::services::{ByteSpan, CommandServices};
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::string_type::StringValidationSettings;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_NOT_ALLOWED_WHILE_PAUSED, STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
};
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::window::rust_window::assert_none_borrowed;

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
    pub(crate) fn new() -> Self {
        // SAFETY: The module contract: the game-state mutex is held.
        unsafe {
            *COUNTER.get() = (*COUNTER.get()).wrapping_add(1);
        }
        Self(())
    }

    /// Drops a counter that a console fixture leaked while it held it.
    #[cfg(feature = "native-test-support")]
    pub(crate) fn leave() {
        drop(Self(()));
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
pub(crate) fn is_top_level() -> bool {
    // SAFETY: The module contract: the game-state mutex is held.
    unsafe { *COUNTER.get() == 1 }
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
    res: &mut CommandCost,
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
    out: &mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    mut body: impl FnMut(&mut CommandCost, DoCommandFlags) -> T,
) -> T {
    /* `body` never raises. */
    command_do_unwinding(s, out, tile, flags, |out, flags| Ok(body(out, flags))).unwrap_or_default()
}

/// [`command_do`] around a procedure that can raise. `Err` when it did: the nesting level is
/// restored and nothing after the procedure runs, as while an exception unwinds.
fn command_do_unwinding<T: Default>(
    s: &CommandServices,
    out: &mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    mut body: impl FnMut(&mut CommandCost, DoCommandFlags) -> Result<T, Raised>,
) -> Result<T, Raised> {
    /* Do not even think about executing out-of-bounds tile-commands. */
    if tile_rejected(s.shared, tile, flags.test(DoCommandFlag::AllTiles)) {
        cmd_error(out);
        return Ok(T::default());
    }

    let _counter = RecursiveCommandCounter::new();

    /* Only execute the test call if it's toplevel, or we're not execing. */
    // The two `IsTopLevel()` reads have no call between them, so they share one load.
    let top_level = is_top_level();
    if top_level || !flags.test(DoCommandFlag::Execute) {
        internal_do_before(s, top_level, true);
        let res = body(out, flags.reset(DoCommandFlag::Execute))?;
        internal_do_after(s, out, flags, is_top_level(), true); // Can modify res.

        if out.failed() || !flags.test(DoCommandFlag::Execute) {
            return Ok(res);
        }
    }

    /* Execute the command here. All cost-relevant functions set the expenses type
     * themselves to the cost object at some point. */
    internal_do_before(s, is_top_level(), false);
    let res = body(out, flags)?;
    internal_do_after(s, out, flags, is_top_level(), false);

    Ok(res)
}

/// `Command<cmd>::Do(flags, args)` around the Rust procedure `body` of a command with no tile
/// argument, whose result each caller discards. The shared table's `station_commands` getter
/// gives the command table.
#[expect(unsafe_code, reason = "the process-lifetime station command table")]
pub(crate) fn command_do_discard(
    shared: &crate::services::Services,
    flags: DoCommandFlags,
    mut body: impl FnMut(&mut CommandCost, DoCommandFlags),
) {
    // SAFETY: The getter returns the process-lifetime station command table, which names the
    // process-lifetime command table.
    let command = unsafe { &*(&*(shared.station_commands)()).command };
    with_cost(|out| {
        command_do(
            command,
            out,
            TileIndex::from_base(0),
            flags,
            |out, flags| {
                body(out, flags);
            },
        );
    });
}

/// `IsCommandAllowedWhilePaused`: returns whether the command is allowed while the game is
/// paused.
pub(crate) fn is_command_allowed_while_paused(cmd: Commands) -> bool {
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

    native_assert!(crate::command_table::is_valid_command(cmd));
    crate::session::game_mode() == GameMode::GM_EDITOR
        || COMMAND_TYPE_LOOKUP
            [usize::from(crate::command_table::get_command_type(cmd).to_underlying())]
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
    res: &mut CommandCost,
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
            !networking() || crate::genworld::generating() || network_command,
            false,
        );
    }

    let send_net = networking() && !crate::genworld::generating() && !network_command;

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
    res_test: &CommandCost,
    res_exec: &mut CommandCost,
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
        && crate::command_table::get_command_type(execution.cmd) != CommandType::ServerSetting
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
    out: &mut CommandCost,
    str: StringID,
    value: u64,
) {
    out.error(str);
    if is_local_company(shared) {
        let message = crate::strings_func::get_encoded_string(
            str,
            &[crate::strings_type::StringParameterData::Integer(value)],
        );
        out.set_encoded_message(message);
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
    let only_sending = networking() && !network_command;

    if crate::session::pause_mode().any() && !is_command_allowed_while_paused(cmd) && !estimate_only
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
    res: &mut CommandCost,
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
            crate::error::show_command_error(&summary, x, y, res);
        }
    } else if estimate_only {
        crate::gui::show_estimated_cost_or_income(res.get_cost(), x, y);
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
pub(crate) fn log_command_execution(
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
        crate::command_table::get_command_name(cmd)
    );
}

/// Own one stack-allocated [`CommandCost`] for a synchronous nested call.
pub(crate) fn with_cost<T>(body: impl FnOnce(&mut CommandCost) -> T) -> T {
    let mut cost = CommandCost::new();
    body(&mut cost)
}

/// Construct `N` scratch slots via `make` and pass `[a, b, ...]` to `body`, dropping them in
/// reverse (LIFO) order (`c`, `b`, `a`) on normal return or unwind.
fn with_lifo_slots<const N: usize, T, R>(
    mut make: impl FnMut() -> T,
    body: impl FnOnce([&mut T; N]) -> R,
) -> R {
    let mut slots = std::array::from_fn::<_, N, _>(|_| make());
    let mut refs = slots.each_mut();
    refs.reverse();
    body(refs)
}

/// [`with_cost`] of `N` results, constructed in order and destroyed in reverse (LIFO):
/// the scratch results a procedure takes from its caller.
pub(crate) fn with_costs<const N: usize, T>(body: impl FnOnce([&mut CommandCost; N]) -> T) -> T {
    with_lifo_slots(CommandCost::new, body)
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
pub trait PostedCommand: PackCommand {
    /// `CommandTraits<cmd>::proc`: the procedure, over the process's tables. Its `CommandCost`
    /// goes to `out`, which is `CommandCost()` at the start.
    fn proc(&self, out: &mut CommandCost, flags: DoCommandFlags) -> Self::Results;

    /// [`PostedCommand::proc`] for a caller with an exception slot, which a procedure that can
    /// raise fills. `CmdCompanyCtrl` alone can, when it starts an AI.
    ///
    /// # Errors
    /// The procedure raised.
    fn proc_unwinding(
        &self,
        out: &mut CommandCost,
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
        internal_post_local(
            &mut Posting::new(self),
            tile,
            err_message,
            callback,
            std::ptr::null_mut(),
        )
        .unwrap_or(false)
    }

    /// [`PostedCommand::post`] of a command that can raise, as the one that starts an AI: `Err`
    /// when it did, with the exception in `unwind`.
    ///
    /// # Errors
    /// The command raised.
    fn post_unwinding(
        self,
        err_message: StringID,
        callback: CommandCallback,
        unwind: *mut ScriptUnwind,
    ) -> Result<bool, Raised>
    where
        Self: Sized,
    {
        let tile = self.tile();
        internal_post_local(&mut Posting::new(self), tile, err_message, callback, unwind)
    }

    /// `Post(err_message, callback, location, args...)`: [`PostedCommand::post`] of a command
    /// that doesn't take a `TileIndex` by itself, with the `location` for the error window and
    /// the text effects.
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
        internal_post_local(
            &mut Posting::new(self),
            location,
            err_message,
            callback,
            std::ptr::null_mut(),
        )
        .unwrap_or(false)
    }

    /// `Do(flags, args...)`: [`command_do`] of this command. `take` gets its `CommandCost` and
    /// the results after it.
    fn run<T>(
        &self,
        flags: DoCommandFlags,
        take: impl FnOnce(&mut CommandCost, Self::Results) -> T,
    ) -> T {
        let s = (crate::command_post::services().command)();
        with_cost(|out| {
            let results = command_do(s, out, self.tile(), flags, |out, flags| {
                /* The test run and the execution each start with `CommandCost()`. */
                out.zero();
                Some(self.proc(out, flags))
            });
            /* A rejected tile gives `Tret{}` with the error. */
            take(out, results.unwrap_or_else(Self::Results::empty))
        })
    }

    /// `Do(CommandFlagsToDCFlags(GetCommandFlags<cmd>()), args...).Succeeded()`: whether the command
    /// would succeed, by its test run alone.
    fn would_succeed(&self) -> bool {
        let cmd_flags = crate::command_table::get_command_flags(Self::CMD);
        self.run(command_flags_to_dc_flags(cmd_flags), |cost, _| {
            cost.succeeded()
        })
    }

    /// `SendNet(err_message, company, args...)`: prepare a command to be send over the
    /// network. `err_message`: message prefix to show on error; `company`: the company that
    /// wants to send the command.
    fn send_net(&self, err_message: StringID, company: CompanyID)
    where
        Self: Sized,
    {
        crate::network_command::send_command(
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
        out: &mut CommandCost,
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
        out: &mut CommandCost,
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
/// `unwind` is the caller's exception slot, or null where the command may not raise.
fn internal_post_local(
    posting: &mut dyn CommandPosting,
    tile: TileIndex,
    err_message: StringID,
    callback: CommandCallback,
    unwind: *mut ScriptUnwind,
) -> Result<bool, Raised> {
    // A command can change what any window shows, and its callback open one.
    assert_none_borrowed();
    let post = Post {
        err_message,
        callback,
        my_cmd: true,
        network_command: false,
        tile,
        unwind,
    };
    internal_post(posting, post)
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
fn internal_post(posting: &mut dyn CommandPosting, post: Post) -> Result<bool, Raised> {
    let Post {
        err_message, tile, ..
    } = post;
    let s = (crate::command_post::services().command)();
    let cmd = posting.cmd();
    let flags = crate::command_table::get_command_flags(cmd);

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

    with_cost(|res| {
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

/// `Command<cmd>::Unsafe(STR_NULL, nullptr, true, false, location, args)`: [`execute`] without
/// the admission and estimate steps of [`internal_post`], its result discarded.
pub(crate) fn execute_unsafe<C: PostedCommand>(location: TileIndex, args: C) {
    let post = Post {
        err_message: crate::table::strings::STR_NULL,
        callback: CommandCallback::NONE,
        my_cmd: true,
        network_command: false,
        tile: location,
        unwind: std::ptr::null_mut(),
    };
    with_cost(|res| {
        let _ = execute(&mut Posting::new(args), post, false, res);
    });
}

/// `Execute`: top-level network safe command execution without safety checks, its `CommandCost`
/// in `res` and its other results in `posting`. `estimate_only`: whether to give only the
/// estimate or also execute the command. `Err` when the procedure raised: the nesting level
/// and the company are restored, and the storage mode stays, as while an exception unwinds.
fn execute(
    posting: &mut dyn CommandPosting,
    post: Post,
    estimate_only: bool,
    res: &mut CommandCost,
) -> Unwound {
    let tables = crate::command_post::services();
    let s = (tables.command)();
    let cmd = posting.cmd();
    let Post { err_message, .. } = post;

    /* Prevent recursion; it gives a mess over the network */
    let _counter = RecursiveCommandCounter::new();
    native_assert!(is_top_level());

    /* Command flags are used internally */
    let cmd_flags = crate::command_table::get_command_flags(cmd);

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
            log_command_execution(cmd, err_message, &posting.args(), true);
        }
        execution.cur_company.restore();
        return Ok(());
    }

    /* If we are in network, and the command is not from the network
     * send it to the command-queue and abort execution. */
    if send_net {
        crate::network_command::send_command(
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
        log_command_execution(cmd, err_message, &posting.args(), false);
    }

    /* Actually try and execute the command. */
    with_cost(|res2| {
        posting.run_proc(res2, flags.set(DoCommandFlag::Execute), post.unwind)?;

        /* Convention: If the second result element is of type Money,
         * this is the additional cash required for the command. */
        let additional_money = posting.additional_money();

        internal_execute_process_result(s, execution, res, res2, additional_money);
        res.take(res2);
        Ok(())
    })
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
            tile: if entry.flags.test(CommandFlag::Location) {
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
    // SAFETY: The caller's contract: `args` is readable and `out` is exclusive for the call.
    let (args, out) = unsafe { (posting.args.bytes(), &mut *out) };
    crate::command_table::entry(posting.cmd).unpack(args, |command| {
        let post = Post {
            err_message: posting.err_message,
            callback: posting.callback,
            my_cmd: true,
            network_command: false,
            tile: posting.location,
            unwind,
        };
        let _ = execute(command, post, estimate_only, out);
        command.write_results(results);
    });
}

/// [`command_do`] of `command`, its `CommandCost` in `out` and its other results in `command`.
/// `Err` when it raised.
fn do_unwinding(
    command: &mut dyn CommandPosting,
    out: &mut CommandCost,
    flags: DoCommandFlags,
    unwind: *mut ScriptUnwind,
) -> Unwound {
    let s = crate::command_post::command();
    let tile = command.tile();
    command_do_unwinding(s, out, tile, flags, |out, flags| {
        /* The test run and the execution each start with `CommandCost()`. */
        out.zero();
        command.run_proc(out, flags, unwind)
    })
}

/// `Command<cmd>::Do(flags, args...)` of a native caller, whose `CommandCost` is `out`:
/// [`command_do`] of the command. An exception goes to `unwind`.
///
/// # Safety
/// `cmd` is a valid command and `args` its packed arguments, live for the call; `out`,
/// `results` and `unwind` are as for [`openttd_rust_command_unsafe`].
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "the native export over the caller's arguments and result"
)]
pub unsafe extern "C" fn openttd_rust_command_do(
    cmd: Commands,
    args: ByteSpan,
    flags: u16,
    out: *mut CommandCost,
    results: &mut PackedResults,
    unwind: *mut ScriptUnwind,
) {
    // SAFETY: The caller's contract: `args` is readable and `out` is exclusive for the call.
    let (args, out) = unsafe { (args.bytes(), &mut *out) };
    crate::command_table::entry(cmd).unpack(args, |command| {
        /* A rejected tile runs nothing and leaves the results of `Tret{}`. */
        if do_unwinding(command, out, DoCommandFlags::from_base(flags), unwind).is_ok() {
            command.write_results(results);
        }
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
    use crate::test_kit::leak;
    use crate::test_tables::{COMMANDS, FINANCE};
    use std::cell::Cell;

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
    }
    extern "C" fn local_company() -> u8 {
        1
    }

    /// A `CommandCost` initialized with `amount` and `expense`.
    fn cost_of(expense: ExpensesType, amount: i64) -> CommandCost {
        let mut cost = CommandCost::new();
        cost.expense_money(expense, amount);
        cost
    }

    /// `Do`'s steps around a procedure that wrote `result`: `InternalDoBefore`, then
    /// `InternalDoAfter`'s reconciliation of that result.
    fn run(
        command: &CommandServices,
        result: &mut CommandCost,
        flags: DoCommandFlags,
        top: bool,
        test: bool,
    ) {
        internal_do_before(command, false, test);
        internal_do_after(command, result, flags, top, test);
    }

    /// A failed result, a nested call, bankruptcy and a cost query read no finance state.
    fn check_short_circuits() {
        let command = COMMANDS;
        for test in [false, true] {
            let mut failed = CommandCost::new();
            failed.error(StringID::INVALID_STRING_ID);
            run(&command, &mut failed, DoCommandFlags::EMPTY, true, test);
            assert!(failed.failed());
            for flags in [
                DoCommandFlags::EMPTY,
                DoCommandFlags::from_element(DoCommandFlag::Bankrupt),
                DoCommandFlags::from_element(DoCommandFlag::QueryCost),
            ] {
                if !test && flags.test(DoCommandFlag::QueryCost) {
                    continue;
                }
                let mut result = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, 50);
                run(&command, &mut result, flags, flags.base() != 0, test);
                assert!(result.succeeded(), "flags {:#x} test {test}", flags.base());
            }
        }
    }

    /// Non-positive amounts pass before any finance read; infinite money passes.
    fn check_passes() {
        let mut command = COMMANDS;
        for amount in [-5, 0] {
            let mut result = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, amount);
            assert!(check_company_has_money(
                command.shared,
                command.finance,
                &mut result,
            ));
        }
        command.shared = with_infinite_money(true);
        let mut huge = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, i64::MAX);
        assert!(check_company_has_money(
            command.shared,
            command.finance,
            &mut huge,
        ));
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "reads the fixture company's live finance record"
    )]
    fn money_short_circuits_and_cash_error() {
        check_short_circuits();
        check_passes();

        let mut command = COMMANDS;
        let huge = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, i64::MAX);

        // Company 0 holds 20: a cost of 21 fails once through the cash error, unchanged, and
        // the company, which is not the local company, gets no encoded message.
        command.shared = with_infinite_money(false);
        let mut finance = FINANCE;
        let companies = crate::test_kit::TestCompanies::new().leak();
        let company = companies.add(CompanyID::from_base(0), |c| c.finances.money = 20);
        finance.pool = companies.slot();
        command.finance = leak(finance);
        OWNER.set(company.finances());
        set_current_company(CompanyID::from_base(0));
        let mut short = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, 21);
        assert!(!check_company_has_money(
            command.shared,
            command.finance,
            &mut short,
        ));
        assert_eq!(
            (
                short.succeeded(),
                short.get_cost(),
                short.get_error_message(),
                short.encoded_message(),
            ),
            (
                false,
                21,
                STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
                &[][..],
            )
        );

        // A zero cost subtracts nothing.
        let zero = cost_of(ExpensesType::EXPENSES_CONSTRUCTION, 0);
        subtract_money_from_company_cost(command.finance, &zero);
        // Executed top-level commands subtract construction, revenue and running costs.
        for (amount, kind) in [
            (5, ExpensesType::EXPENSES_CONSTRUCTION),
            (-3, ExpensesType::EXPENSES_ROADVEH_REVENUE),
            (2, ExpensesType::EXPENSES_ROADVEH_RUN),
        ] {
            let mut result = cost_of(kind, amount);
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
        subtract_money_from_company_cost(command.finance, &huge);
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
        log_command_execution(
            Commands::CMD_PAUSE,
            StringID::from_base(0xBEEF),
            &[0x01, 0xAB],
            false,
        );
        log_command_execution(Commands::CMD_PAUSE, StringID::from_base(0), &[], true);
        crate::timer_game_common::set_economy_date(saved.0);
        crate::timer_game_common::set_economy_date_fract(saved.1);
        let line = |text: &str| ("desync".to_owned(), 1, text.as_bytes().to_vec());
        assert_eq!(
            crate::debug::tests::take(),
            [
                line("cmd: 00001234; 1a; 03; 00000047; 0000beef; 01AB (CmdPause)"),
                line("cmdf: 00001234; 1a; 03; 00000047; 00000000;  (CmdPause)"),
            ]
        );
    }

    /// `with_costs` drops `[a, b, c]` in strict LIFO order (`c`, `b`, `a`).
    #[test]
    fn with_costs_drops_slots_in_lifo_order() {
        use std::cell::RefCell;

        struct Tagged<'a> {
            label: &'static str,
            dropped: &'a RefCell<Vec<&'static str>>,
        }
        impl Drop for Tagged<'_> {
            fn drop(&mut self) {
                self.dropped.borrow_mut().push(self.label);
            }
        }

        let dropped = RefCell::new(Vec::new());
        with_lifo_slots(
            || Tagged {
                label: "",
                dropped: &dropped,
            },
            |[a, b, c]| {
                a.label = "a";
                b.label = "b";
                c.label = "c";
            },
        );
        assert_eq!(*dropped.borrow(), ["c", "b", "a"]);

        // `with_costs` maps `a`, `b`, `c` to descending backing-array indices so `c` drops first.
        with_costs(|[a, b, c]| {
            let pa = std::ptr::from_ref(a) as usize;
            let pb = std::ptr::from_ref(b) as usize;
            let pc = std::ptr::from_ref(c) as usize;
            assert!(pc < pb && pb < pa);
        });
    }

    /// `IsCommandAllowedWhilePaused` asserts `IsValidCommand(cmd)` before it reads the game
    /// mode: the child ends at that assertion.
    #[test]
    fn allowed_while_paused_asserts_a_valid_command() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        // In the editor the mode test alone would allow the command: the assertion comes first.
        crate::session::set_game_mode(GameMode::GM_EDITOR);
        is_command_allowed_while_paused(Commands::CMD_END);
        unreachable!("CMD_END is not a valid command");
    }
}
