/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The order of effects of one post, over recording tables: `CmdScrollViewport`, whose first
//! argument is a tile and whose execution ends the active tool and scrolls the main view.
use super::{
    CommandPosting, PostedCommand, Posting, RecursiveCommandCounter, do_unwinding, is_top_level,
};
use crate::command_type::{
    CommandCost, CommandPauseLevel, Commands, DoCommandFlag, DoCommandFlags,
};
use crate::company_type::Owner;
use crate::depot_type::DepotID;
use crate::direction_type::DiagDirection;
use crate::error::{ErrorMessageData, WarningLevel};
use crate::geometry_type::{Point, Rect};
use crate::ground_vehicle::{set_engine, set_front_engine};
use crate::map_func::World;
use crate::network_command::CommandCallback;
use crate::openttd::{PauseMode, PauseModes};
use crate::rail_type::RailType;
use crate::script_instance::{Raised, ScriptUnwind};
use crate::services::{ByteSpan, CommandServices};
use crate::sprites::{PAL_NONE, SPR_CURSOR_MOUSE};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::table::strings::{STR_MESSAGE_ESTIMATED_COST, STR_NULL};
use crate::test_kit::leak;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::HighLightStyle;
use crate::town_type::TownID;
use crate::track_type::TrackBits;
use crate::vehicle::VehicleRef;
use crate::vehicle::occupancy::update_position;
use crate::vehicle_base::{VehState, VehStates, VehicleRecord};
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::viewport::placing::set_object_to_place;
use crate::viewport_cmd::CmdScrollViewport;
use crate::viewport_type::{ViewportRef, ViewportScrollTarget};
use crate::window::installed::{NO_WINDOWS, RustWindows};
use crate::window_func::testing::{Effect, open_window, take};
use crate::window_gui::{WindowHandlerTable, WindowRecord};
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::{Cell, RefCell};

/// The tile (3, 5) of the 64 by 64 map.
const TILE: TileIndex = TileIndex::from_base(5 * 64 + 3);
/// The middle of that tile in the middle of the main view, of 2560 by 1920 at this zoom.
const SCROLLED: &str = "scroll to -1024 -384";

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// What the post did, in order.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static COMMAND: Cell<Option<&'static CommandServices>> = const { Cell::new(None) };
    static NETWORK: Cell<Option<&'static crate::network_command::Services>> =
        const { Cell::new(None) };
    /// The view of the main window, and whether its scroll is logged.
    static MAIN_VIEW: Cell<Option<ViewportRef>> = const { Cell::new(None) };
    static IS_SCROLLED: Cell<bool> = const { Cell::new(false) };
    static COMPANY: Cell<Option<&'static crate::company::Services>> = const { Cell::new(None) };
}
fn log(entry: String) {
    let scrolled = MAIN_VIEW
        .get()
        .is_some_and(|view| view.dest_scrollpos_x() != 0);
    if scrolled && !IS_SCROLLED.replace(true) {
        log(format!("scroll to {}", dest_of_main_view()));
    }
    LOG.with_borrow_mut(|log| log.push(entry));
}
/// Where the main view goes, in its coordinates.
fn dest_of_main_view() -> String {
    let view = MAIN_VIEW.get().expect("the main window has a view");
    format!("{} {}", view.dest_scrollpos_x(), view.dest_scrollpos_y())
}
extern "C" fn deity() -> u8 {
    Owner::OWNER_DEITY.base()
}
/// Log the rising texts since the last call.
fn log_texts() {
    for text in crate::texteff::testing::take() {
        log(format!("text {:?} {:?}", text.position, text.msg));
    }
}
/// `ShowErrorMessage` of the error with the caller's message, of an estimate of no
/// cost, or of a command without a message that the pause refuses.
fn show_error_message(wl: WarningLevel, data: &ErrorMessageData) {
    assert_eq!(wl, WarningLevel::WL_INFO);
    let Point { x, y } = data.position;
    let cost = crate::strings_type::StringParameterData::Integer(0);
    if data.summary_msg == get_encoded_string(STR_MESSAGE_ESTIMATED_COST, &[cost]) {
        log(format!("estimate {x} {y} 0"));
        return;
    }
    if data.summary_msg == get_encoded_string(STR_NULL, &[]) {
        log(format!("refused {x} {y}"));
        return;
    }
    assert_eq!(data.summary_msg, get_encoded_string(MESSAGE, &[]));
    log(format!("error {x} {y}"));
}
static WINDOWS: RustWindows = RustWindows {
    show_error_message: |wl, data| show_error_message(wl, &data),
    ..NO_WINDOWS
};
#[expect(
    unsafe_code,
    reason = "native callback receives a live CommandCost pointer"
)]
extern "C" fn native_callback(
    index: u8,
    cmd: u8,
    result: *const CommandCost,
    args: ByteSpan,
    results: ByteSpan,
) {
    assert_ne!(args.size, 0);
    assert_eq!(results.size, 0);
    log_texts();
    // SAFETY: `network_command` passes a live command result to the native callback.
    let succeeded = unsafe { (&*result).succeeded() };
    log(format!("callback {index} {cmd} {succeeded}"));
}
extern "C" fn command() -> &'static CommandServices {
    COMMAND.get().unwrap()
}
extern "C" fn network() -> &'static crate::network_command::Services {
    NETWORK.get().unwrap()
}
extern "C" fn company() -> *const crate::company::Services {
    COMPANY.get().unwrap()
}

/// The message the posts show.
const MESSAGE: StringID = StringID::from_base(0x123);

/// A single-player game on a flat map whose local company is the deity.
fn install() {
    crate::window::installed::install(&WINDOWS);
    crate::map_func::fixture::install(6, 64 * 64, 64 * 64, true, |_, _| {});
    let movement = Box::leak(Box::new(crate::test_tables::MOVEMENT));
    let shared = leak(crate::services::Services {
        movement: &raw const *movement,
        company_identity: crate::test_kit::company_identity,
        local_company: deity,
        ..*crate::map_func::fixture::recording()
    });
    movement.shared = shared;
    movement.train = leak(crate::train::Leaves {
        physics: leak(crate::ground_vehicle::Services {
            capabilities: leak(crate::engine_capabilities::test_table_with_shared(shared)),
            ..crate::test_tables::GROUND_VEHICLE
        }),
        ..crate::test_tables::TRAIN_LEAVES
    });
    let finance = leak(crate::company::FinanceServices {
        pool: crate::test_kit::no_company_pool(),
    });
    crate::test_kit::valid_companies(&[]);
    crate::network::set_network_server(true);
    let companies = leak(crate::company::Services {
        finance,
        shared,
        ..crate::test_tables::COMPANY
    });
    COMPANY.set(Some(companies));
    COMMAND.set(Some(leak(CommandServices {
        company,
        finance,
        shared,
        ..crate::test_tables::COMMANDS
    })));
    NETWORK.set(Some(leak(crate::network_command::Services {
        company: companies,
        native_callback,
        ..crate::test_tables::NETWORK_COMMAND
    })));
    crate::command_post::bind(leak(crate::command_post::Services {
        command,
        network,
        ..crate::test_tables::COMMAND_POST
    }));
    crate::company_func::set_current_company(Owner::OWNER_DEITY);
    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    crate::viewport::testing::bind_shared(shared);
    crate::viewport::testing::bind_window_openers();
    crate::texteff::testing::take();
    take();
    let screen = Rect {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    };
    let number = WindowNumber::from_base(0);
    let main = open_window(
        WindowClass::WC_MAIN_WINDOW,
        number,
        screen,
        Some(crate::viewport::testing::view(screen)),
        &NO_TOOL_CALLBACKS,
    );
    open_window(TOOL_WINDOW, number, screen, None, &TOOL_CALLBACKS);
    MAIN_VIEW.set(main.viewport());
}

/// The window of the tool that is active before each post.
const TOOL_WINDOW: WindowClass = WindowClass::WC_BUILD_TOOLBAR;
extern "C" fn abort_tool(_: *mut WindowRecord) {
    log("reset object".to_owned());
}
extern "C" fn abort_no_tool(_: *mut WindowRecord) {}
/// Without a tool the main window is the one that is told.
static NO_TOOL_CALLBACKS: WindowHandlerTable = WindowHandlerTable {
    on_place_object_abort: abort_no_tool,
    ..WindowHandlerTable::TEST_TABLE
};
static TOOL_CALLBACKS: WindowHandlerTable = WindowHandlerTable {
    on_place_object_abort: abort_tool,
    ..WindowHandlerTable::TEST_TABLE
};

/// Post the scroll with a message and a callback; whether it succeeded, and its effects.
fn post(target: ViewportScrollTarget) -> (bool, Vec<String>) {
    // The post scrolls from the map's corner, which `log` sees with the next entry.
    let view = MAIN_VIEW.get().expect("the main window has a view");
    view.set_dest_scrollpos_x(0);
    IS_SCROLLED.set(false);
    set_object_to_place(
        SPR_CURSOR_MOUSE,
        PAL_NONE,
        HighLightStyle::HT_NONE,
        TOOL_WINDOW,
        WindowNumber::from_base(0),
    );
    LOG.take();
    let succeeded = CmdScrollViewport {
        tile: TILE,
        target,
        r#ref: 0x0403_0201,
    }
    .post(MESSAGE, CommandCallback::CcAI);
    log_texts();
    (succeeded, LOG.take())
}

/// `InternalPost` runs a command, which costs nothing here, then calls the callback. A failure
/// opens the error window with the caller's message before its callback. An estimate shows
/// the cost and calls none.
#[test]
fn a_local_post_shows_its_result_and_then_calls_back() {
    install();
    let cmd = Commands::CMD_SCROLL_VIEWPORT.to_underlying();
    assert_eq!(
        post(ViewportScrollTarget::VST_EVERYONE),
        (
            true,
            vec![
                "reset object".to_owned(),
                SCROLLED.to_owned(),
                format!("callback 18 {cmd} true"),
            ]
        )
    );
    let unknown = ViewportScrollTarget::from_underlying(9);
    assert_eq!(
        post(unknown),
        (
            false,
            vec!["error 48 80".to_owned(), format!("callback 18 {cmd} false")]
        )
    );
    crate::gfx_func::screen::set_shift_pressed(true);
    assert_eq!(
        post(ViewportScrollTarget::VST_EVERYONE),
        (true, vec!["estimate 48 80 0".to_owned()])
    );
}

/// In a network game the post queues the message, the callback's index and the packed
/// arguments after its test run, and shows and calls nothing. A failed test run opens the
/// error window and sends nothing.
#[test]
fn a_networked_post_queues_the_command_and_calls_nothing() {
    install();
    crate::network::set_networking(true);
    assert_eq!(post(ViewportScrollTarget::VST_EVERYONE), (true, Vec::new()));
    let queued = crate::network_command::queued_for_test();
    let [packet] = queued.as_slice() else {
        panic!("one queued command, not {}", queued.len());
    };
    assert_eq!(
        (packet.cmd, packet.err_msg, packet.callback, packet.company),
        (
            Commands::CMD_SCROLL_VIEWPORT,
            MESSAGE,
            CommandCallback::CcAI,
            Owner::OWNER_DEITY
        )
    );
    assert_eq!(packet.data.as_slice(), [0x43, 1, 0, 0, 0, 1, 2, 3, 4]);

    let (succeeded, effects) = post(ViewportScrollTarget::from_underlying(9));
    assert!(!succeeded);
    assert_eq!(effects, ["error 48 80"]);
    assert_eq!(crate::network_command::queued_for_test().len(), 1);
}

/// `Post` of a command with `CommandFlag::Location` checks the location it is given, and a
/// tile outside the map ends the post with nothing shown.
#[test]
fn a_post_at_a_tile_outside_the_map_does_nothing() {
    install();
    let action = crate::town::commands::CmdDoTownAction {
        town_id: TownID::from_base(0),
        action: crate::town::TownAction::from_underlying(0),
    };
    let outside = TileIndex::from_base(64 * 64);
    assert!(!action.post_at(outside, MESSAGE, CommandCallback::CcAI));
    assert_eq!(LOG.take(), Vec::<String>::new());
    assert_eq!(crate::company_func::current_company(), Owner::OWNER_DEITY);
}

/// A command that adds to its cost, as the area commands do.
struct AddsCost {
    tile: TileIndex,
    amount: i64,
}
crate::endian_buffer::command_args!(CMD_PLACE_SIGN: AddsCost { tile, amount });
impl PostedCommand for AddsCost {
    fn proc(&self, out: &mut CommandCost, _: DoCommandFlags) -> Self::Results {
        out.add_cost(self.amount);
    }
}

/// `InternalPostResult` shows what a command cost or earned at its tile, before the callback.
#[test]
fn a_local_post_shows_its_cost_before_it_calls_back() {
    install();
    crate::viewport::testing::bind();
    let cmd = Commands::CMD_PLACE_SIGN.to_underlying();
    let pt = crate::landscape::remap_coords(48, 80, 0);
    let income = AddsCost {
        tile: TILE,
        amount: -7,
    };
    assert!(income.post(MESSAGE, CommandCallback::CcAI));
    log_texts();
    let msg = crate::strings_func::get_encoded_string(
        crate::table::strings::STR_INCOME_FLOAT_INCOME,
        &[crate::strings_type::StringParameterData::Integer(7)],
    );
    assert_eq!(
        LOG.take(),
        [
            format!("text {:?} {msg:?}", (pt.x, pt.y)),
            format!("callback 18 {cmd} true"),
        ]
    );
}

/// `Do` runs the test and the execution each from an empty `CommandCost`, so an executed
/// command costs what one run of it adds. `CmdMoneyCheat` gives its amount as income.
#[test]
fn a_run_takes_its_cost_from_the_execution_alone() {
    install();
    let cost = |out: &mut CommandCost, ()| (out.succeeded(), out.get_cost());
    let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let adds = AddsCost {
        tile: TILE,
        amount: 5,
    };
    assert_eq!(adds.run(execute, cost), (true, 5));
    let cheat = crate::misc_cmd::CmdMoneyCheat { amount: 7 };
    assert_eq!(cheat.run(DoCommandFlags::EMPTY, cost), (true, -7));
}

/// A command that returns how often it has run, records each pass's flags, and raises in `raise_in`.
struct CountsRuns {
    tile: TileIndex,
    raise_in: u32,
}
crate::endian_buffer::command_args!(CMD_CLEAR_AREA: CountsRuns { tile, raise_in } -> (i64,));
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static RUNS: Cell<u32> = const { Cell::new(0) };
    static RUN_FLAGS: RefCell<Vec<DoCommandFlags>> = const { RefCell::new(Vec::new()) };
}
impl PostedCommand for CountsRuns {
    fn proc(&self, out: &mut CommandCost, flags: DoCommandFlags) -> Self::Results {
        out.add_cost(5);
        RUNS.set(RUNS.get() + 1);
        RUN_FLAGS.with_borrow_mut(|seen| seen.push(flags));
        (i64::from(RUNS.get()),)
    }
    fn proc_unwinding(
        &self,
        out: &mut CommandCost,
        flags: DoCommandFlags,
        _: *mut ScriptUnwind,
    ) -> Result<Self::Results, Raised> {
        let results = self.proc(out, flags);
        if RUNS.get() == self.raise_in {
            return Err(Raised);
        }
        Ok(results)
    }
}

/// The native `Do` of a command with the arguments `args` as an execution, outside any other
/// command: whether it returned, its cost, its extra result and the number of its runs.
fn native_do(args: CountsRuns) -> (bool, bool, i64, i64, u32) {
    RUNS.set(0);
    RUN_FLAGS.with_borrow_mut(Vec::clear);
    let mut command = Posting::new(args);
    let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let mut result = CommandCost::new();
    let returned = do_unwinding(&mut command, &mut result, execute, std::ptr::null_mut());
    let counter = RecursiveCommandCounter::new();
    assert!(is_top_level(), "the command left its nesting level");
    drop(counter);
    (
        returned.is_ok(),
        result.succeeded(),
        result.get_cost(),
        command.additional_money(),
        RUNS.get(),
    )
}

/// The native `Do` returns the cost and the results of the execution, not of the test run nor
/// of both; a top-level executed `Do` runs a test pass (`Execute` unset) followed by an
/// execute pass (`Execute` set), while a non-execute `Do` runs only the test pass and a tile
/// outside the map gives an error, the results of `Tret{}` and no run.
#[test]
fn a_native_do_returns_what_its_last_run_gave() {
    install();
    let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let at = |tile| CountsRuns { tile, raise_in: 0 };
    assert_eq!(native_do(at(TILE)), (true, true, 5, 2, 2));
    assert_eq!(RUN_FLAGS.take(), [DoCommandFlags::EMPTY, execute]);

    // `PostedCommand::run` (`command_do`) likewise runs test then execute for `Execute`,
    // and only the test pass when `Execute` is unset.
    RUNS.set(0);
    RUN_FLAGS.with_borrow_mut(Vec::clear);
    let res = at(TILE).run(execute, |out, (count,)| {
        (out.succeeded(), out.get_cost(), count)
    });
    assert_eq!(res, (true, 5, 2));
    assert_eq!(RUN_FLAGS.take(), [DoCommandFlags::EMPTY, execute]);

    RUNS.set(0);
    RUN_FLAGS.with_borrow_mut(Vec::clear);
    let test_only = at(TILE).run(DoCommandFlags::EMPTY, |out, (count,)| {
        (out.succeeded(), out.get_cost(), count)
    });
    assert_eq!(test_only, (true, 5, 1));
    assert_eq!(RUN_FLAGS.take(), [DoCommandFlags::EMPTY]);

    let outside = TileIndex::from_base(64 * 64);
    assert_eq!(native_do(at(outside)), (true, false, 0, 0, 0));
    assert_eq!(RUN_FLAGS.take(), []);
}

/// A procedure that raises ends the native `Do` at once: no execution follows a raised test
/// run, and the nesting level is restored after either.
#[test]
fn a_raised_native_do_leaves_its_nesting_level() {
    install();
    for raise_in in [1, 2] {
        let (returned, .., runs) = native_do(CountsRuns {
            tile: TILE,
            raise_in,
        });
        assert_eq!((returned, runs), (false, raise_in));
    }
}

/// A train of one stopped engine in the rail depot at [`TILE`].
#[expect(unsafe_code, reason = "fills the test's own record")]
fn stopped_train() -> VehicleRef {
    let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
    // SAFETY: The test's own record, of which nothing else holds a reference.
    unsafe {
        (*record).subtype = set_front_engine(set_engine(0));
        (*record).tile = TILE;
        (*(*record).train).track = TrackBits::TRACK_BIT_DEPOT;
    }
    let v = VehicleRef::of(record);
    v.set_vehstatus(VehStates::from_element(VehState::Stopped));
    v
}

/// `CcBuildWagon` moves the bought wagon to the one stopped train in its depot, and then tells the
/// train lists outside GUI scope. Without a train, or with two, it does neither. The paused game
/// here refuses each command, which shows the error at the depot.
#[test]
fn a_bought_wagon_joins_only_a_single_train() {
    install();
    let shared = crate::services_assert::shared();
    let map = shared.map();
    World::new(shared).make_rail_depot(
        TILE,
        Owner::OWNER_DEITY,
        DepotID::from_base(0),
        DiagDirection::DIAGDIR_NE,
        RailType::RAILTYPE_RAIL,
    );
    crate::settings_type::settings_game()
        .construction
        .command_pause_level
        .set(CommandPauseLevel::NoActions);
    crate::session::set_pause_mode(PauseModes::from_element(PauseMode::Normal));
    let bought = || {
        LOG.take();
        take();
        let result = CommandCost::new();
        crate::train_gui::cc_build_wagon(&result, VehicleID::from_base(7), TILE);
        let told: Vec<_> = take()
            .into_iter()
            .filter(|effect| matches!(effect, Effect::InvalidateWindowClassesData(..)))
            .collect();
        (LOG.take(), told)
    };

    assert_eq!(bought(), (vec![], vec![]));
    update_position(stopped_train(), map);
    let lists = Effect::InvalidateWindowClassesData(WindowClass::WC_TRAINS_LIST, 0, false);
    assert_eq!(bought(), (vec!["refused 48 80".to_owned()], vec![lists]));
    update_position(stopped_train(), map);
    assert_eq!(bought(), (vec![], vec![]));
}
