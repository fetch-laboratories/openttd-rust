/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptVehicle` where no scenario shows it: an aircraft off the map, the order of the
//! vehicle states, an aircraft with a range, the displayed speed of each vehicle type, the
//! disabled vehicle types, and the packed arguments of the commands. Expectations are
//! `script_vehicle.cpp`'s, `script_gamesettings.cpp`'s and the vehicle headers'.

use super::*;
use crate::engine::records::{ShipVehicleInfo, VehicleInfo};
use crate::raw_field::write_field;
use crate::script_engine::tests::{ENGINE, host_with, record};
use crate::script_host::test_support::{last_error, with_active_host};
use crate::script_object::packed;
use crate::script_object::test_support::{COMPANY, Fixture};
use crate::settings_type::SettingAddresses;
use crate::test_kit::{ScopedTls, leak};
use crate::track_type::TrackBits;
use crate::vehicle_base::VehStates;
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ORDERS: Cell<*const crate::orders::Leaves> = const { Cell::new(ptr::null()) };
}
extern "C" fn orders() -> *const crate::orders::Leaves {
    ORDERS.get()
}

/// Run `body` over a host table whose vehicle pool is the orders fixture's, with [`ENGINE`] a
/// ship [`COMPANY`] may buy and `settings` the settings the bodies read.
fn with_vehicles(settings: SettingAddresses, body: impl FnOnce(&Services)) {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let pool = crate::orders::tests::leaves();
    let _orders = ScopedTls::set(&ORDERS, ptr::from_ref(pool.leaves));
    let mut ship = record(
        GameVehicleType::VEH_SHIP,
        VehicleInfo {
            ship: ShipVehicleInfo::default(),
        },
    );
    ship.company_avail = 1 << COMPANY.base();
    let (s, _) = host_with(&fixture, ship, settings, orders);
    with_active_host(COMPANY, || body(&s));
}

/// The vehicle the tests add to the pool.
const VEHICLE: VehicleID = VehicleID::from_base(3);
fn vehicle(kind: GameVehicleType) -> VehicleRef {
    crate::orders::tests::vehicle(3, kind)
}

/// `GetLocation` of an aircraft divides its position as `uint`: one beyond the northern edge is
/// at the far edge of the 64x64 map, like one beyond the southern edge.
#[test]
fn an_aircraft_off_the_map_is_at_the_far_edge() {
    with_vehicles(SettingAddresses::NULL, |s| {
        let v = vehicle(GameVehicleType::VEH_AIRCRAFT);
        for (x, y, expected) in [
            (0, 0, 0),
            (5 * 16 + 15, 7 * 16, 7 * 64 + 5),
            (-1, 7 * 16, 7 * 64 + 62),
            (5 * 16, -16, 62 * 64 + 5),
            (63 * 16, 5000, 62 * 64 + 62),
        ] {
            v.set_xy(x, y);
            assert_eq!(
                get_location(s, VEHICLE),
                TileIndex::from_base(expected),
                "{x}, {y}"
            );
        }
    });
}

/// `GetState` reports the first of its conditions that holds: with all of them set, clearing
/// one at a time gives the next.
#[test]
fn a_vehicle_reports_its_first_state() {
    with_vehicles(SettingAddresses::NULL, |s| {
        let v = vehicle(GameVehicleType::VEH_SHIP);
        let ship = crate::ship_control::Ship::of(v);
        let stopped = VehStates::from_element(VehState::Stopped);
        v.set_vehstatus(stopped.with(VehStates::from_element(VehState::Crashed)));
        v.set_breakdown_ctr(1);
        ship.set_state(TrackBits::TRACK_BIT_DEPOT);
        crate::orders::current_order(v).make_loading(true);

        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_CRASHED);
        v.set_vehstatus(stopped);
        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_BROKEN);
        v.set_breakdown_ctr(0);
        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_IN_DEPOT);
        ship.set_state(TrackBits::TRACK_BIT_X);
        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_STOPPED);
        v.set_vehstatus(VehStates::from_base(0));
        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_AT_STATION);
        crate::orders::free(v);
        assert_eq!(get_state(s, VEHICLE), VehicleState::VS_RUNNING);
        assert_eq!(
            get_state(s, VehicleID::from_base(4)),
            VehicleState::VS_INVALID
        );
    });
}

/// `GetMaximumOrderDistance` of an aircraft is its cached squared range as an unsigned number,
/// and 0 for another vehicle.
#[test]
fn the_maximum_order_distance_is_the_cached_square() {
    with_vehicles(SettingAddresses::NULL, |s| {
        let v = vehicle(GameVehicleType::VEH_AIRCRAFT);
        crate::aircraft::Vehicle::from_vehicle(v).set_cached_max_range_sqr(0xFFFE_0001);
        assert_eq!(get_maximum_order_distance(s, VEHICLE), 0xFFFE_0001);
    });
    with_vehicles(SettingAddresses::NULL, |s| {
        vehicle(GameVehicleType::VEH_SHIP);
        assert_eq!(get_maximum_order_distance(s, VEHICLE), 0);
    });
}

/// `GetDisplaySpeed` reads the last displayed speed of a ground vehicle and the current speed of
/// a ship or aircraft, and halves a road vehicle's and a ship's; an effect vehicle has none.
#[test]
#[expect(unsafe_code, reason = "writes the test vehicle's live ground owner")]
fn each_vehicle_type_displays_its_own_speed() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _pool = crate::orders::tests::leaves();
    for (index, (kind, expected)) in [
        (GameVehicleType::VEH_TRAIN, 101),
        (GameVehicleType::VEH_ROAD, 50),
        (GameVehicleType::VEH_SHIP, 35),
        (GameVehicleType::VEH_AIRCRAFT, 71),
        (GameVehicleType::VEH_EFFECT, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let v = crate::orders::tests::vehicle(index, kind);
        v.set_cur_speed(71);
        if v.is_ground_vehicle() {
            write_field!(v.ground(), cache.last_speed, 101);
        }
        assert_eq!(vehicle_base::get_display_speed(v), expected, "{kind:?}");
    }
}

/// `IsDisabledVehicleType` reads each type's own setting and is true for an invalid type.
/// `BuildVehicle` of a disabled type is refused with `ERR_VEHICLE_BUILD_DISABLED`, and of
/// another type plans the build with the wrapper's callback.
#[test]
fn a_disabled_vehicle_type_is_not_built() {
    const TYPES: [VehicleType; 4] = [
        VehicleType::VT_RAIL,
        VehicleType::VT_ROAD,
        VehicleType::VT_WATER,
        VehicleType::VT_AIR,
    ];
    for disabled in 0..4 {
        let on = |index: usize| ptr::from_ref(leak(index == disabled));
        let settings = SettingAddresses {
            ai_disable_veh_train: on(0),
            ai_disable_veh_roadveh: on(1),
            ai_disable_veh_ship: on(2),
            ai_disable_veh_aircraft: on(3),
            ..SettingAddresses::NULL
        };
        with_vehicles(settings, |s| {
            let shared = s.command.shared;
            for (index, r#type) in TYPES.into_iter().enumerate() {
                assert_eq!(is_disabled_vehicle_type(shared, r#type), index == disabled);
            }
            assert!(is_disabled_vehicle_type(shared, VehicleType::VT_INVALID));

            let mut plan = CommandPlan::new();
            let planned = build_vehicle(s, TileIndex::from_base(0x102), ENGINE, &mut plan);
            if TYPES[disabled] == VehicleType::VT_WATER {
                assert!(!planned);
                // `ERR_CAT_VEHICLE << ERR_CAT_BIT_SIZE`, then the third message after the base.
                assert_eq!(last_error(), ScriptErrorType::from_base(0x203));
            } else {
                assert!(planned && plan.use_callback);
                assert_eq!(
                    plan.packed(),
                    [2, 1, 0, 0, 0x23, 1, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]
                );
                assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
            }
        });
    }
}

/// Each command's arguments pack in the order of its `CMD_*` parameters (`vehicle_cmd.h`,
/// `train_cmd.h`, `roadveh_cmd.h`) and in the size its plan counts on.
#[test]
fn the_vehicle_commands_pack_their_parameters_in_order() {
    let veh_id = VehicleID::from_base(0x0001_0203);
    let id = [3, 2, 1, 0];
    let bytes = |rest: &[u8]| [&id, rest].concat();
    let client_id = ClientID::from_underlying(9);
    assert_eq!(
        packed(&CmdCloneVehicle {
            tile: TileIndex::from_base(0x0001_0203),
            veh_id: VehicleID::from_base(7),
            share_orders: true,
        }),
        bytes(&[7, 0, 0, 0, 1])
    );
    assert_eq!(
        packed(&CmdMoveRailVehicle {
            src_veh: veh_id,
            dest_veh: VehicleID::from_base(7),
            move_chain: true,
        }),
        bytes(&[7, 0, 0, 0, 1])
    );
    assert_eq!(
        packed(&CmdRefitVehicle {
            veh_id,
            new_cargo_type: CargoType::from_base(5),
            new_subtype: 6,
            auto_refit: true,
            only_this: false,
            num_vehicles: 8,
        }),
        bytes(&[5, 6, 1, 0, 8])
    );
    assert_eq!(
        packed(&CmdSellVehicle {
            v_id: veh_id,
            sell_chain: true,
            backup_order: false,
            client_id,
        }),
        bytes(&[1, 0, 9, 0, 0, 0])
    );
    assert_eq!(
        packed(&CmdSendVehicleToDepot {
            veh_id,
            depot_cmd: DepotCommandFlags::from_element(DepotCommandFlag::Service),
            vli: VehicleListIdentifier {
                r#type: crate::vehiclelist::VehicleListType::VL_DEPOT_LIST,
                vtype: GameVehicleType::VEH_SHIP,
                company: COMPANY,
                index: 11,
            },
        }),
        bytes(&[1, 3, 2, 0, 11, 0, 0, 0])
    );
    assert_eq!(
        packed(&CmdStartStopVehicle {
            veh_id,
            evaluate_startstop_cb: true,
        }),
        bytes(&[1])
    );
    assert_eq!(packed(&CmdTurnRoadVeh { veh_id }), id);
    assert_eq!(
        packed(&CmdReverseTrainDirection {
            veh_id,
            reverse_single_veh: true,
        }),
        bytes(&[1])
    );
}
