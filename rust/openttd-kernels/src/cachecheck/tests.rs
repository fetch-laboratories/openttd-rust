/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What `CheckCaches` reports. No scenario has a wrong cache.

use super::check_caches;
use crate::debug::tests::{set_desync_level, take};
use crate::map_func::fixture::TestMap;
use crate::session::Session;
use crate::test_kit::leak;
use crate::test_tables;
use crate::town::record::fixture::TestTowns;
use crate::vehicle::scheduler::{SchedulerServices, Tables};

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static SCHEDULER: std::cell::Cell<*const SchedulerServices> =
        const { std::cell::Cell::new(std::ptr::null()) };
    static CATCHMENT: std::cell::Cell<*const crate::station::CatchmentServices> =
        const { std::cell::Cell::new(std::ptr::null()) };
}
extern "C" fn tables() -> Tables {
    Tables {
        group: std::ptr::null(),
        loading: std::ptr::null(),
        refit_cost: std::ptr::null_mut(),
        refit_temporary: std::ptr::null_mut(),
        road_slot: std::ptr::null_mut(),
        scheduler: SCHEDULER.get(),
        station: std::ptr::null(),
        transaction: std::ptr::null(),
        visits: std::ptr::null(),
    }
}
extern "C" fn catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    &crate::newgrf_vehicle::TEST_TABLE
}

/// A town whose population is not that of its map's houses, of which there are none, gives the
/// original's one warning at desync level 2, and the check leaves the right count behind. Below
/// that level nothing is checked.
#[test]
#[expect(unsafe_code, reason = "reads and writes the test's live town")]
fn a_wrong_town_cache_is_reported() {
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.company_identity = crate::test_kit::no_companies;
        s.station_catchment = catchment;
    });
    let shared = leak(*map.shared());
    CATCHMENT.set(leak(crate::station::CatchmentServices {
        shared,
        ..test_tables::CATCHMENT
    }));
    SCHEDULER.set(leak(SchedulerServices {
        shared,
        vehicle: leak(crate::vehicle::VehicleServices {
            newgrf,
            ..test_tables::VEHICLE
        }),
        ..SchedulerServices::TEST_TABLE
    }));
    let services = crate::session::Services {
        shared,
        town: leak(crate::town::Leaves {
            houses: leak(crate::town::house::HouseServices::TEST_TABLE),
            ..test_tables::TOWN_LEAVES
        }),
        vehicle_calendar_tables: tables,
        ..test_tables::SESSION
    };
    let session = Session::new(&services, std::ptr::null_mut());
    let towns = TestTowns::new();
    let town = towns.add_at(17, |_| {});
    // SAFETY: The test's live town.
    let population = || unsafe { (*town).cache.population };
    // SAFETY: As above.
    let set_population = |value| unsafe { (*town).cache.population = value };

    take();
    // The first check gives the new town its building counts.
    check_caches(&session);
    take();
    check_caches(&session);
    assert_eq!(take(), []);

    set_desync_level(1);
    set_population(999);
    check_caches(&session);
    assert_eq!((take(), population()), (vec![], 999));

    set_desync_level(2);
    check_caches(&session);
    let warning = b"warning: town cache mismatch: town 17".to_vec();
    assert_eq!(take(), [("desync".to_owned(), 2, warning)]);
    assert_eq!(population(), 0);
}
