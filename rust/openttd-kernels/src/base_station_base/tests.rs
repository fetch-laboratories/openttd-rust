/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of `STATION_POOL`, its filtered iteration over live mutation and growth,
//! indexed allocation/reuse/defaults, `on_clean_base_station`, and road stop tile data.
use super::*;
use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket};

/// The number of allocated slots in `STATION_POOL`, which grows when an index exceeds it.
#[expect(unsafe_code, reason = "reads the pool's live descriptor")]
fn slot_count() -> usize {
    // SAFETY: Process-wide station pool descriptor; single-test serialization.
    unsafe {
        (*PoolCore::descriptor(STATION_POOL.core()))
            .slots
            .as_slice()
            .len()
    }
}

/// `Station::Iterate()` while its body changes `STATION_POOL`: the visited station deletes itself;
/// at station 2 a nested walk sees the live stations, a station made behind the cursor waits, and
/// one made ahead, one that reuses a deleted index and one that makes the pool grow are visited.
/// The deleted station 5 and the waypoint at 1 never are.
#[test]
fn filtered_iteration_reads_the_live_pool_at_each_step() {
    const GROWN: u16 = 200;
    let mut stations = fixture::TestStations::new();
    for id in [0, 2, 4, 5] {
        stations.add(StationID::from_base(id), |st| {
            add_facilities(st, StationFacilities::from_element(StationFacility::Train));
        });
    }
    stations.add_waypoint(StationID::from_base(1), |_| {});
    let mut visits = Vec::new();
    for st in Station::iterate() {
        let id = index(st).base();
        visits.push(id);
        if id == 0 {
            stations.remove(StationID::from_base(0));
        }
        if id != 2 {
            continue;
        }
        let nested: Vec<_> = Station::iterate().map(|st| index(st).base()).collect();
        assert_eq!(nested, [2, 4, 5]);
        stations.add(StationID::from_base(0), |st| {
            add_facilities(st, StationFacilities::from_element(StationFacility::Train));
        });
        stations.add(StationID::from_base(3), |st| {
            add_facilities(st, StationFacilities::from_element(StationFacility::Train));
        });
        stations.remove(StationID::from_base(4));
        stations.add(StationID::from_base(4), |st| {
            add_facilities(st, StationFacilities::from_element(StationFacility::Train));
        });
        stations.remove(StationID::from_base(5));
        assert!(slot_count() <= usize::from(GROWN));
        stations.add(StationID::from_base(GROWN), |st| {
            add_facilities(st, StationFacilities::from_element(StationFacility::Train));
        });
        assert!(
            slot_count() > usize::from(GROWN),
            "the pool grew during the walk"
        );
    }
    assert_eq!(visits, [0, 2, 3, 4, GROWN]);
}

/// `STATION_POOL` indexed allocation, slot reuse, original defaults, and `STATION_POOL.clean()`
/// invoking `on_clean_base_station` to empty every `StationCargoList` without touching freed
/// `CARGOPACKET_POOL` entries — including for a damaged-save `Station` whose `facilities` byte
/// was mutated to include `StationFacility::Waypoint`.
#[test]
#[expect(
    unsafe_code,
    reason = "reads defaults, mutates pool records, and verifies clean-pool ordering"
)]
fn station_pool_allocation_reuse_defaults_and_clean_pool() {
    let _guard = fixture::TestStations::with_assertions();
    let _packets = crate::cargo_storage::tests::packets();

    assert!(BaseStation::can_allocate_item(1));
    let st = new_station(TileIndex::from_base(1));
    let id = index(st);
    assert_eq!(id, StationID::from_base(0));
    // SAFETY: `st` is a live record in `STATION_POOL`.
    unsafe {
        assert_eq!((*st).members.delete_ctr, 0);
        assert_eq!((*st).members.goods[63].rating, 175);
        assert_eq!((*st).members.goods[63].amount_fract, 0);
        assert_eq!((*st).members.time_since_load, 255);
        assert_eq!((*st).members.time_since_unload, 255);
        assert_eq!((*st).members.goods[0].time_since_pickup, 255);
        assert_eq!(
            (*st).members.last_vehicle_type,
            VehicleType::VEH_INVALID.to_underlying()
        );
        (*st).members.delete_ctr = 7;
        (*st).members.goods[63].rating = 1;
        (*st).members.goods[63].amount_fract = 255;
        STATION_POOL.delete(st);
    }
    assert!(BaseStation::get_if_valid(id).is_null());

    // Ordinary allocation reuses the freed slot with fresh original defaults.
    assert!(BaseStation::can_allocate_item(1));
    let reused = new_station(TileIndex::from_base(1));
    assert_eq!(index(reused), id);
    // SAFETY: `reused` is live in `STATION_POOL`.
    unsafe {
        assert_eq!((*reused).members.delete_ctr, 0);
        assert_eq!((*reused).members.goods[63].rating, 175);
        assert_eq!((*reused).members.goods[63].amount_fract, 0);
        assert_eq!((*reused).members.time_since_load, 255);
    }

    // Indexed station and waypoint allocations, plus duplicate/out-of-range errors.
    let indexed =
        new_station_at(StationID::from_base(17), TileIndex::from_base(2)).expect("slot 17 free");
    assert_eq!(index(indexed), StationID::from_base(17));
    assert_eq!(xy(indexed), TileIndex::from_base(2));
    assert!(!facilities(indexed).test(StationFacility::Waypoint));
    // SAFETY: `indexed` is live in `STATION_POOL`.
    unsafe {
        assert_eq!((*indexed).members.goods[0].time_since_pickup, 255);
        assert_eq!(
            (*indexed).members.last_vehicle_type,
            VehicleType::VEH_INVALID.to_underlying()
        );
    }

    let wp =
        new_waypoint_at(StationID::from_base(19), TileIndex::from_base(3)).expect("slot 19 free");
    assert_eq!(index(wp), StationID::from_base(19));
    assert!(facilities(wp).test(StationFacility::Waypoint));
    assert_eq!(delete_ctr(wp), 0);

    assert_eq!(
        new_station_at(StationID::from_base(17), TileIndex::from_base(0)).unwrap_err(),
        "Station index 17 already in use"
    );
    assert_eq!(
        new_station_at(StationID::End, TileIndex::from_base(0)).unwrap_err(),
        format!(
            "Station index {} out of range ({})",
            StationID::End.base(),
            StationID::End.base()
        )
    );

    // Attach waiting cargo packets to both a normal station (`indexed`) and a damaged-save
    // station (`damaged`) allocated as a `Station` whose `facilities` byte later acquired
    // `StationFacility::Waypoint`. Clean `CARGOPACKET_POOL` FIRST, then `STATION_POOL.clean()`:
    // `on_clean_base_station` must dispatch on concrete construction kind (`!is_waypoint`) and
    // empty both stations' cargo lists before `Drop` runs `GoodsEntry::clear_data`, so no freed
    // `CargoPacket` is touched.
    let damaged =
        new_station_at(StationID::from_base(21), TileIndex::from_base(4)).expect("slot 21 free");
    let cargo0 = crate::cargo_type::CargoType::from_base(0);
    for st in [indexed, damaged] {
        assert!(CARGOPACKET_POOL.can_allocate(1));
        let packet = CargoPacket::create_loaded(10, 0, index(st), TileIndex::INVALID_TILE, 0);
        // SAFETY: `st` is live; `packet` belongs to no list yet.
        unsafe {
            crate::cargo_storage::StationCargoList::append(
                GoodsEntry::get_or_create_cargo(goods(st, cargo0)),
                packet,
                StationID::Invalid,
            );
        }
    }
    // Mutate `damaged`'s facilities to `Waypoint` (simulating a damaged `STNN` save).
    add_facilities(
        damaged,
        StationFacilities::from_element(StationFacility::Waypoint),
    );
    assert!(!Station::is_expected(damaged));
    assert!(Waypoint::is_expected(damaged));

    // Free all packets before cleaning `STATION_POOL` — any `GoodsEntry::clear_data` that failed
    // to call `on_clean_pool()` first would dereference a freed `CargoPacket` here.
    CARGOPACKET_POOL.clean();
    assert_eq!(CARGOPACKET_POOL.num_items(), 0);

    STATION_POOL.clean();
    assert_eq!(STATION_POOL.num_items(), 0);
    assert_eq!(STATION_POOL.pool_size(), 0);
    // SAFETY: Process-wide station pool; single-test serialization.
    assert!(!unsafe { STATION_POOL.view().cleaning() });
}

/// `BaseStation::SetRoadStopTileData` and `RemoveRoadStopTileData` (`station.cpp`) over one
/// station: a setter reports whether the value changed, a tile's first data does so unless it is
/// zero, both values of a tile share its element, and removal moves the last element into the
/// removed one's place.
#[test]
fn road_stop_tile_data_reports_changes_and_swaps_the_last_into_a_removed_place() {
    let mut stations = crate::test_kit::TestStations::new();
    let st = stations.add(StationID::from_base(3), |_| ());
    let tile = TileIndex::from_base;
    let data = || {
        let list = custom_roadstop_tile_data(st);
        (0..list.size())
            .map(|i| list.get(i))
            .map(|d| (d.tile.base(), d.random_bits, d.animation_frame))
            .collect::<Vec<_>>()
    };

    // A first zero is stored and is no change.
    assert!(!set_road_stop_animation_frame(st, tile(10), 0));
    assert!(set_road_stop_animation_frame(st, tile(11), 7));
    assert!(!set_road_stop_animation_frame(st, tile(11), 7));
    assert!(set_road_stop_animation_frame(st, tile(10), 9));
    set_road_stop_random_bits(st, tile(10), 0xA5);
    set_road_stop_random_bits(st, tile(12), 0x5A);
    assert!(set_road_stop_animation_frame(st, tile(13), 1));
    assert_eq!(
        data(),
        [(10, 0xA5, 9), (11, 0, 7), (12, 0x5A, 0), (13, 0, 1)]
    );
    assert_eq!(get_road_stop_random_bits(st, tile(12)), 0x5A);
    assert_eq!(get_road_stop_animation_frame(st, tile(12)), 0);
    assert_eq!(get_road_stop_animation_frame(st, tile(11)), 7);
    assert_eq!(get_road_stop_random_bits(st, tile(99)), 0);

    // A middle one, an absent one, then the last.
    remove_road_stop_tile_data(st, tile(11));
    assert_eq!(data(), [(10, 0xA5, 9), (13, 0, 1), (12, 0x5A, 0)]);
    remove_road_stop_tile_data(st, tile(11));
    remove_road_stop_tile_data(st, tile(12));
    assert_eq!(data(), [(10, 0xA5, 9), (13, 0, 1)]);
}
