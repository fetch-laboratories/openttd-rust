/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `vehicle_sl.cpp`'s conversions of the loaded vehicles, which `AfterLoadGame` and
//! `ReloadNewGRFData` call at the original places. A conversion that reached `SlErrorCorrupt`
//! returns its message, null on success, and the C++ caller raises it: the vehicles converted
//! before it stay converted.
//!
//! Each body reads and writes the loaded vehicles in place through the parent's contract, over the
//! live pool walk, which looks up the next vehicle when the previous one's body has run. Nothing
//! here loads a game, allocates the map or yields the game-state mutex, and no reference to a
//! vehicle, an order or a queue spans a call: `Phase2` deletes the vehicle it visits.

use super::super::misc_sl::openttd_rust_age_cargo_skip_counter;
use super::super::order_sl::get_old_order;
use super::super::{SaveLoadVersion, version_before, version_before_minor};
use crate::aircraft::{self, AircraftSubType};
use crate::airport::{AirportBlocks, AirportMovementStates};
use crate::base_station_base::Station;
use crate::bitmath_func::{clr_bit8, has_bit, set_bit8};
use crate::cargo_payment::CargoPayment;
use crate::company::{CompanyRef, company_service_interval};
use crate::disaster_vehicle::DisasterSubType;
use crate::engine_capabilities::{get_pool_size, iterate};
use crate::engine_type::{EngineID, RailVehicleTypes};
use crate::ground_vehicle::{
    is_engine, is_free_wagon, is_multiheaded, set_articulated_part, set_engine, set_free_wagon,
    set_front_engine, set_multiheaded, set_wagon,
};
use crate::map_func::World;
use crate::order_type::OrderType;
use crate::orders;
use crate::raw_field::{read_field, write_field};
use crate::road::{get_road_tram_type, get_road_type_info};
use crate::road_type::RoadType;
use crate::services_assert::native_assert;
use crate::ship_control::{self, Ship};
use crate::station_base::Airport;
use crate::station_service::{
    loading_vehicles_begin, loading_vehicles_erase, loading_vehicles_next, loading_vehicles_value,
};
use crate::texteff::INVALID_TE_ID;
use crate::tile_type::TileIndex;
use crate::timer_game_economy::EconomyDate;
use crate::track_func::track_to_track_bits;
use crate::track_type::TrackBits;
use crate::train::{self, CCF_SAVELOAD, CCF_TRACK, Handle, TrainForceProceeding};
use crate::vehicle::{VehicleRef, VehicleServices, get_new_vehicle_pos};
use crate::vehicle_base::{GroundVehicleSubtypeFlags, VehState, get_if_valid, vehicles_of};
use crate::vehicle_func::count_vehicles_in_chain;
use crate::vehicle_type::{AccelerationModel, VEHICLE_LENGTH, VehicleID, VehicleType};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char};

/// An `SlErrorCorrupt` message the C++ caller raises; null where the conversion finished.
type Corrupt = *const c_char;

/// The result of a conversion that can reach `SlErrorCorrupt`, with its message.
type Conversion = Result<(), &'static CStr>;

/// `SLV_160`.
const SLV_160: SaveLoadVersion = SaveLoadVersion(160);

/// The message of `result` for the C++ caller, null on success.
fn message(result: Conversion) -> Corrupt {
    result.map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

/// `T::Iterate()` for the vehicle type `kind`, or `Vehicle::Iterate()` for `None`.
fn iterate_vehicles(
    vs: &VehicleServices,
    kind: Option<VehicleType>,
) -> impl Iterator<Item = VehicleRef> {
    vehicles_of(vs.scheduler().shared(), kind)
}

/// Change `v->subtype` by one of the `GroundVehicle` subtype setters.
fn edit_subtype(v: VehicleRef, set: impl FnOnce(u8) -> u8) {
    v.set_subtype(set(v.subtype()));
}

/// `ClearEngine`: clear engine status.
fn clear_engine(mut subtype: u8) -> u8 {
    clr_bit8(
        &mut subtype,
        GroundVehicleSubtypeFlags::GVSF_ENGINE.to_underlying(),
    )
}

/// `ClearMultiheaded`: clear multiheaded engine property.
fn clear_multiheaded(mut subtype: u8) -> u8 {
    clr_bit8(
        &mut subtype,
        GroundVehicleSubtypeFlags::GVSF_MULTIHEADED.to_underlying(),
    )
}

/// `ConnectMultiheadedTrains`: link front and rear multiheaded engines to each other. This is
/// done when loading a savegame.
fn connect_multiheaded_trains(vs: &VehicleServices) {
    for v in iterate_vehicles(vs, Some(VehicleType::VEH_TRAIN)) {
        v.set_other_multiheaded_part(None);
    }

    for v in iterate_vehicles(vs, Some(VehicleType::VEH_TRAIN)) {
        if v.is_front_engine() || is_free_wagon(v.subtype()) {
            connect_multiheaded_parts(v);
        }
    }
}

/// `ConnectMultiheadedTrains` for the chain that starts at `v`.
///
/// Two ways to associate multiheaded parts to each other:
/// sequential-matching: Trains shall be arranged to look like <..>..<..>..<..>..
/// bracket-matching:    Free vehicle chains shall be arranged to look like ..<..<..>..<..>..>..
///
/// Note: Old savegames might contain chains which do not comply with these rules, e.g.
///   - the front and read parts have invalid orders
///   - different engine types might be combined
///   - there might be different amounts of front and rear parts.
///
/// Note: The multiheaded parts need to be matched exactly like they are matched on the server,
/// else desyncs will occur. This is why two matching strategies are needed.
fn connect_multiheaded_parts(v: VehicleRef) {
    let sequential_matching = v.is_front_engine();

    let mut part = Some(v);
    while let Some(u) = part {
        // Linking the parts changes neither the chain nor which parts are articulated.
        part = u.next_vehicle();
        if u.other_multiheaded_part().is_some() {
            continue; // we already linked this one
        }

        if is_multiheaded(u.subtype()) {
            if !is_engine(u.subtype()) {
                /* we got a rear car without a front car. We will convert it to a front one */
                edit_subtype(u, set_engine);
                u.set_spritenum(u.spritenum().wrapping_sub(1));
            }

            /* Find a matching back part */
            let eid = u.engine_type();
            let mut candidates = std::iter::successors(u.next_vehicle(), |w| w.next_vehicle())
                .filter(|w| {
                    w.engine_type() == eid
                        && w.other_multiheaded_part().is_none()
                        && is_multiheaded(w.subtype())
                });
            let w = if sequential_matching {
                let w = candidates.next();
                /* we found a car to partner with this engine. Now we will make sure it face the right way */
                if let Some(w) = w
                    && is_engine(w.subtype())
                {
                    edit_subtype(w, clear_engine);
                    w.set_spritenum(w.spritenum().wrapping_add(1));
                }
                w
            } else {
                let mut stack_pos = 0_u32;
                candidates.find(|w| {
                    if is_engine(w.subtype()) {
                        stack_pos += 1;
                    } else {
                        if stack_pos == 0 {
                            return true;
                        }
                        stack_pos -= 1;
                    }
                    false
                })
            };

            if let Some(w) = w {
                w.set_other_multiheaded_part(Some(u));
                u.set_other_multiheaded_part(Some(w));
            } else {
                /* we got a front car and no rear cars. We will fake this one for forget that it should have been multiheaded */
                edit_subtype(u, clear_multiheaded);
            }
        }
    }
}

/// [`connect_multiheaded_trains`]'s export.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_connect_multiheaded_trains(vs: &VehicleServices) {
    connect_multiheaded_trains(vs);
}

/// `ConvertOldMultiheadToNew`: converts all trains to the new subtype format introduced in
/// savegame 16.2. It also links multiheaded engines or make them forget they are multiheaded if
/// no suitable partner is found.
fn convert_old_multihead_to_new(vs: &VehicleServices) -> Conversion {
    for t in iterate_vehicles(vs, Some(VehicleType::VEH_TRAIN)) {
        // indicates that it's the old format and needs to be converted in the next loop
        edit_subtype(t, |mut subtype| set_bit8(&mut subtype, 7));
    }

    for t in iterate_vehicles(vs, Some(VehicleType::VEH_TRAIN)) {
        if !has_bit(t.subtype(), 7) || !matches!(t.subtype() & !0x80, 0 | 4) {
            continue;
        }
        let mut part = Some(t);
        while let Some(u) = part {
            let rvi = u.get_engine(vs).rail_veh_info();

            edit_subtype(u, |mut subtype| clr_bit8(&mut subtype, 7));
            match u.subtype() {
                /* TS_Front_Engine */
                0 => {
                    if rvi.railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD {
                        edit_subtype(u, set_multiheaded);
                    }
                    edit_subtype(u, set_front_engine);
                    edit_subtype(u, set_engine);
                }

                /* TS_Artic_Part */
                1 => u.set_subtype(set_articulated_part(0)),

                /* TS_Not_First */
                2 => {
                    u.set_subtype(0);
                    if rvi.railveh_type() == RailVehicleTypes::RAILVEH_WAGON {
                        /* normal wagon */
                        edit_subtype(u, set_wagon);
                    } else if rvi.railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD
                        && i32::from(rvi.image_index()) == i32::from(u.spritenum()) - 1
                    {
                        /* rear end of a multiheaded engine */
                        edit_subtype(u, set_multiheaded);
                    } else {
                        if rvi.railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD {
                            edit_subtype(u, set_multiheaded);
                        }
                        edit_subtype(u, set_engine);
                    }
                }

                /* TS_Free_Car */
                4 => u.set_subtype(set_free_wagon(set_wagon(0))),

                _ => return Err(c"Invalid train subtype"),
            }
            part = u.next();
        }
    }
    Ok(())
}

/// [`convert_old_multihead_to_new`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_convert_old_multihead_to_new(vs: &VehicleServices) -> Corrupt {
    message(convert_old_multihead_to_new(vs))
}

/// `UpdateOldAircraft`: need to be called to load aircraft from old version.
#[expect(
    unsafe_code,
    reason = "the live aircraft's flags byte, the stations' queues and the vehicles' payments"
)]
fn update_old_aircraft(vs: &VehicleServices) {
    let shared = vs.scheduler().shared();
    let leaves = vs.scheduler().aircraft();
    let map = World::new(shared).dimensions;

    /* set airport_flags to 0 for all airports just to be sure */
    for st in Station::iterate(shared) {
        Airport::set_blocks(st, AirportBlocks::from_base(0)); // reset airport
    }

    for v in iterate_vehicles(vs, Some(VehicleType::VEH_AIRCRAFT)) {
        /* airplane has another vehicle with subtype 4 (shadow), helicopter also has 3 (rotor)
         * skip those */
        if !aircraft::is_normal_aircraft(v.subtype()) {
            continue;
        }
        let a = aircraft::Vehicle::of(v);
        /* airplane in terminal stopped doesn't hurt anyone, so goto next */
        if v.vehstatus().test(VehState::Stopped) && a.state() == 0 {
            a.set_state(AirportMovementStates::HANGAR.to_underlying());
            continue;
        }

        aircraft::aircraft_leave_hangar(leaves, a, v.direction()); // make airplane visible if it was in a depot for example
        v.set_vehstatus(v.vehstatus().reset(VehState::Stopped)); // make airplane moving
        // SAFETY: The process-lifetime table and the live aircraft.
        unsafe { aircraft::update_aircraft_cache(leaves, a, false) };
        v.set_cur_speed(v.cached_max_speed()); // so aircraft don't have zero speed while in air
        if !v.current_order().is_type(OrderType::OT_GOTO_STATION)
            && !v.current_order().is_type(OrderType::OT_GOTO_DEPOT)
        {
            /* reset current order so aircraft doesn't have invalid "station-only" order */
            orders::make_dummy(v);
        }
        a.set_state(AirportMovementStates::FLYING.to_underlying());
        aircraft::aircraft_next_airport_pos_and_order(leaves, a); // move it to the entry point of the airport
        let gp = get_new_vehicle_pos(v, map);
        v.set_tile(TileIndex::from_base(0)); // aircraft in air is tile=0

        /* correct speed of helicopter-rotors */
        if v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
            // SAFETY: A helicopter has a shadow and a rotor, which the original dereferences.
            unsafe { v.next_unchecked().next_unchecked() }.set_cur_speed(32);
        }

        /* set new position x,y,z */
        let mut z_pos = v.z_pos();
        aircraft::get_aircraft_flight_level_bounds(leaves, v, Some(&mut z_pos), None);
        v.set_z_pos(z_pos);
        // SAFETY: The live aircraft's flags byte, which nothing else reaches during the call.
        let z = unsafe {
            aircraft::get_aircraft_flight_level(leaves, v, &raw mut (*a.state).flags, false)
        };
        aircraft::set_aircraft_position(leaves, a, gp.x, gp.y, z);
    }

    /* Clear aircraft from loading vehicles, if we bumped them into the air. */
    let payments = vs.visits().loading.storage().payment();
    for st in Station::iterate(shared) {
        // SAFETY: The live station's queue, whose entries hold live vehicles; an erased entry is
        // not named again. The payment is the vehicle's own, null or live.
        unsafe {
            let mut iter = loading_vehicles_begin(st);
            while !iter.is_null() {
                let v = VehicleRef::of(loading_vehicles_value(iter));
                if v.r#type() == VehicleType::VEH_AIRCRAFT
                    && !v.current_order().is_type(OrderType::OT_LOADING)
                {
                    iter = loading_vehicles_erase(st, iter);
                    CargoPayment::delete(v.cargo_payment(), payments);
                } else {
                    iter = loading_vehicles_next(iter);
                }
            }
        }
    }
}

/// [`update_old_aircraft`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_old_aircraft(vs: &VehicleServices) {
    update_old_aircraft(vs);
}

/// `CheckValidVehicles`: check all vehicles to ensure their engine type is valid for the
/// currently loaded `NewGRF`s (that includes none...). This only makes a difference if `NewGRF`s
/// are missing, otherwise all vehicles will be valid. This does not make such a game playable, it
/// only prevents crash.
fn check_valid_vehicles(vs: &VehicleServices) {
    let total_engines = get_pool_size(vs);
    let first_engine = [
        VehicleType::VEH_TRAIN,
        VehicleType::VEH_ROAD,
        VehicleType::VEH_SHIP,
        VehicleType::VEH_AIRCRAFT,
    ]
    .map(|kind| {
        iterate(vs)
            .find(|e| e.r#type() == kind)
            .map_or(EngineID::Invalid, |e| e.index())
    });

    for v in iterate_vehicles(vs, None) {
        /* Test if engine types match */
        match v.r#type() {
            VehicleType::VEH_TRAIN
            | VehicleType::VEH_ROAD
            | VehicleType::VEH_SHIP
            | VehicleType::VEH_AIRCRAFT => {
                if usize::from(v.engine_type().base()) >= total_engines
                    || v.r#type() != v.get_engine(vs).r#type()
                {
                    v.set_engine_type(first_engine[usize::from(v.r#type().to_underlying())]);
                }
            }

            _ => {}
        }
    }
}

/// The part of `AfterLoadVehiclesPhase1` that creates the order lists: create shared vehicle
/// chain for very old games (pre 5,2) and create `OrderList` from shared vehicle chains. For this
/// to work correctly, the following conditions must be fulfilled:
/// a) both `next_shared` and `previous_shared` are not set for pre 5,2 games
/// b) both `next_shared` and `previous_shared` are set for later games
#[expect(unsafe_code, reason = "reads the live old orders in place")]
fn create_order_lists(vs: &VehicleServices) {
    let leaves = vs.orders();
    let mut mapping = BTreeMap::new();

    for v in iterate_vehicles(vs, None) {
        // Pre-105 didn't save an OrderList
        if version_before(SaveLoadVersion::SLV_105) {
            let members = read_field!(v.0.as_ptr(), orders);
            let old_orders = read_field!(members, old_orders);
            if old_orders == 0 {
                continue;
            }
            if let Some(&list) = mapping.get(&old_orders) {
                orders::set_order_list(v, Some(list));
                /* For old games (case a) we must create the shared vehicle chain */
                if version_before_minor(SaveLoadVersion::SLV_5, 2) {
                    orders::add_to_shared(v, list.first_shared_unchecked(), leaves);
                }
            } else {
                /* This adds the whole shared vehicle chain for case b */

                /* Creating an OrderList here is safe because the number of vehicles
                 * allowed in these savegames matches the number of OrderLists. As
                 * such each vehicle can get an OrderList and it will (still) fit. */
                native_assert!((leaves.list_can_allocate_item)() != 0);
                let list = orders::new_order_list(
                    v,
                    |list| {
                        let mut old_order = get_old_order(old_orders as usize);
                        while !old_order.is_null() {
                            list.orders().push_back(read_field!(old_order, order));
                            old_order = get_old_order(read_field!(old_order, next) as usize);
                        }
                    },
                    leaves,
                );
                mapping.insert(old_orders, list);
                orders::set_order_list(v, Some(list));
            }
        } else if let Some(list) = orders::order_list(v) {
            // OrderList was saved as such, only recalculate not saved values
            if orders::previous_shared(v).is_none() {
                list.initialize(v);
            }
        }
    }
}

/// The savegame conversions of `AfterLoadVehiclesPhase1`, after the `first` links are filled.
#[expect(
    unsafe_code,
    reason = "field-sized reads of the loaded cargo age counter and of the live company"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the int16_t rotation coordinates of the int positions and the int32_t date of the uint64_t timetable start"
)]
fn convert_loaded_vehicles(vs: &VehicleServices) -> Conversion {
    let leaves = vs.orders();
    let shared = vs.scheduler().shared();

    if version_before(SaveLoadVersion::SLV_105) {
        /* Before 105 there was no order for shared orders, thus it messed up horribly */
        for v in iterate_vehicles(vs, None) {
            if v.first() != v
                || orders::order_list(v).is_some()
                || orders::previous_shared(v).is_some()
                || orders::next_shared(v).is_none()
            {
                continue;
            }

            /* As above, allocating OrderList here is safe. */
            native_assert!((leaves.list_can_allocate_item)() != 0);
            let list = orders::new_shared_order_list(v, leaves);
            let mut u = Some(v);
            while let Some(sharing) = u {
                orders::set_order_list(sharing, Some(list));
                u = orders::next_shared(sharing);
            }
        }
    }

    if version_before(SaveLoadVersion::SLV_157) {
        /* The road vehicle subtype was converted to a flag. */
        for rv in iterate_vehicles(vs, Some(VehicleType::VEH_ROAD)) {
            if rv.subtype() == 0 {
                /* The road vehicle is at the front. */
                edit_subtype(rv, set_front_engine);
            } else if rv.subtype() == 1 {
                /* The road vehicle is an articulated part. */
                rv.set_subtype(set_articulated_part(0));
            } else {
                return Err(c"Invalid road vehicle subtype");
            }
        }
    }

    if version_before(SLV_160) {
        /* In some old savegames there might be some "crap" stored. */
        for v in iterate_vehicles(vs, None) {
            if !v.is_primary_vehicle() && v.r#type() != VehicleType::VEH_DISASTER {
                orders::free(v);
                v.set_unitnumber(0);
            }
        }
    }

    if version_before(SaveLoadVersion::SLV_162) {
        /* Set the vehicle-local cargo age counter from the old global counter. */
        for v in iterate_vehicles(vs, None) {
            // SAFETY: The process-wide counter, which only a load writes.
            let counter = unsafe { openttd_rust_age_cargo_skip_counter().read() };
            v.set_cargo_age_counter(u16::from(counter));
        }
    }

    if version_before(SaveLoadVersion::SLV_180) {
        /* Set service interval flags */
        for v in iterate_vehicles(vs, None) {
            if !v.is_primary_vehicle() {
                continue;
            }

            let c = CompanyRef::get(shared, v.owner());
            let settings = (crate::command_post::company(shared).settings)();
            let interval = company_service_interval(settings, Some(c), v.r#type());

            v.set_service_interval_is_custom(i32::from(v.get_service_interval()) != interval);
            v.set_service_interval_is_percent(read_field!(c.vehicle_defaults(), servint_ispercent));
        }
    }

    if version_before(SaveLoadVersion::SLV_SHIP_ROTATION) {
        /* Ship rotation added */
        for s in iterate_vehicles(vs, Some(VehicleType::VEH_SHIP)) {
            Ship::of(s).set_rotation(s.direction());
        }
    } else {
        for s in iterate_vehicles(vs, Some(VehicleType::VEH_SHIP)) {
            let ship = Ship::of(s);
            if ship.rotation() == s.direction() {
                continue;
            }
            crate::witness::hit(crate::witness::SHIP_ROTATION_RELOAD);
            /* In case we are rotating on gameload, set the rotation position to
             * the current position, otherwise the applied workaround offset would
             * be with respect to 0,0.
             */
            ship.set_rotation_x_pos(s.x_pos() as i16);
            ship.set_rotation_y_pos(s.y_pos() as i16);
        }
    }

    if version_before(SaveLoadVersion::SLV_TIMETABLE_START_TICKS) {
        /* Convert timetable start from a date to an absolute tick in TimerGameTick::counter. */
        for v in iterate_vehicles(vs, None) {
            let consist = orders::consist(v);
            /* If the start date is 0, the vehicle is not waiting to start and can be ignored. */
            if consist.timetable_start() == 0 {
                continue;
            }

            let date = EconomyDate::from_base(consist.timetable_start() as i32);
            consist.set_timetable_start(orders::get_start_tick_from_date(date, leaves));
        }
    }

    if version_before(SaveLoadVersion::SLV_VEHICLE_ECONOMY_AGE) {
        /* Set vehicle economy age based on calendar age. */
        for v in iterate_vehicles(vs, None) {
            v.set_economy_age(EconomyDate::from_base(v.age().base()));
        }
    }
    Ok(())
}

/// `AfterLoadVehiclesPhase1`: called after load for phase 1 of vehicle initialisation.
#[expect(
    unsafe_code,
    reason = "field-sized stores to the live vehicles' records"
)]
fn after_load_vehicles_phase1(vs: &VehicleServices, part_of_load: bool) -> Conversion {
    for v in iterate_vehicles(vs, None) {
        /* Reinstate the previous pointer */
        if let Some(next) = v.next() {
            write_field!(next.0.as_ptr(), previous, v.0.as_ptr());
        }
        if let Some(next) = orders::next_shared(v) {
            let next = read_field!(next.0.as_ptr(), orders);
            write_field!(next, previous_shared, v.0.as_ptr());
        }

        if part_of_load {
            write_field!(v.0.as_ptr(), fill_percent_te_id, INVALID_TE_ID);
        }
        write_field!(v.0.as_ptr(), first, std::ptr::null_mut());
        if v.is_ground_vehicle() {
            v.get_ground_vehicle_cache()
                .set_first_engine(EngineID::Invalid);
        }
    }

    /* AfterLoadVehicles may also be called in case of NewGRF reload, in this
     * case we may not convert orders again. */
    if part_of_load {
        create_order_lists(vs);
    }

    for v in iterate_vehicles(vs, None) {
        /* Fill the first pointers */
        if v.previous().is_none() {
            let mut part = Some(v);
            while let Some(u) = part {
                write_field!(u.0.as_ptr(), first, v.0.as_ptr());
                part = u.next();
            }
        }
    }

    if part_of_load {
        convert_loaded_vehicles(vs)?;
    }

    check_valid_vehicles(vs);
    Ok(())
}

/// [`after_load_vehicles_phase1`]'s export.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_after_load_vehicles_phase1(
    vs: &VehicleServices,
    part_of_load: u8,
) -> Corrupt {
    message(after_load_vehicles_phase1(vs, part_of_load != 0))
}

/// `AfterLoadVehiclesPhase2`'s caches of a road vehicle's front `rv` and its parts.
#[expect(
    unsafe_code,
    reason = "field-sized stores to the live road vehicles and the process-lifetime road table"
)]
fn update_road_vehicle(vs: &VehicleServices, w: &World<'_>, rv: VehicleRef) -> Conversion {
    let leaves = vs.scheduler().road();
    let shared = vs.scheduler().shared();
    write_field!(rv.ground(), cache.last_speed, rv.cur_speed()); // update displayed road vehicle speed

    let set_types = |u: VehicleRef, roadtype, compatible_roadtypes| {
        // SAFETY: The live road vehicle's owner.
        unsafe {
            crate::road::set_roadtype(u.road(), roadtype);
            crate::road::set_compatible_roadtypes(u.road(), compatible_roadtypes);
        }
    };
    let roadtype = rv.get_engine(vs).road_veh_info().roadtype();
    let compatible_roadtypes =
        get_road_type_info(crate::type_availability::services(shared), roadtype)
            .powered_roadtypes();
    let rtt = get_road_tram_type(roadtype);
    let mut part = Some(rv);
    while let Some(u) = part {
        set_types(u, roadtype, compatible_roadtypes);
        if w.get_road_type(u.tile(), rtt) == RoadType::INVALID_ROADTYPE {
            return Err(c"Road vehicle on invalid road type");
        }
        part = u.next();
    }

    // SAFETY: The live front road vehicle and the process-lifetime table.
    unsafe { crate::road::road_veh_update_cache(leaves, rv, false) };
    if shared.settings().roadveh_acceleration_model() != AccelerationModel::AM_ORIGINAL {
        // SAFETY: The road table names the process-lifetime ground vehicle table.
        crate::ground_vehicle::cargo_changed(unsafe { &*leaves.ground }.physics, rv);
    }
    Ok(())
}

/// `AfterLoadVehiclesPhase2`'s test of the disaster vehicle `v`: a small UFO on its way to a road
/// vehicle becomes that vehicle's target entry. Returns whether the UFO was deleted, because the
/// vehicle is already a target.
#[expect(
    unsafe_code,
    reason = "field-sized access to the live disaster and road vehicles' owners"
)]
fn delete_ufo_of_a_taken_target(vs: &VehicleServices, v: VehicleRef) -> bool {
    if v.subtype() != DisasterSubType::ST_SMALL_UFO.to_underlying()
        || read_field!(v.disaster(), state) == 0
    {
        return false;
    }
    let target = VehicleID::from_base(v.dest_tile().base());
    let Some(u) = get_if_valid(vs.scheduler().pool(), target)
        .filter(|u| u.r#type() == VehicleType::VEH_ROAD && u.is_front_engine())
    else {
        return false;
    };
    // SAFETY: The live road vehicle's owner; the read ends before the deletion.
    let disaster_vehicle = unsafe { crate::road::disaster_vehicle(u.road()) };
    if disaster_vehicle != VehicleID::Invalid && disaster_vehicle != v.index() {
        /* Delete UFO targetting a vehicle which is already a target. */
        crate::vehicle::lifecycle::delete_vehicle(v, vs);
        return true;
    }
    // SAFETY: As above.
    unsafe { crate::road::set_disaster_vehicle(u.road(), v.index()) };
    false
}

/// `AfterLoadVehiclesPhase2`: called after load for phase 2 of vehicle initialisation.
#[expect(
    unsafe_code,
    reason = "field-sized store to the live train and the aircraft table's rotor image slot"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "`trip_occupancy = CalcPercentVehicleFilled(..)` converts uint8_t to int8_t"
)]
fn after_load_vehicles_phase2(vs: &VehicleServices, part_of_load: bool) -> Conversion {
    let scheduler = vs.scheduler();
    let shared = scheduler.shared();
    let w = World::new(shared);

    for v in iterate_vehicles(vs, None) {
        native_assert!(v.first_link().is_some());

        let filled = crate::vehicle::visits::percent_filled(v, None, vs.visits());
        v.set_trip_occupancy(filled as i8);

        match v.r#type() {
            VehicleType::VEH_TRAIN => {
                if v.is_front_engine() || is_free_wagon(v.subtype()) {
                    write_field!(v.ground(), cache.last_speed, v.cur_speed()); // update displayed train speed
                    let t = Handle::from_vehicle(v);
                    train::consist_changed(scheduler.train(), shared, t, CCF_SAVELOAD);
                }
            }

            VehicleType::VEH_ROAD => {
                if v.is_front_engine() {
                    update_road_vehicle(vs, &w, v)?;
                }
            }

            VehicleType::VEH_SHIP => {
                let tables = ship_control::Tables::new(scheduler.ship(), shared);
                ship_control::update_cache(&tables, Ship::of(v));
            }

            _ => {}
        }
    }

    /* Stop non-front engines */
    if part_of_load && version_before(SaveLoadVersion::SLV_112) {
        for v in iterate_vehicles(vs, None) {
            if v.r#type() == VehicleType::VEH_TRAIN && !v.is_front_engine() {
                if is_engine(v.subtype()) {
                    v.set_vehstatus(v.vehstatus().set(VehState::Stopped));
                }
                /* cur_speed is now relevant for non-front parts - nonzero breaks
                 * moving-wagons-inside-depot- and autoreplace- code */
                v.set_cur_speed(0);
            }
            /* trains weren't stopping gradually in old OTTD versions (and TTO/TTD)
             * other vehicle types didn't have zero speed while stopped (even in 'recent' OTTD versions) */
            if v.vehstatus().test(VehState::Stopped)
                && (v.r#type() != VehicleType::VEH_TRAIN
                    || version_before_minor(SaveLoadVersion::SLV_2, 1))
            {
                v.set_cur_speed(0);
            }
        }
    }

    for v in iterate_vehicles(vs, None) {
        match v.r#type() {
            VehicleType::VEH_ROAD | VehicleType::VEH_TRAIN | VehicleType::VEH_SHIP => {
                (vs.get_image)(v);
            }

            VehicleType::VEH_AIRCRAFT => {
                if aircraft::is_normal_aircraft(v.subtype()) {
                    let a = aircraft::Vehicle::of(v);
                    (vs.get_image)(v);

                    /* The aircraft's shadow will have the same image as the aircraft, but no colour */
                    let shadow = v.next().ok_or(c"Missing shadow for aircraft")?;

                    shadow.copy_sprite_seq_without_palette(v);

                    /* In the case of a helicopter we will update the rotor sprites */
                    if v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying() {
                        shadow.next().ok_or(c"Missing rotor for helicopter")?;

                        // SAFETY: The live helicopter, whose rotor the slot writes.
                        unsafe { (scheduler.aircraft().rotor_image)(a) };
                    }

                    // SAFETY: The process-lifetime table and the live aircraft.
                    unsafe { aircraft::update_aircraft_cache(scheduler.aircraft(), a, true) };
                }
            }

            VehicleType::VEH_DISASTER => {
                if delete_ufo_of_a_taken_target(vs, v) {
                    continue;
                }
            }

            _ => {}
        }

        if part_of_load && v.unitnumber() != 0 {
            CompanyRef::get(shared, v.owner())
                .freeunits(v.r#type())
                .use_id(v.unitnumber());
        }

        (vs.update_delta)(v);
        if v.r#type() != VehicleType::VEH_EFFECT {
            crate::vehicle::occupancy::update_position(v, w.dimensions);
        }
        (vs.load_viewport)(v);
    }
    Ok(())
}

/// [`after_load_vehicles_phase2`]'s export.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_after_load_vehicles_phase2(
    vs: &VehicleServices,
    part_of_load: u8,
) -> Corrupt {
    message(after_load_vehicles_phase2(vs, part_of_load != 0))
}

/// `FixupTrainLengths`'s two loops that turn the train `u` around.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original's `int` of the number of vehicles"
)]
fn swap_train(vs: &VehicleServices, u: Handle) {
    let (leaves, shared) = (vs.scheduler().train(), vs.scheduler().shared());
    let mut r = count_vehicles_in_chain(u.vehicle()) as i32 - 1; // number of vehicles - 1
    let mut l = 0;
    loop {
        train::reverse_train_swap_veh(leaves, shared, u, l, r);
        l += 1;
        r -= 1;
        if l > r {
            break;
        }
    }
}

/// `FixupTrainLengths`: fixup old train spacing.
///
/// Vehicle center was moved from 4 units behind the front to half the length behind the front.
/// Move vehicles so they end up on the same spot.
fn fixup_train_lengths(vs: &VehicleServices) {
    let (leaves, shared) = (vs.scheduler().train(), vs.scheduler().shared());
    for v in iterate_vehicles(vs, None) {
        if v.r#type() == VehicleType::VEH_TRAIN && v.is_primary_vehicle() {
            let v = Handle::from_vehicle(v);
            /* The vehicle center is now more to the front depending on vehicle length,
             * so we need to move all vehicles forward to cover the difference to the
             * old center, otherwise wagon spacing in trains would be broken upon load. */
            fixup_train_length(vs, v);

            /* Update all cached properties after moving the vehicle chain around. */
            train::consist_changed(leaves, shared, v, CCF_TRACK);
        }
    }
}

/// `FixupTrainLengths` for the parts of the train `v`.
fn fixup_train_length(vs: &VehicleServices, v: Handle) {
    let (leaves, shared) = (vs.scheduler().train(), vs.scheduler().shared());
    let controller =
        |v, nomove, reverse| train::train_controller(leaves, shared, v, nomove, reverse);

    let mut part = v;
    while part != Handle::NONE {
        let u = part;
        // The swaps below exchange the parts' positions and keep the chain's links.
        let next = u.next();
        part = next;
        if u.track() == TrackBits::TRACK_BIT_DEPOT
            || u.vehicle().vehstatus().test(VehState::Crashed)
        {
            continue;
        }

        /* Try to pull the vehicle half its length forward. */
        let diff = (VEHICLE_LENGTH.wrapping_sub(u32::from(u.vehicle().cached_veh_length())) / 2)
            .cast_signed();
        let mut done = 0;
        while done < diff && controller(u, next, false) {
            done += 1;
        }

        if next != Handle::NONE && done < diff && u.is_front_engine() {
            /* Pulling the front vehicle forwards failed, we either encountered a dead-end
             * or a red signal. To fix this, we try to move the whole train the required
             * space backwards and re-do the fix up of the front vehicle. */

            /* Ignore any signals when backtracking. */
            let old_tfp = u.force_proceed();
            u.set_force_proceed(TrainForceProceeding::TFP_SIGNAL);

            /* Swap start<>end, start+1<>end-1, ... */
            swap_train(vs, u);

            /* We moved the first vehicle which is now the last. Move it back to the
             * original position as we will fix up the last vehicle later in the loop. */
            for _ in 0..done {
                controller(u.last(), Handle::NONE, true);
            }

            /* Move the train backwards to get space for the first vehicle. As the stopping
             * distance from a line end is rounded up, move the train one unit more to cater
             * for front vehicles with odd lengths. */
            let mut moved = 0;
            while moved < diff + 1 && controller(u, Handle::NONE, false) {
                moved += 1;
            }

            /* Swap start<>end, start+1<>end-1, ... again. */
            swap_train(vs, u);

            u.set_force_proceed(old_tfp);

            /* Tracks are too short to fix the train length. The player has to fix the
             * train in a depot. Bail out so we don't damage the vehicle chain any more. */
            if moved < diff + 1 {
                break;
            }

            /* Re-do the correction for the first vehicle. */
            for _ in 0..diff {
                controller(u, next, false);
            }

            /* We moved one unit more backwards than needed for even-length front vehicles,
             * try to move that unit forward again. We don't care if this step fails. */
            controller(u, Handle::NONE, false);
        }

        /* If the next wagon is still in a depot, check if it shouldn't be outside already. */
        if next != Handle::NONE && next.track() == TrackBits::TRACK_BIT_DEPOT {
            let d = crate::movement::ticks_to_leave_depot(shared, u);
            if d <= 0 {
                /* Next vehicle should have left the depot already, show it and pull forward. */
                let n = next.vehicle();
                n.set_vehstatus(n.vehstatus().reset(VehState::Hidden));
                next.set_track(track_to_track_bits(
                    World::new(shared).get_rail_depot_track(n.tile()),
                ));
                for _ in d..=0 {
                    controller(next, Handle::NONE, true);
                }
            }
        }
    }
}

/// [`fixup_train_lengths`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fixup_train_lengths(vs: &VehicleServices) {
    fixup_train_lengths(vs);
}

#[cfg(test)]
mod tests;
