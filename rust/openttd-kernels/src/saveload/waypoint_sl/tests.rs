/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CHKP` of version 50 through load, pointer fixing and `MoveWaypointsToBaseStations`, over
//! fixture station, vehicle and order list pools; no save the scenarios load has such a row.

use super::super::strings_sl::{initialize_old_names, reset_old_names, with_old_names};
use super::super::test_codec::{CH_ARRAY, Loaded, TestCodec, array, test_sprite_groups};
use super::super::vehicle_sl::new_vehicle_at;
use super::super::vehicle_sl::tests::{Vehicles, vehicle_next};
use super::super::{SL_STATUS_CORRUPT, SaveLoadAction};
use super::*;
use crate::map_func::fixture::{TestMap, statics};
use crate::order_type::{DestinationID, OrderListID};
use crate::orders::{NativeOrderList, Order, OrderList, OrderListRef, openttd_rust_order_list_new};
use crate::raw_field::write_field;
use crate::station_type::StationType;
use crate::test_kit::{TestPool, TestStations, leak};
use crate::town::record::fixture::TestTowns;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleID;
use std::cell::RefCell;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static STATIONS: RefCell<Option<TestStations>> = const { RefCell::new(None) };
}

/// `new Waypoint(tile)` at the lowest free index of the fixture pool.
extern "C" fn new_waypoint(tile: u32) -> *mut BaseStation {
    STATIONS.with_borrow_mut(|stations| {
        let stations = stations.as_mut().expect("fixture pool");
        let shared = Services {
            station_pool: stations.slot(),
            ..crate::test_tables::SHARED
        };
        let index = (0..StationID::End.base())
            .map(StationID::from_base)
            .find(|&index| BaseStation::get_if_valid(&shared, index).is_null())
            .expect("a free index");
        stations.add(index, |wp| {
            base_station_base::set_xy(wp, TileIndex::from_base(tile));
            base_station_base::add_facilities(
                wp,
                StationFacilities::from_element(StationFacility::Waypoint),
            );
        })
    })
}

/// `MakeRailWaypoint` over the fixture map; the tile keeps its owner and rail type.
extern "C" fn make_rail_waypoint(
    tile: u32,
    owner: u8,
    index: u16,
    axis: u8,
    section: u8,
    _: crate::rail_type::RailType,
) {
    let shared = Services {
        map: statics(),
        ..crate::test_tables::SHARED
    };
    let (w, t) = (World::new(&shared), TileIndex::from_base(tile));
    assert_eq!(w.owner(t).base(), owner);
    let _ = w
        .types
        .set_kind(t, TileType::MP_STATION.to_underlying() << 4);
    let _ = w.types.set_m2(t, index);
    let _ = w.types.set_m5(t, section + axis);
    let _ = w
        .types
        .set_m6(t, StationType::RailWaypoint.to_underlying() << 3);
}

extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    leak(crate::station_cmd::CommandServicesTable {
        make_rail_waypoint,
        new_waypoint,
        ..crate::test_tables::STATION_COMMANDS
    })
}

extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    leak(crate::test_tables::CATCHMENT)
}

/// A game before the conversion: station 0, town 3, a map whose tiles 10 and 20 are the rail
/// waypoints 0 and 1 of company 2, and `Old` as the old custom name 1.
struct Fixture {
    map: TestMap,
    codec: TestCodec,
    town: *mut TownHandle,
    _towns: TestTowns,
    vehicles: Vehicles,
    shared: &'static Services,
}

impl Fixture {
    fn new() -> Self {
        let vehicles = Vehicles::new();
        // The classes a game has before any load; `vehicles` holds the lock of the registry.
        StationClass::reset();
        let towns = TestTowns::new();
        let town = towns.add_at(3, |_| ());
        let codec = TestCodec::new(SaveLoadVersion(50));
        let mut map = TestMap::new(6, 6);
        for (tile, index, axis) in [(10, 0, 1), (20, 1, 0)] {
            let tile = TileIndex::from_base(tile);
            map.set_tile_type(tile, TileType::MP_RAILWAY);
            map.set_m2(tile, index);
            // Bit 4 is a reservation only from `SLV_100`.
            map.set_m5(tile, 0x90 | axis);
        }
        let mut stations = TestStations::new();
        stations.add(StationID::from_base(0), |_| ());
        let shared = leak(Services {
            map: statics(),
            sprite_groups: test_sprite_groups,
            station_catchment,
            station_commands,
            station_pool: stations.slot(),
            vehicle_next,
            ..crate::test_tables::SHARED
        });
        STATIONS.set(Some(stations));
        let w = World::new(shared);
        for tile in [10, 20] {
            w.set_tile_owner(TileIndex::from_base(tile), Owner::from_base(2));
        }
        initialize_old_names();
        with_old_names(|names| names[1] = b"Old".to_vec());
        Self {
            map,
            codec,
            town,
            _towns: towns,
            vehicles,
            shared,
        }
    }

    /// Load `CHKP` with a row of each tile and town, then fix its pointers.
    fn load(&self, rows: &[(u32, u16)]) -> Loaded {
        let services = OpenTTDSaveLoadServices {
            shared: self.shared,
            ..self.codec.services()
        };
        let rows: Vec<Vec<u8>> = rows
            .iter()
            .map(|&(xy, town)| {
                [
                    &xy.to_be_bytes()[..],
                    &town.to_be_bytes(),
                    &[7],                      // town_cn
                    &0x7801_u16.to_be_bytes(), // string_id: the custom name 1
                    &[9],                      // delete_ctr
                    &1234_i32.to_be_bytes(),   // build_date
                    &[5],                      // localidx
                    &0_u32.to_be_bytes(),      // grfid
                ]
                .concat()
            })
            .collect();
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = TestCodec::load_with(&services, &CHKP, &array(CH_ARRAY, None, &rows));
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
            CHKP.fix_pointers(services)
        })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        STATIONS.take();
        reset_old_waypoints();
        reset_old_names();
    }
}

/// An order to the old waypoint 1.
fn waypoint_order() -> Order {
    Order::new(
        OrderType::OT_GOTO_WAYPOINT.to_underlying(),
        0,
        DestinationID::from_base(1),
    )
}

/// Each old waypoint becomes a waypoint at the free indices after station 0: the first at its
/// own tile, the second at the tile the map holds it on, not at its sign's. The orders of
/// trains follow the new index, those of ships do not.
#[test]
#[expect(unsafe_code, reason = "links the fixture's order lists")]
fn old_rail_waypoints_become_waypoints() {
    let fixture = Fixture::new();
    let mut lists: TestPool<OrderListID, OrderList, NativeOrderList> = TestPool::new(8);
    let mut consists: Vec<(VehicleRef, OrderListRef)> = Vec::new();
    for (index, kind) in [VehicleType::VEH_TRAIN, VehicleType::VEH_SHIP]
        .into_iter()
        .enumerate()
    {
        let id = VehicleID::from_base(u32::try_from(index).unwrap());
        let v = new_vehicle_at(fixture.vehicles.scheduler, kind, id).unwrap();
        // SAFETY: The new vehicle's order, which nothing else reaches.
        unsafe { *v.current_order_pointer() = waypoint_order() };
        let record = openttd_rust_order_list_new();
        write_field!(record, first_shared, v.0.as_ptr());
        lists.insert(index, std::ptr::without_provenance_mut(index + 1), record);
        let list = OrderListRef::of(record);
        list.orders().push_back(waypoint_order());
        consists.push((v, list));
    }
    let orders = Leaves {
        pool: lists.descriptor_slot(),
        ..crate::test_tables::ORDERS
    };

    assert_eq!(fixture.load(&[(10, 3), (11, 3)]).status, Ok(()));
    assert_eq!(
        openttd_rust_move_waypoints_to_base_stations(fixture.shared, &orders),
        0
    );

    let w = World::new(fixture.shared);
    for (index, tile, axis) in [(1, 10, 1), (2, 20, 0)] {
        let (id, tile) = (StationID::from_base(index), TileIndex::from_base(tile));
        let wp = base_station_base::Waypoint::get_if_valid(fixture.shared, id);
        assert!(!wp.is_null(), "waypoint {index}");
        assert_eq!(base_station_base::xy(wp), tile);
        assert_eq!(base_station_base::town(wp), fixture.town.cast_const());
        assert_eq!(base_station_base::town_cn(wp), 7);
        assert!(base_station_base::name_equals(wp, ByteSpan::of(b"Old")));
        assert_eq!(base_station_base::delete_ctr(wp), 0);
        assert_eq!(base_station_base::build_date(wp).base(), 1234);
        assert_eq!(base_station_base::owner(wp), Owner::from_base(2));
        assert_eq!(base_station_base::string_id(wp), STR_SV_STNAME_WAYPOINT);
        assert!(base_station_base::facilities(wp).test(StationFacility::Train));
        // SAFETY: The live waypoint's rectangle.
        assert!(!unsafe { crate::station::rect_is_empty(wp) });
        assert!(w.is_rail_waypoint(tile));
        assert_eq!(w.get_station_index(tile), id);
        assert_eq!(w.get_station_gfx(tile).base(), axis);
        assert!(!w.has_station_reservation(tile));
    }

    let destinations = |(v, list): &(VehicleRef, OrderListRef)| {
        [v.current_order(), list.order(0).view()].map(|o| o.get_destination().base())
    };
    assert_eq!(destinations(&consists[0]), [2, 2]);
    assert_eq!(destinations(&consists[1]), [1, 1]);
    assert_eq!(with_old_waypoints(|list| list.len()), 0);
}

/// A waypoint that no tile holds stops the conversion and leaves the list for
/// `ResetOldWaypoints`; a town that does not exist stops the pointer fixing and clears it, as
/// the null pointer pass follows.
#[test]
fn a_missing_tile_keeps_the_old_waypoints_and_a_missing_town_clears_them() {
    let mut fixture = Fixture::new();
    fixture.map.set_m2(TileIndex::from_base(20), 9);
    let lists: TestPool<OrderListID, OrderList, NativeOrderList> = TestPool::new(8);
    let orders = Leaves {
        pool: lists.descriptor_slot(),
        ..crate::test_tables::ORDERS
    };
    assert_eq!(fixture.load(&[(10, 3), (11, 3)]).status, Ok(()));
    assert_eq!(
        openttd_rust_move_waypoints_to_base_stations(fixture.shared, &orders),
        2
    );
    assert_eq!(with_old_waypoints(|list| list.len()), 2);
    openttd_rust_reset_old_waypoints();
    assert_eq!(with_old_waypoints(|list| list.len()), 0);

    let fixed = fixture.load(&[(10, 3), (11, 4)]);
    assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(fixed.error, b"Referencing invalid Town");
    assert_eq!(with_old_waypoints(|list| list.len()), 0);
}
