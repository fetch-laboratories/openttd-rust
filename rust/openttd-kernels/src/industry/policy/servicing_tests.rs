/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `WhoCanServiceIndustry` over vehicles with stored orders, `IsTileForestIndustry` and
//! `IndustrySpec::GetRemovalCost`.
#![deny(unsafe_code)]

use super::{Servicing, is_tile_forest_industry, removal_cost, servicing};
use crate::cargo_type::CargoType;
use crate::company_type::CompanyID;
use crate::economy_type::Price;
use crate::industry::record::fixture::TestIndustries;
use crate::industry::{AcceptedCargo, ProducedCargo, Services};
use crate::industrytype::{INDUSTRYLIFE_BLACK_HOLE, IndustryLifeType, IndustryLifeTypes};
use crate::map_func::fixture::TestMap;
use crate::order_type::OrderUnloadType;
use crate::orders::{Order, OrderList, openttd_rust_order_list_new};
use crate::station_type::StationID;
use crate::test_kit::{TestStations, leak};
use crate::test_tables as tables;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::{VehicleID, VehicleType};
use std::cell::{Cell, RefCell};
use std::ptr;

const LOCAL: CompanyID = CompanyID::from_base(1);
const RIVAL: CompanyID = CompanyID::from_base(2);
const COAL: CargoType = CargoType::from_base(1);
const WOOD: CargoType = CargoType::from_base(7);
/// The station near the industry and one away from it.
const NEAR: StationID = StationID::from_base(3);
const FAR: StationID = StationID::from_base(4);

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static VEHICLES: RefCell<Vec<*mut VehicleRecord>> = const { RefCell::new(Vec::new()) };
    static STATIONS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
}
extern "C" fn local_company() -> u8 {
    LOCAL.base()
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATIONS.get()
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    let record = VEHICLES.with_borrow(|v| v.get(from as usize).copied());
    record.map(VehicleRef::of)
}
fn go_to(station: StationID, unload: OrderUnloadType) -> Order {
    let mut order = Order::default();
    order.edit().make_go_to_station(station);
    order.edit().set_unload_type(unload);
    order
}
/// Add a road vehicle of `owner` that carries `cargo` along `orders`; its records are leaked.
#[cfg(test)] // tools/code-standards-inventory.py reads this file without its parent.
#[expect(unsafe_code, reason = "fills the test's own vehicle and order records")]
fn add(owner: CompanyID, cargo: CargoType, orders: Vec<Order>) {
    let list: *mut OrderList = openttd_rust_order_list_new();
    let v = VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_ROAD);
    let orders = Box::leak(orders.into_boxed_slice());
    VEHICLES.with_borrow_mut(|vehicles| {
        // SAFETY: The records allocated above, which nothing else reaches yet.
        unsafe {
            (*list).orders.data = orders.as_mut_ptr();
            (*list).orders.length = orders.len();
            (*list).orders.capacity = orders.len();
            (*v).index = VehicleID::from_base(u32::try_from(vehicles.len()).unwrap());
            (*v).owner = owner;
            (*v).cargo_type = cargo;
            (*(*v).orders).orders = list;
        }
        vehicles.push(v);
    });
}

/// Without a nearby station nobody services the industry, whatever the orders say. A vehicle
/// of another company makes it a competitor's and one of the local company the company's, in
/// either order, if its cargo is accepted or produced and an order goes to the station to do
/// more than transfer. An order to unload ends the search in a vehicle of the produced cargo.
/// All of a list's orders count, past the 255 of `GetNumOrders`.
#[test]
#[expect(unsafe_code, reason = "adds the station to the test's own industry")]
fn the_orders_of_every_vehicle_decide_who_services_an_industry() {
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut stations = TestStations::new();
    let near = stations.add(NEAR, |_| ());
    stations.add(FAR, |_| ());
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.local_company = local_company;
        s.station_commands = station_commands;
        s.station_pool = stations.slot();
        s.vehicle_next = vehicle_next;
    });
    let shared: &'static crate::services::Services = leak(*map.shared());
    STATIONS.set(leak(crate::station_cmd::CommandServicesTable {
        airport_runtime: leak(crate::newgrf_airport::Services::with_shared(shared)),
        ..tables::STATION_COMMANDS
    }));
    let services = Services {
        shared,
        resolver: leak(crate::industry::resolver::ResolverServices {
            shared,
            ..tables::INDUSTRY_RESOLVER
        }),
        ..Services::TEST_TABLE
    };
    let industries = TestIndustries::new();
    let industry = industries.add_at(0, |i| {
        i.produced.push(ProducedCargo::new(COAL));
        i.accepted.push(AcceptedCargo::new(WOOD));
    });
    let who = |vehicles: Vec<(CompanyID, CargoType, Vec<Order>)>| {
        VEHICLES.take();
        for (owner, cargo, orders) in vehicles {
            add(owner, cargo, orders);
        }
        match servicing(industry, &services) {
            Servicing::Nobody => 0,
            Servicing::Other => 1,
            Servicing::Company => 2,
        }
    };
    let (load, unload, transfer) = (
        OrderUnloadType::UnloadIfPossible,
        OrderUnloadType::Unload,
        OrderUnloadType::Transfer,
    );
    let route = |station, action| vec![go_to(station, action)];
    assert_eq!(who(vec![(LOCAL, COAL, route(NEAR, load))]), 0);
    // SAFETY: The pool's live industry, to which no reference is held.
    unsafe { (*industry).stations_near.insert(near, NEAR) };

    let (rival, local) = (
        || (RIVAL, COAL, route(NEAR, load)),
        || (LOCAL, COAL, route(NEAR, load)),
    );
    for (vehicles, expected) in [
        (vec![], 0),
        (vec![rival()], 1),
        (vec![local()], 2),
        (vec![rival(), local()], 2),
        (vec![local(), rival()], 2),
        (vec![rival(), rival()], 1),
        // Another cargo, station or kind of stop.
        (vec![(LOCAL, CargoType::from_base(2), route(NEAR, load))], 0),
        (
            vec![(LOCAL, CargoType::INVALID_CARGO, route(NEAR, load))],
            0,
        ),
        (vec![(LOCAL, COAL, route(FAR, load))], 0),
        (vec![(LOCAL, COAL, route(NEAR, transfer))], 0),
        // The industry takes the wood that is unloaded, not its own coal.
        (vec![(LOCAL, WOOD, route(NEAR, unload))], 2),
        (vec![(LOCAL, COAL, route(NEAR, unload))], 0),
        (
            vec![(LOCAL, COAL, vec![go_to(FAR, unload), go_to(NEAR, load)])],
            0,
        ),
    ] {
        assert_eq!(who(vehicles), expected);
    }
    let mut wide = vec![Order::default(); 256];
    wide.push(go_to(NEAR, load));
    assert_eq!(who(vec![(LOCAL, COAL, wide)]), 2);
    VEHICLES.take();
}

/// `IsTileForestIndustry`: a tile of an organic industry that produces wood, whatever else it
/// produces; not a processing or extractive one, another organic one or clear land.
#[test]
#[expect(unsafe_code, reason = "changes an industry spec under GLOBAL_LOCK")]
fn a_forest_is_an_organic_industry_that_produces_wood() {
    use crate::cargo_type::CargoLabel;
    use crate::industry_type::IndustryType;
    use crate::industrytype::get_industry_spec;
    use crate::tile_type::{TileIndex, TileType};
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let cargo = |bitnum, label| crate::cargotype::CargoSpec {
        label,
        bitnum,
        ..crate::cargotype::CargoSpec::DEFAULT
    };
    let _cargoes = crate::cargo_registry::TestCargoRegistry::new()
        .spec(1, cargo(1, CargoLabel::CT_COAL))
        .spec(7, cargo(7, CargoLabel::CT_WOOD));
    let mut map = TestMap::new(6, 6);
    let tile = TileIndex::from_base(100);
    let services = Services {
        shared: leak(*map.shared()),
        ..Services::TEST_TABLE
    };
    assert!(!is_tile_forest_industry(tile, &services));
    map.set_tile_type(tile, TileType::MP_INDUSTRY);
    map.set_m2(tile, 6);
    let spec = get_industry_spec(IndustryType::from_base(3));
    // SAFETY: The process-wide spec, serialized by the lock; field-sized accesses, as below.
    let saved = unsafe { (*spec).life_type };
    let [extractive, organic, processing] = [
        IndustryLifeType::Extractive,
        IndustryLifeType::Organic,
        IndustryLifeType::Processing,
    ]
    .map(IndustryLifeTypes::from_element);
    for (life, produced, forest) in [
        (organic, &[COAL, WOOD][..], true),
        (organic, &[COAL], false),
        (organic, &[CargoType::INVALID_CARGO], false),
        (extractive, &[WOOD], false),
        (processing, &[WOOD], false),
        (INDUSTRYLIFE_BLACK_HOLE, &[WOOD], false),
    ] {
        let industries = TestIndustries::new();
        industries.add_at(6, |i| {
            i.r#type = IndustryType::from_base(3);
            for cargo in produced {
                i.produced.push(ProducedCargo::new(*cargo));
            }
        });
        // SAFETY: As above.
        unsafe { (*spec).life_type = life.base() };
        assert_eq!(is_tile_forest_industry(tile, &services), forest);
    }
    // SAFETY: As above.
    unsafe { (*spec).life_type = saved };
}

/// `GetRemovalCost`: the multiplier is converted to `int`, the product saturates as
/// `OverflowSafeInt64` and its shift rounds down.
#[test]
fn the_removal_cost_saturates_before_its_shift() {
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let earlier = crate::economy_func::tests::set_price(Price::PR_CLEAR_INDUSTRY, 0);
    let (least, most) = (-36_028_797_018_963_968, 36_028_797_018_963_967);
    for (price, costs) in [
        (i64::MIN, [0, least, least, most, most]),
        (-12345, [0, -49, -103_557_365_712, 103_557_365_760, 48]),
        (0, [0; 5]),
        (12345, [0, 48, 103_557_365_711, -103_557_365_760, -49]),
        (i64::MAX, [0, most, most, least, least]),
    ] {
        crate::economy_func::tests::set_price(Price::PR_CLEAR_INDUSTRY, price);
        let multipliers = [0, 1, 0x7FFF_FFFF, 0x8000_0000, u32::MAX];
        assert_eq!(multipliers.map(removal_cost), costs, "{price}");
    }
    crate::economy_func::tests::set_price(Price::PR_CLEAR_INDUSTRY, earlier);
}
