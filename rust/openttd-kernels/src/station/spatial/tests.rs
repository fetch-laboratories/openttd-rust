/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The station index over ten stations. The orders of the visits are the original's `Kdtree`
//! (`core/kdtree.hpp`) over the same points and operations; no two stations share a coordinate, so
//! no order depends on how `std::nth_element` leaves equal keys.
#![deny(unsafe_code)]
use super::*;
use crate::company_type::CompanyID;
use crate::map_func::fixture::TestMap;
use crate::station_service::fixture::{rate, rating};
use crate::station_type::{StationFacilities, StationFacility};
use crate::test_kit::{TestStations, leak};
use std::sync::{MutexGuard, PoisonError};

/// The signs of stations 0 to 9.
const SIGNS: [(u32, u32); 10] = [
    (30, 30),
    (34, 26),
    (27, 33),
    (37, 31),
    (25, 28),
    (32, 38),
    (41, 29),
    (29, 24),
    (36, 35),
    (23, 32),
];
const CENTER: TileIndex = tile((30, 30));
const COMPANY: CompanyID = CompanyID::from_base(0);
const fn tile((x, y): (u32, u32)) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}

extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    leak(crate::station_cmd::CommandServicesTable {
        virtual_coord: crate::test_tables::noop1,
        ..crate::test_tables::STATION_COMMANDS
    })
}

/// The stations of [`SIGNS`] in the index, inserted in order.
struct Signs {
    map: TestMap,
    stations: Vec<*mut BaseStation>,
    _lock: MutexGuard<'static, ()>,
}
impl Signs {
    fn new() -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let pool = Box::leak(Box::new(TestStations::new()));
        let map = TestMap::new(6, 6).with_shared(|s| {
            s.station_pool = pool.slot();
            s.station_commands = station_commands;
            s.kdtree_partition = crate::kdtree::test_partition;
        });
        rebuild_station_kdtree(map.shared());
        let stations = (0..)
            .zip(SIGNS)
            .map(|(id, sign)| {
                let st = pool.add(StationID::from_base(id), |st| {
                    base_station_base::set_xy(st, tile(sign));
                    base_station_base::set_owner(st, COMPANY);
                    rate(st, 100);
                });
                insert(map.shared(), st);
                st
            })
            .collect();
        Self {
            map,
            stations,
            _lock: lock,
        }
    }
    /// The stations that `ForAllStationsRadius` visits, in order.
    fn visits(&self, center: TileIndex, radius: u32) -> Vec<u16> {
        let mut visits = Vec::new();
        for_all_stations_radius(self.map.shared(), center, radius, |st| {
            visits.push(base_station_base::index(st).base());
        });
        visits
    }
}
impl Drop for Signs {
    fn drop(&mut self) {
        rebuild_station_kdtree(&crate::services::Services {
            station_pool: TestStations::new().slot(),
            ..*self.map.shared()
        });
    }
}

/// `ForAllStationsRadius` visits the square around the tile, cut at the map's edges, in the order
/// of the tree. `Station::MoveSign` puts a moved sign back at its new place and leaves the tree
/// alone where the sign does not move. A removed station is not visited, and one that takes its
/// tile again is.
#[test]
fn visits_follow_the_tree_through_moves_removal_and_reuse() {
    let signs = Signs::new();
    for (radius, visits) in [
        (0, &[0][..]),
        (1, &[0]),
        (5, &[0, 4, 2, 1]),
        (8, &[5, 0, 7, 4, 2, 9, 3, 1, 8]),
    ] {
        assert_eq!(signs.visits(CENTER, radius), visits, "radius {radius}");
    }
    assert_eq!(signs.visits(tile((0, 0)), 1), []);
    assert_eq!(
        signs.visits(tile((63, 63)), 40),
        [5, 0, 7, 4, 2, 9, 3, 6, 1, 8]
    );

    let s = signs.map.shared();
    station_move_sign(s, signs.stations[1], tile(SIGNS[1]));
    assert_eq!(signs.visits(CENTER, 8), [5, 0, 7, 4, 2, 9, 3, 1, 8]);
    station_move_sign(s, signs.stations[1], tile((31, 27)));
    assert_eq!(signs.visits(CENTER, 8), [5, 0, 7, 4, 1, 2, 9, 3, 8]);

    remove(s, StationID::from_base(0));
    assert_eq!(signs.visits(CENTER, 8), [1, 9, 7, 4, 2, 8, 3, 5]);
    assert_eq!(signs.visits(CENTER, 0), []);
    insert(s, signs.stations[0]);
    assert_eq!(signs.visits(CENTER, 8), [1, 9, 7, 4, 0, 2, 8, 3, 5]);
    assert_eq!(signs.visits(CENTER, 0), [0]);

    rebuild_station_kdtree(s);
    assert_eq!(signs.visits(CENTER, 8), [1, 0, 7, 4, 2, 9, 8, 3, 5]);
}

/// `ModifyStationRatingAround` changes the ratings of the owner's stations within the Manhattan
/// distance, of which the visited square holds more, and stops at 0 and 255.
#[test]
fn ratings_change_within_the_distance_and_stop_at_their_limits() {
    let signs = Signs::new();
    base_station_base::set_owner(signs.stations[2], CompanyID::from_base(1));
    // Within 8: stations 0, 1 (8), 2 (6, another owner's), 3 (8), 4 (7) and 7 (7).
    for (radius, amount, near, center) in [
        (0, -160, 100, 0),
        (8, 1, 101, 1),
        (8, 0, 101, 1),
        (8, 255, 255, 255),
        (8, -1, 254, 254),
        (8, -300, 0, 0),
    ] {
        modify_station_rating_around(signs.map.shared(), CENTER, COMPANY, amount, radius);
        let ratings: Vec<u8> = signs.stations.iter().map(|&st| rating(st)).collect();
        let expected = [center, near, 100, near, near, 100, 100, near, 100, 100];
        assert_eq!(ratings, expected, "radius {radius}, amount {amount}");
    }
}

/// `GetClosestDeletedStation` takes the closest station of the company without facilities nearer
/// than 8 tiles, and of two at the same distance the one with the lower ID, whichever the tree
/// visits first.
#[test]
fn the_closest_deleted_station_is_reused_and_a_tie_takes_the_lower_id() {
    let signs = Signs::new();
    let closest = || {
        let st = crate::station_cmd::closest_deleted_station_fixture(signs.map.shared(), CENTER);
        (!st.is_null()).then(|| base_station_base::index(st).base())
    };
    assert_eq!(closest(), Some(0));
    let train = StationFacilities::from_element(StationFacility::Train);
    base_station_base::add_facilities(signs.stations[0], train);
    // Station 2 is 6 tiles away, and stations 4 and 7 are 7.
    assert_eq!(closest(), Some(2));
    base_station_base::set_owner(signs.stations[2], CompanyID::from_base(1));
    assert_eq!(closest(), Some(4));
    remove(signs.map.shared(), StationID::from_base(4));
    insert(signs.map.shared(), signs.stations[4]);
    assert_eq!(closest(), Some(4));
    base_station_base::add_facilities(signs.stations[4], train);
    assert_eq!(closest(), Some(7));
    base_station_base::add_facilities(signs.stations[7], train);
    // Stations 1 and 3 are 8 tiles away: too far.
    assert_eq!(closest(), None);
}
