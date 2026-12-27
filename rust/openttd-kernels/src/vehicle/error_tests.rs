/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ShowNewGrfVehicleError` (`vehicle.cpp`), and what the tests of its callers see of it.

use crate::command_post::Services as Post;
use crate::company::{FinanceServices, Services as Company};
use crate::newgrf_commons::callback_tests::with_config;
use crate::newgrf_config::{GRFBug, GRFBugs};
use crate::news_func::testing::{Effect, take};
use crate::openttd::{PauseMode, PauseModes};
use crate::services::{CommandServices, Services};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::{Empty, Integer, String};
use crate::table::strings::{STR_NEWGRF_BROKEN, STR_NEWGRF_BROKEN_CAPACITY};
use crate::test_kit::leak;
use crate::vehicle::{VehicleServices, show_newgrf_vehicle_error};
use std::cell::Cell;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// `_networking`.
    static NETWORKING: Cell<bool> = const { Cell::new(false) };
    /// The tables of the pause command.
    static COMMANDS: Cell<Option<&'static CommandServices>> = const { Cell::new(None) };
    /// The resolver table.
    static RESOLVER: Cell<Option<&'static crate::newgrf_vehicle::Services>> =
        const { Cell::new(None) };
}

extern "C" fn networking() -> bool {
    NETWORKING.get()
}
extern "C" fn command() -> &'static CommandServices {
    COMMANDS.get().expect("the test's table")
}
extern "C" fn company() -> *const Company {
    leak(Company {
        finance: leak(FinanceServices {
            networking,
            ..crate::test_tables::FINANCE
        }),
        ..crate::test_tables::COMPANY
    })
}
extern "C" fn pause_change(_: u8, _: PauseMode) {}
extern "C" fn session() -> &'static crate::session::Services {
    leak(crate::session::Services {
        company: company(),
        pause_change,
        ..crate::test_tables::SESSION
    })
}

extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    leak(crate::station_cmd::CommandServicesTable {
        command: command(),
        cost: command().cost,
        ..crate::test_tables::STATION_COMMANDS
    })
}

/// Bind the tables that the error reads in a game without a network, which it pauses. They have
/// the map statics of this thread.
pub(crate) fn bind_game() -> &'static Services {
    let shared = leak(Services {
        map: crate::map_func::fixture::statics(),
        station_commands,
        ..crate::test_tables::SHARED
    });
    COMMANDS.set(Some(leak(CommandServices {
        company,
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        finance: leak(FinanceServices {
            networking,
            ..crate::test_tables::FINANCE
        }),
        shared,
        ..crate::test_tables::COMMANDS
    })));
    crate::command_post::bind(leak(Post {
        command,
        session,
        ..crate::test_tables::COMMAND_POST
    }));
    crate::services_assert::bind_test_services(shared, true);
    shared
}

/// `_pause_mode`, which is empty afterwards.
pub(crate) fn take_pause_mode() -> PauseModes {
    let mode = crate::session::pause_mode();
    crate::session::set_pause_mode(PauseModes::default());
    mode
}

/// A file without the bug shows the error, notes the bug and pauses, each once, with the mode
/// that `critical` asks for; the two debug lines come each time. A network game does not pause,
/// and a file without a config does nothing at all.
#[test]
fn the_error_shows_once_and_logs_each_time() {
    const GRFID: u32 = 0x4142_4344;
    extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
        RESOLVER.get().expect("the test's table")
    }
    crate::services_assert::isolate_test!(isolate_test_record);
    let _map = crate::map_func::fixture::TestMap::new(6, 6);
    let shared = bind_game();

    let mut engines = crate::test_kit::TestEngines::new();
    let mut add = |id: u16, grfid| {
        let id = crate::engine_type::EngineID::from_base(id);
        let mut file = crate::newgrf::GRFFile::new();
        file.grfid = grfid;
        let e = engines.add(id, crate::engine::Lifecycle::default());
        e.grf_prop().set_grf_file(leak(file));
        id
    };
    let (engine, unconfigured) = (add(7, GRFID), add(8, 0x5152_5354));
    let capabilities =
        leak(crate::engine_capabilities::test_table_with_shared(shared).with_pool(engines.slot()));
    RESOLVER.set(Some(leak(
        crate::newgrf_vehicle::TEST_TABLE.with_capabilities(capabilities),
    )));
    let vs = VehicleServices {
        newgrf,
        ..crate::test_tables::VEHICLE
    };
    let show = |engine, bug, critical| {
        show_newgrf_vehicle_error(
            &vs,
            engine,
            STR_NEWGRF_BROKEN,
            STR_NEWGRF_BROKEN_CAPACITY,
            bug,
            critical,
        );
        (take(), crate::debug::tests::take(), take_pause_mode())
    };

    let shown = Effect::ShowErrorMessage {
        summary_msg: get_encoded_string(STR_NEWGRF_BROKEN, &[String(b"grf-41424344")])
            .as_bytes()
            .to_vec(),
        detailed_msg: get_encoded_string(STR_NEWGRF_BROKEN_CAPACITY, &[Empty, Integer(7)])
            .as_bytes()
            .to_vec(),
        wl: 3,
        x: 0,
        y: 0,
        extra_msg: Vec::new(),
        company: 255,
    };
    let logged = [
        format!("S{}:grf-41424344", STR_NEWGRF_BROKEN.base()),
        format!("S{}:7", STR_NEWGRF_BROKEN_CAPACITY.base()),
    ]
    .map(|line| ("grf".to_owned(), 0, line.into_bytes()))
    .to_vec();
    let bugs = with_config(GRFID, GRFBugs::EMPTY, || {
        let mode = PauseModes::from_element;
        assert_eq!(
            show(engine, GRFBug::VehCapacity, true),
            (vec![shown.clone()], logged.clone(), mode(PauseMode::Error))
        );
        let again = (vec![], logged.clone(), PauseModes::default());
        assert_eq!(show(engine, GRFBug::VehCapacity, true), again);
        // Another bug of the file is shown too, and not every error is critical.
        assert_eq!(
            show(engine, GRFBug::VehPoweredWagon, false),
            (vec![shown.clone()], logged.clone(), mode(PauseMode::Normal))
        );
        NETWORKING.set(true);
        assert_eq!(
            show(engine, GRFBug::VehRefit, true),
            (vec![shown.clone()], logged.clone(), PauseModes::default())
        );
        assert_eq!(
            show(unconfigured, GRFBug::VehLength, true),
            (vec![], vec![], PauseModes::default())
        );
    });
    let noted = [
        GRFBug::VehCapacity,
        GRFBug::VehPoweredWagon,
        GRFBug::VehRefit,
    ];
    let expected = noted.into_iter().fold(GRFBugs::EMPTY, GRFBugs::set);
    assert_eq!(bugs, expected);
    assert_eq!(crate::services_assert::failure_count(), 0);
}
