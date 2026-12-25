/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CountActiveStations` and `UpdateTownRating` over twenty stations at the town. The expected
//! ratings are those that the reference game printed as `spatial602-town` for the retired
//! `tools/simulation/station-spatial-console.hpp`.
#![deny(unsafe_code)]
use super::record::fixture::TestTowns;
use super::*;
use crate::map_func::fixture::TestMap;
use crate::station_type::StationID;
use crate::test_kit::TestStations;

/// Half of the stations saw a vehicle within 20 rating intervals, and all but one, which did not,
/// are the company's: each active station raises the rating by 12 and each other one lowers it by
/// 15. A low rating first grows by 5. The sums stop at the limits of `int16_t`, and the rating
/// then at -1000 and 1000.
#[test]
#[expect(unsafe_code, reason = "edits the test's town and stations")]
fn active_stations_raise_the_rating_and_idle_ones_lower_it() {
    let _lock = tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let company = CompanyID::from_base(0);
    // Binds the recording window table.
    crate::window_func::testing::take();
    let companies = crate::test_kit::valid_companies(&[company.base()]);
    assert!(!companies.record(company).is_null());
    let mut stations = TestStations::new();
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.company_identity = crate::test_kit::company_identity;
        s.station_pool = stations.slot();
        s.kdtree_partition = crate::kdtree::test_partition;
    });
    let s = map.shared();
    crate::station::spatial::rebuild_station_kdtree(s);
    for id in 0..20_u16 {
        let st = stations.add(StationID::from_base(id), |st| {
            // Each has a column and a row of its own, which the tests' split needs.
            let sign = (20 + u32::from(id)) * 65;
            base_station_base::set_xy(st, TileIndex::from_base(sign));
            base_station_base::set_owner(
                st,
                if id == 19 {
                    CompanyID::OWNER_NONE
                } else {
                    company
                },
            );
            // SAFETY: The new record; field-sized stores.
            unsafe {
                (*st).members.time_since_load = if id % 2 == 0 { 20 } else { 21 };
                (*st).members.time_since_unload = 255;
            }
        });
        crate::station::spatial::insert(s, st);
    }
    let towns = TestTowns::new();
    let town = towns.add_at(0, |t| {
        t.xy = TileIndex::from_base(20 * 64 + 20);
        t.cache.squared_town_zone_radius = [1000; 5];
    });
    let leaves = Leaves {
        shared: &raw const *s,
        ..crate::test_tables::TOWN_LEAVES
    };
    let engine = engine(&raw const leaves, &raw const *s).bind(town);
    assert_eq!(engine.count_active_stations(), 10);
    for (initial, rating) in [
        (i16::MIN, -1000),
        (-1000, -1000),
        (999, 984),
        (i16::MAX, 1000),
    ] {
        // SAFETY: The test's live town; field-sized accesses around the update.
        unsafe { (*town).ratings[usize::from(company.base())] = initial };
        engine.update_town_rating(TownID::from_base(0));
        // SAFETY: As above.
        let found = unsafe { (*town).ratings[usize::from(company.base())] };
        assert_eq!(found, rating, "from {initial}");
    }
    for id in 0..20 {
        crate::station::spatial::remove(s, StationID::from_base(id));
    }
}
