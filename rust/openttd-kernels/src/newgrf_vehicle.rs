/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Vehicle invocation state and the per-shell `NewGRF` cache. Shells and evaluator stack
//! facades stay native; common Action2 evaluation is in `newgrf_spritegroup.rs`.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::struct_field_names,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::missing_safety_doc,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::bool_to_int_with_if, // Preserve native movement state branches.
    clippy::invalid_upcast_comparisons, // Signed byte narrowing is intentional.
    clippy::too_many_arguments
)]
use crate::cargo_type::{INVALID_CARGO, NUM_CARGO};
use crate::debug::debug;
use crate::engine_type::EngineID;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CBID_VEHICLE_BUILD_PROBABILITY, CBID_VEHICLE_MODIFY_PROPERTY, CallbackID,
};
use crate::newgrf_properties::PropertyID;
use crate::order_type::OrderType;
use crate::vehicle::{OpenTTDEngine, OpenTTDVehicle, VehicleRef, VehicleServices};
use crate::vehicle_base::{
    NCVV_COMPANY_INFORMATION, NCVV_CONSIST_CARGO_INFORMATION, NCVV_END,
    NCVV_POSITION_CONSIST_LENGTH, NCVV_POSITION_IN_VEHICLE, NCVV_POSITION_SAME_ID_LENGTH,
};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
type V = *mut OpenTTDVehicle;
type Group = *const c_void;
/// `BuildProbabilityType::Reversed`.
pub const BUILD_PROBABILITY_REVERSED: u8 = 0;
#[repr(C)]
#[derive(Default)]
pub struct Cache {
    position_consist_length: u32,
    position_same_id_length: u32,
    consist_cargo_information: u32,
    company_information: u32,
    position_in_vehicle: u32,
    cache_valid: u8,
}
#[cfg(test)]
impl Cache {
    /// A cache whose `cache_valid` bits are `valid`, for tests that observe an invalidation.
    pub(crate) fn with_valid(valid: u8) -> Self {
        Self {
            cache_valid: valid,
            ..Self::default()
        }
    }
    /// The cache's `cache_valid` bits.
    pub(crate) fn valid(&self) -> u8 {
        self.cache_valid
    }
}
// The first member preserves the native NewGRFCache alias and its ABI.
#[repr(C)]
#[derive(Default)]
struct VehicleCacheOwner {
    grf: Cache,
    visual_effect: u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Scope {
    v: V,
    self_type: u16,
    rotor_in_gui: bool,
}
impl Scope {
    /// `VehicleScopeResolver::SetVehicle`.
    fn set_vehicle(&mut self, v: V) {
        self.v = v;
    }
}
#[repr(C)]
pub struct State {
    self_scope: Scope,
    parent: Scope,
    relative: Scope,
    cached_relative_count: u8,
    root: Group,
}
#[repr(C)]
pub struct OrderState {
    unload: u8,
    load: u8,
    loading: bool,
}
#[repr(C)]
pub struct RandomResult {
    used: u32,
    reseed: u32,
}
#[repr(C)]
pub struct CargoInfo {
    classes: u16,
    weight: u8,
}
#[repr(C)]
pub struct Services {
    pub(crate) vehicle: &'static VehicleServices,
    pub(crate) shared: &'static crate::services::Services,
    pub(crate) cache: unsafe extern "C" fn(V) -> *mut Cache,
    pub(crate) capabilities: &'static crate::engine_capabilities::Services,
    pub(crate) cargo_classes: unsafe extern "C" fn(u8) -> u16,
    cargo_bitnum: unsafe extern "C" fn(u8) -> u8,
    livery: unsafe extern "C" fn(u16, u8, u16, V) -> *const c_void,
    company_info: unsafe extern "C" fn(u8, *const c_void) -> u32,
    pub(crate) cached_override: unsafe extern "C" fn(V) -> Group,
    write_override: unsafe extern "C" fn(V, Group),
    random_bits: unsafe extern "C" fn(V) -> u16,
    waiting: unsafe extern "C" fn(V) -> u8,
    write_random: unsafe extern "C" fn(V, u16),
    write_waiting: unsafe extern "C" fn(V, u8),
    resolve_callback: unsafe extern "C" fn(*mut State, u16, u16, u32, u32, *mut i32, usize) -> u16,
    resolve_random: unsafe extern "C" fn(*mut State, u16, u8) -> RandomResult,
    order: unsafe extern "C" fn(V) -> OrderState,
    pub(crate) cargo_owner:
        unsafe extern "C" fn(V) -> *const crate::cargo_storage::VehicleCargoList,
    engine_by_id: unsafe extern "C" fn(u16) -> *const OpenTTDEngine,
    cargo_info: unsafe extern "C" fn(u8) -> CargoInfo,
    pub(crate) build_year: unsafe extern "C" fn(V) -> i32,
    pub(crate) date_of_last_service: unsafe extern "C" fn(V) -> i32,
    last_service: unsafe extern "C" fn(V) -> i32,
    primary: unsafe extern "C" fn(V) -> bool,
    train_services: unsafe extern "C" fn() -> *const crate::train::Leaves,
    pub(crate) id: unsafe extern "C" fn(V) -> u32,
    old_order: unsafe extern "C" fn(V) -> u16,
    num_orders: unsafe extern "C" fn(V) -> u8,
    real_order: unsafe extern "C" fn(V) -> u8,
    load_ticks: unsafe extern "C" fn(V) -> u16,

    pub(crate) service_interval: unsafe extern "C" fn(V) -> u16,
    /// `Vehicle::SetServiceInterval`.
    pub(crate) set_service_interval: unsafe extern "C" fn(V, u16),

    pub(crate) cargo_type: unsafe extern "C" fn(V) -> u8,
    pub(crate) cargo_subtype: unsafe extern "C" fn(V) -> u8,
    pub(crate) age: unsafe extern "C" fn(V) -> i32,
    pub(crate) max_age: unsafe extern "C" fn(V) -> i32,
    pub(crate) unit: unsafe extern "C" fn(V) -> u16,
    pub(crate) sprite: unsafe extern "C" fn(V) -> u8,
    pub(crate) breakdowns: unsafe extern "C" fn(V) -> u8,
    pub(crate) breakdown_delay: unsafe extern "C" fn(V) -> u8,
    pub(crate) breakdown_chance: unsafe extern "C" fn(V) -> u8,
    pub(crate) reliability: unsafe extern "C" fn(V) -> u16,
    pub(crate) reliability_decay: unsafe extern "C" fn(V) -> u16,
    pub(crate) value: unsafe extern "C" fn(V) -> i64,
    profit_this: unsafe extern "C" fn(V) -> i64,
    vehicle_flags: unsafe extern "C" fn(V) -> u16,
    target_airport: unsafe extern "C" fn(V) -> *const crate::station::Station,
    moving_flags: unsafe extern "C" fn(*const c_void, u8) -> u16,
    pub(crate) roadtype: unsafe extern "C" fn(V) -> crate::services::RoadType,
    tile_roadtype:
        unsafe extern "C" fn(u32, crate::services::RoadTramType) -> crate::services::RoadType,
    rail_catenary: unsafe extern "C" fn(crate::services::RailType) -> bool,
    road_catenary: unsafe extern "C" fn(crate::services::RoadType) -> bool,
    compatible_rail:
        unsafe extern "C" fn(crate::services::RailType, crate::services::RailType) -> bool,
    powered_rail: unsafe extern "C" fn(u64, crate::services::RailType) -> bool,
    powered_single_rail:
        unsafe extern "C" fn(crate::services::RailType, crate::services::RailType) -> bool,
    badge_count: unsafe extern "C" fn(*const c_void) -> usize,
    badge_at: unsafe extern "C" fn(*const c_void, u32) -> u32,
    pub(crate) rail_badge:
        unsafe extern "C" fn(crate::services::RailType) -> crate::newgrf_specs::BadgeSpan,
    pub(crate) road_badge:
        unsafe extern "C" fn(crate::services::RoadType) -> crate::newgrf_specs::BadgeSpan,
    aircraft_leaves: unsafe extern "C" fn() -> *const crate::aircraft::Leaves,
    ground: unsafe extern "C" fn() -> *const crate::ground_vehicle::Services,
    cargo_services: unsafe extern "C" fn() -> *const crate::cargo_storage::Services,
}

impl Services {
    /// `CargoStorageServices()`: the packet pool and payment table of `Vehicle::cargo`.
    pub(crate) fn storage(&self) -> &crate::cargo_storage::Services {
        // SAFETY: The binding returns the immutable process-lifetime storage table.
        unsafe { &*(self.cargo_services)() }
    }
    /// `Engine::Get(id)`, through the resolver's `RustEngineByID` binding.
    pub(crate) fn engine(&self, id: EngineID) -> crate::vehicle::EngineRef {
        // SAFETY: The binding is `RustEngineByID`, which asserts the ID in the native engine
        // pool and returns its live engine.
        crate::vehicle::EngineRef::of(unsafe { (self.engine_by_id)(id.0) })
    }
}

/// `GetVehicleProperty` returns the callback's result when callback 0x36 answers and the
/// fallback when it fails. The properties and fallbacks are those the aircraft and road
/// boundary fixtures supply, which those fixtures no longer see: the callback service is not
/// given the fallback.
#[cfg(test)]
mod property_tests {
    use super::{Services, State, TEST_TABLE, V, get_vehicle_property};
    use crate::engine_type::OpenTTDEngine;
    use crate::newgrf_callbacks::{CALLBACK_FAILED, CBID_VEHICLE_MODIFY_PROPERTY};
    use crate::newgrf_properties::PropertyID;
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::VehicleType;
    use std::cell::Cell;

    thread_local! {
        static ENGINE: Cell<*const OpenTTDEngine> = const { Cell::new(std::ptr::null()) };
        /// The callback's answer, and the property it was last asked for.
        static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
        static ASKED: Cell<Option<(u16, u32)>> = const { Cell::new(None) };
    }
    unsafe extern "C" fn engine_by_id(_: u16) -> *const OpenTTDEngine {
        ENGINE.get()
    }
    unsafe extern "C" fn cargo_type(_: V) -> u8 {
        0
    }
    unsafe extern "C" fn resolve_callback(
        _: *mut State,
        _: u16,
        callback: u16,
        param1: u32,
        _: u32,
        _: *mut i32,
        _: usize,
    ) -> u16 {
        ASKED.set(Some((callback, param1)));
        ANSWER.get()
    }

    #[test]
    fn get_vehicle_property_returns_the_fallback_when_the_callback_fails() {
        let s = Services {
            resolve_callback,
            engine_by_id,
            cargo_type,
            ..TEST_TABLE
        };
        let engine = crate::engine::openttd_rust_engine_new();
        ENGINE.set(engine);
        let record = crate::vehicle_base::openttd_rust_vehicle_record_new(
            std::ptr::null_mut(),
            VehicleType::VEH_AIRCRAFT,
        );
        // SAFETY: The test's fresh record is its own first part.
        unsafe { (*record).first = record };
        let v = VehicleRef::of(record);
        for (property, fallback) in [
            (PropertyID::PROP_AIRCRAFT_SPEED, 0),
            (PropertyID::PROP_AIRCRAFT_CARGO_AGE_PERIOD, 71),
            (PropertyID::PROP_AIRCRAFT_RANGE, 41),
            (PropertyID::PROP_ROADVEH_CARGO_AGE_PERIOD, 0),
            (PropertyID::PROP_ROADVEH_RUNNING_COST_FACTOR, 3),
        ] {
            ANSWER.set(CALLBACK_FAILED);
            assert_eq!(get_vehicle_property(&s, v, property, fallback), fallback);
            assert_eq!(
                ASKED.get(),
                Some((CBID_VEHICLE_MODIFY_PROPERTY.0, u32::from(property.0)))
            );
            ANSWER.set(200);
            assert_eq!(get_vehicle_property(&s, v, property, fallback), 200);
        }
        // SAFETY: The test's owners, deleted once.
        unsafe {
            crate::vehicle_base::openttd_rust_vehicle_record_delete(record);
            crate::engine::openttd_rust_engine_destroy(engine);
        }
    }
}

/// `TEST_TABLE` answering engine property callbacks: `engine_by_id` names the engine and
/// `resolve_callback` answers, for tests outside this module.
#[cfg(test)]
pub(crate) const fn test_table_with_callback(
    engine_by_id: unsafe extern "C" fn(u16) -> *const OpenTTDEngine,
    resolve_callback: unsafe extern "C" fn(*mut State, u16, u16, u32, u32, *mut i32, usize) -> u16,
) -> Services {
    Services {
        resolve_callback,
        engine_by_id,
        ..TEST_TABLE
    }
}

/// Builders over a test table, for tests outside this module, which cannot name its private
/// fields.
#[cfg(test)]
macro_rules! test_leaves {
    ($($(#[$doc:meta])* $with:ident: $field:ident: $ty:ty;)*) => {
        impl Services {
            $(
                $(#[$doc])*
                pub(crate) const fn $with(self, $field: $ty) -> Self {
                    Self { $field, ..self }
                }
            )*
        }
    };
}
#[cfg(test)]
test_leaves! {
    with_age: age: unsafe extern "C" fn(V) -> i32;
    with_cache: cache: unsafe extern "C" fn(V) -> *mut Cache;
    with_capabilities: capabilities: &'static crate::engine_capabilities::Services;
    with_cargo_owner: cargo_owner: unsafe extern "C" fn(V) -> *const crate::cargo_storage::VehicleCargoList;
    with_cargo_services: cargo_services: unsafe extern "C" fn() -> *const crate::cargo_storage::Services;
    with_cargo_type: cargo_type: unsafe extern "C" fn(V) -> u8;
    with_engine_by_id: engine_by_id: unsafe extern "C" fn(u16) -> *const OpenTTDEngine;
    with_id: id: unsafe extern "C" fn(V) -> u32;
    with_resolve_callback: resolve_callback:
        unsafe extern "C" fn(*mut State, u16, u16, u32, u32, *mut i32, usize) -> u16;
    with_shared: shared: &'static crate::services::Services;
    /// `VehicleScopeResolver`'s store of the waiting random triggers.
    with_write_waiting: write_waiting: unsafe extern "C" fn(V, u8);
}
#[cfg(test)]
impl Services {
    /// This table with a randomisation that reads no waiting trigger, no random bits and no
    /// reseed, and stores no random bits.
    pub(crate) const fn with_inert_randomisation(self) -> Self {
        unsafe extern "C" fn waiting(_: V) -> u8 {
            0
        }
        unsafe extern "C" fn resolve_random(_: *mut State, _: u16, _: u8) -> RandomResult {
            RandomResult { used: 0, reseed: 0 }
        }
        unsafe extern "C" fn random_bits(_: V) -> u16 {
            0
        }
        unsafe extern "C" fn write_random(_: V, _: u16) {}
        Self {
            random_bits,
            waiting,
            write_random,
            resolve_random,
            ..self
        }
    }
}

/// `TEST_TABLE` with the vehicle member readers `id` (`v->index`), `cargo_type`,
/// `cargo_subtype` and `cargo_owner` (`v->cargo`), for tests outside this module.
#[cfg(test)]
pub(crate) const fn test_table_with_members(
    id: unsafe extern "C" fn(V) -> u32,
    cargo_type: unsafe extern "C" fn(V) -> u8,
    cargo_subtype: unsafe extern "C" fn(V) -> u8,
    cargo_owner: unsafe extern "C" fn(V) -> *const crate::cargo_storage::VehicleCargoList,
) -> Services {
    Services {
        cargo_owner,
        id,
        cargo_type,
        cargo_subtype,
        ..TEST_TABLE
    }
}

/// `table` answering engine property callbacks: `engine_by_id` names the engine and
/// `resolve_callback` answers, for tests outside this module.
#[cfg(test)]
pub(crate) const fn test_table_answering(
    table: &Services,
    engine_by_id: unsafe extern "C" fn(u16) -> *const OpenTTDEngine,
    resolve_callback: unsafe extern "C" fn(*mut State, u16, u16, u32, u32, *mut i32, usize) -> u16,
) -> Services {
    Services {
        resolve_callback,
        engine_by_id,
        ..*table
    }
}

/// Test-only table with every leaf unreachable; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services {
    vehicle: &crate::test_tables::VEHICLE,
    shared: &crate::test_tables::SHARED,
    cache: crate::test_tables::unreachable1,
    capabilities: &crate::engine_capabilities::TEST_TABLE,
    cargo_classes: crate::test_tables::unreachable1,
    cargo_bitnum: crate::test_tables::unreachable1,
    livery: crate::test_tables::unreachable4,
    company_info: crate::test_tables::unreachable2,
    cached_override: crate::test_tables::unreachable1,
    write_override: crate::test_tables::unreachable2,
    random_bits: crate::test_tables::unreachable1,
    waiting: crate::test_tables::unreachable1,
    write_random: crate::test_tables::unreachable2,
    write_waiting: crate::test_tables::unreachable2,
    resolve_callback: crate::test_tables::unreachable7,
    resolve_random: crate::test_tables::unreachable3,
    order: crate::test_tables::unreachable1,
    cargo_owner: crate::test_tables::unreachable1,
    engine_by_id: crate::test_tables::unreachable1,
    cargo_info: crate::test_tables::unreachable1,
    build_year: crate::test_tables::unreachable1,
    date_of_last_service: crate::test_tables::unreachable1,
    last_service: crate::test_tables::unreachable1,
    primary: crate::test_tables::unreachable1,
    train_services: crate::test_tables::unreachable0,
    id: crate::test_tables::unreachable1,
    old_order: crate::test_tables::unreachable1,
    num_orders: crate::test_tables::unreachable1,
    real_order: crate::test_tables::unreachable1,
    load_ticks: crate::test_tables::unreachable1,

    service_interval: crate::test_tables::unreachable1,
    set_service_interval: crate::test_tables::unreachable2,

    cargo_type: crate::test_tables::unreachable1,
    cargo_subtype: crate::test_tables::unreachable1,
    age: crate::test_tables::unreachable1,
    max_age: crate::test_tables::unreachable1,
    unit: crate::test_tables::unreachable1,
    sprite: crate::test_tables::unreachable1,
    breakdowns: crate::test_tables::unreachable1,
    breakdown_delay: crate::test_tables::unreachable1,
    breakdown_chance: crate::test_tables::unreachable1,
    reliability: crate::test_tables::unreachable1,
    reliability_decay: crate::test_tables::unreachable1,
    value: crate::test_tables::unreachable1,
    profit_this: crate::test_tables::unreachable1,
    vehicle_flags: crate::test_tables::unreachable1,
    target_airport: crate::test_tables::unreachable1,
    moving_flags: crate::test_tables::unreachable2,
    roadtype: crate::test_tables::unreachable1,
    tile_roadtype: crate::test_tables::unreachable2,
    rail_catenary: crate::test_tables::unreachable1,
    road_catenary: crate::test_tables::unreachable1,
    compatible_rail: crate::test_tables::unreachable2,
    powered_rail: crate::test_tables::unreachable2,
    powered_single_rail: crate::test_tables::unreachable2,
    badge_count: crate::test_tables::unreachable1,
    badge_at: crate::test_tables::unreachable2,
    rail_badge: crate::test_tables::unreachable1,
    road_badge: crate::test_tables::unreachable1,
    aircraft_leaves: crate::test_tables::unreachable0,
    ground: crate::test_tables::unreachable0,
    cargo_services: crate::test_tables::unreachable0,
};
fn handle(v: V) -> VehicleRef {
    VehicleRef(std::ptr::NonNull::new(v).unwrap())
}
fn next(v: V) -> V {
    (handle(v)).next().map_or(null_mut(), |v| v.0.as_ptr())
}
fn engine(v: V) -> u16 {
    handle(v).engine_type_raw()
}
fn ground(v: V) -> bool {
    crate::vehicle_base::is_ground_vehicle(handle(v).vehicle_type())
}
// SAFETY throughout: the game-state mutex serializes shell/cache access. The
// caller retains live shells and immutable services. Raw cache reads/writes are
// short operations, ending before any native callback or evaluator entry.
unsafe fn livery(s: &Services, id: u16, v: V) -> *const c_void {
    unsafe {
        if v.is_null() {
            let company = (s.shared.current_company)();
            if !(s.shared.company_valid)(company) {
                return null();
            }
            (s.livery)(id, company, crate::engine_type::INVALID_ENGINE, v)
        } else {
            let first_engine = if ground(v) {
                first_engine(v)
            } else {
                crate::engine_type::INVALID_ENGINE
            };
            (s.livery)(engine(v), handle(v).owner_raw(), first_engine, v)
        }
    }
}
/// `GroundVehicleCache::first_engine` of a live ground record.
fn first_engine(v: V) -> u16 {
    crate::raw_field::read_field!(
        crate::vehicle::VehicleRef::of(v).ground_cache(),
        first_engine
    )
}
unsafe fn position(v: V, consecutive: bool) -> u32 {
    {
        let mut before = 0u8;
        let mut after = 0u8;
        let mut u = crate::vehicle::VehicleRef::of(v).first().0.as_ptr();
        while u != v {
            before = before.wrapping_add(1);
            if consecutive && engine(u) != engine(v) {
                before = 0;
            }
            u = next(u);
        }
        while !next(u).is_null() && (!consecutive || engine(next(u)) == engine(v)) {
            after = after.wrapping_add(1);
            u = next(u);
        }
        u32::from(before)
            | u32::from(after) << 8
            | (u32::from(before) + u32::from(after) + u32::from(consecutive)) << 16
    }
}
fn first_max(values: &[u8]) -> u8 {
    let mut best = 0;
    for i in 1..values.len() {
        if values[i] > values[best] {
            best = i;
        }
    }
    if values[best] == 0 {
        u8::MAX
    } else {
        best as u8
    }
}
unsafe fn cached_variable(s: &Services, v: V, variable: u8, grf: *const c_void) -> u32 {
    unsafe {
        let (bit, field) = match variable {
            0x40 => (NCVV_POSITION_CONSIST_LENGTH, 0),
            0x41 => (NCVV_POSITION_SAME_ID_LENGTH, 1),
            0x42 => (NCVV_CONSIST_CARGO_INFORMATION, 2),
            0x43 => (NCVV_COMPANY_INFORMATION, 3),
            0x4d => (NCVV_POSITION_IN_VEHICLE, 4),
            _ => unreachable!(),
        };
        let cache = (s.cache)(v);
        if !crate::bitmath_func::has_bit((*cache).cache_valid, bit) {
            let value = match variable {
                0x40 | 0x41 => position(v, variable == 0x41),
                0x42 => {
                    let mut cargoes = [0u8; NUM_CARGO as usize];
                    let mut classes = 0u8;
                    let mut user_data = 0u8;
                    let mut u = v;
                    while !u.is_null() {
                        if handle(v).vehicle_type_raw() == 0 {
                            user_data |= crate::train::Handle::from_vehicle(
                                crate::vehicle::VehicleRef::of(u),
                            )
                            .user_def_data();
                        }
                        if crate::engine_capabilities::openttd_rust_engine_can_carry_abi(
                            s.capabilities,
                            (s.vehicle.engine)(handle(u)).0.as_ptr(),
                        ) != 0
                        {
                            let cargo_type = (s.cargo_type)(u);
                            classes |= (s.cargo_classes)(cargo_type) as u8;
                            cargoes[cargo_type as usize] =
                                cargoes[cargo_type as usize].wrapping_add(1);
                        }
                        u = next(u);
                    }
                    let cargo = first_max(&cargoes);
                    let mut subtypes = [0u8; 256];
                    u = v;
                    while !u.is_null() {
                        let cargo_type = (s.cargo_type)(u);
                        if cargo_type == cargo
                            && (crate::engine_capabilities::openttd_rust_engine_can_carry_abi(
                                s.capabilities,
                                (s.vehicle.engine)(handle(u)).0.as_ptr(),
                            ) != 0)
                        {
                            let subtype = usize::from((s.cargo_subtype)(u));
                            subtypes[subtype] = subtypes[subtype].wrapping_add(1);
                        }
                        u = next(u);
                    }
                    u32::from(classes)
                        | u32::from(cargo) << 8
                        | u32::from(first_max(&subtypes)) << 16
                        | u32::from(user_data) << 24
                }
                0x43 => (s.company_info)(handle(v).owner_raw(), livery(s, engine(v), v)),
                0x4d => {
                    let mut before = 0u8;
                    let mut after = 0u8;
                    let mut u = v;
                    while crate::vehicle::VehicleRef::of(u).is_articulated_part() {
                        before = before.wrapping_add(1);
                        u = crate::vehicle::VehicleRef::of(u)
                            .previous()
                            .map_or(std::ptr::null_mut(), |v| v.0.as_ptr());
                    }
                    u = v;
                    while crate::vehicle::VehicleRef::of(u).has_articulated_part() {
                        after = after.wrapping_add(1);
                        u = next(u);
                    }
                    u32::from(before) | u32::from(after) << 8
                }
                _ => unreachable!(),
            };
            // Each field is accessed separately; cache is never borrowed across a service.
            match field {
                0 => (*cache).position_consist_length = value,
                1 => (*cache).position_same_id_length = value,
                2 => (*cache).consist_cargo_information = value,
                3 => (*cache).company_information = value,
                _ => (*cache).position_in_vehicle = value,
            }
            let mut valid = u32::from((*cache).cache_valid);
            crate::bitmath_func::set_bit(&mut valid, bit);
            (*cache).cache_valid = valid as u8;
        }
        let value = match field {
            0 => (*cache).position_consist_length,
            1 => (*cache).position_same_id_length,
            2 => (*cache).consist_cargo_information,
            3 => (*cache).company_information,
            _ => (*cache).position_in_vehicle,
        };
        if variable != 0x42 {
            return value;
        }
        let cargo = (value >> 8) as u8;
        let bitnum = if cargo == INVALID_CARGO {
            255
        } else if grf.is_null() || (s.shared.grf_file_version)(grf) < 8 {
            (s.cargo_bitnum)(cargo)
        } else {
            (s.shared.grf_cargo_map)(grf, cargo)
        };
        (value & 0xffff_00ff) | u32::from(bitnum) << 8
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_grf_cache_new() -> *mut Cache {
    Box::into_raw(Box::<VehicleCacheOwner>::default()).cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_visual_cache(cache: *mut Cache) -> *mut u8 {
    unsafe { &raw mut (*cache.cast::<VehicleCacheOwner>()).visual_effect }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_grf_cache_delete(cache: *mut Cache) {
    unsafe {
        drop(Box::from_raw(cache.cast::<VehicleCacheOwner>()));
    }
}
/// `Vehicle::InvalidateNewGRFCache`: invalidates cached `NewGRF` variables.
///
/// # Safety
/// `v` is a live serialized record.
pub(crate) unsafe fn invalidate_newgrf_cache(s: &Services, v: VehicleRef) {
    // SAFETY: As this function's contract; the cache belongs to `v`.
    unsafe { (*(s.cache)(v.0.as_ptr())).cache_valid = 0 };
}
/// `Vehicle::InvalidateNewGRFCacheOfChain`: invalidates cached `NewGRF` variables of all
/// vehicles in the chain (after the current vehicle).
///
/// # Safety
/// `v` and its chain are live serialized records.
pub(crate) unsafe fn invalidate_newgrf_cache_of_chain(s: &Services, v: VehicleRef) {
    let mut u = Some(v);
    while let Some(part) = u {
        // SAFETY: As this function's contract.
        unsafe { invalidate_newgrf_cache(s, part) };
        u = part.next();
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_grf_invalidate(s: &Services, v: V, chain: bool) {
    // SAFETY: The native `this` is a live serialized record.
    unsafe {
        if chain {
            invalidate_newgrf_cache_of_chain(s, handle(v));
        } else {
            invalidate_newgrf_cache(s, handle(v));
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_grf_fill(s: &Services, v: V) {
    unsafe {
        for (bit, variable) in [0x40, 0x41, 0x42, 0x43, 0x4d].into_iter().enumerate() {
            if (*(s.cache)(v)).cache_valid & (1 << bit) == 0 {
                cached_variable(s, v, variable, null());
            }
        }
        crate::movement::native_assert(
            s.shared,
            (*(s.cache)(v)).cache_valid == (1 << NCVV_END) - 1,
        );
    }
}
/// `UsesWagonOverride` (`newgrf_engine.cpp`): check if a wagon is currently using a wagon
/// override.
pub(crate) fn uses_wagon_override(s: &Services, v: VehicleRef) -> bool {
    crate::services_assert::assert_with(|| {
        v.vehicle_type() == crate::vehicle_type::VehicleType::VEH_TRAIN
    });
    // SAFETY: A live record and the immutable binding; one field read.
    !unsafe { (s.cached_override)(v.0.as_ptr()) }.is_null()
}
unsafe fn wagon_override(s: &Services, id: u16, cargo: u8, overriding: u16) -> Group {
    let engine = unsafe { (s.engine_by_id)(id) };
    crate::engine::bindings::get_wagon_override_sprite_set(
        crate::vehicle::EngineRef::of(engine),
        crate::cargo_type::CargoType(cargo),
        crate::engine_type::EngineID(overriding),
    )
    .cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_wagon_override(
    s: &Services,
    id: u16,
    cargo: u8,
    overriding: u16,
) -> Group {
    unsafe { wagon_override(s, id, cargo, overriding) }
}
unsafe fn init(s: &Services, id: u16, v: V, wagon: u8, rotor: bool) -> State {
    unsafe {
        let scope = Scope {
            v,
            self_type: id,
            rotor_in_gui: rotor,
        };
        let mut state = State {
            self_scope: scope,
            parent: Scope {
                v: if v.is_null() {
                    v
                } else {
                    crate::vehicle::VehicleRef::of(v).first().0.as_ptr()
                },
                ..scope
            },
            relative: scope,
            cached_relative_count: 0,
            root: null(),
        };
        if wagon == 3 {
            state.root = wagon_override(s, id, crate::newgrf_commons::SG_DEFAULT, id);
        } else {
            if wagon != 0 && !v.is_null() && ground(v) {
                crate::movement::native_assert(s.shared, engine(v) == id);
                state.root = if wagon == 2 && handle(v).vehicle_type_raw() == 0 {
                    (s.cached_override)(v)
                } else {
                    wagon_override(s, engine(v), (s.cargo_type)(v), first_engine(v))
                };
            }
            if state.root.is_null() {
                use crate::newgrf_commons::CargoGRFFileProps;
                let cargo = if v.is_null() {
                    CargoGRFFileProps::SG_PURCHASE
                } else {
                    crate::cargo_type::CargoType((s.cargo_type)(v))
                };
                state.root = crate::newgrf_commons::get_first_sprite_group_of(
                    [cargo, CargoGRFFileProps::SG_DEFAULT],
                    |cargo| {
                        crate::vehicle::EngineRef::of((s.engine_by_id)(id))
                            .grf_prop()
                            .get_sprite_group(cargo)
                            .cast()
                    },
                );
            }
        }
        state
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_resolver_init(
    s: &Services,
    state: *mut State,
    id: u16,
    v: V,
    wagon: u8,
    rotor: bool,
) {
    unsafe {
        state.write(init(s, id, v, wagon, rotor));
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_scope_set(scope: *mut Scope, v: V) {
    unsafe {
        (*scope).set_vehicle(v);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_scope_random(
    s: &Services,
    scope: *const Scope,
    triggers: bool,
) -> u32 {
    unsafe { scope_random(s, scope, triggers) }
}
/// `VehicleScopeResolver::GetRandomBits`, or `GetRandomTriggers` for `triggers`.
///
/// # Safety
/// `scope` is the evaluating object's live scope.
pub(crate) unsafe fn scope_random(s: &Services, scope: *const Scope, triggers: bool) -> u32 {
    unsafe {
        let v = (*scope).v;
        if v.is_null() {
            return 0;
        }
        if triggers {
            u32::from((s.waiting)(v))
        } else {
            u32::from((s.random_bits)(v))
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_resolver_scope(
    s: &Services,
    state: *mut State,
    _ro: *const c_void,
    scope: u8,
    relative: u8,
) -> u8 {
    unsafe {
        get_scope(
            s,
            state,
            crate::newgrf_spritegroup::VarSpriteGroupScope(scope),
            relative,
        )
        .0
    }
}
/// `VehicleResolverObject::GetScope`: the scope it returns, after it updates the relative
/// scope.
///
/// # Safety
/// `state` is the evaluating object's live state.
pub(crate) unsafe fn get_scope(
    _s: &Services,
    state: *mut State,
    scope: crate::newgrf_spritegroup::VarSpriteGroupScope,
    relative: u8,
) -> crate::newgrf_spritegroup::VarSpriteGroupScope {
    unsafe {
        if scope != crate::newgrf_spritegroup::VarSpriteGroupScope::VSG_SCOPE_RELATIVE {
            return scope;
        }
        let self_v = (*state).self_scope.v;
        let mut count = i32::from(relative & 15);
        if !self_v.is_null() && (relative != (*state).cached_relative_count || count == 0) {
            // Note: This caching only works as long as the VSG_SCOPE_RELATIVE cannot be used in
            // VarAct2 with procedure calls.
            if count == 0 {
                count = crate::newgrf_spritegroup::get_register(0x100);
            }
            let v = match relative >> 6 {
                // count back (away from the engine), starting at this vehicle
                0 => self_v,
                // count forward (toward the engine), starting at this vehicle
                1 => {
                    count = count.wrapping_neg();
                    self_v
                }
                // count back, starting at the engine
                2 => (*state).parent.v,
                // count back, starting at the first vehicle in this chain of vehicles with the
                // same ID, as for vehicle variable 41
                _ => {
                    let mut first: V = null_mut();
                    let mut u = crate::vehicle::VehicleRef::of(self_v).first().0.as_ptr();
                    while u != self_v {
                        if engine(u) != engine(self_v) {
                            first = null_mut();
                        } else if first.is_null() {
                            first = u;
                        }
                        u = next(u);
                    }
                    if first.is_null() { self_v } else { first }
                }
            };
            // Original initializes cached_relative_count but never updates it.
            let relative_v = crate::vehicle::VehicleRef::move_by(v, count);
            (*state).relative.set_vehicle(relative_v);
        }
        scope
    }
}
/// `VehicleResolverObject::ResolveReal`.
///
/// # Safety
/// `state` is the evaluating object's live state and `group` a live `RealSpriteGroup`.
pub(crate) unsafe fn resolve_real(
    s: &Services,
    common: &crate::newgrf_spritegroup::Services,
    state: *const State,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) -> *const crate::newgrf_spritegroup::SpriteGroup {
    use crate::newgrf_spritegroup::{loaded, loading};
    unsafe {
        let v = (*state).self_scope.v;
        if v.is_null() {
            let loading = loading(common, group);
            if loading.len != 0 {
                return *loading.data;
            }
            let loaded = loaded(common, group);
            if loaded.len != 0 {
                return *loaded.data;
            }
            return null();
        }
        let order = (s.order)(crate::vehicle::VehicleRef::of(v).first().0.as_ptr());
        let not_loading = order.unload == crate::order_type::OUFB_NO_UNLOAD
            && order.load == crate::order_type::OLFB_NO_LOAD;
        let in_motion = !order.loading || not_loading;
        let groups = if in_motion {
            loaded(common, group)
        } else {
            loading(common, group)
        };
        let totalsets = groups.len as u32;
        if totalsets == 0 {
            return null();
        }
        let cargo = (*(s.cargo_owner)(v)).stored_count();
        let set = cargo.wrapping_mul(totalsets)
            / u32::from(crate::vehicle::VehicleRef::of(v).cargo_cap().max(1));
        *groups.data.add(set.min(totalsets - 1) as usize)
    }
}
/// `VehicleResolverObject::WO_NONE`: no wagon override.
const WO_NONE: u8 = 0;
/// `VehicleResolverObject::WO_UNCACHED`: the uncached wagon override.
const WO_UNCACHED: u8 = 1;

/// The arguments of `GetVehicleCallback` and `GetVehicleCallbackParent`.
pub(crate) struct VehicleCallback<'a> {
    /// The callback to evaluate.
    pub callback: CallbackID,
    /// First parameter of the callback.
    pub param1: u32,
    /// Second parameter of the callback.
    pub param2: u32,
    /// Engine type of the vehicle to evaluate the callback for.
    pub engine: EngineID,
    /// The vehicle to evaluate the callback for, or `None` if it doesn't exist yet.
    pub v: Option<VehicleRef>,
    /// `GetVehicleCallbackParent`'s vehicle for the parent scope.
    pub parent: Option<V>,
    /// Additional result values from registers 100+, written only where the callback
    /// result sets them.
    pub regs100: &'a mut [std::mem::MaybeUninit<i32>],
}

/// `GetVehicleCallback`, or `GetVehicleCallbackParent` where `parent` is given: evaluate a
/// newgrf callback for vehicles. Returns the value the callback returned, or
/// `CALLBACK_FAILED` if it failed.
pub(crate) fn resolve_vehicle_callback(s: &Services, args: VehicleCallback<'_>) -> u16 {
    let VehicleCallback {
        callback,
        param1,
        param2,
        engine,
        v,
        parent,
        regs100,
    } = args;
    let v = v.map_or(null_mut(), |v| v.0.as_ptr());
    let wagon = if parent.is_some() {
        WO_NONE
    } else {
        WO_UNCACHED
    };
    // SAFETY: A handle names a live record of the serialized game state, and a parent is
    // the caller's live vehicle.
    unsafe {
        let mut state = init(s, engine.0, v, wagon, false);
        if let Some(parent) = parent {
            state.parent.set_vehicle(parent);
        }
        // No Rust reference into state is retained while generic Action2 reenters.
        (s.resolve_callback)(
            &raw mut state,
            engine.0,
            callback.0,
            param1,
            param2,
            regs100.as_mut_ptr().cast::<i32>(),
            regs100.len(),
        )
    }
}

/// `GetVehicleCallback(callback, param1, param2, engine, v)` with no register output.
pub(crate) fn get_vehicle_callback(
    s: &Services,
    callback: CallbackID,
    param1: u32,
    param2: u32,
    engine: EngineID,
    v: Option<VehicleRef>,
) -> u16 {
    resolve_vehicle_callback(
        s,
        VehicleCallback {
            callback,
            param1,
            param2,
            engine,
            v,
            parent: None,
            regs100: &mut [],
        },
    )
}

/// The export of [`resolve_vehicle_callback`]; `regs` and `count` give the register output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_callback(
    s: &Services,
    callback: u16,
    p1: u32,
    p2: u32,
    id: u16,
    v: V,
    parent: V,
    override_parent: bool,
    regs: *mut i32,
    count: usize,
) -> u16 {
    let regs100: &mut [std::mem::MaybeUninit<i32>] = if regs.is_null() {
        &mut []
    } else {
        // SAFETY: The caller's span of `count` registers, live for the call; the slice
        // claims no initialisation.
        unsafe { std::slice::from_raw_parts_mut(regs.cast(), count) }
    };
    resolve_vehicle_callback(
        s,
        VehicleCallback {
            callback: CallbackID(callback),
            param1: p1,
            param2: p2,
            engine: EngineID(id),
            v: std::ptr::NonNull::new(v).map(VehicleRef),
            parent: override_parent.then_some(parent),
            regs100,
        },
    )
}
/// `GetEngineProperty`: callback 0x36 for `property` of `engine`, or `orig_value` if the
/// callback fails. `v` is `None` for an engine without a vehicle.
pub(crate) fn get_engine_property(
    s: &Services,
    engine: EngineID,
    property: PropertyID,
    orig_value: i32,
    v: Option<VehicleRef>,
    is_signed: bool,
) -> i32 {
    let callback = get_vehicle_callback(
        s,
        CBID_VEHICLE_MODIFY_PROPERTY,
        u32::from(property.0),
        0,
        engine,
        v,
    );
    if callback != CALLBACK_FAILED {
        if is_signed {
            /* Sign extend 15 bit integer */
            return i32::from((callback << 1) as i16) / 2;
        }
        return i32::from(callback);
    }

    orig_value
}
/// `GetVehicleProperty(v, property, orig_value)`, the unsigned form.
pub(crate) fn get_vehicle_property(
    s: &Services,
    v: VehicleRef,
    property: PropertyID,
    orig_value: i32,
) -> i32 {
    get_engine_property(s, v.engine_type(), property, orig_value, Some(v), false)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_property(
    s: &Services,
    id: u16,
    property: u8,
    fallback: i32,
    v: V,
    signed: bool,
) -> i32 {
    let v = std::ptr::NonNull::new(v).map(VehicleRef);
    get_engine_property(s, EngineID(id), PropertyID(property), fallback, v, signed)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_build_probability(
    s: &Services,
    v: V,
    id: u16,
    kind: u8,
) -> i8 {
    let result = get_vehicle_callback(
        s,
        CBID_VEHICLE_BUILD_PROBABILITY,
        u32::from(kind),
        0,
        EngineID(id),
        std::ptr::NonNull::new(v).map(VehicleRef),
    );
    if result == CALLBACK_FAILED {
        -1
    } else {
        i8::from(u32::from(result) + s.shared.random_range(100) >= 100)
    }
}
unsafe fn randomise(s: &Services, v: V, trigger: u8, base: u16, first: bool) {
    unsafe {
        crate::movement::native_assert(s.shared, !v.is_null());
        let mut state = init(s, engine(v), v, 2, false);
        let waiting = (s.waiting)(v) | (1 << trigger);
        (s.write_waiting)(v, waiting);
        let result = (s.resolve_random)(&raw mut state, engine(v), waiting);
        (s.write_waiting)(v, (s.waiting)(v) & !(result.used as u8));
        let random = s.shared.random() as u16; // Draw even if reseed is zero.
        let bits = (s.random_bits)(v);
        (s.write_random)(
            v,
            (bits & !(result.reseed as u16))
                | ((if first { random } else { base }) & result.reseed as u16),
        );
        match trigger {
            0 => {
                crate::movement::native_assert(s.shared, first);
                randomise(
                    s,
                    crate::vehicle::VehicleRef::of(v).first().0.as_ptr(),
                    Trigger::AnyNewCargo.0,
                    random,
                    false,
                );
            }
            1 => {
                let u = next(v);
                if !u.is_null() {
                    randomise(s, u, trigger, 0, true);
                }
            }
            2 => {
                let u = next(v);
                if !u.is_null() {
                    randomise(s, u, trigger, if first { random } else { base }, false);
                }
            }
            3 => {
                crate::movement::native_assert(s.shared, !first);
                let u = next(v);
                if !u.is_null() {
                    randomise(s, u, trigger, base, false);
                }
            }
            _ => {}
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_randomise(s: &Services, v: V, trigger: u8) {
    unsafe {
        invalidate_newgrf_cache_of_chain(s, handle(v));
        randomise(s, v, trigger, 0, true);
        invalidate_newgrf_cache_of_chain(s, handle(v));
    }
}
// Named source compatibility helpers. Opaque shells remain native; these helpers
// read only scalars at the original branches and never retain owner references.
unsafe fn current_max_speed(s: &Services, v: V, kind: u8) -> i32 {
    unsafe {
        match kind {
            0 => crate::train::get_current_max_speed(
                &*(s.train_services)(),
                s.shared,
                crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v)),
            ),
            1 => crate::road::current_max_speed(s.shared, handle(v)),
            2 => crate::ship_control::get_current_max_speed(handle(v)),
            3 => crate::aircraft::speed_old_units(u32::from((handle(v)).cached_max_speed())) as i32,
            _ => 0,
        }
    }
}
unsafe fn old_subtype(s: &Services, v: V, kind: u8) -> u32 {
    match kind {
        0 => {
            let subtype = handle(v).subtype();
            if crate::ground_vehicle::is_engine(subtype) {
                0
            } else if crate::ground_vehicle::is_free_wagon(subtype) {
                4
            } else {
                2
            }
        }
        1 | 2 => 0,
        3 | 5 => u32::from(handle(v).subtype()),
        4 => u32::from(handle(v).subtype()) << 1,
        _ => {
            crate::movement::native_assert(s.shared, false);
            unreachable!()
        }
    }
}
const AMS_TTDP_HANGAR: u32 = 0;
const AMS_TTDP_TO_HANGAR: u32 = 1;
const AMS_TTDP_TO_PAD1: u32 = 2;
const AMS_TTDP_TO_PAD2: u32 = 3;
const AMS_TTDP_TO_PAD3: u32 = 4;
const AMS_TTDP_TO_ENTRY_2_AND_3_AND_H: u32 = 6;
const AMS_TTDP_TO_JUNCTION: u32 = 7;
const AMS_TTDP_TO_INWAY: u32 = 9;
const AMS_TTDP_TO_OUTWAY: u32 = 11;
const AMS_TTDP_TAKEOFF: u32 = 13;
const AMS_TTDP_CLIMBING: u32 = 15;
const AMS_TTDP_FLIGHT_APPROACH: u32 = 16;
const AMS_TTDP_FLIGHT_TO_TOWER: u32 = 18;
const AMS_TTDP_FLIGHT_DESCENT: u32 = 21;
const AMS_TTDP_BRAKING: u32 = 22;
const AMS_TTDP_HELI_TAKEOFF_AIRPORT: u32 = 23;
const AMS_TTDP_HELI_LAND_AIRPORT: u32 = 25;
const AMS_TTDP_HELI_TAKEOFF_HELIPORT: u32 = 26;
const AMS_TTDP_HELI_LAND_HELIPORT: u32 = 28;
const AMA_TTDP_IN_HANGAR: u32 = 0;
const AMA_TTDP_ON_PAD1: u32 = 1;
const AMA_TTDP_ON_PAD2: u32 = 2;
const AMA_TTDP_ON_PAD3: u32 = 3;
const AMA_TTDP_LANDING_TO_PAD1: u32 = 7;
const AMA_TTDP_LANDING_TO_PAD2: u32 = 8;
const AMA_TTDP_LANDING_TO_PAD3: u32 = 9;
const AMA_TTDP_PAD1_TO_TAKEOFF: u32 = 13;
const AMA_TTDP_LANDING_TO_HANGAR: u32 = 17;
const AMA_TTDP_IN_FLIGHT: u32 = 18;

unsafe fn aircraft_movement_state(s: &Services, v: V) -> u32 {
    use crate::airport::{
        AMD_BRAKE, AMD_EXACT_POSITION, AMD_HELI_LOWER, AMD_HELI_RAISE, AMD_HOLD, AMD_SLOW_TURN,
        ENDLANDING, ENDTAKEOFF, FLYING, HANGAR, HELIENDLANDING, HELILANDING, HELIPAD1, HELIPAD2,
        HELIPAD3, HELITAKEOFF, LANDING, STARTTAKEOFF, TAKEOFF, TERM1, TERM2, TERM3, TERM4, TERM5,
        TERM6, TERM7, TERM8,
    };
    unsafe {
        let st = (s.target_airport)(v);
        if st.is_null() {
            return AMS_TTDP_FLIGHT_TO_TOWER;
        } // AMS_TTDP_FLIGHT_TO_TOWER
        let leaves = &*(s.aircraft_leaves)();
        let airport = crate::station_base::station_airport_get_fta(
            st.cast_mut().cast(),
            crate::newgrf_airport::runtime(),
        );
        let a = crate::vehicle::VehicleRef::of(v).aircraft_state();
        let flags = (s.moving_flags)(airport, (*a).pos);
        let has = |flag: u8| flags & (1u16 << flag) != 0;
        match (*a).state {
            HANGAR => {
                if has(AMD_HELI_LOWER) {
                    AMS_TTDP_HELI_LAND_AIRPORT
                } else if has(AMD_SLOW_TURN) {
                    AMS_TTDP_FLIGHT_TO_TOWER
                } else if has(AMD_EXACT_POSITION) {
                    AMS_TTDP_HANGAR
                } else {
                    AMS_TTDP_TO_HANGAR
                }
            }
            TERM1 => {
                if has(AMD_EXACT_POSITION) {
                    AMS_TTDP_TO_PAD1
                } else {
                    AMS_TTDP_TO_JUNCTION
                }
            }
            TERM2 => {
                if has(AMD_EXACT_POSITION) {
                    AMS_TTDP_TO_PAD2
                } else {
                    AMS_TTDP_TO_ENTRY_2_AND_3_AND_H
                }
            }
            TERM3 | TERM4 | TERM5 | TERM6 | TERM7 | TERM8 => {
                if has(AMD_EXACT_POSITION) {
                    AMS_TTDP_TO_PAD3
                } else {
                    AMS_TTDP_TO_ENTRY_2_AND_3_AND_H
                }
            }
            HELIPAD1 | HELIPAD2 | HELIPAD3 => {
                if has(AMD_HELI_LOWER) {
                    AMS_TTDP_HELI_LAND_AIRPORT
                } else if has(AMD_SLOW_TURN) {
                    AMS_TTDP_FLIGHT_TO_TOWER
                } else {
                    AMS_TTDP_TO_JUNCTION
                }
            }
            TAKEOFF => AMS_TTDP_TO_OUTWAY,
            STARTTAKEOFF => AMS_TTDP_TAKEOFF,
            ENDTAKEOFF => AMS_TTDP_CLIMBING,
            HELITAKEOFF => {
                if (leaves.airport_delta_z)(airport) == 0 {
                    if has(AMD_HELI_RAISE) {
                        AMS_TTDP_HELI_TAKEOFF_AIRPORT
                    } else {
                        AMS_TTDP_TO_JUNCTION
                    }
                } else {
                    AMS_TTDP_HELI_TAKEOFF_HELIPORT
                }
            }
            FLYING => {
                if has(AMD_HOLD) {
                    AMS_TTDP_FLIGHT_APPROACH
                } else {
                    AMS_TTDP_FLIGHT_TO_TOWER
                }
            }
            LANDING => AMS_TTDP_FLIGHT_DESCENT,
            ENDLANDING => {
                if has(AMD_BRAKE) {
                    AMS_TTDP_BRAKING
                } else {
                    AMS_TTDP_TO_INWAY
                }
            }
            HELILANDING | HELIENDLANDING => {
                if has(AMD_HELI_LOWER) {
                    if (leaves.airport_delta_z)(airport) == 0 {
                        AMS_TTDP_HELI_LAND_AIRPORT
                    } else {
                        AMS_TTDP_HELI_LAND_HELIPORT
                    }
                } else {
                    AMS_TTDP_FLIGHT_TO_TOWER
                }
            }
            _ => AMS_TTDP_HANGAR,
        }
    }
}
unsafe fn aircraft_movement_action(v: V) -> u32 {
    use crate::airport::{
        ENDLANDING, ENDTAKEOFF, FLYING, HANGAR, HELIENDLANDING, HELILANDING, HELIPAD1, HELIPAD2,
        HELIPAD3, HELITAKEOFF, LANDING, STARTTAKEOFF, TAKEOFF, TERM1, TERM2, TERM3, TERM4, TERM5,
        TERM6, TERM7, TERM8,
    };
    unsafe {
        let a = crate::vehicle::VehicleRef::of(v).aircraft_state();
        match (*a).state {
            HANGAR => {
                if (handle(v)).cur_speed() > 0 {
                    AMA_TTDP_LANDING_TO_HANGAR
                } else {
                    AMA_TTDP_IN_HANGAR
                }
            }
            TERM1 | HELIPAD1 => {
                if handle(v).current_order().kind() == OrderType::OT_LOADING {
                    AMA_TTDP_ON_PAD1
                } else {
                    AMA_TTDP_LANDING_TO_PAD1
                }
            }
            TERM2 | HELIPAD2 => {
                if handle(v).current_order().kind() == OrderType::OT_LOADING {
                    AMA_TTDP_ON_PAD2
                } else {
                    AMA_TTDP_LANDING_TO_PAD2
                }
            }
            TERM3 | TERM4 | TERM5 | TERM6 | TERM7 | TERM8 | HELIPAD3 => {
                if handle(v).current_order().kind() == OrderType::OT_LOADING {
                    AMA_TTDP_ON_PAD3
                } else {
                    AMA_TTDP_LANDING_TO_PAD3
                }
            }
            TAKEOFF | STARTTAKEOFF | ENDTAKEOFF | HELITAKEOFF => AMA_TTDP_PAD1_TO_TAKEOFF,
            FLYING => AMA_TTDP_IN_FLIGHT,
            LANDING | ENDLANDING | HELILANDING | HELIENDLANDING => {
                if handle(v).current_order().kind() == OrderType::OT_GOTO_DEPOT {
                    AMA_TTDP_LANDING_TO_HANGAR
                } else {
                    AMA_TTDP_LANDING_TO_PAD1
                }
            }
            _ => AMA_TTDP_IN_HANGAR,
        }
    }
}
fn service_date(date: i32) -> u32 {
    date.wrapping_sub(crate::timer_game_common::DAYS_TILL_ORIGINAL_BASE_YEAR)
        .clamp(0, i32::from(u16::MAX)) as u32
}
fn old_year(year: i32) -> u32 {
    use crate::timer_game_common::{ORIGINAL_BASE_YEAR, ORIGINAL_MAX_YEAR};
    (year.clamp(ORIGINAL_BASE_YEAR, ORIGINAL_MAX_YEAR) - ORIGINAL_BASE_YEAR) as u32
}
unsafe fn cargo_info(s: &Services, cargo: u8, grf: *const c_void) -> u32 {
    unsafe {
        let info = (s.cargo_info)(cargo);
        u32::from(info.classes) << 16
            | u32::from(info.weight) << 8
            | u32::from((s.shared.grf_cargo_map)(grf, cargo))
    }
}
unsafe fn variable(
    s: &Services,
    v: V,
    rotor: bool,
    ro: *const c_void,
    grf: *const c_void,
    callback: u16,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    use crate::direction_func::{change_dir_diff_raw, dir_difference_raw};
    use crate::direction_type::{DIR_W, DIRDIFF_REVERSE, DIRDIFF_SAME};
    use crate::newgrf_callbacks::{
        CBID_NO_CALLBACK, CBID_RANDOM_TRIGGER, CBID_TRAIN_ALLOW_WAGON_ATTACH,
        CBID_VEHICLE_32DAY_CALLBACK, CBID_VEHICLE_COLOUR_MAPPING, CBID_VEHICLE_SPAWN_VISUAL_EFFECT,
        CBID_VEHICLE_START_STOP_CHECK,
    };
    unsafe {
        let h = handle(v);
        let kind = || h.vehicle_type_raw();
        let check = |ok| crate::movement::native_assert(s.shared, ok);
        match variable {
            0x25 => {
                return crate::engine_capabilities::openttd_rust_engine_grfid(
                    s.capabilities,
                    (s.vehicle.engine)(handle(v)).0.as_ptr(),
                );
            }
            0x40 | 0x41 | 0x42 | 0x43 | 0x4d => return cached_variable(s, v, variable, grf),
            0x44 => {
                if kind() != 3 || !crate::aircraft::is_normal_aircraft(h.subtype()) {
                    return u32::MAX;
                }
                let w = next(v);
                crate::movement::native_assert(s.shared, !w.is_null());
                let altitude = (h)
                    .z_pos()
                    .wrapping_sub((handle(w)).z_pos())
                    .clamp(0, i32::from(u16::MAX));
                let st = (s.target_airport)(v);
                let leaves = &*(s.aircraft_leaves)();
                let airport = if !st.is_null()
                    && (leaves.airport_tile)(st) != crate::tile_type::INVALID_TILE
                {
                    let airports = crate::newgrf_airport::runtime();
                    (airports.ttd_airport_type)(crate::station_base::station_airport_get_spec(
                        st.cast(),
                        airports,
                    ))
                    .0
                } else {
                    crate::newgrf_airport::TTDPAirportType::ATP_TTDP_LARGE.0
                };
                return (altitude.min(i32::from(u8::MAX)) as u32) << 8 | u32::from(airport);
            }
            0x45 => {
                if !ground(v) {
                    return 0;
                }
                let p = crate::vehicle::VehicleRef::of(v)
                    .previous()
                    .map_or(std::ptr::null_mut(), |v| v.0.as_ptr());
                let n = next(v);
                let direction = (h).direction_raw();
                let f = if p.is_null() {
                    DIRDIFF_SAME
                } else {
                    dir_difference_raw((handle(p)).direction_raw(), direction, check)
                };
                let b = if n.is_null() {
                    DIRDIFF_SAME
                } else {
                    dir_difference_raw(direction, (handle(n)).direction_raw(), check)
                };
                let t = change_dir_diff_raw(f, b);
                let encode = |d| u32::from(if d > DIRDIFF_REVERSE { d | 8 } else { d });
                return encode(t) << 16 | encode(b) << 8 | encode(f);
            }
            0x46 => return crate::vehicle::VehicleRef::of(v).motion_counter(),
            0x47 => return cargo_info(s, (s.cargo_type)(v), grf),
            0x48 => {
                return u32::from((s.vehicle.engine)(h).flags().0);
            }
            0x49 => return (s.build_year)(v) as u32,
            0x4a => {
                let tile = (h).tile_raw();
                match kind() {
                    0 => {
                        let rt = crate::map_func::World::new(s.shared)
                            .get_tile_rail_type(crate::tile_type::TileIndex(tile));
                        let types =
                            crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v))
                                .railtypes()
                                .0;
                        return (u32::from((s.rail_catenary)(rt)) * 0x200)
                            | (u32::from((s.powered_rail)(types, rt)) * 0x100)
                            | u32::from(crate::type_registry::openttd_rust_rail_reverse(
                                rt.0, grf,
                            ));
                    }
                    1 => {
                        let rtt = crate::road::get_road_tram_type((s.roadtype)(v));
                        let rt = (s.tile_roadtype)(tile, rtt);
                        return (u32::from((s.road_catenary)(rt)) * 0x200)
                            | 0x100
                            | u32::from(crate::type_registry::openttd_rust_road_reverse(
                                rt.0, grf,
                            ));
                    }
                    _ => return 0,
                }
            }
            0x4b => return (s.last_service)(v) as u32,
            0x4c => {
                return if (s.primary)(v) {
                    current_max_speed(s, v, kind()) as u32
                } else {
                    0
                };
            }
            0x60 => {
                if kind() != 0 {
                    return u32::from(
                        u32::from(
                            (*(s.vehicle.engine)(h).0.as_ptr())
                                .bindings
                                .grf_prop
                                .local_id,
                        ) == parameter,
                    );
                }
                let mut count = 0u32;
                let mut u = v;
                while !u.is_null() {
                    if u32::from(
                        (*(s.vehicle.engine)(handle(u)).0.as_ptr())
                            .bindings
                            .grf_prop
                            .local_id,
                    ) == parameter
                    {
                        count = count.wrapping_add(1);
                    }
                    u = next(u);
                }
                return count;
            }
            0x61 => {
                if ground(v)
                    && parameter != 0x61
                    && [
                        CBID_NO_CALLBACK.0,
                        CBID_RANDOM_TRIGGER.0,
                        CBID_TRAIN_ALLOW_WAGON_ATTACH.0,
                        CBID_VEHICLE_START_STOP_CHECK.0,
                        CBID_VEHICLE_32DAY_CALLBACK.0,
                        CBID_VEHICLE_COLOUR_MAPPING.0,
                        CBID_VEHICLE_SPAWN_VISUAL_EFFECT.0,
                    ]
                    .contains(&callback)
                {
                    let u = crate::vehicle::VehicleRef::move_by(
                        v,
                        crate::newgrf_spritegroup::get_register(0x10f),
                    );
                    if u.is_null() {
                        return 0;
                    }
                    if parameter == 0x5f {
                        return u32::from((s.random_bits)(u)) << 8 | u32::from((s.waiting)(u));
                    }
                    return self::variable(
                        s,
                        u,
                        rotor,
                        ro,
                        grf,
                        callback,
                        parameter as u8,
                        crate::newgrf_spritegroup::get_register(0x10e) as u32,
                        available,
                    );
                }
            }
            0x62 => {
                if !ground(v) {
                    return 0;
                }
                let u = crate::vehicle::VehicleRef::move_by(v, i32::from(parameter as i8));
                if u.is_null() {
                    return 0;
                }
                let prev = (parameter as i8) < 0;
                let a = (h).direction_raw();
                let b = (handle(u)).direction_raw();
                let mut result = u32::from(if prev {
                    dir_difference_raw(b, a, check)
                } else {
                    dir_difference_raw(a, b, check)
                });
                if result > u32::from(DIRDIFF_REVERSE) {
                    result |= 8;
                }
                if (handle(u)).vehstatus_raw() & crate::vehicle_base::VS_HIDDEN != 0 {
                    result |= 0x80;
                }
                let a = (h.x_pos(), h.y_pos(), h.z_pos());
                let b = (handle(u).x_pos(), handle(u).y_pos(), handle(u).z_pos());
                let difference = |a: i32, b: i32| {
                    (if prev {
                        b.wrapping_sub(a)
                    } else {
                        a.wrapping_sub(b)
                    } as u32)
                        & 0xff
                };
                return result
                    | difference(a.0, b.0) << 8
                    | difference(a.1, b.1) << 16
                    | difference(a.2, b.2) << 24;
            }
            0x63 => match kind() {
                0 => {
                    let param = crate::services::RailType(
                        crate::type_registry::openttd_rust_rail_translate(parameter as u8, grf),
                    );
                    if param.0 == crate::rail_type::INVALID_RAILTYPE {
                        return 0;
                    }
                    let tile = crate::map_func::World::new(s.shared)
                        .get_tile_rail_type(crate::tile_type::TileIndex((h).tile_raw()));
                    if tile.0 == param.0 {
                        return 15;
                    }
                    return (u32::from((s.powered_single_rail)(param, tile)) * 4)
                        | (u32::from((s.compatible_rail)(param, tile)) * 2)
                        | 1;
                }
                1 => {
                    let rtt = crate::road::get_road_tram_type((s.roadtype)(v));
                    let param = crate::services::RoadType(
                        crate::type_registry::openttd_rust_road_translate(
                            rtt,
                            parameter as u8,
                            grf,
                        ),
                    );
                    if param.0 == crate::road_type::INVALID_ROADTYPE {
                        return 0;
                    }
                    let tile = (s.tile_roadtype)((h).tile_raw(), rtt);
                    if tile.0 == param.0 {
                        return 15;
                    }
                    return if (s.shared.road_powered)(param.0, tile.0) {
                        7
                    } else {
                        1
                    };
                }
                _ => return 0,
            },
            0x64 => {
                if kind() != 0 {
                    return (s.vehicle.engine)(h)
                        .badges()
                        .get_badge_variable_result_raw(s.shared, ro, parameter);
                }
                if u64::from(parameter) >= (s.badge_count)(grf) as u64 {
                    return u32::MAX;
                }
                let badge = (s.badge_at)(grf, parameter);
                let mut count = 0u32;
                let mut u = v;
                while !u.is_null() {
                    if (*((s.vehicle.engine)(handle(u)).0.as_ptr()))
                        .bindings
                        .badges
                        .as_slice()
                        .contains(&badge)
                    {
                        count = count.wrapping_add(1);
                    }
                    u = next(u);
                }
                return count;
            }
            0x65 => match kind() {
                0 => {
                    return (s.rail_badge)(((&*(s.ground)()).rail_type)((h).tile_raw()))
                        .get_badge_variable_result_raw(s.shared, ro, parameter);
                }
                1 => {
                    let rtt = crate::road::get_road_tram_type((s.roadtype)(v));
                    return (s.road_badge)((s.tile_roadtype)((h).tile_raw(), rtt))
                        .get_badge_variable_result_raw(s.shared, ro, parameter);
                }
                _ => return u32::MAX,
            },
            0x7a => {
                return (s.vehicle.engine)(h)
                    .badges()
                    .get_badge_variable_result_raw(s.shared, ro, parameter);
            }
            0xfe | 0xff => {
                let mut flags = 0u32;
                if kind() == 0 {
                    let t = crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v));
                    let f = t.flags();
                    let wagon = f.test(crate::train::VehicleRailFlag::PoweredWagon);
                    let u = if wagon {
                        crate::train::Handle::from_vehicle(
                            crate::vehicle::VehicleRef::of(v).first(),
                        )
                    } else {
                        t
                    };
                    let rt = ((&*(s.ground)()).rail_type)((h).tile_raw());
                    let powered = crate::ground_vehicle::is_engine(h.subtype()) || wagon;
                    let power = (s.powered_rail)(u.railtypes().0, rt);
                    if powered {
                        flags |= if power { 1 << 5 } else { 1 << 6 };
                    }
                    if f.test(crate::train::VehicleRailFlag::Reversed) {
                        flags |= 1 << 8;
                    }
                }
                let f = (s.vehicle_flags)(v);
                if f & crate::base_consist::VF_CARGO_UNLOADING != 0 {
                    flags |= 1 << 1;
                }
                if f & crate::base_consist::VF_BUILT_AS_PROTOTYPE != 0 {
                    flags |= 1 << 10;
                }
                return if variable == 0xfe { flags } else { flags >> 8 };
            }
            _ => {}
        }
        // Byte slices are computed here from the complete scalar, preserving the
        // source distinction between an unmasked low word and its high bytes.
        let high = |value: u32| {
            if variable & 1 == 0 {
                value
            } else {
                (value >> 8) & 0xff
            }
        };
        match variable {
            0x80 => return u32::from(kind()) + 0x10,
            0x81 => return old_subtype(s, v, kind()),
            0x84 | 0x85 => return high((s.id)(v)),
            0x8a => return u32::from((s.old_order)(v)),
            0x8b => return u32::from(h.current_order().destination_raw()),
            0x8c => return u32::from((s.num_orders)(v)),
            0x8d => return u32::from((s.real_order)(v)),
            0x90 | 0x91 => {
                let ticks = if h.current_order().kind() == OrderType::OT_LOADING {
                    u32::from((s.load_ticks)(v))
                } else {
                    match kind() {
                        0 => u32::from(
                            crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v))
                                .wait_counter(),
                        ),
                        3 => u32::from(
                            (*crate::vehicle::VehicleRef::of(v).aircraft_state()).turn_counter,
                        ),
                        _ => 0,
                    }
                };
                return high(ticks);
            }
            0x92 | 0x93 => return high(service_date((s.last_service)(v))),
            0x94 | 0x95 => return high(u32::from((s.service_interval)(v))),
            0x96 => return u32::from((h).last_station_visited_raw()),
            0x97 => return u32::from((h).tick_counter()),
            0x98 | 0x99 => {
                let speed = u32::from((h).cached_max_speed());
                return high(if kind() == 3 {
                    crate::aircraft::speed_old_units(speed)
                } else {
                    speed
                });
            }
            0x9a | 0x9b => return high((h).x_pos() as u32),
            0x9c | 0x9d => return high((h).y_pos() as u32),
            0x9e => return (h).z_pos() as u32,
            0x9f => {
                return u32::from(if rotor { DIR_W } else { (h).direction_raw() });
            }
            0xa8 | 0xa9 | 0xb3 => return 0,
            0xb2 => return u32::from((h).vehstatus_raw()),
            0xb4 | 0xb5 => {
                let speed = u32::from((h).cur_speed());
                return high(if kind() == 3 { speed * 10 / 128 } else { speed });
            }
            0xb6 => return u32::from((h).subspeed()),
            0xb7 => return u32::from(crate::vehicle::VehicleRef::of(v).acceleration()),
            0xb9 => return u32::from((s.cargo_type)(v)),
            0xba | 0xbb => return high(u32::from(crate::vehicle::VehicleRef::of(v).cargo_cap())),
            0xbc | 0xbd => {
                return high(
                    (*(s.cargo_owner)(v))
                        .stored_count()
                        .min(u32::from(u16::MAX)),
                );
            }
            0xbe => {
                return u32::from((*(s.cargo_owner)(v)).get_first_station(s.storage()).0);
            }
            0xbf => {
                return (*(s.cargo_owner)(v))
                    .periods_in_transit()
                    .min(u32::from(u8::MAX));
            }
            0xc0 | 0xc1 => return high((s.age)(v).clamp(0, i32::from(u16::MAX)) as u32),
            0xc2 | 0xc3 => return high((s.max_age)(v).clamp(0, i32::from(u16::MAX)) as u32),
            0xc4 => return old_year((s.build_year)(v)),
            0xc5 => return u32::from((s.unit)(v)),
            0xc6 | 0xc7 => {
                return high(u32::from(
                    (*(s.vehicle.engine)(h).0.as_ptr())
                        .bindings
                        .grf_prop
                        .local_id,
                ));
            }
            0xc8 => {
                let sprite = (s.sprite)(v);
                if kind() != 0 || sprite != crate::vehicle_func::CUSTOM_VEHICLE_SPRITENUM {
                    return u32::from(sprite);
                }
                return u32::from(
                    if crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v))
                        .flags()
                        .test(crate::train::VehicleRailFlag::Flipped)
                    {
                        crate::vehicle_func::CUSTOM_VEHICLE_SPRITENUM_REVERSED
                    } else {
                        crate::vehicle_func::CUSTOM_VEHICLE_SPRITENUM
                    },
                );
            }
            0xc9 => return u32::from((h).day_counter()),
            0xca => return u32::from((s.breakdowns)(v)),
            0xcb => return u32::from(crate::vehicle::VehicleRef::of(v).breakdown_ctr()),
            0xcc => return u32::from((s.breakdown_delay)(v)),
            0xcd => return u32::from((s.breakdown_chance)(v)),
            0xce | 0xcf => return high(u32::from((s.reliability)(v))),
            0xd0 | 0xd1 => return high(u32::from((s.reliability_decay)(v))),
            0xd2..=0xd9 | 0xdc..=0xdf => {
                let value = match variable {
                    0xd2..=0xd5 => (s.profit_this)(v),
                    0xd6..=0xd9 => {
                        crate::vehicle::VehicleRef::of(v).get_display_profit_last_year(s.vehicle)
                    }
                    _ => (s.value)(v),
                }
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as u32;
                let shift = u32::from(match variable {
                    0xd2..=0xd5 => variable - 0xd2,
                    0xd6..=0xd9 => variable - 0xd6,
                    _ => variable - 0xdc,
                }) * 8;
                return value >> shift;
            }
            0xda => {
                let n = next(v);
                return if n.is_null() {
                    crate::vehicle_type::VehicleID::INVALID.0
                } else {
                    (s.id)(n)
                };
            }
            0xf2 => return u32::from((s.cargo_subtype)(v)),
            0xfa => return u32::from((s.random_bits)(v)),
            0xfb => return u32::from((s.waiting)(v)),
            _ => {}
        }
        match kind() {
            0 => match variable {
                0xe2 => {
                    return u32::from(
                        crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v))
                            .track()
                            .0,
                    );
                }
                0xe6 => {
                    let bits =
                        crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v))
                            .railtypes()
                            .0;
                    return u32::from(
                        crate::base_bitset_type::get_nth_set_bit(bits, 0)
                            .unwrap_or(crate::rail_type::INVALID_RAILTYPE),
                    );
                }
                0xf3 => {
                    let owner = crate::ground_vehicle::Owner::of(handle(v));
                    return (0x80 + u32::from(crate::vehicle::VEHICLE_LENGTH))
                        .wrapping_sub(u32::from((*owner.state).cache.cached_veh_length));
                }
                0xf4..=0xf7 => {
                    let owner = crate::ground_vehicle::Owner::of(handle(v));
                    return (*owner.state).cache.cached_power >> (u32::from(variable - 0xf4) * 8);
                }
                0xfc | 0xfd => {
                    return high((s.id)(crate::vehicle::VehicleRef::of(v).first().0.as_ptr()));
                }
                0xff => return 0,
                _ => {}
            },
            1 => match variable {
                0xe2 | 0xe4..=0xe9 => {
                    let owner = crate::ground_vehicle::Owner::of(handle(v));
                    return match variable {
                        0xe2 => u32::from(crate::road::state(owner.road)),
                        0xe4 | 0xe5 => high(u32::from(crate::road::blocked_ctr(owner.road))),
                        0xe6 => u32::from(crate::road::overtaking(owner.road)),
                        0xe7 => u32::from(crate::road::overtaking_ctr(owner.road)),
                        _ => high(u32::from(crate::road::crashed_ctr(owner.road))),
                    };
                }
                _ => {}
            },
            2 => {
                let ship = crate::ship_control::Ship::from_vehicle(handle(v));
                if variable == 0xe2 {
                    return u32::from(ship.state().0);
                }
            }
            3 => match variable {
                0xe2 => return aircraft_movement_state(s, v),
                0xe3 => {
                    return u32::from(
                        (*crate::vehicle::VehicleRef::of(v).aircraft_state()).targetairport,
                    );
                }
                0xe6 => return aircraft_movement_action(v),
                _ => {}
            },
            _ => {}
        }
        debug!(
            grf,
            1,
            "Unhandled vehicle variable 0x{:X}, type 0x{:X}",
            variable,
            u32::from(kind())
        );
        *available = false;
        u32::MAX
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_scope_variable(
    s: &Services,
    scope: *const Scope,
    ro: *const c_void,
    grf: *const c_void,
    callback: u16,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    unsafe {
        get_variable(
            s,
            scope,
            VariableObject { ro, grf, callback },
            variable,
            parameter,
            available,
        )
    }
}
/// What `VehicleScopeResolver::GetVariable` reads of its resolver object.
#[derive(Clone, Copy)]
pub(crate) struct VariableObject {
    /// The C++ `VehicleResolverObject`.
    pub(crate) ro: *const c_void,
    /// Its `grffile`.
    pub(crate) grf: *const c_void,
    /// Its `callback`.
    pub(crate) callback: u16,
}
/// `VehicleScopeResolver::GetVariable`.
///
/// # Safety
/// `scope` is the evaluating object's live scope and `available` is writable.
pub(crate) unsafe fn get_variable(
    s: &Services,
    scope: *const Scope,
    object: VariableObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let VariableObject { ro, grf, callback } = object;
    unsafe {
        let v = (*scope).v;
        if !v.is_null() {
            return self::variable(
                s,
                v,
                (*scope).rotor_in_gui,
                ro,
                grf,
                callback,
                variable,
                parameter,
                available,
            );
        }
        match variable {
            0x43 => (s.company_info)(
                (s.shared.current_company)(),
                livery(s, (*scope).self_type, null_mut()),
            ),
            0x46 | 0xf2 => 0,
            0x47 => {
                let cargo = crate::vehicle::EngineRef::of((s.engine_by_id)((*scope).self_type))
                    .get_default_cargo_type()
                    .0;
                if crate::cargo_type::is_valid_cargo_type(cargo) {
                    cargo_info(s, cargo, grf)
                } else {
                    0xff
                }
            }
            0x48 => u32::from(
                crate::vehicle::EngineRef::of((s.engine_by_id)((*scope).self_type))
                    .flags()
                    .0,
            ),
            0x49 => crate::timer_game_common::calendar_year().0 as u32,
            0x4b => crate::timer_game_common::calendar_date().0 as u32,
            0x7a => crate::vehicle::EngineRef::of((s.engine_by_id)((*scope).self_type))
                .badges()
                .get_badge_variable_result_raw(s.shared, ro, parameter),
            0x92 => service_date(crate::timer_game_common::calendar_date().0),
            0x93 => service_date(crate::timer_game_common::calendar_date().0) >> 8,
            0xc4 => old_year(crate::timer_game_common::calendar_year().0),
            0xc6 => u32::from(
                (*(s.engine_by_id)((*scope).self_type))
                    .bindings
                    .grf_prop
                    .local_id,
            ),
            0xc7 => {
                u32::from(
                    (*(s.engine_by_id)((*scope).self_type))
                        .bindings
                        .grf_prop
                        .local_id,
                ) >> 8
            }
            0xda => crate::vehicle_type::VehicleID::INVALID.0,
            _ => {
                *available = false;
                u32::MAX
            }
        }
    }
}

/// Compatibility name for the original vehicle trigger element.
pub use crate::vehicle_type::VehicleRandomTrigger as Trigger;
/// `Train::tcache.cached_override = GetWagonOverrideSpriteSet(...)`.
pub(crate) unsafe fn cache_override(vs: &VehicleServices, v: VehicleRef) {
    unsafe {
        let s = &*(vs.newgrf)();
        let shell = v.0.as_ptr();
        let group = wagon_override(
            s,
            v.engine_type_raw(),
            (s.cargo_type)(shell),
            first_engine(shell),
        );
        (s.write_override)(shell, group);
    }
}
/// Direct owner entry; the caller preserves the live shell through evaluation.
pub(crate) unsafe fn trigger(vs: &VehicleServices, v: VehicleRef, trigger: Trigger) {
    unsafe { openttd_rust_vehicle_randomise(&*(vs.newgrf)(), v.0.as_ptr(), trigger.0) }
}
/// Direct callback; `None` preserves purchase/clone-estimate contexts without a shell.
pub(crate) unsafe fn callback(
    vs: &VehicleServices,
    v: Option<VehicleRef>,
    engine: u16,
    callback: u16,
    parameter: u32,
    parent: V,
    override_parent: bool,
    registers: *mut i32,
    count: usize,
) -> u16 {
    let regs100: &mut [std::mem::MaybeUninit<i32>] = if registers.is_null() {
        &mut []
    } else {
        // SAFETY: The caller's span of `count` registers, live for the call; the slice
        // claims no initialisation.
        unsafe { std::slice::from_raw_parts_mut(registers.cast(), count) }
    };
    resolve_vehicle_callback(
        vs.newgrf(),
        VehicleCallback {
            callback: CallbackID(callback),
            param1: parameter,
            param2: 0,
            engine: EngineID(engine),
            v,
            parent: override_parent.then_some(parent),
            regs100,
        },
    )
}
/// `TestVehicleBuildProbability(..., Reversed).has_value()` still consumes its RNG.
pub(crate) unsafe fn reverse_probability(vs: &VehicleServices, v: VehicleRef) -> bool {
    unsafe {
        openttd_rust_vehicle_build_probability(
            &*(vs.newgrf)(),
            v.0.as_ptr(),
            v.engine_type_raw(),
            BUILD_PROBABILITY_REVERSED,
        ) >= 0
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleLoadingOrder" ["vehicle_resolver"] => OrderState { unload, load, loading };
    "OpenTTDVehicleRandomResult" ["vehicle_resolver"] => RandomResult { used, reseed };
    "OpenTTDVehicleCargoInfo" ["vehicle_resolver"] => CargoInfo { classes, weight };
    "OpenTTDVehicleResolverServices" ["vehicle_resolver"] => Services {
        vehicle,
        shared,
        cache,
        capabilities,
        cargo_classes,
        cargo_bitnum,
        livery,
        company_info,
        cached_override,
        write_override,
        random_bits,
        waiting,
        write_random,
        write_waiting,
        resolve_callback,
        resolve_random,
        order,
        cargo_owner,
        engine_by_id,
        cargo_info,
        build_year,
        date_of_last_service,
        last_service,
        primary,
        train_services,
        id,
        old_order,
        num_orders,
        real_order,
        load_ticks,

        service_interval,
        set_service_interval,

        cargo_type,
        cargo_subtype,
        age,
        max_age,
        unit,
        sprite,
        breakdowns,
        breakdown_delay,
        breakdown_chance,
        reliability,
        reliability_decay,
        value,
        profit_this,
        vehicle_flags,
        target_airport,
        moving_flags,
        roadtype,
        tile_roadtype,
        rail_catenary,
        road_catenary,
        compatible_rail,
        powered_rail,
        powered_single_rail,
        badge_count,
        badge_at,
        rail_badge,
        road_badge,
        aircraft_leaves,
        ground,
        cargo_services,
    };
    "NewGRFCache" ["vehicle_resolver"] => Cache { position_consist_length, position_same_id_length, consist_cargo_information, company_information, position_in_vehicle, cache_valid };
    "OpenTTDVehicleScopeState" ["vehicle_resolver"] => Scope { v, self_type, rotor_in_gui };
    "OpenTTDVehicleResolverState" ["vehicle_resolver"] => State { self_scope => self_, parent, relative, cached_relative_count, root };
}
