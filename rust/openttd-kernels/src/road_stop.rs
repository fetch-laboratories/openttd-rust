/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Road stops (`roadstop.cpp`): bay admission, entrance status and drive-through entry
//! topology and occupancy. A stop is a [`RoadStop`] record of the road stop pool
//! (`roadstop_base.rs`), live from its creation to its deletion; the `BaseEntry` stop of a
//! drive-through line owns the [`Entries`] every stop of the line points at. The game-state
//! mutex serialises every access, and each reads or writes one field.
#![allow(unsafe_code, clippy::many_single_char_names)]
use crate::base_station_base::BaseStation;
use crate::base_station_base::Station;
use crate::bitmath_func::{has_bit, sb, set_bit};
use crate::cargotype::{CargoClass, CargoClasses, is_cargo_in_class};
use crate::direction_func::dir_to_diag_dir;
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::Map;
use crate::map_func::World;
use crate::raw_field::{read_field, write_field};
use crate::road::State as RoadState;
use crate::roadstop_base::{
    Entries, Entry, ROADSTOP_POOL, RoadStop, RoadStopStatusFlag as StatusFlag,
    RoadStopStatusFlags as StatusFlags,
};
use crate::roadveh::RoadVehicleStates;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::station_base::get_primary_road_stop;
use crate::station_type::RoadStopType;
use crate::tile_type::{TILE_SIZE, TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehState;
use crate::vehicle_type::VehicleType;

/// `TILE_SIZE` in the `uint16_t` entry arithmetic.
#[allow(clippy::cast_possible_truncation)] // TILE_SIZE is 16.
const TILE_UNITS: u16 = TILE_SIZE as u16;

/// Map dimensions read at the entry's use.
fn map(s: &Services) -> Map {
    s.map()
}

/// `RoadVehicle::IsBus`: check whether a roadvehicle is a bus.
pub(crate) fn is_bus(v: VehicleRef) -> bool {
    native_assert!(v.is_front_engine());
    is_cargo_in_class(
        v.cargo_type(),
        CargoClasses::from_element(CargoClass::Passengers),
    )
}
/// `Station::GetPrimaryRoadStop(const RoadVehicle *)`.
pub(crate) fn primary_for_vehicle(
    s: &Services,
    station: *mut BaseStation,
    v: VehicleRef,
) -> *mut RoadStop {
    let r#type = if is_bus(v) {
        RoadStopType::Bus
    } else {
        RoadStopType::Truck
    };
    let head = get_primary_road_stop(station, r#type);
    accessible(s, head, v)
}
/// `RoadStop::GetNextRoadStop`: get the next road stop accessible by this
/// vehicle, retaining the native linked-list order.
pub(crate) fn next_for_vehicle(s: &Services, stop: *mut RoadStop, v: VehicleRef) -> *mut RoadStop {
    accessible(s, next(stop), v)
}
/// The first stop from `stop` onward that the vehicle can use.
fn accessible(s: &Services, mut stop: *mut RoadStop, v: VehicleRef) -> *mut RoadStop {
    let world = crate::map_func::World::new(s);
    while !stop.is_null() {
        let tile = xy(stop);
        // The vehicle cannot go to this roadstop (different roadtype)
        if !world.has_tile_any_road_type(tile, v.compatible_roadtypes()) {
            stop = next(stop);
            continue;
        }
        // The vehicle is articulated and can therefore not go to a standard road stop.
        if world.is_bay_road_stop_tile(tile) && v.has_articulated_part() {
            stop = next(stop);
            continue;
        }

        // The vehicle can actually go to this road stop. So, return it!
        return stop;
    }
    std::ptr::null_mut()
}

// The accessors of a stop's fields. `stop` is live from its creation to its deletion and the
// game-state mutex serialises the access (the module's contract), which each copies or stores
// whole through `raw_field.rs`.

/// `RoadStop::xy`.
#[expect(unsafe_code, reason = "reads one field of the live stop")]
pub(crate) fn xy(stop: *const RoadStop) -> TileIndex {
    read_field!(stop, xy)
}
/// `RoadStop::next`.
#[expect(unsafe_code, reason = "reads one field of the live stop")]
pub(crate) fn next(stop: *const RoadStop) -> *mut RoadStop {
    read_field!(stop, next)
}
/// `stop->next = next`.
#[expect(unsafe_code, reason = "writes one field of the live stop")]
pub(crate) fn set_next(stop: *mut RoadStop, next: *mut RoadStop) {
    write_field!(stop, next, next);
}
/// `RoadStop::status`.
#[expect(unsafe_code, reason = "reads one field of the live stop")]
pub(crate) fn status(stop: *const RoadStop) -> StatusFlags {
    read_field!(stop, status)
}
#[expect(unsafe_code, reason = "writes one field of the live stop")]
fn set_status(stop: *mut RoadStop, status: StatusFlags) {
    write_field!(stop, status, status);
}
#[expect(unsafe_code, reason = "reads one field of the live stop")]
fn entries(stop: *const RoadStop) -> *mut Entries {
    read_field!(stop, entries)
}
#[expect(unsafe_code, reason = "writes one field of the live stop")]
fn set_entries(stop: *mut RoadStop, entries: *mut Entries) {
    write_field!(stop, entries, entries);
}
/// `&entries->east` or `&entries->west`.
fn side(entries: *mut Entries, east: bool) -> *mut Entry {
    // SAFETY: Live shared entries; only the place is computed.
    unsafe {
        if east {
            &raw mut (*entries).east
        } else {
            &raw mut (*entries).west
        }
    }
}
/// `RoadStop::GetEntry(dir)`: get the drive through road stop entry struct
/// for the given direction.
fn entry(stop: *mut RoadStop, dir: DiagDirection) -> *mut Entry {
    side(entries(stop), dir < DiagDirection::DIAGDIR_SW)
}
fn add_length(entries: *mut Entries, amount: u16) {
    // SAFETY: Live shared entries; uint16_t arithmetic.
    unsafe {
        (*entries).east.length = (*entries).east.length.wrapping_add(amount);
        (*entries).west.length = (*entries).west.length.wrapping_add(amount);
    }
}
fn sub_length(entries: *mut Entries, amount: u16) {
    // SAFETY: Live shared entries; uint16_t arithmetic.
    unsafe {
        (*entries).east.length = (*entries).east.length.wrapping_sub(amount);
        (*entries).west.length = (*entries).west.length.wrapping_sub(amount);
    }
}

/// `RoadStop::IsDriveThroughRoadStopContinuation`: checks whether the `next`
/// tile is still part of the same drive through stop `rs` in the same
/// direction for the same vehicle.
pub(crate) fn is_drive_through_road_stop_continuation(
    s: &Services,
    rs: TileIndex,
    next: TileIndex,
) -> bool {
    let world = crate::map_func::World::new(s);
    world.is_tile_type(next, TileType::MP_STATION)
        && world.get_station_index(next) == world.get_station_index(rs)
        && world.get_station_type(next) == world.get_station_type(rs)
        && world.is_drive_through_stop_tile(next)
        && world.get_drive_through_stop_axis(next) == world.get_drive_through_stop_axis(rs)
}

/// `RoadStop::GetByTile`: find a roadstop at given tile.
pub(crate) fn get_by_tile(s: &Services, tile: TileIndex, kind: RoadStopType) -> *mut RoadStop {
    let world = World::new(s);
    let mut rs = get_primary_road_stop(Station::get_by_tile(&world, tile), kind);
    loop {
        if xy(rs) == tile {
            return rs;
        }
        let next = next(rs);
        native_assert!(world.assertions() => !next.is_null());
        rs = next;
    }
}
/// `RoadStop::GetByTile(tile, GetRoadStopType(tile))`.
pub(crate) fn at(s: &Services, tile: TileIndex) -> *mut RoadStop {
    get_by_tile(
        s,
        tile,
        crate::map_func::World::new(s).get_road_stop_type(tile),
    )
}

/// `rs->GetEntry(dir)`, copied for a native-equivalent read.
pub(crate) fn entry_read(stop: *mut RoadStop, dir: DiagDirection) -> Entry {
    // SAFETY: Live shared entries of a drive-through stop; the copy ends the load.
    unsafe { *entry(stop, dir) }
}
/// `RoadStop::HasFreeBay`: checks whether there is a free bay in this road
/// stop.
pub(crate) fn has_free_bay(stop: *mut RoadStop) -> bool {
    status(stop).any(StatusFlags::from_element(StatusFlag::Bay0Free).set(StatusFlag::Bay1Free))
}
/// `RoadStop::IsFreeBay`: checks whether the given bay is free in this road
/// stop.
pub(crate) fn is_free_bay(stop: *mut RoadStop, nr: u8) -> bool {
    match nr {
        0 => status(stop).test(StatusFlag::Bay0Free),
        1 => status(stop).test(StatusFlag::Bay1Free),
        _ => crate::services_assert::not_reached(),
    }
}
/// `RoadStop::IsEntranceBusy`: checks whether the entrance of the road stop
/// is occupied by a vehicle.
pub(crate) fn is_entrance_busy(stop: *mut RoadStop) -> bool {
    status(stop).test(StatusFlag::EntryBusy)
}
/// `RoadStop::SetEntranceBusy`: makes an entrance occupied or free.
pub(crate) fn set_entrance_busy(stop: *mut RoadStop, busy: bool) {
    let status = status(stop);
    set_status(
        stop,
        if busy {
            status.set(StatusFlag::EntryBusy)
        } else {
            status.reset(StatusFlag::EntryBusy)
        },
    );
}
/// `RoadStop::AllocateBay`: allocates a bay and returns its number.
fn allocate_bay(s: &Services, stop: *mut RoadStop) -> u8 {
    native_assert!(World::new(s).assertions() => has_free_bay(stop));
    // Find the first free bay.
    let mut bay_nr = 0;
    while !is_free_bay(stop, bay_nr) {
        bay_nr += 1;
    }
    allocate_drive_through_bay(stop, bay_nr);
    bay_nr
}
/// `RoadStop::AllocateDriveThroughBay`: allocates a bay in a drive-through
/// road stop.
fn allocate_drive_through_bay(stop: *mut RoadStop, nr: u8) {
    set_status(
        stop,
        status(stop).reset(match nr {
            0 => StatusFlag::Bay0Free,
            1 => StatusFlag::Bay1Free,
            _ => crate::services_assert::not_reached(),
        }),
    );
}
/// `RoadStop::FreeBay`: frees the given bay.
fn free_bay(stop: *mut RoadStop, nr: u8) {
    set_status(
        stop,
        status(stop).set(match nr {
            0 => StatusFlag::Bay0Free,
            1 => StatusFlag::Bay1Free,
            _ => crate::services_assert::not_reached(),
        }),
    );
}

/// `RoadStop::Entry::Enter`: enter the road stop.
fn enter_entry(entry: *mut Entry, total_length: u16) {
    // we cannot assert on this->occupied < this->length because of the
    // remote possibility that RVs are running through each other when
    // trying to prevention an infinite jam.
    // SAFETY: Live shared entry; uint16_t arithmetic.
    unsafe { (*entry).occupied = (*entry).occupied.wrapping_add(total_length) };
}
/// `RoadStop::Entry::Leave`: leave the road stop.
fn leave_entry(s: &Services, entry: *mut Entry, total_length: u16) {
    // SAFETY: Live shared entry; the copy ends the load before the native assertion.
    native_assert!(World::new(s).assertions() => unsafe { (*entry).occupied } >= total_length);
    // SAFETY: Live shared entry; uint16_t arithmetic.
    unsafe { (*entry).occupied = (*entry).occupied.wrapping_sub(total_length) };
}

/// `RoadStop::Enter`: enter the road stop.
/// # Safety
/// Live serialized stop and road owners of the front vehicle `v`.
pub(crate) unsafe fn enter(
    s: &Services,
    stop: *mut RoadStop,
    v: VehicleRef,
    road: *mut RoadState,
) -> bool {
    if crate::map_func::World::new(s).is_bay_road_stop_tile(xy(stop)) {
        // For normal (non drive-through) road stops
        // Check if station is busy or if there are no free bays or whether it is a articulated vehicle.
        if is_entrance_busy(stop) || !has_free_bay(stop) || v.has_articulated_part() {
            crate::witness::hit(crate::witness::ROAD_STOP_ENTER_REFUSED);
            return false;
        }
        // SAFETY: Caller's live road owner; no service runs during these stores.
        unsafe {
            let mut rv_state = u32::from(crate::road::state(road));
            set_bit(
                &mut rv_state,
                RoadVehicleStates::RVS_IN_ROAD_STOP.to_underlying(),
            );
            crate::road::set_state(road, state_byte(rv_state));
            // Allocate a bay and update the road state
            let bay_nr = allocate_bay(s, stop);
            crate::witness::hit(if bay_nr == 0 {
                crate::witness::ROAD_STOP_ENTER_BAY0
            } else {
                crate::witness::ROAD_STOP_ENTER_BAY1
            });
            let mut rv_state = u32::from(crate::road::state(road));
            sb(
                &mut rv_state,
                RoadVehicleStates::RVS_USING_SECOND_BAY.to_underlying(),
                1,
                u32::from(bay_nr),
            );
            crate::road::set_state(road, state_byte(rv_state));
        }
        // Mark the station entrance as busy
        set_entrance_busy(stop, true);
        return true;
    }
    crate::witness::hit(crate::witness::ROAD_STOP_ENTER_DRIVE);
    // Vehicles entering a drive-through stop from the 'normal' side use first bay (bay 0).
    let e = entry(stop, dir_to_diag_dir(v.direction()));
    enter_entry(e, v.gcache().cached_total_length());
    // Indicate a drive-through stop
    // SAFETY: Caller's live road owner; no service runs during the store.
    unsafe {
        let mut rv_state = u32::from(crate::road::state(road));
        set_bit(
            &mut rv_state,
            RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
        );
        crate::road::set_state(road, state_byte(rv_state));
    }
    true
}

/// The `uint8_t RoadVehicle::state` store after `SetBit`/`SB`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "SetBit and SB store back into the original uint8_t RoadVehicle::state"
)]
fn state_byte(value: u32) -> u8 {
    value as u8
}

/// `RoadStop::Leave`: leave the road stop, for a vehicle on tile `tile`.
/// # Safety
/// Live serialized stop and road owners of the front vehicle `v`.
pub(crate) unsafe fn leave(
    s: &Services,
    stop: *mut RoadStop,
    tile: TileIndex,
    v: VehicleRef,
    road: *mut RoadState,
) {
    if crate::map_func::World::new(s).is_bay_road_stop_tile(tile) {
        crate::witness::hit(crate::witness::ROAD_STOP_LEAVE_BAY);
        // SAFETY: Caller's live road owner, read before any store.
        let rv_state = unsafe { crate::road::state(road) };
        // Vehicle is leaving a road stop tile, mark bay as free
        free_bay(
            stop,
            u8::from(has_bit(
                rv_state,
                RoadVehicleStates::RVS_USING_SECOND_BAY.to_underlying(),
            )),
        );
        set_entrance_busy(stop, false);
    } else {
        crate::witness::hit(crate::witness::ROAD_STOP_LEAVE_DRIVE);
        // Otherwise just leave the drive through's entry cache.
        let e = entry(stop, dir_to_diag_dir(v.direction()));
        leave_entry(s, e, v.gcache().cached_total_length());
    }
}
/// `RoadStop::GetByTile(v->tile, GetRoadStopType(v->tile))->Leave(v)`.
/// # Safety
/// Live serialized road owner of the front vehicle `v`.
pub(crate) unsafe fn leave_vehicle(s: &Services, v: VehicleRef, road: *mut RoadState) {
    let tile = v.tile();
    // SAFETY: Caller's contract.
    unsafe { leave(s, at(s, tile), tile, v, road) };
}

/// `GetEntryDirection`: get the `DiagDirection` for entering the drive
/// through stop from the given 'side' (east or west) on the given axis.
fn entry_direction(east: bool, axis: Axis) -> DiagDirection {
    match axis {
        Axis::AXIS_X => {
            if east {
                DiagDirection::DIAGDIR_NE
            } else {
                DiagDirection::DIAGDIR_SW
            }
        }
        Axis::AXIS_Y => {
            if east {
                DiagDirection::DIAGDIR_SE
            } else {
                DiagDirection::DIAGDIR_NW
            }
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// `RoadStop::Entry::Rebuild`: rebuild, from scratch, the vehicles and other
/// metadata on this stop, from the base stop `stop`, into `this`. As the
/// original, the length is written per tile and the occupied space is summed
/// from the vehicles' cached lengths after the traversal.
fn rebuild_entry(s: &Services, stop: *mut RoadStop, east: bool, this: *mut Entry) {
    native_assert!(World::new(s).assertions() => status(stop).test(StatusFlag::BaseEntry));
    let xy = xy(stop);
    let axis = crate::map_func::World::new(s).get_drive_through_stop_axis(xy);
    let entry_dir = entry_direction(east, axis);
    let mut vehicles: Vec<VehicleRef> = Vec::new();
    // SAFETY: `this` is the caller's live entry; no service runs during the write.
    unsafe { (*this).length = 0 };
    let offset = map(s).offs_by_axis(axis).cast_unsigned();
    let mut tile = xy;
    while is_drive_through_road_stop_continuation(s, xy, tile) {
        // SAFETY: As above; the read and write end before the vehicle traversal.
        unsafe { (*this).length = (*this).length.wrapping_add(TILE_UNITS) };
        crate::vehicle_func::vehicles_on_tile(map(s), tile, |v| {
            // Not a RV or not in the right direction or crashed :(
            if v.r#type() != VehicleType::VEH_ROAD
                || dir_to_diag_dir(v.direction()) != entry_dir
                || !v.is_front_engine()
                || v.vehstatus().test(VehState::Crashed)
            {
                return;
            }
            // Don't add ones not in a road stop
            // SAFETY: Live road owner of this road vehicle shell.
            let road = crate::raw_field::read_field!(v.0.as_ptr(), road).cast();
            if unsafe { crate::road::state(road) }
                < RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()
            {
                return;
            }
            crate::witness::hit(crate::witness::ROAD_STOP_REBUILD_VEHICLE);
            // `include(vehicles, rv)`.
            if !vehicles.contains(&v) {
                vehicles.push(v);
            }
        });
        tile = tile + offset;
    }
    // SAFETY: As above; each write ends before the next vehicle read.
    unsafe { (*this).occupied = 0 };
    for &v in &vehicles {
        let cached_total_length = v.gcache().cached_total_length();
        unsafe { (*this).occupied = (*this).occupied.wrapping_add(cached_total_length) };
    }
}
/// `entries->east.Rebuild(rs)` or `entries->west.Rebuild(rs)`.
fn rebuild(s: &Services, stop: *mut RoadStop, east: bool) {
    crate::witness::hit(crate::witness::ROAD_STOP_REBUILD);
    // Live shared entries of this base stop.
    rebuild_entry(s, stop, east, side(entries(stop), east));
}

/// `RoadStop::MakeDriveThrough`: join this road stop to another
/// 'base' road stop if possible; fill all necessary data to become an actual
/// drive through road stop. Also update the length etc.
pub(crate) fn make_drive_through(s: &Services, stop: *mut RoadStop) {
    native_assert!(World::new(s).assertions() => entries(stop).is_null());
    let xy = xy(stop);
    let rst = crate::map_func::World::new(s).get_road_stop_type(xy);
    let axis = crate::map_func::World::new(s).get_drive_through_stop_axis(xy);
    let offset = map(s).offs_by_axis(axis).cast_unsigned();

    // Information about the tile north of us
    let north_tile = xy - offset;
    let north = is_drive_through_road_stop_continuation(s, xy, north_tile);
    let rs_north = if north {
        get_by_tile(s, north_tile, rst)
    } else {
        std::ptr::null_mut()
    };
    // Information about the tile south of us
    let mut south_tile = xy + offset;
    let south = is_drive_through_road_stop_continuation(s, xy, south_tile);
    let mut rs_south = if south {
        get_by_tile(s, south_tile, rst)
    } else {
        std::ptr::null_mut()
    };

    // Amount of road stops that will be added to the 'northern' head
    let mut added: u16 = 1;
    if north && !entries(rs_north).is_null() {
        // There is a more northern one, so this can join them
        let joined = entries(rs_north);
        set_entries(stop, joined);
        if south && !entries(rs_south).is_null() {
            crate::witness::hit(crate::witness::ROAD_STOP_MAKE_MERGE);
            // There more southern tiles too, they must 'join' us too
            set_status(rs_south, status(rs_south).reset(StatusFlag::BaseEntry));
            let southern = entries(rs_south);
            // SAFETY: Distinct live entries; the southern block is freed below.
            unsafe {
                (*joined).east.occupied = (*joined)
                    .east
                    .occupied
                    .wrapping_add((*southern).east.occupied);
                (*joined).west.occupied = (*joined)
                    .west
                    .occupied
                    .wrapping_add((*southern).west.occupied);
                // Free the now unneeded entries struct
                drop(Box::from_raw(southern));
            }
            // Make all 'children' of the southern tile take the new master
            while is_drive_through_road_stop_continuation(s, xy, south_tile) {
                rs_south = get_by_tile(s, south_tile, rst);
                if entries(rs_south).is_null() {
                    break;
                }
                set_entries(rs_south, entries(rs_north));
                added = added.wrapping_add(1);
                south_tile = south_tile + offset;
            }
        } else {
            crate::witness::hit(crate::witness::ROAD_STOP_MAKE_JOIN);
        }
    } else if south && !entries(rs_south).is_null() {
        crate::witness::hit(crate::witness::ROAD_STOP_MAKE_PARENT);
        // There is one to the south, but not to the north... so we become 'parent'
        set_entries(stop, entries(rs_south));
        set_status(stop, status(stop).set(StatusFlag::BaseEntry));
        set_status(rs_south, status(rs_south).reset(StatusFlag::BaseEntry));
    } else {
        crate::witness::hit(crate::witness::ROAD_STOP_MAKE_ALONE);
        // We are the only... so we are automatically the master
        set_entries(stop, Box::into_raw(Box::default()));
        set_status(stop, status(stop).set(StatusFlag::BaseEntry));
    }

    // Now update the lengths
    added = added.wrapping_mul(TILE_UNITS);
    add_length(entries(stop), added);
}

/// `RoadStop::ClearDriveThrough`: prepare for removal of this stop;
/// update other neighbouring stops if needed. Also update the length etc.
pub(crate) fn clear_drive_through(s: &Services, stop: *mut RoadStop) {
    native_assert!(World::new(s).assertions() => !entries(stop).is_null());
    let xy = xy(stop);
    let rst = crate::map_func::World::new(s).get_road_stop_type(xy);
    let axis = crate::map_func::World::new(s).get_drive_through_stop_axis(xy);
    let offset = map(s).offs_by_axis(axis).cast_unsigned();

    // Information about the tile north of us
    let mut north_tile = xy - offset;
    let north = is_drive_through_road_stop_continuation(s, xy, north_tile);
    let mut rs_north = if north {
        get_by_tile(s, north_tile, rst)
    } else {
        std::ptr::null_mut()
    };
    // Information about the tile south of us
    let mut south_tile = xy + offset;
    let south = is_drive_through_road_stop_continuation(s, xy, south_tile);
    let mut rs_south = if south {
        get_by_tile(s, south_tile, rst)
    } else {
        std::ptr::null_mut()
    };

    // Must only be cleared after we determined which neighbours are
    // part of our little entry 'queue'
    crate::ground::do_clear_square(xy, s);

    if north {
        // There is a tile to the north, so we can't clear ourselves.
        if south {
            crate::witness::hit(crate::witness::ROAD_STOP_CLEAR_SPLIT);
            // There are more southern tiles too, they must be split;
            // first make the new southern 'base'
            set_status(rs_south, status(rs_south).set(StatusFlag::BaseEntry));
            set_entries(rs_south, Box::into_raw(Box::default()));

            // Keep track of the base because we need it later on
            let rs_south_base = rs_south;
            let base_tile = south_tile;

            // Make all (even more) southern stops part of the new entry queue
            south_tile = south_tile + offset;
            while is_drive_through_road_stop_continuation(s, base_tile, south_tile) {
                rs_south = get_by_tile(s, south_tile, rst);
                set_entries(rs_south, entries(rs_south_base));
                south_tile = south_tile + offset;
            }

            // Find the other end; the northern most tile
            while is_drive_through_road_stop_continuation(s, base_tile, north_tile) {
                rs_north = get_by_tile(s, north_tile, rst);
                north_tile = north_tile - offset;
            }

            // We have to rebuild the entries because we cannot easily determine
            // how full each part is. So instead of keeping and maintaining a list
            // of vehicles and using that to 'rebuild' the occupied state we just
            // rebuild it from scratch as that removes lots of maintenance code
            // for the vehicle list and it's faster in real games as long as you
            // do not keep split and merge road stop every tick by the millions.
            rebuild(s, rs_south_base, true);
            rebuild(s, rs_south_base, false);

            native_assert!(World::new(s).assertions() => status(rs_north).test(StatusFlag::BaseEntry));
            rebuild(s, rs_north, true);
            rebuild(s, rs_north, false);
        } else {
            crate::witness::hit(crate::witness::ROAD_STOP_CLEAR_TAIL);
            // Only we left, so simple update the length.
            sub_length(entries(rs_north), TILE_UNITS);
        }
    } else if south {
        crate::witness::hit(crate::witness::ROAD_STOP_CLEAR_HEAD);
        // There is only something to the south. Hand over the base entry
        set_status(rs_south, status(rs_south).set(StatusFlag::BaseEntry));
        sub_length(entries(rs_south), TILE_UNITS);
    } else {
        crate::witness::hit(crate::witness::ROAD_STOP_CLEAR_LAST);
        // We were the last
        // SAFETY: This sole stop of its line owns the entries.
        unsafe { drop(Box::from_raw(entries(stop))) };
    }

    // Make sure we don't get used for something 'incorrect'
    set_status(stop, status(stop).reset(StatusFlag::BaseEntry));
    set_entries(stop, std::ptr::null_mut());
}

/// `RoadStop::Entry::CheckIntegrity` of `rs->GetEntry(dir)`: check the
/// integrity of the data in this struct.
fn check_integrity(s: &Services, stop: *mut RoadStop, dir: DiagDirection) {
    if !status(stop).test(StatusFlag::BaseEntry) {
        return;
    }
    crate::witness::hit(crate::witness::ROAD_STOP_INTEGRITY);
    let xy = xy(stop);
    // The tile 'before' the road stop must not be part of this 'line'
    let world = World::new(s);
    native_assert!(world.assertions() => world.is_drive_through_stop_tile(xy));
    native_assert!(world.assertions() => !is_drive_through_road_stop_continuation(
        s,
        xy,
        xy - map(s).offs_by_axis(world.get_drive_through_stop_axis(xy)),
    ));
    let east = dir < DiagDirection::DIAGDIR_SW;
    let mut temp = Entry::default();
    rebuild_entry(s, stop, east, &raw mut temp);
    // SAFETY: Live shared entries; the copy ends the load.
    let current = unsafe { *side(entries(stop), east) };
    if temp != current {
        crate::services_assert::not_reached();
    }
}

/// `RoadStop::Enter` from native tile entry: `RoadStop::GetByTile(tile,
/// GetRoadStopType(tile))->Enter(rv)`.
/// # Safety
/// Live serialized shared table, front road vehicle and its owner.
pub(crate) unsafe fn enter_by_tile(
    s: *const Services,
    tile: TileIndex,
    v: VehicleRef,
    road: *mut RoadState,
) -> bool {
    // SAFETY: Caller's contract.
    unsafe {
        let s = &*s;
        enter(s, at(s, tile), v, road)
    }
}
/// `RoadStop::GetByTile(v->tile, GetRoadStopType(v->tile))->Leave(v)`.
/// # Safety
/// Live serialized shared table, front road vehicle and its owner.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_stop_leave(
    s: *const Services,
    v: VehicleRef,
    road: *mut RoadState,
) {
    // SAFETY: Caller's contract; the road stop table's vehicle table is static.
    unsafe {
        let s = &*s;
        leave_vehicle(s, v, road);
    }
}
/// `CheckCaches`' strict checking of the road stop cache entries.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_stop_check_caches(s: &Services) {
    for rs in ROADSTOP_POOL.iter() {
        if World::new(s).is_bay_road_stop_tile(xy(rs)) {
            continue;
        }

        check_integrity(s, rs, DiagDirection::DIAGDIR_NE);
        check_integrity(s, rs, DiagDirection::DIAGDIR_NW);
    }
}
/// # Safety
/// Live serialized shared table after the ROAD chunk pointers are fixed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_stop_after_load(s: *const Services) {
    // SAFETY: Caller's contract.
    after_load_road_stops(unsafe { &*s });
}
/// `AfterLoadRoadStops`: construct the drive-through entries, then rebuild
/// the data in those entries, each in pool order.
fn after_load_road_stops(s: &Services) {
    // Construct the drive-through entries before rebuilding their data.
    for rs in ROADSTOP_POOL.iter() {
        if World::new(s).is_drive_through_stop_tile(xy(rs)) {
            make_drive_through(s, rs);
        }
    }
    for rs in ROADSTOP_POOL.iter() {
        if status(rs).test(StatusFlag::BaseEntry) {
            crate::witness::hit(crate::witness::ROAD_STOP_AFTER_LOAD);
            rebuild(s, rs, true);
            rebuild(s, rs, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_func::fixture::TestMap;
    use crate::road_type::{RoadType, RoadTypes};

    /// Cleaning the pool frees a drive-through line's shared entries with the line's one
    /// `BaseEntry` stop, wherever it sits among the deleted. A freed index is then reused by a
    /// stop with both bays free and no entries.
    #[test]
    fn cleaning_frees_a_line_and_its_indices_are_reused() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(ROADSTOP_POOL.num_items(), 0);
        let (station_pool, station) = crate::test_kit::TestStations::one(
            crate::station_type::StationID::from_base(0),
            |_| (),
        );
        let mut map = TestMap::new(6, 6).with_shared(|s| s.station_pool = station_pool);
        // Two drive-through bus stops of station 0 along the X axis.
        let tiles = [5 + 64 * 5, 6 + 64 * 5].map(TileIndex::from_base);
        for tile in tiles {
            map.set_tile_type(tile, TileType::MP_STATION);
            map.set_m5(tile, crate::station_map::GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET);
            map.set_m6(
                tile,
                crate::station_type::StationType::Bus.to_underlying() << 3,
            );
        }
        let s = map.shared();
        for base_first in [true, false] {
            assert!(ROADSTOP_POOL.can_allocate(2));
            // The northern stop of the line becomes the base in either order, so cleaning, which
            // goes by slot, reaches the owner of the entries first or last.
            let mut stops = if base_first {
                tiles.map(|tile| RoadStop::create(s, tile))
            } else {
                [tiles[1], tiles[0]].map(|tile| RoadStop::create(s, tile))
            };
            crate::base_station_base::set_bus_stops(station, stops[0]);
            set_next(stops[0], stops[1]);
            for stop in stops {
                make_drive_through(s, stop);
            }
            if !base_first {
                stops.reverse();
            }
            assert_eq!(stops.map(|rs| xy(rs)), tiles);
            assert_eq!(
                stops.map(|rs| status(rs).test(StatusFlag::BaseEntry)),
                [true, false]
            );
            assert!(!entries(stops[0]).is_null());
            assert_eq!(entries(stops[0]), entries(stops[1]));
            assert_eq!(
                entry_read(stops[1], DiagDirection::DIAGDIR_NE).length,
                2 * TILE_UNITS
            );

            let frees = crate::test_alloc::frees_during(entries(stops[0]), || {
                ROADSTOP_POOL.clean();
            });
            assert_eq!(frees, 1, "base first: {base_first}");
            assert_eq!(ROADSTOP_POOL.num_items(), 0);

            assert!(ROADSTOP_POOL.can_allocate(1));
            let reused = RoadStop::create(s, tiles[1]);
            assert_eq!(read_field!(reused, index).base(), 0);
            assert_eq!(status(reused).base(), 0b11);
            assert!(entries(reused).is_null() && next(reused).is_null());
            ROADSTOP_POOL.clean();
        }
    }

    /// `Station::GetPrimaryRoadStop` and `RoadStop::GetNextRoadStop` for a road vehicle: a bus
    /// takes the bus stops and another vehicle the truck stops, in list order. A vehicle of
    /// another road type finds none. A full bay is still a stop, but not for an articulated
    /// vehicle, which goes to the drive-through stop behind it.
    #[test]
    #[expect(unsafe_code, reason = "edits and frees the test's own vehicles")]
    fn a_vehicle_finds_the_stops_it_can_use() {
        use crate::cargotype::{CargoClass, CargoClasses, CargoSpec};
        use crate::direction_type::{Axis, DiagDirection};
        use crate::station_map::{MakeDriveThroughRoadStop, MakeRoadStop};
        use crate::station_type::{StationID, StationType};
        use crate::vehicle_base::VehicleRecord;

        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _masks = crate::type_registry::DefaultRoadTypeMasks::new();
        let cargo = |class| CargoSpec {
            classes: CargoClasses::from_element(class),
            ..CargoSpec::DEFAULT
        };
        let _registry = crate::cargo_registry::TestCargoRegistry::new()
            .spec(0, cargo(CargoClass::Passengers))
            .spec(1, cargo(CargoClass::Mail));
        let id = StationID::from_base(2);
        let owner = crate::company_type::CompanyID::from_base(0);
        let (station_pool, station) = crate::test_kit::TestStations::one(id, |_| ());
        let map = TestMap::new(6, 6).with_shared(|s| s.station_pool = station_pool);
        let [bay, through, truck] = [650, 653, 656].map(TileIndex::from_base);
        let (road_rt, tram_rt) = (RoadType::ROADTYPE_ROAD, RoadType::INVALID_ROADTYPE);
        map.with_world(|world| {
            for (tile, rst) in [(bay, RoadStopType::Bus), (truck, RoadStopType::Truck)] {
                world.make_road_stop(
                    tile,
                    MakeRoadStop {
                        o: owner,
                        sid: id,
                        rst,
                        road_rt,
                        tram_rt,
                        d: DiagDirection::DIAGDIR_NE,
                    },
                );
            }
            world.make_drive_through_road_stop(
                through,
                MakeDriveThroughRoadStop {
                    station: owner,
                    road: owner,
                    tram: owner,
                    sid: id,
                    rst: StationType::Bus,
                    road_rt,
                    tram_rt,
                    a: Axis::AXIS_X,
                },
            );
        });
        let s = map.shared();
        assert!(ROADSTOP_POOL.can_allocate(3));
        let [bay, through, truck] = [bay, through, truck].map(|tile| RoadStop::create(s, tile));
        crate::base_station_base::set_bus_stops(station, bay);
        set_next(bay, through);
        crate::base_station_base::set_truck_stops(station, truck);
        // Both bays are taken and the entry is busy.
        set_status(bay, StatusFlags::from_element(StatusFlag::EntryBusy));

        let records =
            [(); 2].map(|()| VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_ROAD));
        let [v, part] = records.map(VehicleRef::of);
        // SAFETY: The test's own records; field-sized stores.
        unsafe {
            (*records[0]).subtype = crate::ground_vehicle::set_front_engine(0);
            (*records[1]).subtype = crate::ground_vehicle::set_articulated_part(0);
        }
        let find = |cargo, types| {
            v.set_cargo_type(crate::cargo_type::CargoType::from_base(cargo));
            // SAFETY: As above.
            unsafe { (*(*v.0.as_ptr()).road).compatible_roadtypes = types };
            let first = primary_for_vehicle(s, station, v);
            let next = if first.is_null() {
                first
            } else {
                next_for_vehicle(s, first, v)
            };
            (first, next)
        };
        let none = std::ptr::null_mut();
        let road = RoadTypes::from_element(RoadType::ROADTYPE_ROAD);
        assert_eq!(find(0, road), (bay, through));
        assert_eq!(find(1, road), (truck, none));
        for cargo in [0, 1] {
            assert_eq!(find(cargo, RoadTypes::from_base(0)), (none, none));
        }
        // SAFETY: As above; the link is taken back before the records are freed.
        unsafe { (*records[0]).next = part.0.as_ptr() };
        assert_eq!(find(0, road), (through, none));
        // SAFETY: Each record is freed once.
        unsafe {
            (*records[0]).next = std::ptr::null_mut();
            for record in records {
                VehicleRecord::delete(record);
            }
        }
        ROADSTOP_POOL.clean();
    }
}
