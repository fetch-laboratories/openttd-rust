/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Road vehicle and aircraft construction: original `CmdBuildRoadVehicle` and
//! `CmdBuildAircraft`. Native leaves allocate shells and store fields; Rust owns
//! the checks, RNG draws, articulated assembly, capacities, caches and chain.
#![allow(clippy::many_single_char_names)]
use super::{ERROR, articulated, build, vehicle_ref};
use crate::aircraft::{AIR_AIRCRAFT, AIR_HELICOPTER};
use crate::airport::HANGAR;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::engine_type::AIR_CTOL;
use crate::engine_type::OpenTTDEngine;
use crate::services::CommandCost;
use crate::station::Station;
use crate::table::strings::STR_ERROR_DEPOT_WRONG_DEPOT_TYPE;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleType;
use std::ptr;

const HRS_ROTOR_STOPPED: u8 = 0;

#[repr(C)]
pub struct Services {
    pub articulated: &'static articulated::Services,
    pub new_road: extern "C" fn(u32) -> *mut (),
    pub road_front: extern "C" fn(*mut (), crate::services::RoadType, u64),
    pub station: extern "C" fn(u32) -> *const Station,
    pub hangar_tile:
        extern "C" fn(*const Station, u32, *const crate::station_cmd::AirportSpec) -> u32,
    pub new_aircraft: extern "C" fn() -> *mut (),
    pub aircraft_place: extern "C" fn(*mut (), *mut (), u32),
    pub aircraft_properties: extern "C" fn(*mut (), *mut (), u8, u16, u8),
    pub rotor: extern "C" fn(*mut (), *mut (), *mut ()),
    pub mail_capacity_address: extern "C" fn(*mut ()) -> *mut u16,
    pub road_capacity: extern "C" fn(*mut (), *mut (), u16),
    pub engine_common: extern "C" fn(*mut (), u16, u16, u16),
    pub service_dates: extern "C" fn(*mut (), u16),
    pub build_stamp: extern "C" fn(*mut ()),
    pub service_flags: extern "C" fn(*mut (), bool, bool),
}
/// Arguments of `CmdBuildRoadVehicle`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoadVehicle {
    pub tile: TileIndex,
    pub e: *const OpenTTDEngine,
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
    let tile = tile.0;
    let k = s.construct;
    let a = k.articulated;
    let r = s.refit;
    let b = r.common.base;
    let e = crate::vehicle::EngineRef::of(e);
    /* Check that the vehicle can drive on the road in question */
    let rt = e.road_veh_info().roadtype();
    // `GetRoadTypeInfo(rt)->powered_roadtypes`.
    let powered_roadtypes = (b.shared.powered_roadtypes)(rt);
    if !crate::map_func::World::new(b.shared).has_tile_any_road_type(
        TileIndex(tile),
        crate::road_type::RoadTypes(powered_roadtypes),
    ) {
        (b.cost.error)(out, STR_ERROR_DEPOT_WRONG_DEPOT_TYPE.0);
        return ptr::null_mut();
    }
    (b.cost.zero)(out);
    if !flags.test(DoCommandFlag::Execute) {
        return ptr::null_mut();
    }
    crate::witness::hit(crate::witness::VT_ROAD);
    let company = CompanyID((b.shared.current_company)());
    // The native allocation clears gcache.first_engine: needs to be set before first callback.
    let v = (k.new_road)(tile);
    unsafe {
        crate::road::set_state(
            super::vehicle_ref(v, r.common.vehicles).road(),
            crate::roadveh::RVSB_IN_DEPOT,
        );
    };
    let engine = e;
    (a.set_part)(
        v,
        engine.road_veh_info().image_index(),
        engine.get_default_cargo_type().0,
        u16::from(engine.road_veh_info().capacity()),
        true,
    );
    (k.engine_common)(
        v,
        crate::engine_capabilities::index(r.capabilities, engine).0,
        engine.reliability(),
        engine.reliability_spd_dec(),
    );
    (r.common.vehicles.set_max_age)(
        unsafe { vehicle_ref(v, r.common.vehicles) },
        crate::engine_capabilities::get_life_length_in_days(r.capabilities, engine).0,
    );
    (k.service_dates)(v, b.interval_default(company, VehicleType::ROAD) as u16);
    (k.build_stamp)(v);
    (a.random_bits)(v, b.shared.random() as u16);
    (k.road_front)(v, rt, powered_roadtypes);
    (k.service_flags)(
        v,
        engine
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview),
        b.interval_is_percent(company),
    );
    unsafe { articulated::add_articulated_parts(a, v) };
    /* Call various callbacks after the whole consist has been constructed */
    (r.invalidate_chain)(
        unsafe { super::vehicle_ref(v, r.common.vehicles) }
            .0
            .as_ptr(),
    );
    let mut u = v;
    while !u.is_null() {
        let part = unsafe { super::vehicle_ref(u, r.common.vehicles) };
        let capacity = crate::engine_capabilities::determine_capacity(
            r.capabilities,
            r.vehicle_engine(part.0.as_ptr()),
            Some(part),
            None,
        );
        (k.road_capacity)(v, u, capacity as u16);
        u = unsafe { super::refit::next(r, u) };
    }
    unsafe {
        crate::road::road_veh_update_cache(r.road, vehicle_ref(v, r.common.vehicles), false);
    }
    /* Initialize cached values for realistic acceleration. */
    if r.common.base.shared.settings().roadveh_acceleration_model()
        != crate::vehicle_type::AccelerationModel::AM_ORIGINAL
    {
        crate::ground_vehicle::cargo_changed(
            r.road_ground.physics,
            unsafe { vehicle_ref(v, r.common.vehicles) }.first(),
        );
    }
    unsafe {
        a.position(v);
    }
    unsafe { articulated::check_consistency_of_articulated_vehicle(a, v) };
    v
}

/// Arguments of `CmdBuildAircraft`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildAircraft {
    pub tile: TileIndex,
    pub e: *const OpenTTDEngine,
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
    let tile = tile.0;
    let k = s.construct;
    let a = k.articulated;
    let r = s.refit;
    let c = r.common;
    let b = c.base;
    let st = (k.station)(tile);
    /* Prevent building aircraft types at places which can't handle them */
    if !crate::vehicle_func::can_engine_use_station(
        crate::engine_type::EngineID((crate::newgrf_airport::runtime().engine_id)(e)),
        st.cast(),
        crate::newgrf_airport::runtime(),
    ) {
        (b.cost.error)(out, ERROR);
        return ptr::null_mut();
    }
    let spec =
        crate::newgrf_airport::station_spec(st.cast_mut().cast(), crate::newgrf_airport::runtime());
    /* Make sure all aircraft end up in the first tile of the hangar. */
    let tile = (k.hangar_tile)(st, tile, spec);
    (b.cost.zero)(out);
    if !flags.test(DoCommandFlag::Execute) {
        return ptr::null_mut();
    }
    crate::witness::hit(crate::witness::VT_AIRCRAFT);
    let company = CompanyID((b.shared.current_company)());
    let v = (k.new_aircraft)(); // aircraft
    let u = (k.new_aircraft)(); // shadow
    (k.aircraft_place)(v, u, tile);
    let engine = crate::vehicle::EngineRef::of(e);
    (a.set_part)(
        v,
        engine.aircraft_veh_info().image_index(),
        engine.get_default_cargo_type().0,
        engine.aircraft_veh_info().passenger_capacity(),
        true,
    );
    crate::vehicle::VehicleRef::of(
        unsafe { super::vehicle_ref(u, r.common.vehicles) }
            .0
            .as_ptr(),
    )
    .set_refit_cap(0);
    let mail =
        crate::cargo_registry::get_cargo_type_by_label(crate::cargo_type::CargoLabel::CT_MAIL).0;
    if (c.valid_cargo)(mail) {
        unsafe { super::vehicle_ref(u, r.common.vehicles) }
            .set_cargo_type(r.common.vehicles, crate::cargo_type::CargoType(mail));
        crate::vehicle::VehicleRef::of(
            unsafe { super::vehicle_ref(u, r.common.vehicles) }
                .0
                .as_ptr(),
        )
        .set_cargo_cap(u16::from(engine.aircraft_veh_info().mail_capacity()));
    }
    (b.clear_name)(v);
    (k.engine_common)(
        v,
        crate::engine_capabilities::index(r.capabilities, engine).0,
        engine.reliability(),
        engine.reliability_spd_dec(),
    );
    (r.common.vehicles.set_max_age)(
        unsafe { vehicle_ref(v, r.common.vehicles) },
        crate::engine_capabilities::get_life_length_in_days(r.capabilities, engine).0,
    );
    let subtype = if engine.aircraft_veh_info().subtype() & AIR_CTOL != 0 {
        AIR_AIRCRAFT
    } else {
        AIR_HELICOPTER
    };
    (k.aircraft_properties)(
        v,
        u,
        engine.aircraft_veh_info().acceleration(),
        crate::engine_capabilities::index(r.capabilities, engine).0,
        subtype,
    );
    unsafe { c.vehicles.set_next_shell(v.cast(), u.cast()) };
    let hv = (r.aircraft_handle)(
        unsafe { super::vehicle_ref(v, r.common.vehicles) }
            .0
            .as_ptr(),
    );
    let hu = (r.aircraft_handle)(
        unsafe { super::vehicle_ref(u, r.common.vehicles) }
            .0
            .as_ptr(),
    );
    (r.common.vehicles.update_delta)(crate::vehicle::VehicleRef::of(hv.handle));
    (r.common.vehicles.update_delta)(crate::vehicle::VehicleRef::of(hu.handle));
    let pos =
        crate::airport::get_vehicle_pos_on_build(TileIndex(tile), crate::newgrf_airport::runtime());
    let target = (b.shared.station_index)(tile);
    // SAFETY: The new aircraft's sole private owner; no callback runs meanwhile.
    unsafe {
        (*hv.state).pos = pos;
        (*hv.state).state = HANGAR;
        (*hv.state).previous_pos = pos;
        (*hv.state).targetairport = target;
    }
    (k.service_dates)(v, b.interval_default(company, VehicleType::AIRCRAFT) as u16);
    (k.build_stamp)(v);
    (k.build_stamp)(u);
    (a.random_bits)(v, b.shared.random() as u16);
    (a.random_bits)(u, b.shared.random() as u16);
    (k.service_flags)(
        v,
        engine
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview),
        b.interval_is_percent(company),
    );
    (r.invalidate_chain)(
        unsafe { super::vehicle_ref(v, r.common.vehicles) }
            .0
            .as_ptr(),
    );
    // Source passes the live mail shell field, so callbacks see each optional write immediately.
    // SAFETY: The shadow's live `cargo_cap` field, written only through the `Cell` meanwhile.
    let mail_capacity = unsafe {
        (k.mail_capacity_address)(u)
            .cast::<std::cell::Cell<u16>>()
            .as_ref()
    };
    let capacity = crate::engine_capabilities::determine_capacity(
        r.capabilities,
        engine,
        Some(unsafe { super::vehicle_ref(v, r.common.vehicles) }),
        mail_capacity,
    );
    crate::vehicle::VehicleRef::of(
        unsafe { super::vehicle_ref(v, r.common.vehicles) }
            .0
            .as_ptr(),
    )
    .set_cargo_cap(capacity as u16);
    (r.invalidate_chain)(
        unsafe { super::vehicle_ref(v, r.common.vehicles) }
            .0
            .as_ptr(),
    );
    unsafe { crate::aircraft::update_aircraft_cache(r.aircraft, hv, true) };
    unsafe {
        a.position(v);
        a.position(u);
    }
    /* Aircraft with 3 vehicles (chopper)? */
    if subtype == AIR_HELICOPTER {
        crate::witness::hit(crate::witness::VT_ROTOR);
        let w = (k.new_aircraft)();
        (k.rotor)(w, v, u);
        unsafe { c.vehicles.set_next_shell(u.cast(), w.cast()) };
        (a.random_bits)(w, b.shared.random() as u16);
        let hw = (r.aircraft_handle)(
            unsafe { super::vehicle_ref(w, r.common.vehicles) }
                .0
                .as_ptr(),
        );
        // SAFETY: As above, for the new rotor's private owner.
        unsafe {
            /* Use rotor's air.state to store the rotor animation frame */
            (*hw.state).state = HRS_ROTOR_STOPPED;
            (r.common.vehicles.update_delta)(crate::vehicle::VehicleRef::of(hw.handle));
        }
        unsafe {
            a.position(w);
        }
    }
    v
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleConstructServices" ["probe"] => Services {
        articulated, new_road, road_front, station,
        hangar_tile, new_aircraft, aircraft_place, aircraft_properties,
        rotor, mail_capacity_address, road_capacity, engine_common, service_dates,
        build_stamp, service_flags,
    };
}
