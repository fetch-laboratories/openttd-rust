/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_engine.h` and `newgrf_engine.cpp`: `NewGRF` handling of engines, without the drawing
//! functions (`GetCustomEngineSprite`, `GetRotorOverrideSprite` and their callers), which stay
//! C++, the wagon override and sprite setters (`engine/bindings.rs`) and the list order
//! functions (`engine_loading.rs`); with `vehicle_base.h`'s `NewGRFCache` and its two
//! invalidations.
//!
//! # The resolver
//!
//! [`VehicleScopeResolver`] is the original's scope as one record that both languages use in
//! place: a Rust caller builds three of them inside its own [`VehicleResolverObject`], and the
//! C++ `VehicleScopeResolver` embeds one for the drawing callers, the debug window and the
//! fixtures that still build the C++ object. The scope's functions take the record on either
//! path.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex, and this table is installed before any entry. A
//! scope's vehicle is null or a live record of the serialized game state, and the chain links
//! of a live record are live. A scope's record is live for its object's evaluation, which may
//! reenter a scope function with the same record, so the record and a vehicle's `NewGRFCache`
//! are read and written through their pointers, field by field, and no Rust reference into
//! either lives across a call.
use crate::bitmath_func::{gb, has_bit, set_bit8, set_bit16};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::cargo_spec_get;
use crate::debug::debug;
use crate::direction_func::{change_dir_diff, dir_difference};
use crate::direction_type::{DirDiff, Direction};
use crate::engine_type::EngineID;
use crate::map_func::World;
use crate::math::{clamp_to_i32, clamp_to_u8, clamp_to_u16};
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_commons::CargoGRFFileProps;
use crate::newgrf_properties::PropertyID;
use crate::newgrf_spritegroup::{
    RandomTriggersBase, RegisterSpan, ResolverClass, ResolverObject, ResolverScopes, ScopeClass,
    ScopeData, ScopeResolver, SpecializedResolverObject, SpriteGroup, VarSpriteGroupScope,
};
use crate::order_type::{OrderLoadType, OrderType, OrderUnloadType};
use crate::services_assert;
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_base::{NewGRFCacheValidValues, VehState};
use crate::vehicle_type::{VehicleID, VehicleRandomTrigger, VehicleRandomTriggers, VehicleType};
use std::ffi::c_void;
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// `VehicleScopeResolver`: resolver for a vehicle scope. The C++ `VehicleScopeResolver`
    /// embeds it.
    #[derive(Clone, Copy)]
    "OpenTTDVehicleScopeResolver" ["vehicle_resolver"] => pub struct VehicleScopeResolver {
        /// The vehicle being resolved.
        pub v: *const VehicleRecord => "const OpenTTDVehicle *",
        /// Type of the vehicle.
        pub self_type: EngineID => "EngineID",
        /// Helicopter rotor is drawn in GUI.
        pub rotor_in_gui: bool,
    }
}

/// `NewGRFCache`: cached often queried values common to all vehicles. One allocation per C++
/// shell, which C++ aliases as `Vehicle::grf_cache` and the vehicle record's `grf_cache`
/// member addresses.
#[repr(C)]
#[derive(Default)]
pub struct NewGRFCache {
    /* Values calculated when they are requested for the first time after invalidating the NewGRF cache. */
    /// Cache for `NewGRF` var 40.
    position_consist_length: u32,
    /// Cache for `NewGRF` var 41.
    position_same_id_length: u32,
    /// Cache for `NewGRF` var 42. (Note: The cargotype is untranslated in the cache because the
    /// accessing GRF is yet unknown.)
    consist_cargo_information: u32,
    /// Cache for `NewGRF` var 43.
    company_information: u32,
    /// Cache for `NewGRF` var 4D.
    position_in_vehicle: u32,
    /// Bitset that indicates which cache values are valid.
    cache_valid: u8,
}

#[cfg(test)]
impl NewGRFCache {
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

/// The shell's `NewGRFCache` and `vcache.cached_vis_effect`, one allocation. The first member
/// is the `NewGRFCache` C++ aliases.
#[repr(C)]
#[derive(Default)]
struct VehicleCacheOwner {
    /// `Vehicle::grf_cache`.
    grf: NewGRFCache,
    /// `Vehicle::vcache.cached_vis_effect`.
    visual_effect: u8,
}

/// The vehicle resolver table, which C++ fills. Each member reader is the one binding of a
/// member of the C++ shell; Rust reads it through `VehicleRef`'s or `train::Handle`'s reader.
#[repr(C)]
pub struct Services {
    /// `Vehicle::age`.
    pub(crate) age: unsafe extern "C" fn(*mut VehicleRecord) -> i32,
    /// The aircraft table. C++ fills it at first use, since static initialisation order does
    /// not give the table's address at this table's.
    aircraft: unsafe extern "C" fn() -> *const crate::aircraft::Leaves,
    /// `Vehicle::breakdown_chance`.
    pub(crate) breakdown_chance: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::breakdown_delay`.
    pub(crate) breakdown_delay: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::breakdowns_since_last_service`.
    pub(crate) breakdowns_since_last_service: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::build_year`.
    pub(crate) build_year: unsafe extern "C" fn(*mut VehicleRecord) -> i32,
    /// `Train::tcache.cached_override`.
    cached_override: unsafe extern "C" fn(*mut VehicleRecord) -> *const SpriteGroup,
    /// The engine table.
    pub(crate) capabilities: &'static crate::engine_capabilities::Services,
    /// `Vehicle::cargo`, the list the shell stores.
    pub(crate) cargo:
        unsafe extern "C" fn(*mut VehicleRecord) -> *const crate::cargo_storage::VehicleCargoList,
    /// The cargo storage table. C++ fills it at first use, as `aircraft`.
    pub(crate) cargo_storage: unsafe extern "C" fn() -> *const crate::cargo_storage::Services,
    /// `Vehicle::cargo_subtype`.
    pub(crate) cargo_subtype: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::cargo_type`.
    pub(crate) cargo_type: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::date_of_last_service`.
    pub(crate) date_of_last_service: unsafe extern "C" fn(*mut VehicleRecord) -> i32,
    /// `Vehicle::date_of_last_service_newgrf`.
    date_of_last_service_newgrf: unsafe extern "C" fn(*mut VehicleRecord) -> i32,
    /// `GetEngineLivery(engine_type, company, parent_engine_type, v, LIT_ALL)`.
    get_engine_livery:
        unsafe extern "C" fn(u16, u8, u16, *mut VehicleRecord) -> *const crate::livery::Livery,
    /// `Vehicle::GetServiceInterval`.
    pub(crate) get_service_interval: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `Vehicle::index`.
    pub(crate) index: unsafe extern "C" fn(*mut VehicleRecord) -> u32,
    /// `Vehicle::load_unload_ticks`.
    pub(crate) load_unload_ticks: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `Vehicle::max_age`.
    pub(crate) max_age: unsafe extern "C" fn(*mut VehicleRecord) -> i32,
    /// `Vehicle::random_bits`.
    random_bits: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `Vehicle::reliability`.
    pub(crate) reliability: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `Vehicle::reliability_spd_dec`.
    pub(crate) reliability_spd_dec: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `RoadVehicle::roadtype`.
    pub(crate) roadtype: unsafe extern "C" fn(*mut VehicleRecord) -> crate::road_type::RoadType,
    /// Store `Train::tcache.cached_override`.
    set_cached_override: unsafe extern "C" fn(*mut VehicleRecord, *const SpriteGroup),
    /// Store `Vehicle::random_bits`.
    set_random_bits: unsafe extern "C" fn(*mut VehicleRecord, u16),
    /// `Vehicle::SetServiceInterval`.
    pub(crate) set_service_interval: unsafe extern "C" fn(*mut VehicleRecord, u16),
    /// Store `Vehicle::waiting_random_triggers`.
    set_waiting_random_triggers: unsafe extern "C" fn(*mut VehicleRecord, u8),
    /// The shared table.
    pub(crate) shared: &'static crate::services::Services,
    /// `Vehicle::spritenum`.
    pub(crate) spritenum: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    /// `Vehicle::unitnumber`.
    pub(crate) unitnumber: unsafe extern "C" fn(*mut VehicleRecord) -> u16,
    /// `Vehicle::value`.
    pub(crate) value: unsafe extern "C" fn(*mut VehicleRecord) -> i64,
    /// The vehicle table.
    pub(crate) vehicle: &'static VehicleServices,
    /// `Vehicle::waiting_random_triggers`.
    waiting_random_triggers: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
}

impl Services {
    /// The aircraft table.
    #[allow(
        unsafe_code,
        reason = "the binding returns the immutable process-lifetime table"
    )]
    fn aircraft(&self) -> &crate::aircraft::Leaves {
        // SAFETY: The binding returns the immutable process-lifetime table.
        unsafe { &*(self.aircraft)() }
    }
    /// The cargo storage table: the packet pool and payment table of `Vehicle::cargo`.
    #[allow(
        unsafe_code,
        reason = "the binding returns the immutable process-lifetime table"
    )]
    pub(crate) fn cargo_storage(&self) -> &crate::cargo_storage::Services {
        // SAFETY: The binding returns the immutable process-lifetime table.
        unsafe { &*(self.cargo_storage)() }
    }
}

#[allow(
    unsafe_code,
    reason = "the slots read and store members of the live record's shell"
)]
impl VehicleRef {
    /// `Vehicle::grf_cache`: the shell's `NewGRFCache`, through the record's `grf_cache`
    /// member, which the shell stores where it allocates the cache.
    pub(crate) fn grf_cache(self) -> *mut NewGRFCache {
        crate::raw_field::read_field!(self.0.as_ptr(), grf_cache)
    }
    /// `Vehicle::build_year`: year the vehicle has been built.
    pub(crate) fn build_year(self, r: &Services) -> crate::timer_game_calendar::CalendarYear {
        // SAFETY: The slot reads the live record's shell.
        crate::timer_game_calendar::CalendarYear::from_base(unsafe {
            (r.build_year)(self.0.as_ptr())
        })
    }
    /// `Vehicle::date_of_last_service_newgrf`: date of the last service for `NewGRF` purposes.
    pub(crate) fn date_of_last_service_newgrf(self, r: &Services) -> CalendarDate {
        // SAFETY: As `build_year`.
        CalendarDate::from_base(unsafe { (r.date_of_last_service_newgrf)(self.0.as_ptr()) })
    }
    /// `Vehicle::load_unload_ticks`: ticks to wait before starting next cycle.
    pub(crate) fn load_unload_ticks(self, r: &Services) -> u16 {
        // SAFETY: As `build_year`.
        unsafe { (r.load_unload_ticks)(self.0.as_ptr()) }
    }
    /// `Vehicle::spritenum`: currently displayed sprite index.
    pub(crate) fn spritenum(self, r: &Services) -> u8 {
        // SAFETY: As `build_year`.
        unsafe { (r.spritenum)(self.0.as_ptr()) }
    }
    /// `Vehicle::random_bits`: bits used for randomized variational spritegroups.
    pub(crate) fn random_bits(self, r: &Services) -> u16 {
        // SAFETY: As `build_year`.
        unsafe { (r.random_bits)(self.0.as_ptr()) }
    }
    /// Store `Vehicle::random_bits`.
    pub(crate) fn set_random_bits(self, r: &Services, value: u16) {
        // SAFETY: As `build_year`.
        unsafe { (r.set_random_bits)(self.0.as_ptr(), value) };
    }
    /// `RoadVehicle::roadtype`: road type of a live road vehicle.
    pub(crate) fn roadtype(self, r: &Services) -> crate::road_type::RoadType {
        // SAFETY: As `build_year`.
        unsafe { (r.roadtype)(self.0.as_ptr()) }
    }
    /// `Vehicle::waiting_random_triggers`: triggers to be yet matched before rerandomizing the
    /// random bits.
    pub(crate) fn waiting_random_triggers(self, r: &Services) -> VehicleRandomTriggers {
        // SAFETY: As `build_year`.
        VehicleRandomTriggers::from_base(unsafe { (r.waiting_random_triggers)(self.0.as_ptr()) })
    }
    /// Store `Vehicle::waiting_random_triggers`.
    pub(crate) fn set_waiting_random_triggers(self, r: &Services, value: VehicleRandomTriggers) {
        // SAFETY: As `build_year`.
        unsafe {
            (r.set_waiting_random_triggers)(self.0.as_ptr(), value.base());
        }
    }
}

#[allow(
    unsafe_code,
    reason = "the slots read and store a member of the live train's shell"
)]
impl crate::train::Handle {
    /// `Train::tcache.cached_override`: cached wagon override spritegroup.
    pub(crate) fn cached_override(self, r: &Services) -> *const SpriteGroup {
        // SAFETY: The slot reads the live train's shell.
        unsafe { (r.cached_override)(self.vehicle().0.as_ptr()) }
    }
    /// Store `Train::tcache.cached_override`.
    pub(crate) fn set_cached_override(self, r: &Services, value: *const SpriteGroup) {
        // SAFETY: As `cached_override`.
        unsafe { (r.set_cached_override)(self.vehicle().0.as_ptr(), value) };
    }
}

/// The vehicle of a scope, or `None` where it is null.
#[allow(
    unsafe_code,
    reason = "a field-sized load of the module's live scope record"
)]
fn scope_vehicle(scope: *const VehicleScopeResolver) -> Option<VehicleRef> {
    // SAFETY: The module's contract: the scope's record is live.
    std::ptr::NonNull::new(unsafe { (*scope).v }.cast_mut()).map(VehicleRef)
}

/// The nullable record of an optional vehicle, as the original's `const Vehicle *`.
fn record_of(v: Option<VehicleRef>) -> *const VehicleRecord {
    v.map_or(ptr::null(), |v| v.0.as_ptr().cast_const())
}

impl VehicleScopeResolver {
    /// `VehicleScopeResolver::VehicleScopeResolver`: scope resolver of a single vehicle.
    /// `engine_type` is the engine type, `v` the %Vehicle being resolved and `rotor_in_gui`
    /// whether the helicopter rotor is drawn in GUI.
    pub(crate) const fn new(
        engine_type: EngineID,
        v: *const VehicleRecord,
        rotor_in_gui: bool,
    ) -> Self {
        Self {
            v,
            self_type: engine_type,
            rotor_in_gui,
        }
    }

    /// `VehicleScopeResolver::SetVehicle`.
    pub(crate) fn set_vehicle(&mut self, v: *const VehicleRecord) {
        self.v = v;
    }
}

/// `VehicleScopeResolver::GetRandomBits`, of a live scope record.
pub(crate) fn get_random_bits(s: &Services, scope: *const VehicleScopeResolver) -> u32 {
    match scope_vehicle(scope) {
        None => 0,
        Some(v) => u32::from(v.random_bits(s)),
    }
}

/// `VehicleScopeResolver::GetRandomTriggers`, of a live scope record.
pub(crate) fn get_random_triggers(s: &Services, scope: *const VehicleScopeResolver) -> u32 {
    match scope_vehicle(scope) {
        None => 0,
        Some(v) => u32::from(v.waiting_random_triggers(s).base()),
    }
}

/// `MapOldSubType`.
fn map_old_sub_type(v: VehicleRef) -> u32 {
    match v.vehicle_type() {
        VehicleType::VEH_TRAIN => {
            let t = crate::train::Handle::from_vehicle(v);
            if t.is_engine() {
                return 0;
            }
            if t.is_free_wagon() {
                return 4;
            }
            2
        }
        VehicleType::VEH_ROAD | VehicleType::VEH_SHIP => 0,
        VehicleType::VEH_AIRCRAFT | VehicleType::VEH_DISASTER => u32::from(v.subtype()),
        VehicleType::VEH_EFFECT => u32::from(v.subtype()) << 1,
        _ => services_assert::not_reached(),
    }
}

/// `TTDPAircraftMovementStates`: TTDP style aircraft movement states for GRF Action 2 Var 0xE2.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TTDPAircraftMovementStates(u8);

#[allow(
    dead_code,
    reason = "newgrf_engine.cpp's whole enum; the mapping names some"
)]
impl TTDPAircraftMovementStates {
    const AMS_TTDP_HANGAR: Self = Self(0);
    const AMS_TTDP_TO_HANGAR: Self = Self(1);
    const AMS_TTDP_TO_PAD1: Self = Self(2);
    const AMS_TTDP_TO_PAD2: Self = Self(3);
    const AMS_TTDP_TO_PAD3: Self = Self(4);
    const AMS_TTDP_TO_ENTRY_2_AND_3: Self = Self(5);
    const AMS_TTDP_TO_ENTRY_2_AND_3_AND_H: Self = Self(6);
    const AMS_TTDP_TO_JUNCTION: Self = Self(7);
    const AMS_TTDP_LEAVE_RUNWAY: Self = Self(8);
    const AMS_TTDP_TO_INWAY: Self = Self(9);
    const AMS_TTDP_TO_RUNWAY: Self = Self(10);
    const AMS_TTDP_TO_OUTWAY: Self = Self(11);
    const AMS_TTDP_WAITING: Self = Self(12);
    const AMS_TTDP_TAKEOFF: Self = Self(13);
    const AMS_TTDP_TO_TAKEOFF: Self = Self(14);
    const AMS_TTDP_CLIMBING: Self = Self(15);
    const AMS_TTDP_FLIGHT_APPROACH: Self = Self(16);
    #[allow(non_upper_case_globals, reason = "the original's name")]
    const AMS_TTDP_UNUSED_0x11: Self = Self(17);
    const AMS_TTDP_FLIGHT_TO_TOWER: Self = Self(18);
    #[allow(non_upper_case_globals, reason = "the original's name")]
    const AMS_TTDP_UNUSED_0x13: Self = Self(19);
    const AMS_TTDP_FLIGHT_FINAL: Self = Self(20);
    const AMS_TTDP_FLIGHT_DESCENT: Self = Self(21);
    const AMS_TTDP_BRAKING: Self = Self(22);
    const AMS_TTDP_HELI_TAKEOFF_AIRPORT: Self = Self(23);
    const AMS_TTDP_HELI_TO_TAKEOFF_AIRPORT: Self = Self(24);
    const AMS_TTDP_HELI_LAND_AIRPORT: Self = Self(25);
    const AMS_TTDP_HELI_TAKEOFF_HELIPORT: Self = Self(26);
    const AMS_TTDP_HELI_TO_TAKEOFF_HELIPORT: Self = Self(27);
    const AMS_TTDP_HELI_LAND_HELIPORT: Self = Self(28);
}

/// `MapAircraftMovementState`: map OTTD aircraft movement states to `TTDPatch` style movement
/// states (`VarAction` 2 Variable 0xE2).
#[allow(
    unsafe_code,
    reason = "field-sized loads of the live aircraft's state and its leaf"
)]
fn map_aircraft_movement_state(s: &Services, v: VehicleRef) -> TTDPAircraftMovementStates {
    use crate::airport::{
        AirportMovingDataFlag, ENDLANDING, ENDTAKEOFF, FLYING, HANGAR, HELIENDLANDING, HELILANDING,
        HELIPAD1, HELIPAD2, HELIPAD3, HELITAKEOFF, LANDING, STARTTAKEOFF, TAKEOFF, TERM1, TERM2,
        TERM3, TERM4, TERM5, TERM6, TERM7, TERM8,
    };
    type S = TTDPAircraftMovementStates;
    let leaves = s.aircraft();
    let st = crate::aircraft::get_target_airport_if_valid(leaves, v);
    if st.is_null() {
        return S::AMS_TTDP_FLIGHT_TO_TOWER;
    }

    let afc = crate::station_base::station_airport_get_fta(
        st.cast_mut().cast(),
        crate::newgrf_airport::runtime(),
    );
    let a = v.aircraft_state();
    // SAFETY: A live aircraft's state, one field-sized load each.
    let (pos, state) = unsafe { ((*a).pos, (*a).state) };
    // SAFETY: The station's live state machine; the leaf asserts the position.
    let amdflag = unsafe { (leaves.moving)(afc, pos) }.flags;

    match state {
        HANGAR => {
            /* The international airport is a special case as helicopters can land in
             * front of the hangar. Helicopters also change their air.state to
             * AirportMovingDataFlag::HeliLower some time before actually descending. */

            /* This condition only occurs for helicopters, during descent,
             * to a landing by the hangar of an international airport. */
            if amdflag.test(AirportMovingDataFlag::HELI_LOWER) {
                return S::AMS_TTDP_HELI_LAND_AIRPORT;
            }

            /* This condition only occurs for helicopters, before starting descent,
             * to a landing by the hangar of an international airport. */
            if amdflag.test(AirportMovingDataFlag::SLOW_TURN) {
                return S::AMS_TTDP_FLIGHT_TO_TOWER;
            }

            /* The final two conditions apply to helicopters or aircraft.
             * Has reached hangar? */
            if amdflag.test(AirportMovingDataFlag::EXACT_POSITION) {
                return S::AMS_TTDP_HANGAR;
            }

            /* Still moving towards hangar. */
            S::AMS_TTDP_TO_HANGAR
        }

        TERM1 => {
            if amdflag.test(AirportMovingDataFlag::EXACT_POSITION) {
                return S::AMS_TTDP_TO_PAD1;
            }
            S::AMS_TTDP_TO_JUNCTION
        }

        TERM2 => {
            if amdflag.test(AirportMovingDataFlag::EXACT_POSITION) {
                return S::AMS_TTDP_TO_PAD2;
            }
            S::AMS_TTDP_TO_ENTRY_2_AND_3_AND_H
        }

        TERM3 | TERM4 | TERM5 | TERM6 | TERM7 | TERM8 => {
            /* TTDPatch only has 3 terminals, so treat these states the same */
            if amdflag.test(AirportMovingDataFlag::EXACT_POSITION) {
                return S::AMS_TTDP_TO_PAD3;
            }
            S::AMS_TTDP_TO_ENTRY_2_AND_3_AND_H
        }

        HELIPAD1 | HELIPAD2 | HELIPAD3 => {
            /* Will only occur for helicopters.*/
            if amdflag.test(AirportMovingDataFlag::HELI_LOWER) {
                return S::AMS_TTDP_HELI_LAND_AIRPORT; // Descending.
            }
            if amdflag.test(AirportMovingDataFlag::SLOW_TURN) {
                return S::AMS_TTDP_FLIGHT_TO_TOWER; // Still hasn't started descent.
            }
            S::AMS_TTDP_TO_JUNCTION // On the ground.
        }

        // Moving to takeoff position.
        TAKEOFF => S::AMS_TTDP_TO_OUTWAY,

        // Accelerating down runway.
        STARTTAKEOFF => S::AMS_TTDP_TAKEOFF,

        // Ascent
        ENDTAKEOFF => S::AMS_TTDP_CLIMBING,

        // Helicopter is moving to take off position.
        HELITAKEOFF => {
            if leaves.airport_delta_z(afc) == 0 {
                if amdflag.test(AirportMovingDataFlag::HELI_RAISE) {
                    S::AMS_TTDP_HELI_TAKEOFF_AIRPORT
                } else {
                    S::AMS_TTDP_TO_JUNCTION
                }
            } else {
                S::AMS_TTDP_HELI_TAKEOFF_HELIPORT
            }
        }

        FLYING => {
            if amdflag.test(AirportMovingDataFlag::HOLD) {
                S::AMS_TTDP_FLIGHT_APPROACH
            } else {
                S::AMS_TTDP_FLIGHT_TO_TOWER
            }
        }

        // Descent
        LANDING => S::AMS_TTDP_FLIGHT_DESCENT,

        // On the runway braking
        ENDLANDING => {
            if amdflag.test(AirportMovingDataFlag::BRAKE) {
                return S::AMS_TTDP_BRAKING;
            }
            /* Landed - moving off runway */
            S::AMS_TTDP_TO_INWAY
        }

        // Helicoptor is descending.
        HELILANDING | HELIENDLANDING => {
            if amdflag.test(AirportMovingDataFlag::HELI_LOWER) {
                if leaves.airport_delta_z(afc) == 0 {
                    S::AMS_TTDP_HELI_LAND_AIRPORT
                } else {
                    S::AMS_TTDP_HELI_LAND_HELIPORT
                }
            } else {
                S::AMS_TTDP_FLIGHT_TO_TOWER
            }
        }

        _ => S::AMS_TTDP_HANGAR,
    }
}

/// `TTDPAircraftMovementActions`: TTDP style aircraft movement action for GRF Action 2 Var
/// 0xE6.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TTDPAircraftMovementActions(u8);

#[allow(
    dead_code,
    reason = "newgrf_engine.cpp's whole enum; the mapping names some"
)]
impl TTDPAircraftMovementActions {
    const AMA_TTDP_IN_HANGAR: Self = Self(0);
    const AMA_TTDP_ON_PAD1: Self = Self(1);
    const AMA_TTDP_ON_PAD2: Self = Self(2);
    const AMA_TTDP_ON_PAD3: Self = Self(3);
    const AMA_TTDP_HANGAR_TO_PAD1: Self = Self(4);
    const AMA_TTDP_HANGAR_TO_PAD2: Self = Self(5);
    const AMA_TTDP_HANGAR_TO_PAD3: Self = Self(6);
    const AMA_TTDP_LANDING_TO_PAD1: Self = Self(7);
    const AMA_TTDP_LANDING_TO_PAD2: Self = Self(8);
    const AMA_TTDP_LANDING_TO_PAD3: Self = Self(9);
    const AMA_TTDP_PAD1_TO_HANGAR: Self = Self(10);
    const AMA_TTDP_PAD2_TO_HANGAR: Self = Self(11);
    const AMA_TTDP_PAD3_TO_HANGAR: Self = Self(12);
    const AMA_TTDP_PAD1_TO_TAKEOFF: Self = Self(13);
    const AMA_TTDP_PAD2_TO_TAKEOFF: Self = Self(14);
    const AMA_TTDP_PAD3_TO_TAKEOFF: Self = Self(15);
    const AMA_TTDP_HANGAR_TO_TAKEOFF: Self = Self(16);
    const AMA_TTDP_LANDING_TO_HANGAR: Self = Self(17);
    const AMA_TTDP_IN_FLIGHT: Self = Self(18);
}

/// `MapAircraftMovementAction`: map OTTD aircraft movement states to `TTDPatch` style movement
/// actions (`VarAction` 2 Variable 0xE6). This is not fully supported yet but it's enough for
/// Planeset.
#[allow(
    unsafe_code,
    reason = "a field-sized load of the live aircraft's state"
)]
fn map_aircraft_movement_action(v: VehicleRef) -> TTDPAircraftMovementActions {
    use crate::airport::{
        ENDLANDING, ENDTAKEOFF, FLYING, HANGAR, HELIENDLANDING, HELILANDING, HELIPAD1, HELIPAD2,
        HELIPAD3, HELITAKEOFF, LANDING, STARTTAKEOFF, TAKEOFF, TERM1, TERM2, TERM3, TERM4, TERM5,
        TERM6, TERM7, TERM8,
    };
    type A = TTDPAircraftMovementActions;
    // SAFETY: A live aircraft's state; one field-sized load.
    let state = unsafe { (*v.aircraft_state()).state };
    match state {
        HANGAR => {
            if v.cur_speed() > 0 {
                A::AMA_TTDP_LANDING_TO_HANGAR
            } else {
                A::AMA_TTDP_IN_HANGAR
            }
        }

        TERM1 | HELIPAD1 => {
            if v.current_order().is_type(OrderType::OT_LOADING) {
                A::AMA_TTDP_ON_PAD1
            } else {
                A::AMA_TTDP_LANDING_TO_PAD1
            }
        }

        TERM2 | HELIPAD2 => {
            if v.current_order().is_type(OrderType::OT_LOADING) {
                A::AMA_TTDP_ON_PAD2
            } else {
                A::AMA_TTDP_LANDING_TO_PAD2
            }
        }

        TERM3 | TERM4 | TERM5 | TERM6 | TERM7 | TERM8 | HELIPAD3 => {
            if v.current_order().is_type(OrderType::OT_LOADING) {
                A::AMA_TTDP_ON_PAD3
            } else {
                A::AMA_TTDP_LANDING_TO_PAD3
            }
        }

        TAKEOFF          // Moving to takeoff position
        | STARTTAKEOFF   // Accelerating down runway
        | ENDTAKEOFF     // Ascent
        | HELITAKEOFF => {
            /* @todo Need to find which terminal (or hangar) we've come from. How? */
            A::AMA_TTDP_PAD1_TO_TAKEOFF
        }

        FLYING => A::AMA_TTDP_IN_FLIGHT,

        LANDING          // Descent
        | ENDLANDING     // On the runway braking
        | HELILANDING
        | HELIENDLANDING => {
            /* @todo Need to check terminal we're landing to. Is it known yet? */
            if v.current_order().is_type(OrderType::OT_GOTO_DEPOT) {
                A::AMA_TTDP_LANDING_TO_HANGAR
            } else {
                A::AMA_TTDP_LANDING_TO_PAD1
            }
        }

        _ => A::AMA_TTDP_IN_HANGAR,
    }
}

/// `VehicleResolverObject::GetScope`: the scope `scope` selects, after it updates the relative
/// scope. `self_scope`, `parent_scope` and `relative_scope` are the object's three scope
/// records and `cached_relative_count` the address of its `cached_relative_count`; nothing of
/// the resolver record is read, since C++ asks an object that has not been evaluated. The
/// caller maps the scope returned to its own scope, and any other scope to
/// `ResolverObject::GetScope`'s.
///
/// # Safety
/// The records are the object's live records.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::match_same_arms,
    reason = "the original's switch, whose default is the base class's scope"
)]
pub(crate) unsafe fn vehicle_get_scope(
    scope: VarSpriteGroupScope,
    relative: u8,
    self_scope: *const VehicleScopeResolver,
    parent_scope: *const VehicleScopeResolver,
    relative_scope: *mut VehicleScopeResolver,
    cached_relative_count: *const u8,
) -> VarSpriteGroupScope {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF | VarSpriteGroupScope::VSG_SCOPE_PARENT => scope,
        VarSpriteGroupScope::VSG_SCOPE_RELATIVE => {
            let mut count = gb(u32::from(relative), 0, 4).cast_signed();
            let self_v = scope_vehicle(self_scope);
            // SAFETY: The caller's contract; one field-sized load.
            let cached = unsafe { *cached_relative_count };
            if let Some(self_v) = self_v
                && (relative != cached || count == 0)
            {
                /* Note: This caching only works as long as the VSG_SCOPE_RELATIVE cannot be used in
                 *       VarAct2 with procedure calls. */
                if count == 0 {
                    count = crate::newgrf_spritegroup::get_register(0x100);
                }

                let v: Option<VehicleRef> = match gb(u32::from(relative), 6, 2) {
                    // count back (away from the engine), starting at this vehicle
                    0x00 => Some(self_v),
                    // count forward (toward the engine), starting at this vehicle
                    0x01 => {
                        count = count.wrapping_neg();
                        Some(self_v)
                    }
                    // count back, starting at the engine
                    0x02 => scope_vehicle(parent_scope),
                    // count back, starting at the first vehicle in this chain of vehicles with
                    // the same ID, as for vehicle variable 41
                    0x03 => {
                        let mut v: Option<VehicleRef> = None;
                        let mut u = self_v.first();
                        while u != self_v {
                            if u.engine_type() != self_v.engine_type() {
                                v = None;
                            } else if v.is_none() {
                                v = Some(u);
                            }
                            // SAFETY: `self_v` follows `u` in its chain.
                            u = unsafe { u.next_unchecked() };
                        }
                        if v.is_none() {
                            v = Some(self_v);
                        }
                        v
                    }
                    _ => services_assert::not_reached(),
                };
                // The original never updates `cached_relative_count`.
                let moved = VehicleRef::move_by(record_of(v).cast_mut(), count);
                // SAFETY: The caller's contract; a field-sized store.
                unsafe { (*relative_scope).set_vehicle(moved.cast_const()) };
            }
            scope
        }
        _ => scope,
    }
}

/// `LiveryHelper`: determines the livery of an engine. This always uses dual company colours
/// independent of GUI settings. So it is desync-safe. `engine` is the engine type and `v` the
/// vehicle, `None` in purchase list; the livery to use is returned, or null.
#[allow(unsafe_code, reason = "the livery slot reads the live vehicle's shell")]
fn livery_helper(
    s: &Services,
    engine: EngineID,
    v: Option<VehicleRef>,
) -> *const crate::livery::Livery {
    let shared = s.shared;

    match v {
        None => {
            let company = (shared.current_company)();
            if !(shared.company_valid)(company) {
                return ptr::null();
            }
            // SAFETY: The slot reads the engine and company the original passes.
            unsafe {
                (s.get_engine_livery)(
                    engine.base(),
                    company,
                    EngineID::INVALID.base(),
                    ptr::null_mut(),
                )
            }
        }
        Some(v) if v.is_ground_vehicle() => {
            // SAFETY: As above; `v` is a live ground vehicle.
            unsafe {
                (s.get_engine_livery)(
                    v.engine_type().base(),
                    v.owner().base(),
                    v.gcache().first_engine().base(),
                    v.0.as_ptr(),
                )
            }
        }
        Some(v) => {
            // SAFETY: As above; `v` is a live vehicle.
            unsafe {
                (s.get_engine_livery)(
                    v.engine_type().base(),
                    v.owner().base(),
                    EngineID::INVALID.base(),
                    v.0.as_ptr(),
                )
            }
        }
    }
}

/// `PositionHelper`: helper to get the position of a vehicle within a chain of vehicles. `v`
/// is the vehicle to get the position of, and `consecutive` whether to look at the whole
/// chain or the vehicles with the same 'engine type'. Returns the position in the chain from
/// front and tail and chain length.
#[allow(unsafe_code, reason = "the live chain's links")]
fn position_helper(v: VehicleRef, consecutive: bool) -> u32 {
    let mut chain_before: u8 = 0;
    let mut chain_after: u8 = 0;

    let mut u = v.first();
    while u != v {
        chain_before = chain_before.wrapping_add(1);
        if consecutive && u.engine_type() != v.engine_type() {
            chain_before = 0;
        }
        // SAFETY: `v` follows `u` in its chain.
        u = unsafe { u.next_unchecked() };
    }

    while let Some(next) = u.next()
        && (!consecutive || next.engine_type() == v.engine_type())
    {
        chain_after = chain_after.wrapping_add(1);
        u = next;
    }

    u32::from(chain_before)
        | u32::from(chain_after) << 8
        | (u32::from(chain_before) + u32::from(chain_after) + u32::from(consecutive)) << 16
}

/// `std::max_element`: the index of the first greatest element of a non-empty array.
fn max_element(values: &[u8]) -> usize {
    let mut best = 0;
    for (i, &value) in values.iter().enumerate().skip(1) {
        if value > values[best] {
            best = i;
        }
    }
    best
}

/// `cs->weight`, as the original's `int` operand.
fn cargo_weight(cs: crate::cargotype::CargoSpecRef<'_>) -> u32 {
    u32::from(cs.weight())
}

/// `CargoSpec::Get(cargo_type)`.
fn cargo_spec(cargo_type: CargoType) -> crate::cargotype::CargoSpecRef<'static> {
    cargo_spec_get(crate::cargo_registry::services(), cargo_type)
}

/// `CargoSpec::Get(cargo_type)->classes.base()`, as the original's `int` operand.
fn cargo_classes(cargo_type: CargoType) -> u16 {
    cargo_spec_get(crate::cargo_registry::services(), cargo_type)
        .classes()
        .base()
}

/// `object->ro.grffile`, which the original dereferences without a test.
///
/// # Safety
/// `ro` is the evaluating object's live record, whose file is live.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn ro_grffile(s: &Services, ro: *const ResolverObject) -> GRFFileRef<'_> {
    // SAFETY: The caller's contract.
    unsafe { GRFFileRef::of(s.shared, (*ro).grffile) }
}

/// `object->ro.grffile`, or `None` where it is null.
///
/// # Safety
/// `ro` is the evaluating object's live record, whose file is null or live.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn ro_grffile_or_none(s: &Services, ro: *const ResolverObject) -> Option<GRFFileRef<'_>> {
    // SAFETY: The caller's contract.
    unsafe { GRFFileRef::new(s.shared, (*ro).grffile) }
}

/// `ClampTo<uint16_t>(date - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR)`.
fn days_since_original_base_year(date: CalendarDate) -> u32 {
    u32::from(clamp_to_u16(i64::from(
        (date - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR).base(),
    )))
}

/// `(Clamp(year, CalendarTime::ORIGINAL_BASE_YEAR, CalendarTime::ORIGINAL_MAX_YEAR) -
/// CalendarTime::ORIGINAL_BASE_YEAR).base()`.
#[allow(
    clippy::cast_sign_loss,
    reason = "the uint32_t return of the original's int32_t base()"
)]
fn years_since_original_base_year(year: crate::timer_game_calendar::CalendarYear) -> u32 {
    crate::math::clamp(
        year.base(),
        CalendarTime::ORIGINAL_BASE_YEAR.base(),
        CalendarTime::ORIGINAL_MAX_YEAR.base(),
        services_assert::native_check,
    )
    .wrapping_sub(CalendarTime::ORIGINAL_BASE_YEAR.base()) as u32
}

/// `VehicleGetVariable`: the variables of the live vehicle `v`, for the scope `object` of the
/// evaluating object's record `ro`.
///
/// # Safety
/// The module's contract: `object`, `ro` and `available` are live and writable.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::too_many_lines,
    reason = "the original's three switch statements, in its order"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the original's conversions of the uint32_t return, the int8_t and uint8_t parameter casts and its int arithmetic"
)]
#[allow(
    clippy::many_single_char_names,
    clippy::match_same_arms,
    reason = "the original's names, and its switch statements, which give each variable its own case and comment"
)]
unsafe fn vehicle_get_variable(
    s: &Services,
    v: VehicleRef,
    object: *const VehicleScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    use crate::newgrf_callbacks::CallbackID as C;
    let shared = s.shared;
    // SAFETY: The module's contract: the vehicle's cache lives as long as its shell.
    let grf_cache = v.grf_cache();
    /* Calculated vehicle parameters */
    match variable {
        // Get engine GRF ID
        0x25 => {
            return crate::engine_capabilities::get_grfid(s.capabilities, (s.vehicle.engine)(v));
        }

        // Get length of consist
        0x40 => {
            // SAFETY: The module's contract; each access is field-sized.
            unsafe {
                if !has_bit(
                    (*grf_cache).cache_valid,
                    NewGRFCacheValidValues::NCVV_POSITION_CONSIST_LENGTH.to_underlying(),
                ) {
                    (*grf_cache).position_consist_length = position_helper(v, false);
                    set_bit8(
                        &mut (*grf_cache).cache_valid,
                        NewGRFCacheValidValues::NCVV_POSITION_CONSIST_LENGTH.to_underlying(),
                    );
                }
                return (*grf_cache).position_consist_length;
            }
        }

        // Get length of same consecutive wagons
        0x41 => {
            // SAFETY: As 0x40.
            unsafe {
                if !has_bit(
                    (*grf_cache).cache_valid,
                    NewGRFCacheValidValues::NCVV_POSITION_SAME_ID_LENGTH.to_underlying(),
                ) {
                    (*grf_cache).position_same_id_length = position_helper(v, true);
                    set_bit8(
                        &mut (*grf_cache).cache_valid,
                        NewGRFCacheValidValues::NCVV_POSITION_SAME_ID_LENGTH.to_underlying(),
                    );
                }
                return (*grf_cache).position_same_id_length;
            }
        }

        // Consist cargo information
        0x42 => {
            // SAFETY: As 0x40.
            let valid = unsafe {
                has_bit(
                    (*grf_cache).cache_valid,
                    NewGRFCacheValidValues::NCVV_CONSIST_CARGO_INFORMATION.to_underlying(),
                )
            };
            if !valid {
                let mut common_cargoes = [0_u8; CargoType::NUM_CARGO.base() as usize];
                let mut cargo_classes_bits: u8 = 0;
                let mut user_def_data: u8 = 0;

                let mut u = Some(v);
                while let Some(part) = u {
                    u = part.next();
                    if v.vehicle_type() == VehicleType::VEH_TRAIN {
                        user_def_data |= crate::train::Handle::from_vehicle(part).user_def_data();
                    }

                    /* Skip empty engines */
                    if !crate::engine_capabilities::can_carry_cargo((s.vehicle.engine)(part)) {
                        continue;
                    }

                    let cargo_type = part.cargo_type(s);
                    cargo_classes_bits |= cargo_classes(cargo_type) as u8;
                    let count = &mut common_cargoes[usize::from(cargo_type.base())];
                    *count = count.wrapping_add(1);
                }

                /* Pick the most common cargo type */
                let cargo_it = max_element(&common_cargoes);
                /* Return INVALID_CARGO if nothing is carried */
                let common_cargo_type = if common_cargoes[cargo_it] == 0 {
                    CargoType::INVALID_CARGO.base()
                } else {
                    cargo_it as u8
                };

                /* Count subcargo types of common_cargo_type */
                let mut common_subtypes = [0_u8; u8::MAX as usize + 1];
                let mut u = Some(v);
                while let Some(part) = u {
                    u = part.next();
                    /* Skip empty engines and engines not carrying common_cargo_type */
                    if part.cargo_type(s).base() != common_cargo_type
                        || !crate::engine_capabilities::can_carry_cargo((s.vehicle.engine)(part))
                    {
                        continue;
                    }

                    let count = &mut common_subtypes[usize::from(part.cargo_subtype(s))];
                    *count = count.wrapping_add(1);
                }

                /* Pick the most common subcargo type*/
                let subtype_it = max_element(&common_subtypes);
                /* Return UINT8_MAX if nothing is carried */
                let common_subtype = if common_subtypes[subtype_it] == 0 {
                    u8::MAX
                } else {
                    subtype_it as u8
                };

                /* Note: We have to store the untranslated cargotype in the cache as the cache can be read by different NewGRFs,
                 *       which will need different translations */
                // SAFETY: As 0x40.
                unsafe {
                    (*grf_cache).consist_cargo_information = u32::from(cargo_classes_bits)
                        | (u32::from(common_cargo_type) << 8)
                        | (u32::from(common_subtype) << 16)
                        | (u32::from(user_def_data) << 24);
                    set_bit8(
                        &mut (*grf_cache).cache_valid,
                        NewGRFCacheValidValues::NCVV_CONSIST_CARGO_INFORMATION.to_underlying(),
                    );
                }
            }

            /* The cargo translation is specific to the accessing GRF, and thus cannot be cached. */
            // SAFETY: As 0x40.
            let consist_cargo_information = unsafe { (*grf_cache).consist_cargo_information };
            let common_cargo_type = ((consist_cargo_information >> 8) & 0xFF) as u8;

            /* Note:
             *  - Unlike everywhere else the cargo translation table is only used since grf version 8, not 7.
             *  - For translating the cargo type we need to use the GRF which is resolving the variable, which
             *    is object->ro.grffile.
             *    In case of CBID_TRAIN_ALLOW_WAGON_ATTACH this is not the same as v->GetGRF().
             *  - The grffile == nullptr case only happens if this function is called for default vehicles.
             *    And this is only done by CheckCaches().
             */
            // SAFETY: The module's contract.
            let grffile = unsafe { ro_grffile_or_none(s, ro) };
            let common_bitnum =
                if CargoType::from_base(common_cargo_type) == CargoType::INVALID_CARGO {
                    0xFF
                } else {
                    match grffile {
                        Some(grffile) if grffile.grf_version() >= 8 => {
                            grffile.cargo_map(CargoType::from_base(common_cargo_type))
                        }
                        _ => cargo_spec_get(
                            crate::cargo_registry::services(),
                            CargoType::from_base(common_cargo_type),
                        )
                        .bitnum(),
                    }
                };

            return (consist_cargo_information & 0xFFFF_00FF) | u32::from(common_bitnum) << 8;
        }

        // Company information
        0x43 => {
            // SAFETY: As 0x40.
            unsafe {
                if !has_bit(
                    (*grf_cache).cache_valid,
                    NewGRFCacheValidValues::NCVV_COMPANY_INFORMATION.to_underlying(),
                ) {
                    let livery = livery_helper(s, v.engine_type(), Some(v));
                    (*grf_cache).company_information =
                        crate::newgrf_commons::get_company_info(shared, v.owner(), livery);
                    set_bit8(
                        &mut (*grf_cache).cache_valid,
                        NewGRFCacheValidValues::NCVV_COMPANY_INFORMATION.to_underlying(),
                    );
                }
                return (*grf_cache).company_information;
            }
        }

        // Aircraft information
        0x44 => {
            if v.vehicle_type() != VehicleType::VEH_AIRCRAFT
                || !crate::aircraft::is_normal_aircraft(v.subtype())
            {
                return u32::MAX;
            }

            let w = v.next();
            services_assert::assert_with(|| w.is_some());
            // SAFETY: An aircraft has its shadow.
            let w = unsafe { v.next_unchecked() };
            let altitude = clamp_to_u16(i64::from(v.z_pos().wrapping_sub(w.z_pos()))); // Aircraft height - shadow height
            let mut airporttype =
                crate::newgrf_airport::TTDPAirportType::ATP_TTDP_LARGE.to_underlying();

            let leaves = s.aircraft();
            let st = crate::aircraft::get_target_airport_if_valid(leaves, v);

            if !st.is_null() && leaves.airport_tile(st) != crate::tile_type::TileIndex::INVALID {
                let airports = crate::newgrf_airport::runtime();
                airporttype = (airports.ttd_airport_type)(
                    crate::station_base::station_airport_get_spec(st.cast(), airports),
                )
                .to_underlying();
            }

            return (u32::from(clamp_to_u8(i64::from(altitude))) << 8) | u32::from(airporttype);
        }

        // Curvature info
        0x45 => {
            /* Format: xxxTxBxF
             * F - previous wagon to current wagon, 0 if vehicle is first
             * B - current wagon to next wagon, 0 if wagon is last
             * T - previous wagon to next wagon, 0 in an S-bend
             */
            if !v.is_ground_vehicle() {
                return 0;
            }

            let u_p = v.previous();
            let u_n = v.next();
            let check = services_assert::native_check;
            let f = match u_p {
                None => DirDiff::DIRDIFF_SAME,
                Some(u_p) => dir_difference(u_p.direction(), v.direction(), check),
            };
            let b = match u_n {
                None => DirDiff::DIRDIFF_SAME,
                Some(u_n) => dir_difference(v.direction(), u_n.direction(), check),
            };
            let t = change_dir_diff(f, b);

            let encode = |d: DirDiff| {
                u32::from(if d > DirDiff::DIRDIFF_REVERSE {
                    d.to_underlying() | 8
                } else {
                    d.to_underlying()
                })
            };
            return (encode(t) << 16) | (encode(b) << 8) | encode(f);
        }

        // Motion counter
        0x46 => return v.motion_counter(),

        // Vehicle cargo info
        0x47 => {
            /* Format: ccccwwtt
             * tt - the cargo type transported by the vehicle,
             *     translated if a translation table has been installed.
             * ww - cargo unit weight in 1/16 tons, same as cargo prop. 0F.
             * cccc - the cargo class value of the cargo transported by the vehicle.
             */
            let cargo_type = v.cargo_type(s);
            let cs = cargo_spec(cargo_type);

            /* Note:
             * For translating the cargo type we need to use the GRF which is resolving the variable, which
             * is object->ro.grffile.
             * In case of CBID_TRAIN_ALLOW_WAGON_ATTACH this is not the same as v->GetGRF().
             */
            // SAFETY: The module's contract.
            let grffile = unsafe { ro_grffile(s, ro) };
            return (u32::from(cs.classes().base()) << 16)
                | (cargo_weight(cs) << 8)
                | u32::from(grffile.cargo_map(cargo_type));
        }

        // Vehicle Type Info
        0x48 => return u32::from((s.vehicle.engine)(v).flags().base()),
        0x49 => return v.build_year(s).base() as u32,

        0x4A => match v.vehicle_type() {
            VehicleType::VEH_TRAIN => {
                let rt = World::new(shared).get_tile_rail_type(v.tile());
                let rti = crate::rail::get_rail_type_info(shared, rt);
                // SAFETY: The module's contract.
                let grffile = unsafe { ro_grffile_or_none(s, ro) };
                return (if rti.flags().test(crate::rail::RailTypeFlag::Catenary) {
                    0x200
                } else {
                    0
                }) | (if crate::rail::has_power_on_rail_types(
                    shared,
                    crate::train::Handle::from_vehicle(v).railtypes(),
                    rt,
                ) {
                    0x100
                } else {
                    0
                }) | u32::from(crate::type_registry::get_reverse_rail_type_translation(
                    rt, grffile,
                ));
            }

            VehicleType::VEH_ROAD => {
                let rt = World::new(shared)
                    .get_road_type(v.tile(), crate::road::get_road_tram_type(v.roadtype(s)));
                let types = crate::type_availability::services(shared);
                let rti = crate::road::get_road_type_info(types, rt);
                // SAFETY: The module's contract.
                let grffile = unsafe { ro_grffile_or_none(s, ro) };
                return (if rti.flags().test(crate::road::RoadTypeFlag::Catenary) {
                    0x200
                } else {
                    0
                }) | 0x100
                    | u32::from(crate::type_registry::get_reverse_road_type_translation(
                        rt, grffile,
                    ));
            }

            _ => return 0,
        },

        // Long date of last service
        0x4B => return v.date_of_last_service_newgrf(s).base() as u32,

        // Current maximum speed in NewGRF units
        0x4C => {
            if !v.is_primary_vehicle() {
                return 0;
            }
            return v.get_current_max_speed(shared) as u32;
        }

        // Position within articulated vehicle
        0x4D => {
            // SAFETY: As 0x40.
            let valid = unsafe {
                has_bit(
                    (*grf_cache).cache_valid,
                    NewGRFCacheValidValues::NCVV_POSITION_IN_VEHICLE.to_underlying(),
                )
            };
            if !valid {
                let mut artic_before: u8 = 0;
                let mut u = v;
                while u.is_articulated_part() {
                    artic_before = artic_before.wrapping_add(1);
                    // SAFETY: An articulated part has a previous part.
                    u = unsafe { u.previous().unwrap_unchecked() };
                }
                let mut artic_after: u8 = 0;
                let mut u = v;
                while u.has_articulated_part() {
                    artic_after = artic_after.wrapping_add(1);
                    // SAFETY: A part with an articulated part has a next part.
                    u = unsafe { u.next_unchecked() };
                }
                // SAFETY: As 0x40.
                unsafe {
                    (*grf_cache).position_in_vehicle =
                        u32::from(artic_before) | u32::from(artic_after) << 8;
                    set_bit8(
                        &mut (*grf_cache).cache_valid,
                        NewGRFCacheValidValues::NCVV_POSITION_IN_VEHICLE.to_underlying(),
                    );
                }
            }
            // SAFETY: As 0x40.
            return unsafe { (*grf_cache).position_in_vehicle };
        }

        /* Variables which use the parameter */
        // Count consist's engine ID occurrence
        0x60 => {
            if v.vehicle_type() != VehicleType::VEH_TRAIN {
                return u32::from(
                    u32::from((s.vehicle.engine)(v).grf_prop().local_id()) == parameter,
                );
            }

            let mut count: u32 = 0;
            let mut u = Some(v);
            while let Some(part) = u {
                if u32::from((s.vehicle.engine)(part).grf_prop().local_id()) == parameter {
                    count = count.wrapping_add(1);
                }
                u = part.next();
            }
            return count;
        }

        // Get variable of n-th vehicle in chain [signed number relative to vehicle]
        0x61 => 'var61: {
            if !v.is_ground_vehicle() || parameter == 0x61 {
                /* Not available */
                break 'var61;
            }

            /* Only allow callbacks that don't change properties to avoid circular dependencies. */
            // SAFETY: The module's contract; a field-sized load.
            let callback = unsafe { (*ro).callback };
            if callback == C::CBID_NO_CALLBACK
                || callback == C::CBID_RANDOM_TRIGGER
                || callback == C::CBID_TRAIN_ALLOW_WAGON_ATTACH
                || callback == C::CBID_VEHICLE_START_STOP_CHECK
                || callback == C::CBID_VEHICLE_32DAY_CALLBACK
                || callback == C::CBID_VEHICLE_COLOUR_MAPPING
                || callback == C::CBID_VEHICLE_SPAWN_VISUAL_EFFECT
            {
                let u = VehicleRef::move_by(
                    v.0.as_ptr(),
                    crate::newgrf_spritegroup::get_register(0x10F),
                );
                let Some(u) = std::ptr::NonNull::new(u).map(VehicleRef) else {
                    return 0; // available, but zero
                };

                if parameter == 0x5F {
                    /* This seems to be the only variable that makes sense to access via var 61, but is not handled by VehicleGetVariable */
                    return (u32::from(u.random_bits(s)) << 8)
                        | u32::from(u.waiting_random_triggers(s).base());
                }
                // SAFETY: The caller's contract.
                return unsafe {
                    vehicle_get_variable(
                        s,
                        u,
                        object,
                        ro,
                        parameter as u8,
                        crate::newgrf_spritegroup::get_register(0x10E) as u32,
                        available,
                    )
                };
            }
            /* Not available */
        }

        // Curvature/position difference for n-th vehicle in chain [signed number relative to vehicle]
        0x62 => {
            /* Format: zzyyxxFD
             * zz - Signed difference of z position between the selected and this vehicle.
             * yy - Signed difference of y position between the selected and this vehicle.
             * xx - Signed difference of x position between the selected and this vehicle.
             * F  - Flags, bit 7 corresponds to VehState::Hidden.
             * D  - Dir difference, like in 0x45.
             */
            if !v.is_ground_vehicle() {
                return 0;
            }

            let u = VehicleRef::move_by(v.0.as_ptr(), i32::from(parameter as i8));
            let Some(u) = std::ptr::NonNull::new(u).map(VehicleRef) else {
                return 0;
            };

            /* Get direction difference. */
            let prev = (parameter as i8).is_negative();
            let check = services_assert::native_check;
            let mut ret = u32::from(
                if prev {
                    dir_difference(u.direction(), v.direction(), check)
                } else {
                    dir_difference(v.direction(), u.direction(), check)
                }
                .to_underlying(),
            );
            if ret > u32::from(DirDiff::DIRDIFF_REVERSE.to_underlying()) {
                ret |= 0x08;
            }

            if u.vehstatus().test(VehState::Hidden) {
                ret |= 0x80;
            }

            /* Get position difference. */
            let difference = |a: i32, b: i32| {
                ((if prev {
                    b.wrapping_sub(a)
                } else {
                    a.wrapping_sub(b)
                }) & 0xFF) as u32
            };
            ret |= difference(v.x_pos(), u.x_pos()) << 8;
            ret |= difference(v.y_pos(), u.y_pos()) << 16;
            ret |= difference(v.z_pos(), u.z_pos()) << 24;

            return ret;
        }

        0x63 => {
            /* Tile compatibility wrt. arbitrary track-type
             * Format:
             *  bit 0: Type 'parameter' is known.
             *  bit 1: Engines with type 'parameter' are compatible with this tile.
             *  bit 2: Engines with type 'parameter' are powered on this tile.
             *  bit 3: This tile has type 'parameter' or it is considered equivalent (alternate labels).
             */
            // SAFETY: The module's contract.
            let grffile = unsafe { ro_grffile_or_none(s, ro) };
            match v.vehicle_type() {
                VehicleType::VEH_TRAIN => {
                    let param_type =
                        crate::type_registry::get_rail_type_translation(parameter as u8, grffile);
                    if param_type == crate::rail_type::RailType::INVALID_RAILTYPE {
                        return 0x00;
                    }
                    let tile_type = World::new(shared).get_tile_rail_type(v.tile());
                    if tile_type == param_type {
                        return 0x0F;
                    }
                    return (if crate::rail::has_power_on_rail(shared, param_type, tile_type) {
                        0x04
                    } else {
                        0x00
                    }) | (if crate::rail::is_compatible_rail(shared, param_type, tile_type) {
                        0x02
                    } else {
                        0x00
                    }) | 0x01;
                }
                VehicleType::VEH_ROAD => {
                    let rtt = crate::road::get_road_tram_type(v.roadtype(s));
                    let param_type = crate::type_registry::get_road_type_translation(
                        rtt,
                        parameter as u8,
                        grffile,
                    );
                    if param_type == crate::road_type::RoadType::INVALID_ROADTYPE {
                        return 0x00;
                    }
                    let tile_type = World::new(shared).get_road_type(v.tile(), rtt);
                    if tile_type == param_type {
                        return 0x0F;
                    }
                    return (if crate::road::has_power_on_road(shared, param_type, tile_type) {
                        0x06
                    } else {
                        0x00
                    }) | 0x01;
                }
                _ => return 0x00,
            }
        }

        // Count consist's badge ID occurrence
        0x64 => {
            // SAFETY: The module's contract.
            let grffile = unsafe { ro_grffile(s, ro) };
            if v.vehicle_type() != VehicleType::VEH_TRAIN {
                return (s.vehicle.engine)(v)
                    .badges()
                    .get_badge_variable_result(shared, grffile, parameter);
            }

            /* Look up badge index. */
            if parameter as usize >= grffile.badge_list_size() {
                return u32::MAX;
            }
            let index = grffile.badge_list(parameter as usize);

            /* Count number of vehicles that contain this badge index. */
            let mut count: u32 = 0;
            let mut u = Some(v);
            while let Some(part) = u {
                if (s.vehicle.engine)(part).badges().contains(index) {
                    count = count.wrapping_add(1);
                }
                u = part.next();
            }

            return count;
        }

        0x65 => {
            if v.vehicle_type() == VehicleType::VEH_TRAIN {
                let rt = World::new(shared).get_rail_type(v.tile());
                // SAFETY: The module's contract.
                let grffile = unsafe { ro_grffile(s, ro) };
                return crate::rail::get_rail_type_info(shared, rt)
                    .badges()
                    .get_badge_variable_result(shared, grffile, parameter);
            }
            if v.vehicle_type() == VehicleType::VEH_ROAD {
                let rt = World::new(shared)
                    .get_road_type(v.tile(), crate::road::get_road_tram_type(v.roadtype(s)));
                // SAFETY: The module's contract.
                let grffile = unsafe { ro_grffile(s, ro) };
                let types = crate::type_availability::services(shared);
                return crate::road::get_road_type_info(types, rt)
                    .badges()
                    .get_badge_variable_result(shared, grffile, parameter);
            }
            return u32::MAX;
        }

        0x7A => {
            // SAFETY: The module's contract.
            let grffile = unsafe { ro_grffile(s, ro) };
            return (s.vehicle.engine)(v)
                .badges()
                .get_badge_variable_result(shared, grffile, parameter);
        }

        0xFE | 0xFF => {
            let mut modflags: u16 = 0;

            if v.vehicle_type() == VehicleType::VEH_TRAIN {
                use crate::train::VehicleRailFlag;
                let t = crate::train::Handle::from_vehicle(v);
                let is_powered_wagon = t.flags().test(VehicleRailFlag::PoweredWagon);
                // for powered wagons the engine defines the type of engine (i.e. railtype)
                let u = if is_powered_wagon {
                    crate::train::Handle::from_vehicle(v.first())
                } else {
                    t
                };
                let railtype = World::new(shared).get_rail_type(v.tile());
                let powered = t.is_engine() || is_powered_wagon;
                let has_power =
                    crate::rail::has_power_on_rail_types(shared, u.railtypes(), railtype);

                if powered && has_power {
                    set_bit16(&mut modflags, 5);
                }
                if powered && !has_power {
                    set_bit16(&mut modflags, 6);
                }
                if t.flags().test(VehicleRailFlag::Reversed) {
                    set_bit16(&mut modflags, 8);
                }
            }
            if v.vehicle_flags()
                .test(crate::base_consist::VehicleFlag::CARGO_UNLOADING)
            {
                set_bit16(&mut modflags, 1);
            }
            if v.vehicle_flags()
                .test(crate::base_consist::VehicleFlag::BUILT_AS_PROTOTYPE)
            {
                set_bit16(&mut modflags, 10);
            }

            return if variable == 0xFE {
                u32::from(modflags)
            } else {
                gb(u32::from(modflags), 8, 8)
            };
        }

        _ => {}
    }

    /*
     * General vehicle properties
     *
     * Some parts of the TTD Vehicle structure are omitted for various reasons
     * (see http://marcin.ttdpatch.net/sv1codec/TTD-locations.html#_VehicleArray)
     */
    match variable.wrapping_sub(0x80) {
        0x00 => return u32::from(v.vehicle_type().to_underlying()) + 0x10,
        0x01 => return map_old_sub_type(v),
        0x02 => {} // not implemented
        0x03 => {} // not implemented
        0x04 => return v.index(s).base(),
        0x05 => return gb(v.index(s).base(), 8, 8),
        0x06 => {} // not implemented
        0x07 => {} // not implemented
        0x08 => {} // not implemented
        0x09 => {} // not implemented
        0x0A => return u32::from(v.current_order().map_old_order()),
        0x0B => return u32::from(v.current_order().destination().base()),
        0x0C => {
            return u32::from(crate::orders::get_num_orders(v, s.vehicle.orders()).base());
        }
        0x0D => return u32::from(v.cur_real_order_index().base()),
        0x0E => {} // not implemented
        0x0F => {} // not implemented
        0x10 | 0x11 => {
            let ticks: u32 = if v.current_order().is_type(OrderType::OT_LOADING) {
                u32::from(v.load_unload_ticks(s))
            } else {
                match v.vehicle_type() {
                    VehicleType::VEH_TRAIN => {
                        u32::from(crate::train::Handle::from_vehicle(v).wait_counter())
                    }
                    // SAFETY: A live aircraft's state; one field-sized load.
                    VehicleType::VEH_AIRCRAFT => {
                        u32::from(unsafe { (*v.aircraft_state()).turn_counter })
                    }
                    _ => 0,
                }
            };
            return if variable.wrapping_sub(0x80) == 0x10 {
                ticks
            } else {
                gb(ticks, 8, 8)
            };
        }
        0x12 => return days_since_original_base_year(v.date_of_last_service_newgrf(s)),
        0x13 => {
            return gb(
                days_since_original_base_year(v.date_of_last_service_newgrf(s)),
                8,
                8,
            );
        }
        0x14 => return u32::from(v.get_service_interval(s)),
        0x15 => return gb(u32::from(v.get_service_interval(s)), 8, 8),
        0x16 => return u32::from(v.last_station_visited().base()),
        0x17 => return u32::from(v.tick_counter()),
        0x18 | 0x19 => {
            let max_speed: u32 = match v.vehicle_type() {
                VehicleType::VEH_AIRCRAFT => {
                    // Convert to old units.
                    crate::aircraft::speed_old_units(u32::from(v.cached_max_speed()))
                }

                _ => u32::from(v.cached_max_speed()),
            };
            return if variable.wrapping_sub(0x80) == 0x18 {
                max_speed
            } else {
                gb(max_speed, 8, 8)
            };
        }
        0x1A => return v.x_pos() as u32,
        0x1B => return gb(v.x_pos() as u32, 8, 8),
        0x1C => return v.y_pos() as u32,
        0x1D => return gb(v.y_pos() as u32, 8, 8),
        0x1E => return v.z_pos() as u32,
        // for rotors the spriteset contains animation frames, so NewGRF need a different way to tell the helicopter orientation.
        0x1F => {
            // SAFETY: The module's contract; a field-sized load.
            let rotor_in_gui = unsafe { (*object).rotor_in_gui };
            return u32::from(
                if rotor_in_gui {
                    Direction::DIR_W
                } else {
                    v.direction()
                }
                .to_underlying(),
            );
        }
        0x20 => {}        // not implemented
        0x21 => {}        // not implemented
        0x22 => {}        // not implemented
        0x23 => {}        // not implemented
        0x24 => {}        // not implemented
        0x25 => {}        // not implemented
        0x26 => {}        // not implemented
        0x27 => {}        // not implemented
        0x28 => return 0, // cur_image is a potential desyncer due to Action1 in static NewGRFs.
        0x29 => return 0, // cur_image is a potential desyncer due to Action1 in static NewGRFs.
        0x2A => {}        // not implemented
        0x2B => {}        // not implemented
        0x2C => {}        // not implemented
        0x2D => {}        // not implemented
        0x2E => {}        // not implemented
        0x2F => {}        // not implemented
        0x30 => {}        // not implemented
        0x31 => {}        // not implemented
        0x32 => return u32::from(v.vehstatus().base()),
        0x33 => return 0, // non-existent high byte of vehstatus
        0x34 => {
            return if v.vehicle_type() == VehicleType::VEH_AIRCRAFT {
                (u32::from(v.cur_speed()) * 10) / 128
            } else {
                u32::from(v.cur_speed())
            };
        }
        0x35 => {
            return gb(
                if v.vehicle_type() == VehicleType::VEH_AIRCRAFT {
                    (u32::from(v.cur_speed()) * 10) / 128
                } else {
                    u32::from(v.cur_speed())
                },
                8,
                8,
            );
        }
        0x36 => return u32::from(v.subspeed()),
        0x37 => return u32::from(v.acceleration()),
        0x38 => {} // not implemented
        0x39 => return u32::from(v.cargo_type(s).base()),
        0x3A => return u32::from(v.cargo_cap()),
        0x3B => return gb(u32::from(v.cargo_cap()), 8, 8),
        // SAFETY: The shell's live list.
        0x3C => {
            return u32::from(clamp_to_u16(i64::from(unsafe {
                (*v.cargo(s)).stored_count()
            })));
        }
        0x3D => {
            // SAFETY: As 0x3C.
            let count = unsafe { (*v.cargo(s)).stored_count() };
            return gb(u32::from(clamp_to_u16(i64::from(count))), 8, 8);
        }
        0x3E => {
            // SAFETY: As 0x3C.
            return u32::from(unsafe { (*v.cargo(s)).get_first_station(s.cargo_storage()) }.base());
        }
        0x3F => {
            // SAFETY: As 0x3C.
            let periods = unsafe { (*v.cargo(s)).periods_in_transit() };
            return u32::from(clamp_to_u8(i64::from(periods)));
        }
        0x40 => return u32::from(clamp_to_u16(i64::from(v.age(s).base()))),
        0x41 => return gb(u32::from(clamp_to_u16(i64::from(v.age(s).base()))), 8, 8),
        0x42 => return u32::from(clamp_to_u16(i64::from(v.max_age(s).base()))),
        0x43 => {
            return gb(
                u32::from(clamp_to_u16(i64::from(v.max_age(s).base()))),
                8,
                8,
            );
        }
        0x44 => return years_since_original_base_year(v.build_year(s)),
        0x45 => return u32::from(v.unitnumber(s)),
        0x46 => return u32::from((s.vehicle.engine)(v).grf_prop().local_id()),
        0x47 => return gb(u32::from((s.vehicle.engine)(v).grf_prop().local_id()), 8, 8),
        0x48 => {
            use crate::vehicle_func::CustomVehicleSpriteNum;
            if v.vehicle_type() != VehicleType::VEH_TRAIN
                || u32::from(v.spritenum(s))
                    != CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.to_underlying()
            {
                return u32::from(v.spritenum(s));
            }
            return if crate::train::Handle::from_vehicle(v)
                .flags()
                .test(crate::train::VehicleRailFlag::Flipped)
            {
                CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM_REVERSED.to_underlying()
            } else {
                CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.to_underlying()
            };
        }

        0x49 => return u32::from(v.day_counter()),
        0x4A => return u32::from(v.breakdowns_since_last_service(s)),
        0x4B => return u32::from(v.breakdown_ctr()),
        0x4C => return u32::from(v.breakdown_delay(s)),
        0x4D => return u32::from(v.breakdown_chance(s)),
        0x4E => return u32::from(v.reliability(s)),
        0x4F => return gb(u32::from(v.reliability(s)), 8, 8),
        0x50 => return u32::from(v.reliability_spd_dec(s)),
        0x51 => return gb(u32::from(v.reliability_spd_dec(s)), 8, 8),
        0x52 => return clamp_to_i32(v.get_display_profit_this_year(s.vehicle)) as u32,
        0x53 => {
            return gb(
                clamp_to_i32(v.get_display_profit_this_year(s.vehicle)) as u32,
                8,
                24,
            );
        }
        0x54 => {
            return gb(
                clamp_to_i32(v.get_display_profit_this_year(s.vehicle)) as u32,
                16,
                16,
            );
        }
        0x55 => {
            return gb(
                clamp_to_i32(v.get_display_profit_this_year(s.vehicle)) as u32,
                24,
                8,
            );
        }
        0x56 => return clamp_to_i32(v.get_display_profit_last_year(s.vehicle)) as u32,
        0x57 => {
            return gb(
                clamp_to_i32(v.get_display_profit_last_year(s.vehicle)) as u32,
                8,
                24,
            );
        }
        0x58 => {
            return gb(
                clamp_to_i32(v.get_display_profit_last_year(s.vehicle)) as u32,
                16,
                16,
            );
        }
        0x59 => {
            return gb(
                clamp_to_i32(v.get_display_profit_last_year(s.vehicle)) as u32,
                24,
                8,
            );
        }
        0x5A => {
            return match v.next() {
                None => VehicleID::INVALID,
                Some(next) => next.index(s),
            }
            .base();
        }
        0x5B => {} // not implemented
        0x5C => return clamp_to_i32(v.value(s)) as u32,
        0x5D => return gb(clamp_to_i32(v.value(s)) as u32, 8, 24),
        0x5E => return gb(clamp_to_i32(v.value(s)) as u32, 16, 16),
        0x5F => return gb(clamp_to_i32(v.value(s)) as u32, 24, 8),
        0x60 => {} // not implemented
        0x61 => {} // not implemented
        0x62 => {} // vehicle specific, see below
        0x63 => {} // not implemented
        0x64 => {} // vehicle specific, see below
        0x65 => {} // vehicle specific, see below
        0x66 => {} // vehicle specific, see below
        0x67 => {} // vehicle specific, see below
        0x68 => {} // vehicle specific, see below
        0x69 => {} // vehicle specific, see below
        0x6A => {} // not implemented
        0x6B => {} // not implemented
        0x6C => {} // not implemented
        0x6D => {} // not implemented
        0x6E => {} // not implemented
        0x6F => {} // not implemented
        0x70 => {} // not implemented
        0x71 => {} // not implemented
        0x72 => return u32::from(v.cargo_subtype(s)),
        0x73 => {} // vehicle specific, see below
        0x74 => {} // vehicle specific, see below
        0x75 => {} // vehicle specific, see below
        0x76 => {} // vehicle specific, see below
        0x77 => {} // vehicle specific, see below
        0x78 => {} // not implemented
        0x79 => {} // not implemented
        0x7A => return u32::from(v.random_bits(s)),
        0x7B => return u32::from(v.waiting_random_triggers(s).base()),
        0x7C => {} // vehicle specific, see below
        0x7D => {} // vehicle specific, see below
        0x7E => {} // not implemented
        0x7F => {} // vehicle specific, see below
        _ => {}
    }

    /* Vehicle specific properties */
    match v.vehicle_type() {
        VehicleType::VEH_TRAIN => {
            let t = crate::train::Handle::from_vehicle(v);
            match variable.wrapping_sub(0x80) {
                0x62 => return u32::from(t.track().to_underlying()),
                0x66 => {
                    return u32::from(
                        crate::base_bitset_type::get_nth_set_bit(t.railtypes().base(), 0)
                            .map_or(crate::rail_type::RailType::INVALID_RAILTYPE, |bit| {
                                crate::rail_type::RailType::from_underlying(bit)
                            })
                            .to_underlying(),
                    );
                }
                0x73 => {
                    return (0x80 + crate::vehicle_type::VEHICLE_LENGTH)
                        .wrapping_sub(u32::from(v.gcache().cached_veh_length()));
                }
                0x74 => return v.gcache().cached_power(),
                0x75 => return gb(v.gcache().cached_power(), 8, 24),
                0x76 => return gb(v.gcache().cached_power(), 16, 16),
                0x77 => return gb(v.gcache().cached_power(), 24, 8),
                0x7C => return v.first().index(s).base(),
                0x7D => return gb(v.first().index(s).base(), 8, 8),
                0x7F => return 0, // Used for vehicle reversing hack in TTDP
                _ => {}
            }
        }

        VehicleType::VEH_ROAD => {
            let rv = v.road();
            // SAFETY: A live road vehicle's state; each reader is one field-sized load.
            unsafe {
                match variable.wrapping_sub(0x80) {
                    0x62 => return u32::from(crate::road::state(rv)),
                    0x64 => return u32::from(crate::road::blocked_ctr(rv)),
                    0x65 => return gb(u32::from(crate::road::blocked_ctr(rv)), 8, 8),
                    0x66 => return u32::from(crate::road::overtaking(rv)),
                    0x67 => return u32::from(crate::road::overtaking_ctr(rv)),
                    0x68 => return u32::from(crate::road::crashed_ctr(rv)),
                    0x69 => return gb(u32::from(crate::road::crashed_ctr(rv)), 8, 8),
                    _ => {}
                }
            }
        }

        VehicleType::VEH_SHIP => {
            let ship = crate::ship_control::Ship::from_vehicle(v);
            if variable.wrapping_sub(0x80) == 0x62 {
                return u32::from(ship.state().to_underlying());
            }
        }

        VehicleType::VEH_AIRCRAFT => match variable.wrapping_sub(0x80) {
            0x62 => return u32::from(map_aircraft_movement_state(s, v).0), // Current movement state
            // Airport to which the action refers
            // SAFETY: A live aircraft's state; one field-sized load.
            0x63 => return u32::from(unsafe { (*v.aircraft_state()).targetairport }),
            0x66 => return u32::from(map_aircraft_movement_action(v).0), // Current movement action
            _ => {}
        },

        _ => {}
    }

    debug!(
        grf,
        1,
        "Unhandled vehicle variable 0x{:X}, type 0x{:X}",
        variable,
        u32::from(v.vehicle_type().to_underlying())
    );

    // SAFETY: The caller's writable flag.
    unsafe { available.write(false) };
    u32::MAX
}

/// `VehicleScopeResolver::GetVariable` of the scope `scope` of the evaluating object's record
/// `ro`.
///
/// # Safety
/// The module's contract: `scope`, `ro` and `available` are live and writable.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::cast_sign_loss,
    reason = "the uint32_t return of the original's int32_t base()"
)]
#[allow(
    clippy::match_same_arms,
    reason = "the original's switch gives each variable its own case and comment"
)]
pub(crate) unsafe fn get_variable(
    s: &Services,
    scope: *const VehicleScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let Some(v) = scope_vehicle(scope) else {
        /* Vehicle does not exist, so we're in a purchase list */
        let shared = s.shared;
        // SAFETY: The module's contract; a field-sized load.
        let self_type = unsafe { (*scope).self_type };
        let engine = || crate::engine_capabilities::get(s.capabilities, self_type);
        match variable {
            // Owner information
            0x43 => {
                let livery = livery_helper(s, self_type, None);
                return crate::newgrf_commons::get_company_info(
                    shared,
                    crate::company_type::CompanyID::from_base((shared.current_company)()),
                    livery,
                );
            }
            0x46 => return 0, // Motion counter
            // Vehicle cargo info
            0x47 => {
                let e = engine();
                let cargo_type = e.get_default_cargo_type();
                if is_valid_cargo_type(cargo_type) {
                    let cs = cargo_spec(cargo_type);
                    // SAFETY: The module's contract.
                    let grffile = unsafe { ro_grffile(s, ro) };
                    return (u32::from(cs.classes().base()) << 16)
                        | (cargo_weight(cs) << 8)
                        | u32::from(grffile.cargo_map(cargo_type));
                }
                return 0x0000_00FF;
            }
            0x48 => return u32::from(engine().flags().base()), // Vehicle Type Info
            0x49 => return crate::timer_game_common::calendar_year().base() as u32, // 'Long' format build year
            0x4B => return crate::timer_game_common::calendar_date().base() as u32, // Long date of last service

            0x7A => {
                // SAFETY: The module's contract.
                let grffile = unsafe { ro_grffile(s, ro) };
                return engine()
                    .badges()
                    .get_badge_variable_result(shared, grffile, parameter);
            }

            // Date of last service
            0x92 => {
                return days_since_original_base_year(crate::timer_game_common::calendar_date());
            }
            0x93 => {
                return gb(
                    days_since_original_base_year(crate::timer_game_common::calendar_date()),
                    8,
                    8,
                );
            }
            // Build year
            0xC4 => {
                return years_since_original_base_year(crate::timer_game_common::calendar_year());
            }
            0xC6 => return u32::from(engine().grf_prop().local_id()),
            0xC7 => return gb(u32::from(engine().grf_prop().local_id()), 8, 8),
            0xDA => return VehicleID::INVALID.base(), // Next vehicle
            0xF2 => return 0,                         // Cargo subtype
            _ => {}
        }

        // SAFETY: The caller's writable flag.
        unsafe { available.write(false) };
        return u32::MAX;
    };

    // SAFETY: The caller's contract.
    unsafe { vehicle_get_variable(s, v, scope, ro, variable, parameter, available) }
}

impl RandomTriggersBase for VehicleRandomTriggers {
    fn base(self) -> u32 {
        u32::from(self.base())
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "static_cast<VehicleRandomTriggers> keeps the original's implicit C++ integer conversion"
    )]
    fn from_base(value: u32) -> Self {
        Self::from_base(value as u8)
    }
}

/// `VehicleResolverObject::WagonOverride`: application of 'wagon overrides'.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WagonOverride(pub u8);
crate::enum_type::impl_underlying!(WagonOverride, u8);

impl WagonOverride {
    /// Resolve no wagon overrides.
    pub(crate) const WO_NONE: Self = Self(0);
    /// Resolve wagon overrides.
    pub(crate) const WO_UNCACHED: Self = Self(1);
    /// Resolve wagon overrides using `TrainCache::cached_override`.
    pub(crate) const WO_CACHED: Self = Self(2);
    /// Resolve self-override (helicopter rotors and such).
    pub(crate) const WO_SELF: Self = Self(3);
}

/// `VehicleResolverObject`: resolver for a vehicle (chain).
pub(crate) struct VehicleResolverObject {
    /// The base resolver.
    base: SpecializedResolverObject<VehicleRandomTriggers>,
    /// Scope resolver for the indicated vehicle.
    self_scope: VehicleScopeResolver,
    /// Scope resolver for its parent vehicle.
    parent_scope: VehicleScopeResolver,
    /// Scope resolver for an other vehicle in the chain.
    relative_scope: VehicleScopeResolver,
    /// Relative position of the other vehicle.
    cached_relative_count: u8,
}

impl VehicleResolverObject {
    /// `VehicleResolverObject::VehicleResolverObject`: resolver of a vehicle (chain).
    /// `engine_type` is the engine type, `v` the %Vehicle being resolved, `wagon_override` the
    /// application of wagon overrides, `callback` the callback ID, and `callback_param1` and
    /// `callback_param2` the first (var 10) and second (var 18) parameters of the callback.
    /// The header's `rotor_in_gui` takes its default, `false`; its one other value is passed
    /// by the C++ drawing caller, which builds the C++ object.
    #[allow(unsafe_code, reason = "the object's own records")]
    pub(crate) fn new(
        s: &Services,
        engine_type: EngineID,
        v: Option<VehicleRef>,
        wagon_override: WagonOverride,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        let rotor_in_gui = false;
        let parent = record_of(v.map(VehicleRef::first));
        let v = record_of(v);
        let mut object = Self {
            base: SpecializedResolverObject::new(ResolverObject::new(
                get_engine_grf_file(s, engine_type),
                callback,
                callback_param1,
                callback_param2,
            )),
            self_scope: VehicleScopeResolver::new(engine_type, v, rotor_in_gui),
            parent_scope: VehicleScopeResolver::new(engine_type, parent, rotor_in_gui),
            relative_scope: VehicleScopeResolver::new(engine_type, v, rotor_in_gui),
            cached_relative_count: 0,
        };
        // SAFETY: The object's own records; the caller's vehicle is null or live.
        unsafe {
            vehicle_resolver_object_body(
                s,
                &raw mut object.base.base,
                &raw const object.self_scope,
                wagon_override,
            );
        }
        object
    }

    /// The record, with the object's scopes bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut self.cached_relative_count).cast::<c_void>();
        self.base.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::VEHICLE,
                ScopeData {
                    vehicle: &raw mut self.self_scope,
                },
            ),
            parent_scope: ScopeResolver::new(
                ScopeClass::VEHICLE,
                ScopeData {
                    vehicle: &raw mut self.parent_scope,
                },
            ),
            relative_scope: ScopeResolver::new(
                ScopeClass::VEHICLE,
                ScopeData {
                    vehicle: &raw mut self.relative_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::VEHICLE, state)
        };
        &raw mut self.base.base
    }

    /// `ResolverObject::ResolveCallback`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn resolve_callback(&mut self, s: &Services, regs100: RegisterSpan) -> u16 {
        let common = s.shared.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, its engine's file and groups are live, and the
        // span is the caller's.
        unsafe { ResolverObject::resolve_callback(common, ro, regs100) }
    }

    /// `SpecializedResolverObject::SetWaitingRandomTriggers`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn set_waiting_random_triggers(&mut self, triggers: VehicleRandomTriggers) {
        // SAFETY: The object's own record.
        unsafe {
            SpecializedResolverObject::set_waiting_random_triggers(&raw mut self.base, triggers);
        }
    }

    /// `ResolverObject::ResolveRerandomisation`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn resolve_rerandomisation(&mut self, s: &Services) {
        let common = s.shared.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, and its engine's file and groups are live.
        unsafe { ResolverObject::resolve_rerandomisation(common, ro) };
    }

    /// `SpecializedResolverObject::GetUsedRandomTriggers`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn get_used_random_triggers(&self) -> VehicleRandomTriggers {
        // SAFETY: The object's own record.
        unsafe { SpecializedResolverObject::get_used_random_triggers(&raw const self.base) }
    }

    /// `ResolverObject::GetReseedSum`.
    #[allow(unsafe_code, reason = "the object's own record")]
    pub(crate) fn get_reseed_sum(&self) -> u32 {
        // SAFETY: The object's own record.
        unsafe { ResolverObject::get_reseed_sum(&raw const self.base.base) }
    }
}

/// `VehicleResolverObject::ResolveReal`: the real sprite group of `group` for the self scope
/// `self_scope`.
///
/// # Safety
/// `self_scope` is the evaluating object's live scope, and `group` a live `RealSpriteGroup`.
#[allow(unsafe_code, reason = "the module's contract")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<uint>(group.loaded.size()) and static_cast<uint>(group.loading.size()) keep the original's conversions"
)]
pub(crate) unsafe fn resolve_real(
    s: &Services,
    common: &crate::newgrf_spritegroup::Services,
    self_scope: *const VehicleScopeResolver,
    group: *const SpriteGroup,
) -> *const SpriteGroup {
    use crate::newgrf_spritegroup::{loaded, loading};
    let Some(v) = scope_vehicle(self_scope) else {
        let loading = loading(common, group);
        if loading.len != 0 {
            // SAFETY: The group's vector holds `len` groups.
            return unsafe { *loading.data };
        }
        let loaded = loaded(common, group);
        if loaded.len != 0 {
            // SAFETY: As above.
            return unsafe { *loaded.data };
        }
        return ptr::null();
    };

    let order = v.first().current_order();
    let not_loading = order.unload_type() == OrderUnloadType::NoUnload
        && order.load_type() == OrderLoadType::NoLoad;
    let in_motion = !order.is_type(OrderType::OT_LOADING) || not_loading;

    let groups = if in_motion {
        loaded(common, group)
    } else {
        loading(common, group)
    };
    let totalsets = groups.len as u32;

    if totalsets == 0 {
        return ptr::null();
    }

    // SAFETY: The shell's live list.
    let stored = unsafe { (*v.cargo(s)).stored_count() };
    let mut set = stored.wrapping_mul(totalsets) / u32::from(std::cmp::max(1, v.cargo_cap()));
    set = std::cmp::min(set, totalsets - 1);

    // SAFETY: `set` is below the vector's length.
    unsafe { *groups.data.add(set as usize) }
}

/// `VehicleResolverObject::GetFeature` of the object whose self scope is `self_scope`.
///
/// # Safety
/// `self_scope` is a live scope record.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_feature(
    s: &Services,
    self_scope: *const VehicleScopeResolver,
) -> GrfSpecFeature {
    // SAFETY: The caller's contract; a field-sized load.
    let self_type = unsafe { (*self_scope).self_type };
    match crate::engine_capabilities::get(s.capabilities, self_type).r#type() {
        VehicleType::VEH_TRAIN => GrfSpecFeature::GSF_TRAINS,
        VehicleType::VEH_ROAD => GrfSpecFeature::GSF_ROADVEHICLES,
        VehicleType::VEH_SHIP => GrfSpecFeature::GSF_SHIPS,
        VehicleType::VEH_AIRCRAFT => GrfSpecFeature::GSF_AIRCRAFT,
        _ => GrfSpecFeature::GSF_INVALID,
    }
}

/// `VehicleResolverObject::GetDebugID` of the object whose self scope is `self_scope`.
///
/// # Safety
/// `self_scope` is a live scope record.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) unsafe fn get_debug_id(s: &Services, self_scope: *const VehicleScopeResolver) -> u32 {
    // SAFETY: The caller's contract; a field-sized load.
    let self_type = unsafe { (*self_scope).self_type };
    u32::from(
        crate::engine_capabilities::get(s.capabilities, self_type)
            .grf_prop()
            .local_id(),
    )
}

/// `GetEngineGrfFile`: get the grf file associated with an engine type.
fn get_engine_grf_file(s: &Services, engine_type: EngineID) -> *const GRFFile {
    let e = crate::engine_capabilities::get_or_null(s.capabilities, engine_type);
    e.and_then(|e| e.get_grf(s.shared))
        .map_or(ptr::null(), GRFFileRef::as_ptr)
}

/// `VehicleResolverObject::VehicleResolverObject`'s body, after the base and the scopes are
/// built: choose the root sprite group of the record `ro` for the self scope `self_scope`.
///
/// # Safety
/// `ro` and `self_scope` are the object's live records, whose vehicle is null or live.
#[allow(unsafe_code, reason = "the module's contract")]
unsafe fn vehicle_resolver_object_body(
    s: &Services,
    ro: *mut ResolverObject,
    self_scope: *const VehicleScopeResolver,
    wagon_override: WagonOverride,
) {
    // SAFETY: The caller's contract; a field-sized load.
    let engine_type = unsafe { (*self_scope).self_type };
    let v = scope_vehicle(self_scope);
    let set_root = |group: *const SpriteGroup| {
        // SAFETY: The caller's contract; a field-sized store.
        unsafe { (*ro).root_spritegroup = group };
    };
    if wagon_override == WagonOverride::WO_SELF {
        set_root(crate::engine::bindings::get_wagon_override_sprite_set(
            crate::engine_capabilities::get(s.capabilities, engine_type),
            CargoGRFFileProps::SG_DEFAULT,
            engine_type,
        ));
    } else {
        if wagon_override != WagonOverride::WO_NONE
            && let Some(v) = v
            && v.is_ground_vehicle()
        {
            services_assert::assert_with(|| v.engine_type() == engine_type); // overrides make little sense with fake scopes

            /* For trains we always use cached value, except for callbacks because the override spriteset
             * to use may be different than the one cached. It happens for callback 0x15 (refit engine),
             * as v->cargo_type is temporary changed to the new type */
            if wagon_override == WagonOverride::WO_CACHED
                && v.vehicle_type() == VehicleType::VEH_TRAIN
            {
                set_root(crate::train::Handle::from_vehicle(v).cached_override(s));
            } else {
                set_root(crate::engine::bindings::get_wagon_override_sprite_set(
                    crate::engine_capabilities::get(s.capabilities, v.engine_type()),
                    v.cargo_type(s),
                    v.gcache().first_engine(),
                ));
            }
        }

        // SAFETY: The caller's contract; a field-sized load.
        if unsafe { (*ro).root_spritegroup }.is_null() {
            let e = crate::engine_capabilities::get(s.capabilities, engine_type);
            let cargo = match v {
                Some(v) => v.cargo_type(s),
                None => CargoGRFFileProps::SG_PURCHASE,
            };
            set_root(
                crate::newgrf_commons::get_first_sprite_group_of(
                    [cargo, CargoGRFFileProps::SG_DEFAULT],
                    |cargo| e.grf_prop().get_sprite_group(cargo).cast(),
                )
                .cast(),
            );
        }
    }
}

/// `VehicleResolverObject::VehicleResolverObject`'s body, for the C++ object's constructor.
///
/// # Safety
/// As [`vehicle_resolver_object_body`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_resolver_object(
    s: &Services,
    ro: *mut ResolverObject,
    self_scope: *const VehicleScopeResolver,
    wagon_override: u8,
) {
    // SAFETY: The caller's contract.
    unsafe { vehicle_resolver_object_body(s, ro, self_scope, WagonOverride(wagon_override)) };
}

/// `VehicleResolverObject::GetScope`, for the C++ object's override: its three scope records,
/// the address of its `cached_relative_count`, and the scope and relative it is asked for.
/// Returns the scope the object maps to its member, or another for `ResolverObject::GetScope`.
///
/// # Safety
/// As [`vehicle_get_scope`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_resolver_scope(
    self_scope: *const VehicleScopeResolver,
    parent_scope: *const VehicleScopeResolver,
    relative_scope: *mut VehicleScopeResolver,
    cached_relative_count: *const u8,
    scope: u8,
    relative: u8,
) -> u8 {
    // SAFETY: The caller's contract.
    unsafe {
        vehicle_get_scope(
            VarSpriteGroupScope::from_underlying(scope),
            relative,
            self_scope,
            parent_scope,
            relative_scope,
            cached_relative_count,
        )
    }
    .to_underlying()
}

/// `VehicleScopeResolver::SetVehicle`, for the C++ scope.
///
/// # Safety
/// `scope` is a live scope record.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_scope_set(
    scope: *mut VehicleScopeResolver,
    v: *const VehicleRecord,
) {
    // SAFETY: The caller's contract.
    unsafe { (*scope).set_vehicle(v) };
}

/// `VehicleScopeResolver::GetVariable`, for the C++ scope: its record and its object's record.
///
/// # Safety
/// As [`get_variable`].
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_scope_variable(
    s: &Services,
    scope: *const VehicleScopeResolver,
    ro: *mut ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { get_variable(s, scope, ro, variable, parameter, available) }
}

/// `VehicleScopeResolver::GetRandomBits`, for the C++ scope.
///
/// # Safety
/// `scope` is a live scope record.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_random_bits(
    s: &Services,
    scope: *const VehicleScopeResolver,
) -> u32 {
    get_random_bits(s, scope)
}

/// `VehicleScopeResolver::GetRandomTriggers`, for the C++ scope.
///
/// # Safety
/// `scope` is a live scope record.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_random_triggers(
    s: &Services,
    scope: *const VehicleScopeResolver,
) -> u32 {
    get_random_triggers(s, scope)
}

/// `Vehicle::InvalidateNewGRFCache`: invalidates cached `NewGRF` variables.
#[allow(unsafe_code, reason = "the module's contract")]
pub(crate) fn invalidate_newgrf_cache(v: VehicleRef) {
    // SAFETY: The module's contract: the shell's cache, one field-sized store.
    unsafe {
        (*v.grf_cache()).cache_valid = 0;
    }
}

/// `Vehicle::InvalidateNewGRFCacheOfChain`: invalidates cached `NewGRF` variables of all
/// vehicles in the chain (after the current vehicle).
pub(crate) fn invalidate_newgrf_cache_of_chain(v: VehicleRef) {
    let mut u = Some(v);
    while let Some(part) = u {
        invalidate_newgrf_cache(part);
        u = part.next();
    }
}

/// `Vehicle::InvalidateNewGRFCache`, for the C++ shell's facade.
///
/// # Safety
/// `v` is a live record.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_invalidate_newgrf_cache(v: *mut VehicleRecord) {
    invalidate_newgrf_cache(VehicleRef::of(v));
}

/// `Vehicle::InvalidateNewGRFCacheOfChain`, for the C++ shell's facade.
///
/// # Safety
/// `v` is a live record.
#[allow(unsafe_code, reason = "the module's contract")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_invalidate_newgrf_cache_of_chain(
    v: *mut VehicleRecord,
) {
    invalidate_newgrf_cache_of_chain(VehicleRef::of(v));
}

/// A new shell's `NewGRFCache` and visual effect, default-initialised.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_grf_cache_new() -> *mut NewGRFCache {
    Box::into_raw(Box::<VehicleCacheOwner>::default()).cast()
}

/// The address of the visual effect of the cache `cache` allocated.
///
/// # Safety
/// `cache` is a live allocation of [`openttd_rust_vehicle_grf_cache_new`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_visual_cache(cache: *mut NewGRFCache) -> *mut u8 {
    // SAFETY: The caller's contract; the address forms no reference.
    unsafe { &raw mut (*cache.cast::<VehicleCacheOwner>()).visual_effect }
}

/// Release the allocation of [`openttd_rust_vehicle_grf_cache_new`].
///
/// # Safety
/// `cache` is a live allocation of [`openttd_rust_vehicle_grf_cache_new`], released once.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_grf_cache_delete(cache: *mut NewGRFCache) {
    // SAFETY: The caller's contract.
    drop(unsafe { Box::from_raw(cache.cast::<VehicleCacheOwner>()) });
}

/// `UsesWagonOverride`: check if a wagon is currently using a wagon override.
pub(crate) fn uses_wagon_override(s: &Services, v: VehicleRef) -> bool {
    services_assert::assert_with(|| v.vehicle_type() == VehicleType::VEH_TRAIN);
    !crate::train::Handle::from_vehicle(v)
        .cached_override(s)
        .is_null()
}

/// `GetWagonOverrideSpriteSet`, for the C++ facade.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_wagon_override(
    s: &Services,
    engine: u16,
    cargo: u8,
    overriding_engine: u16,
) -> *const SpriteGroup {
    crate::engine::bindings::get_wagon_override_sprite_set(
        crate::engine_capabilities::get(s.capabilities, EngineID::from_base(engine)),
        CargoType::from_base(cargo),
        EngineID::from_base(overriding_engine),
    )
}

/// `GetVehicleCallback`: evaluate a newgrf callback for vehicles. `callback` is the callback
/// to evaluate, `param1` and `param2` its first and second parameters, `engine` the engine
/// type of the vehicle to evaluate the callback for, `v` the vehicle to evaluate the callback
/// for, or `None` if it doesn't exist yet, and `regs100` receives additional result values
/// from registers 100+. Returns the value the callback returned, or `CALLBACK_FAILED` if it
/// failed.
pub(crate) fn get_vehicle_callback(
    s: &Services,
    callback: CallbackID,
    param1: u32,
    param2: u32,
    engine: EngineID,
    v: Option<VehicleRef>,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = VehicleResolverObject::new(
        s,
        engine,
        v,
        WagonOverride::WO_UNCACHED,
        callback,
        param1,
        param2,
    );
    object.resolve_callback(s, regs100)
}

/// The arguments of `GetVehicleCallbackParent`, in its parameters' order.
pub(crate) struct VehicleCallbackParent<'a> {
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
    /// The vehicle to use for parent scope.
    pub parent: Option<VehicleRef>,
    /// Additional result values from registers 100+.
    pub regs100: RegisterSpan<'a>,
}

/// `GetVehicleCallbackParent`: evaluate a newgrf callback for vehicles with a different
/// vehicle for parent scope. Returns the value the callback returned, or `CALLBACK_FAILED` if
/// it failed.
pub(crate) fn get_vehicle_callback_parent(s: &Services, args: &VehicleCallbackParent<'_>) -> u16 {
    let mut object = VehicleResolverObject::new(
        s,
        args.engine,
        args.v,
        WagonOverride::WO_NONE,
        args.callback,
        args.param1,
        args.param2,
    );
    object.parent_scope.set_vehicle(record_of(args.parent));
    object.resolve_callback(s, args.regs100)
}

/// `GetVehicleCallback`, or `GetVehicleCallbackParent` where `has_parent`, for the C++
/// facades: `regs` and `count` give the register output.
///
/// # Safety
/// `v` and `parent` are null or live records, and `regs` holds `count` writable values or is
/// null with `count` zero.
#[allow(unsafe_code, reason = "export")]
#[allow(
    clippy::too_many_arguments,
    reason = "the two facades' parameters as base integers, behind one shim"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_callback(
    s: &Services,
    callback: u16,
    param1: u32,
    param2: u32,
    engine: u16,
    v: *mut VehicleRecord,
    parent: *mut VehicleRecord,
    has_parent: bool,
    regs: *mut i32,
    count: usize,
) -> u16 {
    let v = std::ptr::NonNull::new(v).map(VehicleRef);
    // SAFETY: The caller's contract: `regs` addresses `count` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(regs, count) };
    if has_parent {
        get_vehicle_callback_parent(
            s,
            &VehicleCallbackParent {
                callback: CallbackID::from_underlying(callback),
                param1,
                param2,
                engine: EngineID::from_base(engine),
                v,
                parent: std::ptr::NonNull::new(parent).map(VehicleRef),
                regs100,
            },
        )
    } else {
        get_vehicle_callback(
            s,
            CallbackID::from_underlying(callback),
            param1,
            param2,
            EngineID::from_base(engine),
            v,
            regs100,
        )
    }
}

/* Callback 36 handlers */
/// `GetVehicleProperty`.
pub(crate) fn get_vehicle_property(
    s: &Services,
    v: VehicleRef,
    property: PropertyID,
    orig_value: i32,
    is_signed: bool,
) -> i32 {
    get_engine_property(s, v.engine_type(), property, orig_value, Some(v), is_signed)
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
        CallbackID::CBID_VEHICLE_MODIFY_PROPERTY,
        u32::from(property.to_underlying()),
        0,
        engine,
        v,
        RegisterSpan::EMPTY,
    );
    if callback != CALLBACK_FAILED {
        if is_signed {
            /* Sign extend 15 bit integer */
            return i32::from((callback << 1).cast_signed()) / 2;
        }
        return i32::from(callback);
    }

    orig_value
}

/// `GetEngineProperty`, or `GetVehicleProperty` where `v` is given, for the C++ facades.
///
/// # Safety
/// `v` is null or a live record.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_property(
    s: &Services,
    engine: u16,
    property: u8,
    orig_value: i32,
    v: *mut VehicleRecord,
    is_signed: bool,
) -> i32 {
    get_engine_property(
        s,
        EngineID::from_base(engine),
        PropertyID::from_underlying(property),
        orig_value,
        std::ptr::NonNull::new(v).map(VehicleRef),
        is_signed,
    )
}

/// `BuildProbabilityType`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BuildProbabilityType(pub u8);
crate::enum_type::impl_underlying!(BuildProbabilityType, u8);

#[allow(non_upper_case_globals)]
impl BuildProbabilityType {
    /// `BuildProbabilityType::Reversed`.
    pub(crate) const Reversed: Self = Self(0);
}

/// `TestVehicleBuildProbability`: test for vehicle build probability type. `v` is the vehicle
/// whose build probability to test, and `type` the build probability type to test for.
/// Returns true or false depending on the probability result, or `None` if the callback
/// failed.
pub(crate) fn test_vehicle_build_probability(
    s: &Services,
    v: Option<VehicleRef>,
    engine: EngineID,
    r#type: BuildProbabilityType,
) -> Option<bool> {
    const PROBABILITY_RANGE: u16 = 100;
    let p = get_vehicle_callback(
        s,
        CallbackID::CBID_VEHICLE_BUILD_PROBABILITY,
        u32::from(r#type.0),
        0,
        engine,
        v,
        RegisterSpan::EMPTY,
    );
    if p == CALLBACK_FAILED {
        return None;
    }

    Some(
        u32::from(p) + s.shared.random_range(u32::from(PROBABILITY_RANGE))
            >= u32::from(PROBABILITY_RANGE),
    )
}

/// `TestVehicleBuildProbability`, for the C++ facade: -1 for `std::nullopt`, else 0 or 1.
///
/// # Safety
/// `v` is null or a live record.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_build_probability(
    s: &Services,
    v: *mut VehicleRecord,
    engine: u16,
    r#type: u8,
) -> i8 {
    match test_vehicle_build_probability(
        s,
        std::ptr::NonNull::new(v).map(VehicleRef),
        EngineID::from_base(engine),
        BuildProbabilityType(r#type),
    ) {
        None => -1,
        Some(result) => i8::from(result),
    }
}

/// `DoTriggerVehicleRandomisation`.
#[allow(
    clippy::match_same_arms,
    reason = "the original's switch over the five triggers, each with its own comment"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "uint16_t new_random_bits = Random() and the uint16_t random_bits' compound assignments keep the original's conversions"
)]
fn do_trigger_vehicle_randomisation(
    s: &Services,
    v: VehicleRef,
    trigger: VehicleRandomTrigger,
    base_random_bits: u16,
    first: bool,
) {
    /* We can't trigger a non-existent vehicle... */
    // `assert(v != nullptr)`: a reference is never null, and the C++ facade's export asserts.

    let mut object = VehicleResolverObject::new(
        s,
        v.engine_type(),
        Some(v),
        WagonOverride::WO_CACHED,
        CallbackID::CBID_RANDOM_TRIGGER,
        0,
        0,
    );
    // store now for var 5F
    v.set_waiting_random_triggers(s, v.waiting_random_triggers(s).set(trigger));
    object.set_waiting_random_triggers(v.waiting_random_triggers(s));
    object.resolve_rerandomisation(s);

    /* Store remaining triggers. */
    v.set_waiting_random_triggers(
        s,
        v.waiting_random_triggers(s)
            .without(object.get_used_random_triggers()),
    );

    /* Rerandomise bits. Scopes other than SELF are invalid for rerandomisation. For bug-to-bug-compatibility with TTDP we ignore the scope. */
    let new_random_bits = s.shared.random() as u16;
    let reseed = object.get_reseed_sum();
    v.set_random_bits(s, v.random_bits(s) & !(reseed as u16));
    v.set_random_bits(
        s,
        v.random_bits(s)
            | ((if first {
                new_random_bits
            } else {
                base_random_bits
            }) & reseed as u16),
    );

    match trigger {
        VehicleRandomTrigger::NewCargo => {
            /* All vehicles in chain get ANY_NEW_CARGO trigger now.
             * So we call it for the first one and they will recurse.
             * Indexing part of vehicle random bits needs to be
             * same for all triggered vehicles in the chain (to get
             * all the random-cargo wagons carry the same cargo,
             * i.e.), so we give them all the NEW_CARGO triggered
             * vehicle's portion of random bits. */
            services_assert::native_check(first);
            do_trigger_vehicle_randomisation(
                s,
                v.first(),
                VehicleRandomTrigger::AnyNewCargo,
                new_random_bits,
                false,
            );
        }

        VehicleRandomTrigger::Depot => {
            /* We now trigger the next vehicle in chain recursively.
             * The random bits portions may be different for each
             * vehicle in chain. */
            if let Some(next) = v.next() {
                do_trigger_vehicle_randomisation(s, next, trigger, 0, true);
            }
        }

        VehicleRandomTrigger::Empty => {
            /* We now trigger the next vehicle in chain
             * recursively.  The random bits portions must be same
             * for each vehicle in chain, so we give them all
             * first chained vehicle's portion of random bits. */
            if let Some(next) = v.next() {
                do_trigger_vehicle_randomisation(
                    s,
                    next,
                    trigger,
                    if first {
                        new_random_bits
                    } else {
                        base_random_bits
                    },
                    false,
                );
            }
        }

        VehicleRandomTrigger::AnyNewCargo => {
            /* Now pass the trigger recursively to the next vehicle
             * in chain. */
            services_assert::native_check(!first);
            if let Some(next) = v.next() {
                do_trigger_vehicle_randomisation(s, next, trigger, base_random_bits, false);
            }
        }

        VehicleRandomTrigger::Callback32 => { /* Do not do any recursion */ }

        _ => {}
    }
}

/// `TriggerVehicleRandomisation`.
pub(crate) fn trigger_vehicle_randomisation(
    s: &Services,
    v: VehicleRef,
    trigger: VehicleRandomTrigger,
) {
    invalidate_newgrf_cache_of_chain(v);
    do_trigger_vehicle_randomisation(s, v, trigger, 0, true);
    invalidate_newgrf_cache_of_chain(v);
}

/// `TriggerVehicleRandomisation`, for the C++ facade.
///
/// # Safety
/// `v` is a live record.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_randomise(
    s: &Services,
    v: *mut VehicleRecord,
    trigger: u8,
) {
    services_assert::native_check(!v.is_null());
    trigger_vehicle_randomisation(
        s,
        VehicleRef::of(v),
        VehicleRandomTrigger::from_underlying(trigger),
    );
}

/// `FillNewGRFVehicleCache`: fill the `grf_cache` of the given vehicle.
#[allow(
    unsafe_code,
    reason = "the module's contract and the object's own records"
)]
pub(crate) fn fill_newgrf_vehicle_cache(s: &Services, v: VehicleRef) {
    /* These variables we have to check; these are the ones with a cache. */
    const CACHE_ENTRIES: [(u8, NewGRFCacheValidValues); 5] = [
        (0x40, NewGRFCacheValidValues::NCVV_POSITION_CONSIST_LENGTH),
        (0x41, NewGRFCacheValidValues::NCVV_POSITION_SAME_ID_LENGTH),
        (0x42, NewGRFCacheValidValues::NCVV_CONSIST_CARGO_INFORMATION),
        (0x43, NewGRFCacheValidValues::NCVV_COMPANY_INFORMATION),
        (0x4D, NewGRFCacheValidValues::NCVV_POSITION_IN_VEHICLE),
    ];
    const _: () =
        assert!(NewGRFCacheValidValues::NCVV_END.to_underlying() as usize == CACHE_ENTRIES.len());

    let mut ro = VehicleResolverObject::new(
        s,
        v.engine_type(),
        Some(v),
        WagonOverride::WO_NONE,
        CallbackID::CBID_NO_CALLBACK,
        0,
        0,
    );

    /* Resolve all the variables, so their caches are set. */
    let grf_cache = v.grf_cache();
    let record = ro.bind();
    for (variable, bit) in CACHE_ENTRIES {
        /* Only resolve when the cache isn't valid. */
        // SAFETY: The module's contract; a field-sized load.
        if has_bit(unsafe { (*grf_cache).cache_valid }, bit.to_underlying()) {
            continue;
        }
        let mut stub = true;
        // SAFETY: The object's own self scope and record; `stub` is this function's.
        unsafe {
            get_variable(
                s,
                &raw const ro.self_scope,
                record,
                variable,
                0,
                &raw mut stub,
            );
        }
    }

    /* Make sure really all bits are set. */
    // SAFETY: The module's contract; a field-sized load.
    let cache_valid = unsafe { (*grf_cache).cache_valid };
    services_assert::assert_with(|| {
        u32::from(cache_valid) == (1 << NewGRFCacheValidValues::NCVV_END.to_underlying()) - 1
    });
}

/// `FillNewGRFVehicleCache`, for the C++ facade.
///
/// # Safety
/// `v` is a live record.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_grf_fill(s: &Services, v: *mut VehicleRecord) {
    fill_newgrf_vehicle_cache(s, VehicleRef::of(v));
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleResolverServices" ["vehicle_resolver"] => Services {
        age,
        aircraft,
        breakdown_chance,
        breakdown_delay,
        breakdowns_since_last_service,
        build_year,
        cached_override,
        capabilities,
        cargo,
        cargo_storage,
        cargo_subtype,
        cargo_type,
        date_of_last_service,
        date_of_last_service_newgrf,
        get_engine_livery,
        get_service_interval,
        index,
        load_unload_ticks,
        max_age,
        random_bits,
        reliability,
        reliability_spd_dec,
        roadtype,
        set_cached_override,
        set_random_bits,
        set_service_interval,
        set_waiting_random_triggers,
        shared,
        spritenum,
        unitnumber,
        value,
        vehicle,
        waiting_random_triggers,
    };
    "NewGRFCache" ["vehicle_resolver"] => NewGRFCache { position_consist_length, position_same_id_length, consist_cargo_information, company_information, position_in_vehicle, cache_valid };
}

/// Test-only table with every leaf unreachable; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = {
    use crate::test_tables::{unreachable0, unreachable1, unreachable2, unreachable4};
    Services {
        age: unreachable1,
        aircraft: unreachable0,
        breakdown_chance: unreachable1,
        breakdown_delay: unreachable1,
        breakdowns_since_last_service: unreachable1,
        build_year: unreachable1,
        cached_override: unreachable1,
        capabilities: &crate::engine_capabilities::TEST_TABLE,
        cargo: unreachable1,
        cargo_storage: unreachable0,
        cargo_subtype: unreachable1,
        cargo_type: unreachable1,
        date_of_last_service: unreachable1,
        date_of_last_service_newgrf: unreachable1,
        get_engine_livery: unreachable4,
        get_service_interval: unreachable1,
        index: unreachable1,
        load_unload_ticks: unreachable1,
        max_age: unreachable1,
        random_bits: unreachable1,
        reliability: unreachable1,
        reliability_spd_dec: unreachable1,
        roadtype: unreachable1,
        set_cached_override: unreachable2,
        set_random_bits: unreachable2,
        set_service_interval: unreachable2,
        set_waiting_random_triggers: unreachable2,
        shared: &crate::test_tables::SHARED,
        spritenum: unreachable1,
        unitnumber: unreachable1,
        value: unreachable1,
        vehicle: &crate::test_tables::VEHICLE,
        waiting_random_triggers: unreachable1,
    }
};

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
    /// `Vehicle::age`.
    with_age: age: unsafe extern "C" fn(*mut VehicleRecord) -> i32;
    /// The engine table.
    with_capabilities: capabilities: &'static crate::engine_capabilities::Services;
    /// `Vehicle::cargo`.
    with_cargo: cargo: unsafe extern "C" fn(
        *mut VehicleRecord,
    ) -> *const crate::cargo_storage::VehicleCargoList;
    /// The cargo storage table.
    with_cargo_storage: cargo_storage: unsafe extern "C" fn() -> *const crate::cargo_storage::Services;
    /// `Vehicle::cargo_type`.
    with_cargo_type: cargo_type: unsafe extern "C" fn(*mut VehicleRecord) -> u8;
    /// `Vehicle::index`.
    with_index: index: unsafe extern "C" fn(*mut VehicleRecord) -> u32;
    /// The shared table.
    with_shared: shared: &'static crate::services::Services;
    /// Store `Vehicle::waiting_random_triggers`.
    with_set_waiting_random_triggers: set_waiting_random_triggers: unsafe extern "C" fn(*mut VehicleRecord, u8);
    /// `Vehicle::unitnumber`.
    with_unitnumber: unitnumber: unsafe extern "C" fn(*mut VehicleRecord) -> u16;
}

#[cfg(test)]
impl Services {
    /// This table over a copy of its shared table whose sprite-group table is
    /// `sprite_groups`'s.
    pub(crate) fn with_sprite_groups(
        self,
        sprite_groups: extern "C" fn() -> *const crate::newgrf_spritegroup::Services,
    ) -> Self {
        let shared = Box::leak(Box::new(crate::services::Services {
            sprite_groups,
            ..*self.shared
        }));
        Self { shared, ..self }
    }
    /// This table with a randomisation that reads no waiting trigger and no random bits, and
    /// stores none, over a sprite-group table that resolves no group: the engines a test
    /// triggers have no sprite group, so the randomisation reseeds nothing.
    pub(crate) fn with_inert_randomisation(self) -> Self {
        extern "C" fn waiting_random_triggers(_: *mut VehicleRecord) -> u8 {
            0
        }
        extern "C" fn set_waiting_random_triggers(_: *mut VehicleRecord, _: u8) {}
        extern "C" fn random_bits(_: *mut VehicleRecord) -> u16 {
            0
        }
        extern "C" fn set_random_bits(_: *mut VehicleRecord, _: u16) {}
        extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
            &crate::newgrf_spritegroup::TEST_TABLE
        }
        Self {
            random_bits,
            set_random_bits,
            set_waiting_random_triggers,
            waiting_random_triggers,
            ..self
        }
        .with_sprite_groups(sprite_groups)
    }
}

/// `TEST_TABLE` with the vehicle member readers `index`, `cargo_type`, `cargo_subtype` and
/// `cargo`, for tests outside this module.
#[cfg(test)]
pub(crate) const fn test_table_with_members(
    index: unsafe extern "C" fn(*mut VehicleRecord) -> u32,
    cargo_type: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    cargo_subtype: unsafe extern "C" fn(*mut VehicleRecord) -> u8,
    cargo: unsafe extern "C" fn(
        *mut VehicleRecord,
    ) -> *const crate::cargo_storage::VehicleCargoList,
) -> Services {
    Services {
        cargo,
        cargo_subtype,
        cargo_type,
        index,
        ..TEST_TABLE
    }
}

/// The address a test engine's default sprite group stands at: a `native_table`'s groups are
/// native groups whatever their address, and the evaluator only reads them through the
/// table.
#[cfg(test)]
static TEST_GROUP: u8 = 0;

/// Give the test engine `engine` the stand-in default sprite group, so its vehicle callbacks
/// resolve through the table's `common`, a `newgrf_spritegroup::native_table`.
#[cfg(test)]
pub(crate) fn give_test_group(engine: *const crate::engine::Lifecycle) {
    crate::vehicle::EngineRef::of(engine)
        .grf_prop()
        .set_sprite_group(
            CargoGRFFileProps::SG_DEFAULT,
            (&raw const TEST_GROUP).cast(),
        );
}

/// The evaluating record's self scope, for a test's native group.
///
/// # Safety
/// `ro` is a vehicle object's record under evaluation.
#[cfg(test)]
#[allow(unsafe_code, reason = "the evaluating record's bound scope")]
pub(crate) unsafe fn test_self_scope(ro: *const ResolverObject) -> VehicleScopeResolver {
    // SAFETY: The caller's contract: a bound vehicle scope.
    unsafe { *(*ro).scopes.self_scope.data.vehicle }
}

/// `GetVehicleProperty` returns the callback's result when callback 0x36 answers and the
/// fallback when it fails. The properties and fallbacks are those the aircraft and road
/// boundary fixtures supply.
#[cfg(test)]
mod property_tests {
    use super::{Services, TEST_TABLE, get_vehicle_property, give_test_group};
    use crate::engine::Lifecycle;
    use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
    use crate::newgrf_properties::PropertyID;
    use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::VehicleType;
    use std::cell::Cell;

    thread_local! {
        static ENGINE: Cell<*const Lifecycle> = const { Cell::new(std::ptr::null()) };
        /// The callback's answer, and the property it was last asked for.
        static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
        static ASKED: Cell<Option<(u16, u32)>> = const { Cell::new(None) };
    }
    extern "C" fn engine(_: u16) -> *const Lifecycle {
        ENGINE.get()
    }
    extern "C" fn cargo_type(_: *mut crate::vehicle_base::VehicleRecord) -> u8 {
        0
    }
    #[allow(unsafe_code, reason = "the evaluating record")]
    extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
        // SAFETY: The evaluator passes its live record.
        let (callback, param1) = unsafe { ((*ro).callback, (*ro).callback_param1) };
        ASKED.set(Some((callback.to_underlying(), param1)));
        let answer = ANSWER.get();
        if answer == CALLBACK_FAILED {
            return ResolverResult::Monostate.into();
        }
        ResolverResult::CallbackResult(answer).into()
    }
    extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
        thread_local! {
            static TABLE: &'static crate::newgrf_spritegroup::Services =
                Box::leak(Box::new(crate::newgrf_spritegroup::native_table(answer)));
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }

    #[test]
    #[allow(unsafe_code, reason = "the test's own records")]
    fn get_vehicle_property_returns_the_fallback_when_the_callback_fails() {
        let _lock = crate::newgrf_spritegroup::temp_store_lock();
        let capabilities: &'static _ = Box::leak(Box::new(
            (crate::engine_capabilities::TEST_TABLE).with_engine(engine),
        ));
        let s = Services {
            capabilities,
            cargo_type,
            ..TEST_TABLE
        }
        .with_sprite_groups(common);
        let e = crate::engine::openttd_rust_engine_new();
        give_test_group(e);
        ENGINE.set(e);
        let record = crate::vehicle_base::VehicleRecord::new(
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
            assert_eq!(
                get_vehicle_property(&s, v, property, fallback, false),
                fallback
            );
            assert_eq!(
                ASKED.get(),
                Some((
                    CallbackID::CBID_VEHICLE_MODIFY_PROPERTY.to_underlying(),
                    u32::from(property.to_underlying())
                ))
            );
            ANSWER.set(200);
            assert_eq!(get_vehicle_property(&s, v, property, fallback, false), 200);
        }
        // SAFETY: The test's owners, deleted once.
        unsafe {
            crate::vehicle_base::openttd_rust_vehicle_record_delete(record);
            crate::engine::openttd_rust_engine_destroy(e);
        }
    }
}

/// The two native assertions no caller reaches: a wagon override for a vehicle of another
/// engine, and the `NewCargo` trigger of a part that is not the first of its trigger.
#[cfg(test)]
mod assertion_tests {
    use super::{
        Services, TEST_TABLE, VehicleScopeResolver, WagonOverride,
        do_trigger_vehicle_randomisation, vehicle_resolver_object_body,
    };
    use crate::engine::Lifecycle;
    use crate::engine_type::EngineID;
    use crate::newgrf_callbacks::CallbackID;
    use crate::newgrf_spritegroup::ResolverObject;
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::{VehicleRandomTrigger, VehicleType};

    extern "C" fn engine(_: u16) -> *const Lifecycle {
        crate::engine::openttd_rust_engine_new()
    }
    /// The marker each draw writes, so the isolated test can count the draws before the
    /// assertion.
    const DRAW_MARKER: &str = "newgrf_vehicle test random draw";
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        eprintln!("{DRAW_MARKER}");
        0x1234_5678
    }
    extern "C" fn cargo_type(_: *mut crate::vehicle_base::VehicleRecord) -> u8 {
        0
    }

    /// `assert(v->engine_type == engine_type)`: a wagon override other than `WO_NONE` and
    /// `WO_SELF` of a ground vehicle of another engine than the object's.
    #[test]
    #[allow(unsafe_code, reason = "the test's own records")]
    fn a_wagon_override_of_another_engine_ends_at_the_native_assertion() {
        if crate::services_assert::isolate_test_exit(
            "newgrf_vehicle::assertion_tests::a_wagon_override_of_another_engine_ends_at_the_native_assertion",
        ) {
            return;
        }
        let capabilities: &'static _ = Box::leak(Box::new(
            (crate::engine_capabilities::TEST_TABLE).with_engine(engine),
        ));
        let s = Services {
            capabilities,
            ..TEST_TABLE
        };
        let record =
            crate::vehicle_base::VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_TRAIN);
        // SAFETY: The test's fresh record.
        unsafe {
            (*record).engine_type = EngineID::from_base(3);
        }
        let self_scope = VehicleScopeResolver::new(EngineID::from_base(4), record, false);
        let mut ro = ResolverObject::new(std::ptr::null(), CallbackID::CBID_NO_CALLBACK, 0, 0);
        // SAFETY: The test's own records; the body ends at the assertion.
        unsafe {
            vehicle_resolver_object_body(
                &s,
                &raw mut ro,
                &raw const self_scope,
                WagonOverride::WO_UNCACHED,
            );
        }
        unreachable!("the native assertion ends the process");
    }

    /// `assert(first)` of `VehicleRandomTrigger::AnyNewCargo`, after the one draw of the
    /// randomisation.
    #[test]
    fn any_new_cargo_as_the_first_trigger_ends_at_the_native_assertion() {
        if crate::services_assert::isolate_test_exit_after(
            "newgrf_vehicle::assertion_tests::any_new_cargo_as_the_first_trigger_ends_at_the_native_assertion",
            DRAW_MARKER,
        ) {
            return;
        }
        let _lock = crate::newgrf_spritegroup::temp_store_lock();
        let capabilities: &'static _ = Box::leak(Box::new(
            (crate::engine_capabilities::TEST_TABLE).with_engine(engine),
        ));
        let s = Services {
            capabilities,
            shared: Box::leak(Box::new(crate::services::fixture(
                std::ptr::null_mut(),
                random,
            ))),
            ..TEST_TABLE
        }
        .with_cargo_type(cargo_type)
        .with_inert_randomisation();
        let record = crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_AIRCRAFT,
        );
        let v = VehicleRef::of(record);
        do_trigger_vehicle_randomisation(&s, v, VehicleRandomTrigger::AnyNewCargo, 0, true);
        unreachable!("the native assertion ends the process");
    }
}
