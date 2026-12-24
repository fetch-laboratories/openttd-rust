/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tests of the vehicle conversions that no pinned savegame reaches, over records of the tests'
//! own. Expected values come from the pinned `afterload.cpp`.
use super::openttd_rust_afterload_delete_ufos;
use crate::disaster::DisasterVehicle;
use crate::disaster_vehicle::DisasterSubType;
use crate::map_func::fixture::{TestMap, statics};
use crate::order_type::{DestinationID, OrderType};
use crate::orders::{Order, current_order};
use crate::services::Services;
use crate::station_service::{
    loading_vehicles_begin, loading_vehicles_next, loading_vehicles_push_back,
    loading_vehicles_value,
};
use crate::station_type::StationID;
use crate::test_kit::{TestPool, TestStations, leak};
use crate::test_tables::SHARED;
use crate::tile_type::TileIndex;
use crate::vehicle::VehicleRef;
use crate::vehicle::lifecycle::tests::tables;
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::{VehicleRecord, pool_id};
use crate::vehicle_type::{VehicleID, VehicleType};
use std::cell::RefCell;

type Pool = TestPool<VehicleID, VehicleRecord, std::ffi::c_void>;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
    static DESTROYED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}
/// `Vehicle::Iterate(from)` over the test's vehicles, in ID order.
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    VEHICLES.with_borrow(|all| all.iter().copied().find(|v| v.index().base() >= from))
}
/// Records a freed shell and takes it out of the walk, as the pool does.
fn slot(name: &str, v: VehicleRef) {
    if name == "destroy" {
        DESTROYED.with_borrow_mut(|all| all.push(v.index().base()));
        VEHICLES.with_borrow_mut(|all| all.retain(|&other| other != v));
    }
}
/// The next vehicle of the test, of `kind`, in `pool`.
fn vehicle(pool: &mut Pool, kind: VehicleType) -> VehicleRef {
    let index = VEHICLES.with_borrow(Vec::len);
    let record = VehicleRecord::new(std::ptr::without_provenance_mut(index + 1), kind);
    pool.insert(index, std::ptr::without_provenance_mut(index + 1), record);
    let v = VehicleRef::of(record);
    tables::set_index(v, pool_id(index));
    VEHICLES.with_borrow_mut(|all| all.push(v));
    v
}

/// `SLV_121`: a small UFO that heads for a vehicle goes unless that vehicle is a road vehicle's
/// front engine; one still flying at random (state 0) and other disasters stay.
#[test]
fn small_ufos_without_a_road_vehicle_to_head_for_are_deleted() {
    let mut pool = Pool::new(16);
    let mut map = TestMap::new(6, 6);
    map.fill_tile_type(crate::tile_type::TileType::MP_CLEAR);
    let shared: &'static Services = leak(Services {
        map: statics(),
        vehicle_next,
        ..SHARED
    });
    let front = vehicle(&mut pool, VehicleType::VEH_ROAD);
    front.set_subtype(crate::ground_vehicle::set_front_engine(0));
    let part = vehicle(&mut pool, VehicleType::VEH_ROAD);
    part.set_subtype(crate::ground_vehicle::set_articulated_part(0));
    let train = vehicle(&mut pool, VehicleType::VEH_TRAIN);
    train.set_subtype(crate::ground_vehicle::set_front_engine(0));

    let small = DisasterSubType::ST_SMALL_UFO;
    let mut expected = Vec::new();
    for (subtype, state, target, deleted) in [
        (small, 1, front.index().base(), false),
        (small, 1, part.index().base(), true),
        (small, 1, train.index().base(), true),
        // No vehicle there, inside the pool and past it.
        (small, 2, 15, true),
        (small, 1, 4000, true),
        (small, 0, 15, false),
        (DisasterSubType::ST_ZEPPELINER, 1, 15, false),
    ] {
        let ufo = vehicle(&mut pool, VehicleType::VEH_DISASTER);
        ufo.set_subtype(subtype.to_underlying());
        DisasterVehicle::of(ufo).set_state(state);
        ufo.set_dest_tile(TileIndex::from_base(target));
        if deleted {
            expected.push(ufo.index().base());
        }
    }
    let vs = tables::vehicles(&tables::Parts {
        scheduler: SchedulerServices {
            pool: pool.descriptor_slot(),
            ..SchedulerServices::TEST_TABLE
        },
        ..tables::Parts::new(shared, slot)
    });

    // A deletion closes the vehicle's news and windows; this binds their recording tables.
    crate::news_func::testing::take();
    crate::window_func::testing::take();
    openttd_rust_afterload_delete_ufos(vs);

    assert_eq!(DESTROYED.take(), expected);
}

/// `SLV_59`: a vehicle that is not loading leaves its station's queue, at the front, twice in a
/// row and at the end; the loading ones keep their order.
#[test]
#[expect(unsafe_code, reason = "fills and reads the test station's own queue")]
fn vehicles_that_are_not_loading_leave_the_queue() {
    let mut pool = Pool::new(16);
    let mut stations = TestStations::new();
    let st = stations.add(StationID::from_base(3), |_| ());
    let mut loading = Vec::new();
    for kind in [
        OrderType::OT_GOTO_STATION,
        OrderType::OT_LOADING,
        OrderType::OT_NOTHING,
        OrderType::OT_LEAVESTATION,
        OrderType::OT_LOADING,
        OrderType::OT_GOTO_DEPOT,
    ] {
        let v = vehicle(&mut pool, VehicleType::VEH_SHIP);
        current_order(v).copy_assign(Order::new(
            kind.to_underlying(),
            0,
            DestinationID::from_base(3),
        ));
        // SAFETY: The test's live station and vehicle.
        unsafe { loading_vehicles_push_back(st, v.0.as_ptr()) };
        if kind == OrderType::OT_LOADING {
            loading.push(v);
        }
    }

    crate::afterload::openttd_rust_afterload_clean_loading_queues(&Services {
        station_pool: stations.slot(),
        ..SHARED
    });

    let mut left = Vec::new();
    // SAFETY: The test's live queue, which nothing changes any more.
    unsafe {
        let mut node = loading_vehicles_begin(st);
        while !node.is_null() {
            left.push(VehicleRef::of(loading_vehicles_value(node)));
            node = loading_vehicles_next(node);
        }
    }
    assert_eq!(left, loading);
}
