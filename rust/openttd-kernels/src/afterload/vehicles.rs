/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The vehicle and order conversions of `AfterLoadGame` (`saveload/afterload.cpp`), each behind
//! its version gate there, under the parent's contract. No reference to a vehicle, an order or
//! the map spans a call that deletes a vehicle or moves one.

use super::Corrupt;
use crate::aircraft::{self, AircraftSubType};
use crate::airport::AirportMovementStates;
use crate::base_consist::VehicleFlag;
use crate::bitmath_func::{clr_bit16, has_bit, sb_u8, set_bit8, set_bit16};
use crate::cargo_type::CargoType;
use crate::direction_func::{
    axis_to_direction, diag_dir_to_axis, diag_dir_to_dir, dir_to_diag_dir, reverse_diag_dir,
    reverse_dir,
};
use crate::direction_type::{Axis, DiagDirection, Direction};
use crate::disaster::DisasterVehicle;
use crate::engine_type::EngineMiscFlag;
use crate::error::{WarningLevel, show_error_message};
use crate::ground_vehicle::GroundVehicleFlags;
use crate::map_func::World;
use crate::math::ceil_div;
use crate::movement::{get_slope_pixel_z, get_tile_track_status};
use crate::order_type::{
    OrderDepotActionFlags, OrderLoadType, OrderNonStopFlag, OrderNonStopFlags, OrderType,
    OrderUnloadType, VehicleOrderID,
};
use crate::orders::{Leaves, OrderRef, current_order, iterate_lists, order_list, set_order_list};
use crate::rail_type::RailType;
use crate::road::Part;
use crate::road::availability::get_road_tram_type;
use crate::road_cmd::CommandSlot;
use crate::road_data::_ROAD_STOP_STOP_FRAME;
use crate::roadveh::{RVC_DRIVE_THROUGH_STOP_FRAME, RoadVehicleStates};
use crate::saveload::SavegameType;
use crate::saveload::order_sl::convert_from_old_savegame;
use crate::services::Services;
use crate::services_assert::{native_assert, not_reached};
use crate::slope_func::get_inclined_slope_direction;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::STR_WARNING_LOADGAME_REMOVED_TRAMS;
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE, TILE_UNIT_MASK, TileIndex, TileType};
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_economy::EconomyTime;
use crate::track_func::{
    diag_dir_to_diag_track_bits, diag_dir_to_diag_trackdir, track_status_to_track_bits,
};
use crate::track_type::TrackBits;
use crate::train::{Handle, TrainForceProceeding, VehicleRailFlag};
use crate::transport_type::TransportType;
use crate::tunnelbridge_cmd::TUNNEL_VISIBILITY_FRAME;
use crate::vehicle::lifecycle::delete_vehicle;
use crate::vehicle::occupancy::update_position;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::{VehState, VehStates, get_if_valid, vehicles, vehicles_of};
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::water_map::LockPart;

/// `TILE_UNIT_MASK` over the original's `int` coordinates.
const UNIT_MASK: i32 = TILE_UNIT_MASK.cast_signed();

/// `Train::Iterate()`.
fn trains(s: &Services) -> impl Iterator<Item = Handle> + '_ {
    vehicles_of(s, Some(VehicleType::VEH_TRAIN)).map(Handle::from_vehicle)
}

/// `RoadVehicle::Iterate()`.
fn road_vehicles(s: &Services) -> impl Iterator<Item = Part> + '_ {
    vehicles_of(s, Some(VehicleType::VEH_ROAD)).map(Part::of)
}

/// `f` over each order of each order list, in pool order.
fn for_each_order(s: &Leaves, f: impl Fn(OrderRef)) {
    for orderlist in iterate_lists(s) {
        for index in 0..orderlist.len() {
            f(orderlist.order(index));
        }
    }
}

/// `TileVirtXY(v->x_pos, v->y_pos)`.
fn tile_under(w: &World<'_>, v: VehicleRef) -> TileIndex {
    w.dimensions
        .tile_virt_xy(v.x_pos().cast_unsigned(), v.y_pos().cast_unsigned())
}

/// `GetSlopePixelZ(v->x_pos, v->y_pos, true)`.
fn slope_z_under(s: &Services, v: VehicleRef) -> i32 {
    get_slope_pixel_z(s, v.x_pos(), v.y_pos(), true)
}

/// `SLV_42`: vehicles on a bridge.
fn vehicles_on_bridges(s: &Services) -> Result<(), &'static std::ffi::CStr> {
    let w = World::new(s);
    for v in vehicles(s) {
        if !v.is_ground_vehicle() {
            continue;
        }
        if w.is_bridge_tile(v.tile()) {
            let dir = w.get_tunnel_bridge_direction(v.tile());

            if dir != dir_to_diag_dir(v.direction()) {
                continue;
            }
            let at_end = match dir {
                DiagDirection::DIAGDIR_NE => subtile(v.x_pos()) == 0,
                DiagDirection::DIAGDIR_SE => subtile(v.y_pos()) == TILE_END,
                DiagDirection::DIAGDIR_SW => subtile(v.x_pos()) == TILE_END,
                DiagDirection::DIAGDIR_NW => subtile(v.y_pos()) == 0,
                _ => return Err(c"Invalid vehicle direction"),
            };
            if !at_end {
                continue;
            }
        } else if v.z_pos() > w.tile_max_pixel_z(tile_under(&w, v)) {
            v.set_tile(w.get_northern_bridge_end(v.tile()));
            update_position(v, w.dimensions);
        } else {
            continue;
        }
        if v.r#type() == VehicleType::VEH_TRAIN {
            Handle::from_vehicle(v).set_track(TrackBits::TRACK_BIT_WORMHOLE);
        } else {
            Part::of(v).set_state(RoadVehicleStates::RVSB_WORMHOLE.to_underlying());
        }
    }
    Ok(())
}

/// [`vehicles_on_bridges`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_vehicles_on_bridges(s: &Services) -> Corrupt {
    super::corrupt(vehicles_on_bridges(s))
}

/// `SLV_24`: elrails got added in rev 24. Gives each train its engine's rail types; returns
/// the lowest rail type `AfterLoadGame` then converts on the map.
fn rail_types(vs: &VehicleServices) -> RailType {
    let mut min_rail = RailType::RAILTYPE_ELECTRIC;

    for v in trains(vs.scheduler().shared()) {
        let rts = v.vehicle().get_engine(vs).rail_veh_info().railtypes();

        v.set_railtypes(rts);
        if rts.test(RailType::RAILTYPE_ELECTRIC) {
            min_rail = RailType::RAILTYPE_RAIL;
        }
    }
    min_rail
}

/// [`rail_types`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_types(vs: &VehicleServices) -> u8 {
    rail_types(vs).to_underlying()
}

/// `SLV_25`: remove obsolete `VS_WAIT_FOR_SLOT` state from road vehicles.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_wait_for_slot(s: &Services) {
    const OLD_VS_WAIT_FOR_SLOT: VehStates = VehStates::from_base(0x40);
    for rv in vehicles_of(s, Some(VehicleType::VEH_ROAD)) {
        rv.set_vehstatus(rv.vehstatus().without(OLD_VS_WAIT_FOR_SLOT));
    }
}

/// `SLV_31`: time starts at 0 instead of 1920. Account for this in older games by adding an
/// offset, here to each vehicle's last service and build year.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_vehicle_years(s: &Services) {
    for v in vehicles(s) {
        v.set_date_of_last_service(
            v.date_of_last_service() + EconomyTime::DAYS_TILL_ORIGINAL_BASE_YEAR,
        );
        v.set_build_year(v.build_year() + CalendarTime::ORIGINAL_BASE_YEAR);
    }
}

/// `SLV_36`: setting no refit flags to all orders in savegames from before refit in orders
/// were added.
fn no_refit(s: &Leaves) {
    for_each_order(s, |order| order.set_refit(CargoType::CARGO_NO_REFIT));

    for v in vehicles(s.shared()) {
        current_order(v).set_refit(CargoType::CARGO_NO_REFIT);
    }
}

/// [`no_refit`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_no_refit(s: &Leaves) {
    no_refit(s);
}

/// `SLV_45`: originally just the fact that some cargo had been paid for was
/// stored to stop people cheating and cashing in several times. This
/// wasn't enough though as it was cleared when the vehicle started
/// loading again, even if it didn't actually load anything, so now the
/// amount that has been paid is stored.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_paid_for_flag(s: &Services) {
    for v in vehicles(s) {
        v.set_vehicle_flag(VehicleFlag::from_underlying(2), false);
    }
}

/// The aircraft that are not a shadow or a rotor, as `subtype <= AIR_AIRCRAFT` selects them.
fn planes(s: &Services) -> impl Iterator<Item = VehicleRef> + '_ {
    vehicles_of(s, Some(VehicleType::VEH_AIRCRAFT))
        .filter(|v| v.subtype() <= AircraftSubType::AIR_AIRCRAFT.to_underlying())
}

/// `v->acceleration = AircraftVehInfo(v->engine_type)->acceleration`.
fn set_engine_acceleration(vs: &VehicleServices, v: VehicleRef) {
    v.set_acceleration(v.get_engine(vs).aircraft_veh_info().acceleration());
}

/// `SLV_50`: aircraft units changed from 8 mph to 1 km-ish/h.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_aircraft_speed(vs: &VehicleServices) {
    for v in planes(vs.scheduler().shared()) {
        // `cur_speed *= 128` stores into the `uint16_t` before `cur_speed /= 10` reads it.
        v.set_cur_speed(v.cur_speed().wrapping_mul(128) / 10);
        set_engine_acceleration(vs, v);
    }
}

/// `SLV_69`: in some old savegames a bit was cleared when it should not be cleared.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_drive_through_state(s: &Services) {
    for rv in road_vehicles(s) {
        let mut state = rv.state();
        if state == 250 || state == 251 {
            rv.set_state(set_bit8(&mut state, 2));
        }
    }
}

/// `SLV_93`: rework of orders.
fn convert_orders(s: &Leaves, savegame_type: SavegameType) {
    let shared = s.shared();
    for_each_order(s, |o| convert_from_old_savegame(o, shared, savegame_type));

    for v in vehicles(shared) {
        if let Some(list) = order_list(v)
            && let Some(first) = list.get_order_at(VehicleOrderID::from_base(0))
            && first.view().is_type(OrderType::OT_NOTHING)
        {
            list.free_chain(false, s);
            set_order_list(v, None);
        }

        convert_from_old_savegame(current_order(v), shared, savegame_type);
        if v.r#type() == VehicleType::VEH_ROAD
            && v.is_primary_vehicle()
            && crate::orders::first_shared(v) == Some(v)
            && let Some(list) = order_list(v)
        {
            for index in 0..list.len() {
                list.order(index)
                    .set_non_stop_type(OrderNonStopFlags::from_element(
                        OrderNonStopFlag::NoIntermediate,
                    ));
            }
        }
    }
}

/// [`convert_orders`]'s export, behind its version gate in `AfterLoadGame`; `savegame_type` is
/// `_savegame_type`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_convert_orders(s: &Leaves, savegame_type: u8) {
    convert_orders(s, SavegameType::from_underlying(savegame_type));
}

/// `SLV_94`: unload and transfer are now mutual exclusive.
fn unload_transfer(s: &Leaves) {
    let convert = |order: OrderRef| {
        // 3 used to mean transfer and don't load.
        if order.view().unload_type() == OrderUnloadType::from_underlying(3) {
            order.set_unload_type(OrderUnloadType::Transfer);
            order.set_load_type(OrderLoadType::NoLoad);
        }
    };
    for_each_order(s, convert);

    for v in vehicles(s.shared()) {
        convert(current_order(v));
    }
}

/// [`unload_transfer`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_unload_transfer(s: &Leaves) {
    unload_transfer(s);
}

/// `SLV_DEPOT_UNBUNCHING`: `OrderDepotActionFlags` were moved, instead of starting at bit 4
/// they now start at bit 3.
fn depot_action_bits(s: &Leaves) {
    let convert = |order: OrderRef| {
        if order.view().is_type(OrderType::OT_GOTO_DEPOT) {
            order.set_depot_action_type(OrderDepotActionFlags::from_base(
                order.view().get_depot_action_type().base() >> 1,
            ));
        }
    };
    for_each_order(s, convert);

    for v in vehicles(s.shared()) {
        convert(current_order(v));
    }
}

/// [`depot_action_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_depot_action_bits(s: &Leaves) {
    depot_action_bits(s);
}

/// `SLV_88`: profits are now with 8 bit fract.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_profit_fract(s: &Services) {
    for v in vehicles(s) {
        v.set_profit_this_year(v.profit_this_year() << 8);
        v.set_profit_last_year(v.profit_last_year() << 8);
        v.set_running_ticks(0);
    }
}

/// `SLV_62`: remove all trams from savegames without tram support.
/// There would be trams without tram track under causing crashes sooner or later.
fn delete_trams(vs: &VehicleServices) {
    for v in vehicles_of(vs.scheduler().shared(), Some(VehicleType::VEH_ROAD)) {
        if v.first() == v
            && v.get_engine(vs)
                .info()
                .misc_flags()
                .test(EngineMiscFlag::RoadIsTram)
        {
            let none = EncodedString::default();
            show_error_message(
                &get_encoded_string(STR_WARNING_LOADGAME_REMOVED_TRAMS, &[]),
                &none,
                WarningLevel::WL_CRITICAL,
                0,
                0,
                &none,
                crate::company_type::CompanyID::Invalid,
            );
            delete_vehicle(v, vs);
        }
    }
}

/// [`delete_trams`]'s export, behind its version gate in `AfterLoadGame`, which has
/// initialised the statistics pool before.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_delete_trams(vs: &VehicleServices) {
    delete_trams(vs);
}

/// `SLV_101`: reserve all tracks trains are currently on.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_reserve_train_tracks(vs: &VehicleServices) {
    let c = vs.scheduler();
    let game = crate::train_reservation::Game::new(c.train(), c.shared());
    for t in trains(c.shared()) {
        if t.first() == t {
            crate::train_reservation::reserve_track_under_consist(&game, t);
        }
    }
}

/// `SLV_104`: set `engine_type` of shadow and rotor.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_aircraft_part_engines(s: &Services) {
    for a in vehicles_of(s, Some(VehicleType::VEH_AIRCRAFT)) {
        if !aircraft::is_normal_aircraft(a.subtype()) {
            a.set_engine_type(a.first().engine_type());
        }
    }
}

/// `SLV_121`: delete small ufos heading for non-existing vehicles.
fn delete_ufos(vs: &VehicleServices) {
    let c = vs.scheduler();
    for v in vehicles_of(c.shared(), Some(VehicleType::VEH_DISASTER)) {
        if v.subtype() == 2 /* ST_SMALL_UFO */ && DisasterVehicle::of(v).state() != 0 {
            let u = get_if_valid(c.pool(), VehicleID::from_base(v.dest_tile().base()));
            if !u.is_some_and(|u| u.r#type() == VehicleType::VEH_ROAD && u.is_front_engine()) {
                delete_vehicle(v, vs);
            }
        }
    }
}

/// [`delete_ufos`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_delete_ufos(vs: &VehicleServices) {
    delete_ufos(vs);
}

/// `SLV_131`: the behaviour of `force_proceed` has been changed. Now
/// it counts signals instead of some random time out.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_force_proceed(s: &Services) {
    for t in trains(s) {
        if t.force_proceed() != TrainForceProceeding::TFP_NONE {
            t.set_force_proceed(TrainForceProceeding::TFP_STUCK);
        }
    }
}

/// `SLV_136`: wait counter and load/unload ticks got split.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a->turn_counter stores the uint16_t load_unload_ticks into a uint8_t"
)]
fn wait_counters(s: &Services) {
    let ticks = |v: VehicleRef| {
        if v.current_order().is_type(OrderType::OT_LOADING) {
            0
        } else {
            v.load_unload_ticks()
        }
    };
    for a in vehicles_of(s, Some(VehicleType::VEH_AIRCRAFT)) {
        aircraft::Vehicle::of(a).set_turn_counter(ticks(a) as u8);
    }

    for t in trains(s) {
        t.set_wait_counter(ticks(t.vehicle()));
    }
}

/// [`wait_counters`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_wait_counters(s: &Services) {
    wait_counters(s);
}

/// `SLV_146`: in old versions it was possible to remove an airport while a plane was
/// taking off or landing. This gives all kind of problems when building
/// another airport in the same station so we don't allow that anymore.
/// For old savegames with such aircraft we just throw them in the air and
/// treat the aircraft like they were flying already.
fn aircraft_without_airport(vs: &VehicleServices) {
    let c = vs.scheduler();
    let leaves = c.aircraft();
    let flying = AirportMovementStates::FLYING.to_underlying();
    for v in vehicles_of(c.shared(), Some(VehicleType::VEH_AIRCRAFT)) {
        if !aircraft::is_normal_aircraft(v.subtype()) {
            continue;
        }
        let a = aircraft::Vehicle::of(v);
        if aircraft::get_target_airport_if_valid(leaves, v).is_null() && a.state() != flying {
            a.set_state(flying);
            aircraft::update_cache(leaves, a, false);
            aircraft::aircraft_next_airport_pos_and_order(leaves, a);
            /* get aircraft back on running altitude */
            if !v.vehstatus().test(VehState::Crashed) {
                aircraft::set_flight_position(leaves, a, v.x_pos(), v.y_pos());
            }
        }
    }
}

/// [`aircraft_without_airport`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_aircraft_without_airport(vs: &VehicleServices) {
    aircraft_without_airport(vs);
}

/// `SLV_152`: the moment vehicles go from hidden to visible changed. This means
/// that vehicles don't always get visible anymore causing things to
/// get messed up just after loading the savegame. This fixes that.
fn vehicles_in_tunnels(s: &Services) {
    let w = World::new(s);
    for v in vehicles(s) {
        /* Not all vehicle types can be inside a tunnel. Furthermore,
         * testing IsTunnelTile() for invalid tiles causes a crash. */
        if !v.is_ground_vehicle() {
            continue;
        }

        /* Is the vehicle in a tunnel? */
        if !w.is_tunnel_tile(v.tile()) {
            continue;
        }

        /* Is the vehicle actually at a tunnel entrance/exit? */
        let vtile = tile_under(&w, v);
        if !w.is_tunnel_tile(vtile) {
            continue;
        }

        /* Are we actually in this tunnel? Or maybe a lower tunnel? */
        if slope_z_under(s, v) != v.z_pos() {
            continue;
        }

        /* What way are we going? */
        let dir = w.get_tunnel_bridge_direction(vtile);
        let vdir = dir_to_diag_dir(v.direction());

        /* Have we passed the visibility "switch" state already? */
        let pos = subtile(if diag_dir_to_axis(vdir) == Axis::AXIS_X {
            v.x_pos()
        } else {
            v.y_pos()
        });
        let frame = if vdir == DiagDirection::DIAGDIR_NE || vdir == DiagDirection::DIAGDIR_NW {
            TILE_END - pos
        } else {
            pos
        };
        let visibility_frame = TUNNEL_VISIBILITY_FRAME[usize::from(dir.to_underlying())];

        /* Should the vehicle be hidden or not? */
        let hidden;
        if dir == vdir {
            // Entering tunnel
            hidden = frame >= visibility_frame;
            v.set_tile(vtile);
        } else if dir == reverse_diag_dir(vdir) {
            // Leaving tunnel
            hidden = u32::from(frame) < TILE_SIZE - u32::from(visibility_frame);
            /* v->tile changes at the moment when the vehicle leaves the tunnel. */
            v.set_tile(if hidden {
                w.get_other_tunnel_bridge_end(vtile)
            } else {
                vtile
            });
        } else {
            /* We could get here in two cases:
             * - for road vehicles, it is reversing at the end of the tunnel
             * - it is crashed in the tunnel entry (both train or RV destroyed by UFO)
             * Whatever case it is, do not change anything and use the old values.
             * Especially changing RV's state would break its reversing in the middle. */
            continue;
        }

        v.set_hidden(hidden);
        match (v.r#type(), hidden) {
            (VehicleType::VEH_TRAIN, true) => {
                Handle::from_vehicle(v).set_track(TrackBits::TRACK_BIT_WORMHOLE);
            }
            (VehicleType::VEH_ROAD, true) => {
                Part::of(v).set_state(RoadVehicleStates::RVSB_WORMHOLE.to_underlying());
            }
            (VehicleType::VEH_TRAIN, false) => {
                Handle::from_vehicle(v).set_track(diag_dir_to_diag_track_bits(vdir));
            }
            (VehicleType::VEH_ROAD, false) => {
                let rv = Part::of(v);
                rv.set_state(diag_dir_to_diag_trackdir(vdir).to_underlying());
                rv.set_frame(frame);
            }
            _ => not_reached(),
        }
    }
}

/// `TILE_SIZE - 1`, in the `uint8_t` of a frame.
#[expect(clippy::cast_possible_truncation, reason = "15 fits the uint8_t frame")]
const TILE_END: u8 = TILE_UNIT_MASK as u8;

/// `position & TILE_UNIT_MASK`, in the `uint8_t` the original stores it in.
#[expect(clippy::cast_sign_loss, reason = "the masked value is below TILE_SIZE")]
const fn subtile(position: i32) -> u8 {
    (position & UNIT_MASK) as u8
}

/// [`vehicles_in_tunnels`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_vehicles_in_tunnels(s: &Services) {
    vehicles_in_tunnels(s);
}

/// `SLV_153`: set `RVS_ENTERED_STOP` of the road vehicles in a road stop.
fn road_stop_entered(s: &Services) {
    for rv in road_vehicles(s) {
        let mut state = rv.state();
        if state == RoadVehicleStates::RVSB_IN_DEPOT.to_underlying()
            || state == RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
        {
            continue;
        }

        let order = rv.v.current_order();
        let loading =
            order.is_type(OrderType::OT_LOADING) || order.is_type(OrderType::OT_LEAVESTATION);
        let stop_frame = if has_bit(state, RoadVehicleStates::RVS_IN_ROAD_STOP.to_underlying()) {
            let bay = state - RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying();
            let side = usize::from(s.settings().road_side())
                << RoadVehicleStates::RVS_DRIVE_SIDE.to_underlying();
            _ROAD_STOP_STOP_FRAME[usize::from(bay) + side]
        } else if has_bit(
            state,
            RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
        ) {
            RVC_DRIVE_THROUGH_STOP_FRAME
        } else {
            continue;
        };
        sb_u8(
            &mut state,
            RoadVehicleStates::RVS_ENTERED_STOP.to_underlying(),
            1,
            u8::from(loading || rv.frame() > stop_frame),
        );
        rv.set_state(state);
    }
}

/// [`road_stop_entered`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_stop_entered(s: &Services) {
    road_stop_entered(s);
}

/// `SLV_156`: the train's pathfinder lost flag got moved.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_pathfinder_lost_flag(s: &Services) {
    let old = VehicleRailFlag::from_underlying(5);
    for t in trains(s) {
        if t.flags().test(old) {
            t.set_flags(t.flags().reset(old));
            t.vehicle()
                .set_vehicle_flag(VehicleFlag::PathfinderLost, true);
        }
    }
}

/// `SLV_CONSISTENT_PARTIAL_Z`: the logic of `GetPartialPixelZ` has been changed, so the
/// resulting Zs on the map are consistent. This requires that the Z position of some
/// vehicles is updated to reflect this new situation.
///
/// This needs to be before `SLV_158`, because that performs asserts using
/// `GetSlopePixelZ` which internally uses `GetPartialPixelZ`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_consistent_partial_z(s: &Services) {
    let w = World::new(s);
    for v in vehicles(s) {
        if v.is_ground_vehicle() && tile_under(&w, v) == v.tile() {
            /* Vehicle is on the ground, and not in a wormhole. */
            v.set_z_pos(slope_z_under(s, v));
        }
    }
}

/// `FixVehicleInclination`: fixes inclination of a vehicle. Older `OpenTTD` versions didn't
/// update the bits correctly. `dir` is the vehicle's direction, or `INVALID_DIR` if it can be
/// ignored. Returns the inclination bit to set, if any.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "uint8_t entry_z and middle_z store GetSlopePixelZ's int"
)]
fn fix_vehicle_inclination(
    s: &Services,
    v: VehicleRef,
    dir: Direction,
) -> Option<GroundVehicleFlags> {
    /* Compute place where this vehicle entered the tile */
    let mut entry_x = v.x_pos();
    let mut entry_y = v.y_pos();
    match dir {
        Direction::DIR_NE => entry_x |= UNIT_MASK,
        Direction::DIR_NW => entry_y |= UNIT_MASK,
        Direction::DIR_SW => entry_x &= !UNIT_MASK,
        Direction::DIR_SE => entry_y &= !UNIT_MASK,
        Direction::INVALID_DIR => {}
        _ => not_reached(),
    }
    let entry_z = get_slope_pixel_z(s, entry_x, entry_y, true) as u8;

    /* Compute middle of the tile. */
    let half = TILE_SIZE.cast_signed() / 2;
    let middle_x = (v.x_pos() & !UNIT_MASK) + half;
    let middle_y = (v.y_pos() & !UNIT_MASK) + half;
    let middle_z = get_slope_pixel_z(s, middle_x, middle_y, true) as u8;

    /* middle_z == entry_z, no height change. */
    if middle_z == entry_z {
        return None;
    }

    /* middle_z < entry_z, we are going downwards. */
    if middle_z < entry_z {
        return Some(GroundVehicleFlags::GVF_GOINGDOWN_BIT);
    }

    /* middle_z > entry_z, we are going upwards. */
    Some(GroundVehicleFlags::GVF_GOINGUP_BIT)
}

/// `ground->flags |= FixVehicleInclination(v, dir)`.
fn set_inclination(s: &Services, v: VehicleRef, dir: Direction) {
    if let Some(bit) = fix_vehicle_inclination(s, v, dir) {
        let mut flags = v.get_ground_vehicle_flags();
        set_bit16(&mut flags, bit.to_underlying());
        v.set_ground_vehicle_flags(flags);
    }
}

/// `ClrBit` of both inclination bits in `ground->flags`.
fn clear_inclination(v: VehicleRef) {
    let mut flags = v.get_ground_vehicle_flags();
    clr_bit16(
        &mut flags,
        GroundVehicleFlags::GVF_GOINGUP_BIT.to_underlying(),
    );
    clr_bit16(
        &mut flags,
        GroundVehicleFlags::GVF_GOINGDOWN_BIT.to_underlying(),
    );
    v.set_ground_vehicle_flags(flags);
}

/// The train arm of [`vehicle_inclination`].
fn train_inclination(s: &Services, t: Handle) {
    /* Clear old GOINGUP / GOINGDOWN flags.
     * It was changed in savegame version 139, but savegame
     * version 158 doesn't use these bits, so it doesn't hurt
     * to clear them unconditionally. */
    t.set_flags(t.flags().reset(VehicleRailFlag::from_underlying(1)));
    t.set_flags(t.flags().reset(VehicleRailFlag::from_underlying(2)));

    /* Clear both bits first. */
    let v = t.vehicle();
    clear_inclination(v);

    /* Crashed vehicles can't be going up/down. */
    if v.vehstatus().test(VehState::Crashed) {
        return;
    }

    /* Only X/Y tracks can be sloped. */
    if t.track() != TrackBits::TRACK_BIT_X && t.track() != TrackBits::TRACK_BIT_Y {
        return;
    }

    set_inclination(s, v, v.direction());
}

/// The road vehicle arm of [`vehicle_inclination`].
fn road_vehicle_inclination(s: &Services, rv: Part) {
    let v = rv.v;
    clear_inclination(v);

    /* Crashed vehicles can't be going up/down. */
    if v.vehstatus().test(VehState::Crashed) {
        return;
    }

    if rv.state() == RoadVehicleStates::RVSB_IN_DEPOT.to_underlying()
        || rv.state() == RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
    {
        return;
    }

    let ts = get_tile_track_status(
        s,
        v.tile(),
        TransportType::TRANSPORT_ROAD,
        u32::from(get_road_tram_type(v.roadtype()).to_underlying()),
        DiagDirection::INVALID_DIAGDIR,
    );
    let trackbits = track_status_to_track_bits(ts);

    /* Only X/Y tracks can be sloped. */
    if trackbits != TrackBits::TRACK_BIT_X && trackbits != TrackBits::TRACK_BIT_Y {
        return;
    }

    let mut dir = v.direction();

    /* Test if we are reversing. */
    let a = if trackbits == TrackBits::TRACK_BIT_X {
        Axis::AXIS_X
    } else {
        Axis::AXIS_Y
    };
    if axis_to_direction(a) != dir && axis_to_direction(a) != reverse_dir(dir) {
        /* When reversing, the road vehicle is on the edge of the tile,
         * so it can be safely compared to the middle of the tile. */
        dir = Direction::INVALID_DIR;
    }

    set_inclination(s, v, dir);
}

/// `SLV_158`: the inclination bits of the ground vehicles, the height of those on a bridge
/// head, and each primary vehicle's `cur_real_order_index`.
fn vehicle_inclination(vs: &VehicleServices) {
    let s = vs.scheduler().shared();
    let w = World::new(s);
    for v in vehicles(s) {
        match v.r#type() {
            VehicleType::VEH_TRAIN => train_inclination(s, Handle::from_vehicle(v)),
            VehicleType::VEH_ROAD => road_vehicle_inclination(s, Part::of(v)),
            VehicleType::VEH_SHIP => {}
            _ => continue,
        }

        if w.is_bridge_tile(v.tile()) && tile_under(&w, v) == v.tile() {
            /* In old versions, z_pos was 1 unit lower on bridge heads.
             * However, this invalid state could be converted to new savegames
             * by loading and saving the game in a new version. */
            v.set_z_pos(slope_z_under(s, v));
            let dir = w.get_tunnel_bridge_direction(v.tile());
            if v.r#type() == VehicleType::VEH_TRAIN
                && !v.vehstatus().test(VehState::Crashed)
                && v.direction() != diag_dir_to_dir(dir)
            {
                /* If the train has left the bridge, it shouldn't have
                 * track == TRACK_BIT_WORMHOLE - this could happen
                 * when the train was reversed while on the last "tick"
                 * on the ramp before leaving the ramp to the bridge. */
                Handle::from_vehicle(v).set_track(diag_dir_to_diag_track_bits(dir));
            }
        }

        /* If the vehicle is really above v->tile (not in a wormhole),
         * it should have set v->z_pos correctly. */
        native_assert!(v.tile() != tile_under(&w, v) || v.z_pos() == slope_z_under(s, v));
    }

    /* Fill Vehicle::cur_real_order_index */
    for v in vehicles(s) {
        if !v.is_primary_vehicle() {
            continue;
        }

        /* Older versions are less strict with indices being in range and fix them on the fly */
        let consist = crate::orders::consist(v);
        if consist.cur_implicit_order_index() >= crate::orders::get_num_orders(v) {
            consist.set_cur_implicit_order_index(VehicleOrderID::from_base(0));
        }

        consist.set_cur_real_order_index(consist.cur_implicit_order_index());
        crate::orders::update_real_order_index(v);
    }
}

/// [`vehicle_inclination`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_vehicle_inclination(vs: &VehicleServices) {
    vehicle_inclination(vs);
}

/// `SLV_159`: the `max_train_length` setting that fits every train, from its value now.
#[expect(
    clippy::cast_possible_truncation,
    reason = "std::max<uint8_t> converts each train's uint length"
)]
fn max_train_length(s: &Services, max_train_length: u8) -> u8 {
    trains(s).fold(max_train_length, |max, t| {
        max.max(ceil_div(u32::from(t.cached_total_length()), TILE_SIZE) as u8)
    })
}

/// [`max_train_length`]'s export, behind its version gate in `AfterLoadGame`, which stores
/// the result.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_max_train_length(s: &Services, length: u8) -> u8 {
    max_train_length(s, length)
}

/// `SLV_182`: aircraft acceleration variable was bonkers.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_aircraft_acceleration(vs: &VehicleServices) {
    for v in planes(vs.scheduler().shared()) {
        set_engine_acceleration(vs, v);
    }
}

/// `SLV_188`: fix articulated road vehicles.
/// Some curves were shorter than other curves.
/// Now they have the same length, but that means that trailing articulated parts will
/// take longer to go through the curve than the parts in front which already left the curve.
/// So, make articulated parts catch up. `road` is the caller's native command slot.
fn articulated_curves(vs: &VehicleServices, road: *mut CommandSlot) {
    let c = vs.scheduler();
    let roadside = c.shared().settings().road_side() == 1;
    let mut skip_frames: Vec<u32> = Vec::new();
    for v in vehicles_of(c.shared(), Some(VehicleType::VEH_ROAD)) {
        if !v.is_front_engine() {
            continue;
        }
        skip_frames.clear();
        let mut prev_tile = v.tile();
        let mut prev_tile_skip = 0;
        let mut cur_skip = 0;
        let mut part = Some(v);
        while let Some(u) = part {
            if u.tile() == prev_tile {
                cur_skip = prev_tile_skip;
            } else {
                prev_tile_skip = cur_skip;
                prev_tile = u.tile();
            }

            let mut this_skip = prev_tile_skip;

            /* The following 3 curves now take longer than before */
            let rv = Part::of(u);
            let last_frame = match rv.state() {
                2 => Some(if roadside { 9 } else { 5 }),
                4 => Some(if roadside { 5 } else { 9 }),
                5 => Some(if roadside { 4 } else { 2 }),
                _ => None,
            };
            if let Some(last_frame) = last_frame {
                cur_skip += 1;
                if rv.frame() <= last_frame {
                    this_skip = cur_skip;
                }
            }
            skip_frames.push(this_skip);
            part = u.next();
        }
        while cur_skip > skip_frames[0] {
            let mut u = Some(v);
            let mut prev = None;
            for &sf in &skip_frames {
                let Some(part) = u else { break };
                if sf >= cur_skip {
                    crate::road::individual_road_vehicle_controller(c.road(), part, prev, road);
                }

                prev = u;
                u = part.next();
            }
            cur_skip -= 1;
        }
    }
}

/// [`articulated_curves`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_articulated_curves(
    vs: &VehicleServices,
    road: *mut CommandSlot,
) {
    articulated_curves(vs, road);
}

/// `SLV_SHIPS_STOP_IN_LOCKS`: move ships from lock slope to upper or lower position.
fn ships_in_locks(s: &Services) {
    let w = World::new(s);
    for ship in vehicles_of(s, Some(VehicleType::VEH_SHIP)) {
        /* Suitable tile? */
        let tile = ship.tile();
        if !w.is_tile_type(tile, TileType::MP_WATER)
            || !w.is_lock(tile)
            || w.get_lock_part(tile) != LockPart::Middle
        {
            continue;
        }

        /* We don't need to adjust position when at the tile centre */
        let x = ship.x_pos() & 0xF;
        let y = ship.y_pos() & 0xF;
        if x == 8 && y == 8 {
            continue;
        }

        /* Test if ship is on the second half of the tile */
        let shipdiagdir = dir_to_diag_dir(ship.direction());
        let second_half = match shipdiagdir {
            DiagDirection::DIAGDIR_NE => x < 8,
            DiagDirection::DIAGDIR_NW => y < 8,
            DiagDirection::DIAGDIR_SW => x > 8,
            DiagDirection::DIAGDIR_SE => y > 8,
            _ => not_reached(),
        };

        let slopediagdir = get_inclined_slope_direction(w.tile_slope(tile));

        /* Heading up slope == passed half way */
        let z_pos = if (shipdiagdir == slopediagdir) == second_half {
            /* On top half of lock */
            w.tile_max_z(tile)
        } else {
            /* On lower half of lock */
            w.tile_z(tile)
        };
        ship.set_z_pos(z_pos * TILE_HEIGHT.cast_signed());
    }
}

/// [`ships_in_locks`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_ships_in_locks(s: &Services) {
    ships_in_locks(s);
}

/// `SLV_LAST_LOADING_TICK`: use current order time to approximate last loading time.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original converts current_order_time to uint64_t"
)]
fn last_loading_tick(s: &Services) {
    let counter = (s.tick_counter)();
    for v in vehicles(s) {
        let current_order_time = v.current_order_time() as u64;
        v.set_last_loading_tick(
            counter
                .max(current_order_time)
                .wrapping_sub(current_order_time),
        );
    }
}

/// [`last_loading_tick`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_last_loading_tick(s: &Services) {
    last_loading_tick(s);
}

/// `SLV_MULTITRACK_LEVEL_CROSSINGS`: road vehicles stopped on multitrack level crossings need
/// teleporting to a depot to avoid crashing into the side of the train they're waiting for.
///
/// Teleport road vehicles to the nearest depot.
fn teleport_road_vehicles(vs: &VehicleServices) {
    let scheduler = vs.scheduler();
    let shared = scheduler.shared();
    let w = World::new(shared);
    for rv in vehicles_of(shared, Some(VehicleType::VEH_ROAD)) {
        /* Ignore trailers of articulated vehicles. */
        if rv.is_articulated_part() {
            continue;
        }

        /* Ignore moving vehicles. */
        if rv.cur_speed() > 0 {
            continue;
        }

        /* Ignore crashed vehicles. */
        if rv.vehstatus().test(VehState::Crashed) {
            continue;
        }

        /* Ignore vehicles not on level crossings. */
        let cur_tile = rv.tile();
        if !w.is_level_crossing_tile(cur_tile) {
            continue;
        }

        let closest_depot = crate::road::find_closest_depot(rv, scheduler.road());

        /* Try to find a depot with a distance limit of 512 tiles (Manhattan distance). */
        let map = w.dimensions;
        let location = closest_depot.location;
        if closest_depot.found && map.distance_manhattan(rv.tile(), location) < 512 {
            /* Teleport all parts of articulated vehicles. */
            let mut part = Some(rv);
            while let Some(u) = part {
                u.set_tile(location);
                let x = (map.tile_x(location) * TILE_SIZE + TILE_SIZE / 2).cast_signed();
                let y = (map.tile_y(location) * TILE_SIZE + TILE_SIZE / 2).cast_signed();
                u.set_xy(x, y);
                u.set_z_pos(get_slope_pixel_z(shared, x, y, true));

                u.set_hidden(true);
                Part::of(u).set_state(RoadVehicleStates::RVSB_IN_DEPOT.to_underlying());
                update_position(u, map);
                part = u.next();
            }
            crate::road::road_veh_leave_depot(scheduler.road(), rv, false);
        }
    }
}

/// [`teleport_road_vehicles`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_teleport_road_vehicles(vs: &VehicleServices) {
    teleport_road_vehicles(vs);
}

/// `SLV_NEWGRF_LAST_SERVICE`: set service date provided to `NewGRF`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_newgrf_last_service(s: &Services) {
    for v in vehicles(s) {
        v.set_date_of_last_service_newgrf(CalendarDate::from_base(v.date_of_last_service().base()));
    }
}

/// `SLV_SHIP_ACCELERATION`: `NewGRF` acceleration information was added to ships.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_ship_acceleration(vs: &VehicleServices) {
    for ship in vehicles_of(vs.scheduler().shared(), Some(VehicleType::VEH_SHIP)) {
        if ship.acceleration() == 0 {
            ship.set_acceleration(ship.get_engine(vs).ship_veh_info().acceleration());
        }
    }
}

/// `InitializeWindowsAndCaches`'s road vehicle statement: `CargoChanged` of each front engine.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_cargo_changed(vs: &VehicleServices) {
    let c = vs.scheduler();
    for rv in vehicles_of(c.shared(), Some(VehicleType::VEH_ROAD)) {
        if rv.is_front_engine() {
            crate::ground_vehicle::cargo_changed(c.train().physics, rv);
        }
    }
}

/// `CheckGroundVehiclesAtCorrectZ`: check whether the ground vehicles are at the correct
/// Z-coordinate. When they are not, this will cause all kinds of problems later on as the
/// vehicle might not get onto bridges and so on.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_check_ground_vehicle_z(s: &Services) {
    let w = World::new(s);
    for v in vehicles(s) {
        if v.is_ground_vehicle() {
            /*
             * Either the vehicle is not actually on the given tile, i.e. it is
             * in the wormhole of a bridge or a tunnel, or the Z-coordinate must
             * be the same as when it would be recalculated right now.
             */
            native_assert!(v.tile() != tile_under(&w, v) || v.z_pos() == slope_z_under(s, v));
        }
    }
}

#[cfg(test)]
mod tests;
