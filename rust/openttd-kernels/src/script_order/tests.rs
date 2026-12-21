//! `GetOrderTypeByTile`, `ScriptOrder::AreOrderFlagsValid` and
//! `ScriptOrder::IsValidConditionalOrder` against `script_order.cpp`, over a map fixture.

use super::*;
use crate::map_func::fixture::TestMap;
use crate::station_type::StationType;

/// The tiles of the fixture's 8x8 map, at (x, 1).
fn tile(x: u32) -> TileIndex {
    TileIndex::from_base(8 + x)
}

/// A map of clear tiles with one tile of each order destination kind the tile bits decide,
/// a plain rail station tile, and the airport table installed (no hangar lookup reaches it).
fn map() -> TestMap {
    let mut map = TestMap::new(3, 3);
    map.fill_tile_type(TileType::MP_CLEAR);
    // Rail, road and ship depots.
    map.set_tile_type(tile(1), TileType::MP_RAILWAY);
    map.set_m5(tile(1), 0xC0);
    map.set_tile_type(tile(2), TileType::MP_ROAD);
    map.set_m5(tile(2), 0x80);
    map.set_tile_type(tile(3), TileType::MP_WATER);
    map.set_m5(tile(3), 0x30);
    // A buoy, a rail waypoint, a road waypoint and a rail station.
    for (x, kind) in [
        (4, StationType::Buoy),
        (5, StationType::RailWaypoint),
        (6, StationType::RoadWaypoint),
        (7, StationType::Rail),
    ] {
        map.set_tile_type(tile(x), TileType::MP_STATION);
        map.set_m6(tile(x), kind.to_underlying() << 3);
    }
    // Plain rail and road, and a void tile.
    map.set_tile_type(TileIndex::from_base(17), TileType::MP_RAILWAY);
    map.set_tile_type(TileIndex::from_base(18), TileType::MP_ROAD);
    map.set_tile_type(TileIndex::from_base(19), TileType::MP_VOID);
    map
}

/// Test 7: each destination kind the tile bits decide gives the original's order type, and an
/// invalid or plain tile gives `OT_END`; the flags of each type are checked as the original
/// does, `OF_GOTO_NEAREST_DEPOT` making any destination a depot.
#[test]
fn order_types_and_their_flags_follow_the_tile() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = map();
    let airport = crate::newgrf_airport::Services::with_shared(map.shared());
    let saved = crate::newgrf_airport::exchange(&raw const airport);
    map.with_world(|w| {
        let types: Vec<_> = (0..=7)
            .map(|x| get_order_type_by_tile(w, tile(x)))
            .chain([17, 18, 19, 64].map(|t| get_order_type_by_tile(w, TileIndex::from_base(t))))
            .collect();
        assert_eq!(
            types,
            [
                OrderType::OT_END,
                OrderType::OT_GOTO_DEPOT,
                OrderType::OT_GOTO_DEPOT,
                OrderType::OT_GOTO_DEPOT,
                OrderType::OT_GOTO_WAYPOINT,
                OrderType::OT_GOTO_WAYPOINT,
                OrderType::OT_GOTO_WAYPOINT,
                OrderType::OT_GOTO_STATION,
                OrderType::OT_END,
                OrderType::OT_END,
                OrderType::OT_END,
                OrderType::OT_END,
            ]
        );

        let flags = |bits| ScriptOrderFlags(bits);
        let valid = |t, bits| are_order_flags_valid(w, t, flags(bits));
        let station = tile(7);
        // Station: non-stop, unload and load flags, each exclusive group at most once.
        assert!(valid(station, 0x01 | 0x04 | 0x40));
        assert!(valid(station, 0x08 | 0x60));
        assert!(!valid(station, 0x04 | 0x08));
        assert!(!valid(station, 0x10 | 0x80));
        assert!(!valid(station, 0x40 | 0x80));
        assert!(!valid(station, 0x20));
        assert!(!valid(station, 0x100 | 0x200));
        // Depot: non-stop and depot flags, not service-if-needed with stop-in-depot.
        assert!(valid(tile(1), 0x02 | 0x04));
        assert!(!valid(tile(1), 0x04 | 0x08));
        assert!(!valid(tile(1), 0x40));
        // Nearest depot from a plain tile.
        assert!(valid(tile(0), 0x100 | 0x08));
        // Waypoint: non-stop flags only.
        assert!(valid(tile(5), 0x03));
        assert!(!valid(tile(5), 0x04));
        // No order type.
        assert!(!valid(tile(0), 0));
        assert!(!valid(TileIndex::from_base(64), 0));
    });
    crate::newgrf_airport::exchange(saved);
}

/// Each condition takes the original's comparators: the value conditions the six
/// comparisons, `OC_REQUIRES_SERVICE` the two truth tests, `OC_UNCONDITIONALLY` any, and an
/// unknown condition none.
#[test]
fn conditional_orders_take_the_original_comparators() {
    let valid = |condition, compare| {
        is_valid_conditional_order(OrderCondition(condition), CompareFunction(compare))
    };
    for condition in [0, 1, 2, 3, 6, 7] {
        let accepted: Vec<i32> = (-1..=8).filter(|&c| valid(condition, c)).collect();
        assert_eq!(accepted, [0, 1, 2, 3, 4, 5], "condition {condition}");
    }
    assert_eq!(
        (-1..=8).filter(|&c| valid(4, c)).collect::<Vec<_>>(),
        [6, 7]
    );
    assert_eq!((-1..=8).filter(|&c| valid(5, c)).count(), 10);
    assert_eq!((-1..=8).filter(|&c| valid(-1, c)).count(), 0);
    assert_eq!((-1..=8).filter(|&c| valid(8, c)).count(), 0);
}
