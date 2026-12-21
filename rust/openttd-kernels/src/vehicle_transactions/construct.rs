/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Road vehicle and aircraft construction: original `CmdBuildRoadVehicle` and
//! `CmdBuildAircraft`. Native leaves allocate shells and store fields; Rust owns
//! the checks, RNG draws, articulated assembly, capacities, caches and chain.
#![allow(clippy::many_single_char_names)]
use super::{articulated, build, vehicle_ref};
use crate::aircraft::AircraftSubType;
use crate::airport::AirportMovementStates;
use crate::cargo_type::is_valid_cargo_type;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::engine::Lifecycle;
use crate::engine_type::{AircraftSubTypeBits, EngineID};
use crate::services::CommandCost;
use crate::services_assert::native_assert;
use crate::station::Station;
use crate::station_type::StationID;
use crate::table::strings::STR_ERROR_DEPOT_WRONG_DEPOT_TYPE;
use crate::tile_type::TileIndex;
use crate::vehicle_base::{VehState, VehStates};
use crate::vehicle_type::VehicleType;
use std::ptr;

const HRS_ROTOR_STOPPED: u8 = 0;

#[repr(C)]
pub struct Services {
    pub articulated: &'static articulated::Services,
    pub new_road: extern "C" fn(u32) -> *mut (),
    pub station: extern "C" fn(u32) -> *const Station,
    pub new_aircraft: extern "C" fn() -> *mut (),
    pub aircraft_place: extern "C" fn(*mut (), *mut (), u32),
    pub aircraft_properties: extern "C" fn(*mut (), *mut (), u8, u16, u8),
    pub service_flags: extern "C" fn(*mut (), bool, bool),
}
/// Arguments of `CmdBuildRoadVehicle`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoadVehicle {
    pub tile: TileIndex,
    pub e: *const Lifecycle,
}

/// `CmdBuildRoadVehicle`: build a road vehicle at the depot `tile`; returns the
/// new vehicle, or null when only testing or on error.
///
/// # Safety
/// Live native cost and engine; new shells stay live, and no owner access spans a callback.
pub(crate) unsafe fn cmd_build_road_vehicle(
    s: &build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdBuildRoadVehicle,
) -> *mut () {
    let CmdBuildRoadVehicle { tile, e } = cmd;
    let k = s.construct;
    let a = k.articulated;
    let r = s.refit;
    let b = r.common.base;
    let e = crate::vehicle::EngineRef::of(e);
    /* Check that the vehicle can drive on the road in question */
    let rt = e.road_veh_info().roadtype();
    let powered_roadtypes =
        crate::road::get_road_type_info(crate::type_availability::services(b.shared), rt)
            .powered_roadtypes();
    if !crate::map_func::World::new(b.shared).has_tile_any_road_type(tile, powered_roadtypes) {
        (b.cost.error)(out, STR_ERROR_DEPOT_WRONG_DEPOT_TYPE.base());
        return ptr::null_mut();
    }
    (b.cost.zero)(out);
    if !flags.test(DoCommandFlag::Execute) {
        return ptr::null_mut();
    }
    crate::witness::hit(crate::witness::VT_ROAD);
    let company = CompanyID::from_base((b.shared.current_company)());
    // The native allocation clears gcache.first_engine: needs to be set before first callback.
    let shell = (k.new_road)(tile.base());
    let v = unsafe { vehicle_ref(shell, r.common.vehicles) };
    unsafe {
        crate::road::set_state(
            v.road(),
            crate::roadveh::RoadVehicleStates::RVSB_IN_DEPOT.to_underlying(),
        );
    }
    let engine = e;
    v.set_spritenum(engine.road_veh_info().image_index());
    v.set_cargo_type(engine.get_default_cargo_type());
    native_assert!(is_valid_cargo_type(v.cargo_type()));
    v.set_cargo_cap(u16::from(engine.road_veh_info().capacity()));
    v.set_refit_cap(0);
    v.set_last_station_visited(StationID::Invalid);
    v.set_last_loading_station(StationID::Invalid);
    v.set_engine_type(crate::engine_capabilities::index(r.capabilities, engine));
    v.gcache().set_first_engine(EngineID::Invalid); // needs to be set before first callback
    v.set_reliability(engine.reliability());
    v.set_reliability_spd_dec(engine.reliability_spd_dec());
    v.set_max_age(crate::engine_capabilities::get_life_length_in_days(
        r.capabilities,
        engine,
    ));
    v.set_service_interval(b.interval_default(company, VehicleType::VEH_ROAD) as u16);
    v.set_date_of_last_service(crate::timer_game_common::economy_date());
    v.set_date_of_last_service_newgrf(crate::timer_game_common::calendar_date());
    v.set_build_year(crate::timer_game_common::calendar_year());
    (r.common.vehicles.write_sprite_seq)(v, crate::sprites::SPR_IMG_QUERY);
    v.set_random_bits(b.shared.random() as u16);
    v.set_subtype(crate::ground_vehicle::set_front_engine(v.subtype()));
    let road = v.road();
    // SAFETY: The new road vehicle's live owner.
    unsafe {
        crate::road::set_roadtype(road, rt);
        crate::road::set_compatible_roadtypes(road, powered_roadtypes);
    }
    v.gcache()
        .set_cached_veh_length(crate::vehicle_type::VEHICLE_LENGTH as u8);
    (k.service_flags)(
        shell,
        engine
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview),
        b.interval_is_percent(company),
    );
    unsafe { articulated::add_articulated_parts(a, v) };
    crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v);
    /* Call various callbacks after the whole consist has been constructed */
    let mut part = Some(v);
    while let Some(u) = part {
        let capacity = crate::engine_capabilities::determine_capacity(
            r.capabilities,
            r.vehicle_engine(u.0.as_ptr()),
            Some(u),
            None,
        );
        u.set_cargo_cap(capacity as u16);
        u.set_refit_cap(0);
        crate::newgrf_vehicle::invalidate_newgrf_cache(v);
        crate::newgrf_vehicle::invalidate_newgrf_cache(u);
        part = u.next();
    }
    unsafe {
        crate::road::road_veh_update_cache(r.road, v, false);
    }
    /* Initialize cached values for realistic acceleration. */
    if r.common.base.shared.settings().roadveh_acceleration_model()
        != crate::vehicle_type::AccelerationModel::AM_ORIGINAL
    {
        crate::ground_vehicle::cargo_changed(r.road_ground.physics, v.first());
    }
    a.position(v);
    unsafe { articulated::check_consistency_of_articulated_vehicle(a, v) };
    shell
}

/// Arguments of `CmdBuildAircraft`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildAircraft {
    pub tile: TileIndex,
    pub e: *const Lifecycle,
}

/// `CmdBuildAircraft`: build an aircraft at the hangar `tile`, with its shadow
/// and helicopter rotor; returns the new aircraft, or null when only testing or
/// on error.
///
/// # Safety
/// As `cmd_build_road_vehicle`; the station of a hangar tile is live for the whole call.
#[allow(clippy::too_many_lines)]
pub(crate) unsafe fn cmd_build_aircraft(
    s: &build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdBuildAircraft,
) -> *mut () {
    let CmdBuildAircraft { tile, e } = cmd;
    let k = s.construct;
    let a = k.articulated;
    let r = s.refit;
    let c = r.common;
    let b = c.base;
    let st = (k.station)(tile.base());
    /* Prevent building aircraft types at places which can't handle them */
    if !crate::vehicle_func::can_engine_use_station(
        crate::engine_capabilities::index(r.capabilities, crate::vehicle::EngineRef::of(e)),
        st.cast(),
        crate::newgrf_airport::runtime(),
    ) {
        crate::command_func::cmd_error(crate::services::Cost(out, b.cost));
        return ptr::null_mut();
    }
    let airports = crate::newgrf_airport::runtime();
    let (airport, spec) = crate::station_base::AirportHangars::of_station(st.cast(), airports);
    // SAFETY: A slot of the static array or the dummy constant, which no call below changes.
    let r#as = unsafe { &*spec };
    /* Make sure all aircraft end up in the first tile of the hangar. */
    let tile = airport.get_hangar_tile(airport.get_hangar_num(tile, r#as), r#as);
    (b.cost.zero)(out);
    if !flags.test(DoCommandFlag::Execute) {
        return ptr::null_mut();
    }
    crate::witness::hit(crate::witness::VT_AIRCRAFT);
    let company = CompanyID::from_base((b.shared.current_company)());
    let v_shell = (k.new_aircraft)(); // aircraft
    let u_shell = (k.new_aircraft)(); // shadow
    let v = unsafe { vehicle_ref(v_shell, c.vehicles) };
    let u = unsafe { vehicle_ref(u_shell, c.vehicles) };
    (k.aircraft_place)(v_shell, u_shell, tile.base());
    let engine = crate::vehicle::EngineRef::of(e);
    let avi = engine.aircraft_veh_info();
    v.set_spritenum(avi.image_index());
    v.set_cargo_cap(avi.passenger_capacity());
    v.set_refit_cap(0);
    u.set_refit_cap(0);
    v.set_cargo_type(engine.get_default_cargo_type());
    native_assert!(is_valid_cargo_type(v.cargo_type()));
    let mail =
        crate::cargo_registry::get_cargo_type_by_label(crate::cargo_type::CargoLabel::CT_MAIL);
    if is_valid_cargo_type(mail) {
        u.set_cargo_type(mail);
        u.set_cargo_cap(u16::from(avi.mail_capacity()));
    }
    (b.clear_name)(v_shell);
    v.set_last_station_visited(StationID::Invalid);
    v.set_last_loading_station(StationID::Invalid);
    v.set_engine_type(crate::engine_capabilities::index(r.capabilities, engine));
    let subtype = if avi.subtype() & AircraftSubTypeBits::AIR_CTOL.to_underlying() != 0 {
        AircraftSubType::AIR_AIRCRAFT.to_underlying()
    } else {
        AircraftSubType::AIR_HELICOPTER.to_underlying()
    };
    (k.aircraft_properties)(
        v_shell,
        u_shell,
        avi.acceleration(),
        crate::engine_capabilities::index(r.capabilities, engine).base(),
        subtype,
    );
    (c.vehicles.update_delta)(v);
    (c.vehicles.update_delta)(u);
    v.set_reliability(engine.reliability());
    v.set_reliability_spd_dec(engine.reliability_spd_dec());
    v.set_max_age(crate::engine_capabilities::get_life_length_in_days(
        r.capabilities,
        engine,
    ));
    let hv = crate::aircraft::Vehicle::of(v, v.index(c.vehicles.newgrf()));
    let pos = crate::airport::get_vehicle_pos_on_build(tile, crate::newgrf_airport::runtime());
    hv.set_pos(pos);
    hv.set_state(AirportMovementStates::HANGAR.to_underlying());
    hv.set_previous_pos(hv.pos());
    hv.set_targetairport(crate::map_func::World::new(b.shared).get_station_index(tile));
    // SAFETY: The new aircraft and shadow records are live.
    unsafe { crate::vehicle_base::set_next(v.0.as_ptr(), u.0.as_ptr()) };
    v.set_service_interval(b.interval_default(company, VehicleType::VEH_AIRCRAFT) as u16);
    v.set_date_of_last_service(crate::timer_game_common::economy_date());
    v.set_date_of_last_service_newgrf(crate::timer_game_common::calendar_date());
    let year = crate::timer_game_common::calendar_year();
    v.set_build_year(year);
    u.set_build_year(year);
    (c.vehicles.write_sprite_seq)(v, crate::sprites::SPR_IMG_QUERY);
    (c.vehicles.write_sprite_seq)(u, crate::sprites::SPR_IMG_QUERY);
    v.set_random_bits(b.shared.random() as u16);
    u.set_random_bits(b.shared.random() as u16);
    (k.service_flags)(
        v_shell,
        engine
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview),
        b.interval_is_percent(company),
    );
    crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v);
    // Source passes the live mail shell field, so callbacks see each optional write immediately.
    let mail_capacity = std::ptr::NonNull::new(u.cargo_cap_address());
    let capacity = crate::engine_capabilities::determine_capacity(
        r.capabilities,
        engine,
        Some(v),
        mail_capacity,
    );
    v.set_cargo_cap(capacity as u16);
    crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v);
    unsafe { crate::aircraft::update_aircraft_cache(r.aircraft, hv, true) };
    a.position(v);
    a.position(u);
    /* Aircraft with 3 vehicles (chopper)? */
    if subtype == AircraftSubType::AIR_HELICOPTER.to_underlying() {
        crate::witness::hit(crate::witness::VT_ROTOR);
        let w_shell = (k.new_aircraft)();
        let w = unsafe { vehicle_ref(w_shell, c.vehicles) };
        w.set_engine_type(v.engine_type());
        w.set_direction(crate::direction_type::Direction::DIR_N);
        w.set_owner(company);
        w.set_x_pos(v.x_pos());
        w.set_y_pos(v.y_pos());
        w.set_z_pos(v.z_pos() + crate::aircraft::ROTOR_Z_OFFSET);
        w.set_vehstatus(
            VehStates::from_element(VehState::Hidden)
                .with(VehStates::from_element(VehState::Unclickable)),
        );
        w.set_spritenum(0xFF);
        w.set_subtype(AircraftSubType::AIR_ROTOR.to_underlying());
        (c.vehicles.write_sprite_seq)(w, crate::sprites::SPR_ROTOR_STOPPED);
        w.set_random_bits(b.shared.random() as u16);
        let hw = crate::aircraft::Vehicle::of(w, w.index(c.vehicles.newgrf()));
        /* Use rotor's air.state to store the rotor animation frame */
        hw.set_state(HRS_ROTOR_STOPPED);
        (c.vehicles.update_delta)(w);
        // SAFETY: The shadow and the new rotor records are live.
        unsafe { crate::vehicle_base::set_next(u.0.as_ptr(), w.0.as_ptr()) };
        a.position(w);
    }
    v_shell
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleConstructServices" ["probe"] => Services {
        articulated, new_road, station,
        new_aircraft, aircraft_place, aircraft_properties,
        service_flags,
    };
}
