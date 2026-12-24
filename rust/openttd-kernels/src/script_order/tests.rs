//! `GetOrderTypeByTile`, `ScriptOrder::AreOrderFlagsValid` and
//! `ScriptOrder::IsValidConditionalOrder` against `script_order.cpp`, over a map fixture; the
//! order positions of a list with implicit orders and the end of `SetOrderFlags`' retries,
//! which no scenario shows; and the packed arguments of the order commands against
//! `order_cmd.h`.

use super::*;
use crate::map_func::fixture::TestMap;
use crate::script_host::test_support::{callback_values, last_error};
use crate::script_object::packed;
use crate::script_types::ScriptErrorType;
use crate::script_vehicle::tests::with_vehicles;
use crate::settings_type::SettingAddresses;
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

/// The vehicle the order tests add to the pool.
const VEHICLE: VehicleID = VehicleID::from_base(3);

/// A primary ship whose list has implicit orders before, between and after its manual ones:
/// the station order at index 1, the waypoint order at 4 and the conditional order, which
/// jumps to 4, at 5.
fn ship_with_implicit_orders() -> VehicleRef {
    let v = crate::orders::tests::vehicle(3, GameVehicleType::VEH_SHIP);
    crate::orders::tests::share(&[v]);
    for kind in [
        OrderType::OT_IMPLICIT,
        OrderType::OT_GOTO_STATION,
        OrderType::OT_IMPLICIT,
        OrderType::OT_IMPLICIT,
        OrderType::OT_GOTO_WAYPOINT,
        OrderType::OT_CONDITIONAL,
        OrderType::OT_IMPLICIT,
    ] {
        let jump_to = if kind == OrderType::OT_CONDITIONAL {
            4
        } else {
            0
        };
        crate::orders::tests::push(Order::new(
            kind.to_underlying(),
            jump_to,
            DestinationID::from_base(0),
        ));
    }
    v
}

/// A script's position counts only the manual orders: it converts to the index of that manual
/// order, the position past the last to the number of all orders, and an index back to itself
/// less the implicit orders before it, also past the end.
#[test]
fn positions_skip_the_implicit_orders() {
    with_vehicles(&SettingAddresses::NULL, |s| {
        let v = ship_with_implicit_orders();
        assert_eq!(get_order_count(s, VEHICLE), 3);
        let real =
            [0, 1, 2, 3].map(|p| script_order_position_to_real_order_position(v, OrderPosition(p)));
        assert_eq!(real, [1, 4, 5, 7]);
        let script = [0, 1, 2, 3, 4, 5, 6, 7, 9].map(|index| {
            real_order_position_to_script_order_position(v, VehicleOrderID::from_base(index)).0
        });
        assert_eq!(script, [0, 0, 1, 1, 1, 2, 3, 3, 5]);

        assert!(is_goto_station_order(s, VEHICLE, OrderPosition(0)));
        assert!(is_goto_waypoint_order(s, VEHICLE, OrderPosition(1)));
        assert!(is_conditional_order(s, VEHICLE, OrderPosition(2)));
        assert_eq!(
            get_order_jump_to(s, VEHICLE, OrderPosition(2)),
            OrderPosition(1)
        );
        assert!(!is_valid_vehicle_order(s, VEHICLE, OrderPosition(3)));
    });
}

/// `ORDER_CURRENT` is the position of the real order the vehicle is at, whose stored index
/// counts the implicit orders. A depot order that is not part of the orders is the current
/// order itself, but its position is still that of the list.
#[test]
fn the_current_order_is_found_past_implicit_orders() {
    with_vehicles(&SettingAddresses::NULL, |s| {
        let v = ship_with_implicit_orders();
        crate::orders::consist(v).set_cur_real_order_index(VehicleOrderID::from_base(4));
        let current = OrderPosition::ORDER_CURRENT;
        assert_eq!(
            resolve_order_position(s, VEHICLE, current),
            OrderPosition(1)
        );
        assert!(is_goto_waypoint_order(s, VEHICLE, current));
        assert!(is_current_order_part_of_order_list(s, VEHICLE));

        let go_to_depot = |odtf| {
            crate::orders::current_order(v).make_go_to_depot(
                DestinationID::from_base(0),
                odtf,
                OrderNonStopFlags::EMPTY,
                OrderDepotActionFlags::EMPTY,
                CargoType::CARGO_NO_REFIT,
            );
        };
        go_to_depot(OrderDepotTypeFlags::from_element(
            OrderDepotTypeFlag::Service,
        ));
        assert!(is_goto_depot_order(s, VEHICLE, current));
        assert!(!is_current_order_part_of_order_list(s, VEHICLE));
        assert_eq!(
            resolve_order_position(s, VEHICLE, current),
            OrderPosition(1)
        );
        go_to_depot(OrderDepotTypeFlags::from_element(
            OrderDepotTypeFlag::PartOfOrders,
        ));
        assert!(is_goto_waypoint_order(s, VEHICLE, current));
        assert!(is_current_order_part_of_order_list(s, VEHICLE));
    });
}

/// `SetOrderFlags` allows eight rounds. The one after them refuses before it checks anything:
/// it prints the message, sets no error, plans nothing and leaves the count at zero.
#[test]
fn set_order_flags_stops_when_its_retries_run_out() {
    with_vehicles(&SettingAddresses::NULL, |s| {
        crate::debug::tests::take();
        set_order_flags(VEHICLE, OrderPosition(2), ScriptOrderFlags(0x105));
        assert_eq!(callback_values(), [3, 2, 0x105, 8]);

        script_host::set_callback_variable(3, 0);
        let mut plan = CommandPlan::new();
        assert_eq!(
            set_order_flags_round(s, &mut plan),
            SetOrderFlagsRound::REFUSED
        );
        assert_eq!(
            crate::debug::tests::take(),
            [(
                "script".to_owned(),
                0,
                b"Possible infinite loop in SetOrderFlags() detected".to_vec()
            )]
        );
        assert_eq!(callback_values(), [3, 2, 0x105, 0]);
        assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
        assert!(plan.packed().is_empty());
    });
}

/// Each command's arguments pack in the order of its parameters, and an order in the order of
/// `operator <<(EndianBufferWriter &, const Order &)`, all in `order_cmd.h`.
#[test]
fn the_order_commands_pack_their_parameters_in_order() {
    let veh = VehicleID::from_base(0x0001_0203);
    let sel_ord = VehicleOrderID::from_base(9);
    let bytes = |rest: &[u8]| [&[3, 2, 1, 0], rest].concat();

    let order = Order {
        r#type: 0x11,
        flags: 0x12,
        dest: 0x2221,
        refit_cargo: 0x33,
        wait_time: 0x4241,
        travel_time: 0x5251,
        max_speed: 0x6261,
    };
    assert_eq!(
        packed(&CmdInsertOrder {
            veh,
            sel_ord,
            new_order: order.view(),
        }),
        bytes(&[
            9, 0x11, 0x12, 0x21, 0x22, 0x33, 0x41, 0x42, 0x51, 0x52, 0x61, 0x62
        ])
    );
    assert_eq!(
        packed(&CmdModifyOrder {
            veh,
            sel_ord,
            mof: ModifyOrderFlags::MOF_COND_VALUE,
            data: 0x0405,
        }),
        bytes(&[9, 7, 5, 4])
    );
    assert_eq!(
        packed(&CmdDeleteOrder {
            veh_id: veh,
            sel_ord,
        }),
        bytes(&[9])
    );
    assert_eq!(
        packed(&CmdSkipToOrder {
            veh_id: veh,
            sel_ord,
        }),
        bytes(&[9])
    );
    assert_eq!(
        packed(&CmdMoveOrder {
            veh,
            moving_order: sel_ord,
            target_order: VehicleOrderID::from_base(4),
        }),
        bytes(&[9, 4])
    );
    assert_eq!(
        packed(&CmdOrderRefit {
            veh,
            order_number: sel_ord,
            cargo: CargoType::CARGO_AUTO_REFIT,
        }),
        bytes(&[9, 0xFD])
    );
    assert_eq!(
        packed(&CmdCloneOrder {
            action: CloneOptions::CO_UNSHARE,
            veh_dst: veh,
            veh_src: VehicleID::from_base(7),
        }),
        [2, 3, 2, 1, 0, 7, 0, 0, 0]
    );
}
