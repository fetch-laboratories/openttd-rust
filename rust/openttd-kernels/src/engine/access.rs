/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Engine`'s members, its `VehInfo<T>()` variant accessor and the inline member functions
//! of `engine_base.h`, read in place from the generated record.
//!
//! An [`EngineRef`], and each view taken from it, names a live engine record: one of the
//! engine pool's, which C++ allocates and frees outside the game loop and command
//! execution, or a test's own record. A handle is formed in the current serialized entry,
//! and each reader is one field-sized load at its call; none keeps a reference into the
//! record across a callback, a mutation or the record's destruction.
use crate::cargo_type::{CargoType, CargoTypes};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::economy_type::Price;
use crate::engine::Lifecycle;
use crate::engine::records::{
    AircraftVehicleInfo, EngineInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo,
};
use crate::engine_type::{
    EngineClass, EngineDisplayFlags, EngineFlags, EngineID, EngineMiscFlags, ExtraEngineFlags,
    RailVehicleTypes,
};
use crate::landscape_type::LandscapeTypes;
use crate::newgrf::CargoLabelChoice;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::VehicleCallbackMasks;
use crate::rail_type::RailTypes;
use crate::raw_field::{read_field, record_accessors};
use crate::road_type::RoadType;
use crate::sound_type::SoundID;
use crate::strings_type::StringID;
use crate::timer_game_calendar::{CalendarDate, CalendarYear};
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleType;
use std::ptr::NonNull;

impl EngineRef {
    record_accessors! {
        self => self.0.as_ptr();
        /// `Engine::index`: the engine's pool index, or a staged record's position.
        @public get index: EngineID;
        /// `Engine::type`: vehicle type, ie `VEH_ROAD`, `VEH_TRAIN`, etc.
        @public get r#type: VehicleType;
        /// `Engine::flags`: flags of the engine. @see `EngineFlags`
        get flags: EngineFlags as base;
        /// `Engine::company_avail`: bit for each company whether the engine is available for that
        /// company.
        get company_avail: CompanyMask as base;
        /// `Engine::original_image_index`: original vehicle image index, thus the image index of
        /// the overridden vehicle.
        get original_image_index: u8;
        /// `Engine::reliability`: current reliability of the engine.
        @public get reliability: u16;
        /// `Engine::reliability_spd_dec`: speed of reliability decay between services (per day).
        get reliability_spd_dec: u16;
    }
}

#[allow(unsafe_code)] // Field-sized loads and field addresses of the live record.
impl EngineRef {
    /// The handle of a record the original dereferences without a test (`Engine::Get`,
    /// `v->GetEngine()`, a member function's `this`).
    pub(crate) fn of(record: *const Lifecycle) -> Self {
        // SAFETY: The record is live, as the type's contract states, so it is not null.
        Self(unsafe { NonNull::new_unchecked(record.cast_mut()) })
    }

    /// `Engine::info`.
    #[must_use]
    pub fn info(self) -> EngineInfoRef {
        // SAFETY: The record is live (the type's contract); this takes its address only.
        EngineInfoRef(unsafe { &raw const (*self.0.as_ptr()).info })
    }

    /// `VehInfo<RailVehicleInfo>()`, as `RailVehInfo` reads it.
    #[must_use]
    pub fn rail_veh_info(self) -> RailVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RailVehicleInfoRef(unsafe { Lifecycle::rail(self.0.as_ptr()) })
    }

    /// `VehInfo<RoadVehicleInfo>()`, as `RoadVehInfo` reads it.
    #[must_use]
    pub fn road_veh_info(self) -> RoadVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RoadVehicleInfoRef(unsafe { Lifecycle::road(self.0.as_ptr()) })
    }

    /// `VehInfo<ShipVehicleInfo>()`, as `ShipVehInfo` reads it.
    #[must_use]
    pub fn ship_veh_info(self) -> ShipVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        ShipVehicleInfoRef(unsafe { Lifecycle::ship(self.0.as_ptr()) })
    }

    /// `VehInfo<AircraftVehicleInfo>()`, as `AircraftVehInfo` reads it.
    pub(crate) fn aircraft_veh_info(self) -> AircraftVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        AircraftVehicleInfoRef(unsafe { Lifecycle::aircraft(self.0.as_ptr()) })
    }

    /// `Engine::grf_prop`: link to `NewGRF`.
    pub(crate) fn grf_prop(self) -> crate::engine::bindings::GrfPropsRef {
        // SAFETY: The record is live (the type's contract); this takes its address only.
        crate::engine::bindings::GrfPropsRef(unsafe {
            &raw mut (*self.0.as_ptr()).bindings.grf_prop
        })
    }

    /// `Engine::badges`.
    #[must_use]
    pub fn badges(self) -> crate::newgrf_specs::BadgeSpan {
        // SAFETY: The record is live (the type's contract); the view ends before any write
        // to the vector.
        unsafe { &(*self.0.as_ptr()).bindings.badges }.badge_view()
    }

    /// `e->badges = badges`: the record takes the owned list, so the old list is dropped with
    /// no borrow of it live.
    pub(crate) fn set_badges(self, badges: Vec<BadgeID>) {
        // SAFETY: The record is live (the type's contract) and its badge vector Rust-owned; no
        // view of it is held across this store.
        unsafe {
            (*self.0.as_ptr()).bindings.badges = crate::industrytype::NativeVec::from_vec(badges);
        }
    }

    /// `e->badges`, edited in place by `edit`, which makes no call that reaches the engine.
    pub(crate) fn edit_badges<R>(self, edit: impl FnOnce(&mut Vec<BadgeID>) -> R) -> R {
        // SAFETY: The record is live (the type's contract) and its badge vector Rust-owned;
        // nothing else borrows it during the edit.
        unsafe { (*self.0.as_ptr()).bindings.badges.edit(edit) }
    }

    /// `Engine::GetGRF`: the `NewGRF` the engine is tied to, the GRF providing the Action 3;
    /// `None` where it is null.
    #[must_use]
    pub fn get_grf(
        self,
        shared: &crate::services::Services,
    ) -> Option<crate::newgrf::GRFFileRef<'_>> {
        // SAFETY: A non-null `grf_prop.grffile` is a live file: engines are rebuilt before
        // the loader frees the files they name.
        unsafe { crate::newgrf::GRFFileRef::new(shared, self.grf_prop().grffile()) }
    }
}

/// The members `engine.cpp`'s bodies read and store, each a field-sized load or store at
/// its call through the record's pointer.
impl EngineRef {
    record_accessors! {
        self => self.0.as_ptr();
        /// `Engine::company_hidden`: bit for each company whether the engine is normally hidden in
        /// the build gui for that company.
        @public both company_hidden, set_company_hidden: CompanyMask as base;
        /// `Engine::preview_asked`: bit for each company which has already been offered a preview.
        both preview_asked, set_preview_asked: CompanyMask as base;
        /// `Engine::preview_company`: company which is currently being offered a preview
        /// `CompanyID::Invalid()` means no company.
        @public both preview_company, set_preview_company: CompanyID as base;
        /// `Engine::preview_wait`: daily countdown timer for timeout of offering the engine to the
        /// `preview_company` company.
        both preview_wait, set_preview_wait: u8;
        /// `Engine::intro_date`: date of introduction of the engine.
        @public both intro_date, set_intro_date: CalendarDate as base;
        /// `Engine::age`: age of the engine in months.
        both age, set_age: i32;
        /// `Engine::reliability_start`: initial reliability of the engine.
        both reliability_start, set_reliability_start: u16;
        /// `Engine::reliability_max`: maximal reliability of the engine.
        both reliability_max, set_reliability_max: u16;
        /// `Engine::reliability_final`: final reliability of the engine.
        both reliability_final, set_reliability_final: u16;
        /// `Engine::duration_phase_1`: first reliability phase in months, increasing reliability
        /// from `reliability_start` to `reliability_max`.
        both duration_phase_1, set_duration_phase_1: u16;
        /// `Engine::duration_phase_2`: second reliability phase in months, keeping
        /// `reliability_max`.
        both duration_phase_2, set_duration_phase_2: u16;
        /// `Engine::duration_phase_3`: third reliability phase in months, decaying to
        /// `reliability_final`.
        both duration_phase_3, set_duration_phase_3: u16;
        /// `Engine::display_last_variant`: NOSAVE client-side-only last variant selected.
        @public both display_last_variant, set_display_last_variant: EngineID as base;
        set flags, set_flags: EngineFlags as base;
        set company_avail, set_company_avail: CompanyMask as base;
        set reliability, set_reliability: u16;
        set reliability_spd_dec, set_reliability_spd_dec: u16;
        /// `Engine::display_flags`: NOSAVE client-side-only display flags for build engine list.
        @public both display_flags, set_display_flags: EngineDisplayFlags as base;
        /// `Engine::list_position`: the place of the engine in the lists.
        @public both list_position, set_list_position: u16;
    }
}

#[allow(
    unsafe_code,
    reason = "field-sized loads, stores and the name's address of the live record"
)]
impl EngineRef {
    /// `e->name == name`: whether the custom name of engine is `name`. The name is borrowed
    /// only for the comparison, so no view of it outlives this call.
    pub(crate) fn has_name(self, name: &[u8]) -> bool {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned; no
        // borrow of it can be held by the caller, since none leaves this module.
        unsafe { (*self.0.as_ptr()).name.as_slice() == name }
    }

    /// `Engine::name`, as its owned bytes.
    pub(crate) fn name(self) -> Vec<u8> {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned; the
        // copy ends the borrow.
        unsafe { (*self.0.as_ptr()).name.to_vec() }
    }
    /// `e->name = text`: the record takes the owned bytes, so the old name is dropped with no
    /// borrow of it live.
    pub(crate) fn set_name(self, text: Vec<u8>) {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned.
        unsafe { (*self.0.as_ptr()).name = crate::industrytype::NativeVec::from_vec(text) };
    }
}

impl EngineRef {
    /// `Engine::IsHidden`: check whether the engine is hidden in the GUI for the given
    /// company.
    #[must_use]
    pub fn is_hidden(self, c: CompanyID) -> bool {
        c < MAX_COMPANIES && self.company_hidden().test(c)
    }
    /// The handle of a record the original tests for null (`Engine::GetIfValid`), or
    /// `None` for a null record.
    pub(crate) fn new(record: *const Lifecycle) -> Option<Self> {
        NonNull::new(record.cast_mut()).map(Self)
    }

    /// The record itself, for a service or export that takes it.
    pub(crate) fn as_ptr(self) -> *const Lifecycle {
        self.0.as_ptr()
    }

    /// `Engine::GetDefaultCargoType`: determines the default cargo type of an engine.
    ///
    /// Usually a valid cargo is returned, even though the vehicle has zero capacity, and can
    /// therefore not carry anything. But the cargotype is still used for livery selection
    /// etc..
    ///
    /// Vehicles with `INVALID_CARGO` as default cargo are usually not available, but it can
    /// appear as default cargo of articulated parts.
    #[must_use]
    pub fn get_default_cargo_type(self) -> CargoType {
        self.info().cargo_type()
    }

    /// `Engine::IsGroundVehicle`: true iff the engine is a train or a road vehicle.
    pub(crate) fn is_ground_vehicle(self) -> bool {
        self.r#type() == VehicleType::VEH_TRAIN || self.r#type() == VehicleType::VEH_ROAD
    }
}

#[allow(unsafe_code)] // The live record's union payload addresses.
impl Lifecycle {
    /// `std::get<T>(vehicle_info)`'s test: the record holds `variant`, or the original's
    /// `std::bad_variant_access` ends the game.
    fn holds(record: *const Self, variant: VehicleType) {
        if read_field!(record, vehicle_info_type) != variant {
            crate::services_assert::bad_variant_access();
        }
    }

    /// `VehInfo<RailVehicleInfo>()` of a live record: its rail payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn rail(record: *const Self) -> *mut RailVehicleInfo {
        Self::holds(record, VehicleType::VEH_TRAIN);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.rail }
    }

    /// `VehInfo<RoadVehicleInfo>()` of a live record: its road payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn road(record: *const Self) -> *mut RoadVehicleInfo {
        Self::holds(record, VehicleType::VEH_ROAD);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.road }
    }

    /// `VehInfo<ShipVehicleInfo>()` of a live record: its ship payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn ship(record: *const Self) -> *mut ShipVehicleInfo {
        Self::holds(record, VehicleType::VEH_SHIP);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.ship }
    }

    /// `VehInfo<AircraftVehicleInfo>()` of a live record: its aircraft payload, never retained
    /// across a mutation or the record's destruction.
    pub(crate) unsafe fn aircraft(record: *const Self) -> *mut AircraftVehicleInfo {
        Self::holds(record, VehicleType::VEH_AIRCRAFT);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.aircraft }
    }
}

/// `Engine::info` of a live engine, under [`EngineRef`]'s contract.
#[derive(Clone, Copy, Debug)]
pub struct EngineInfoRef(*const EngineInfo);
impl EngineInfoRef {
    record_accessors! {
        self => self.0.cast_mut();
        /// `EngineInfo::lifelength`: lifetime of a single vehicle.
        both lifelength, set_lifelength: CalendarYear as base;
        both load_amount, set_load_amount: u8;
        /// `EngineInfo::climates`: climates supported by the engine.
        both climates, set_climates: LandscapeTypes as base;
        both cargo_type, set_cargo_type: CargoType as base;
        /// `EngineInfo::refit_mask`: cargo types the engine can be refitted to.
        @public both refit_mask, set_refit_mask: CargoTypes as base;
        both refit_cost, set_refit_cost: u8;
        /// `EngineInfo::misc_flags`: miscellaneous flags. @see `EngineMiscFlags`
        @public both misc_flags, set_misc_flags: EngineMiscFlags as base;
        /// `EngineInfo::callback_mask`: bitmask of vehicle callbacks that have to be called.
        @public both callback_mask, set_callback_mask: VehicleCallbackMasks as base;
        /// `EngineInfo::string_id`: default name of engine.
        both string_id, set_string_id: StringID as base;
        /// `EngineInfo::cargo_age_period`: number of ticks before carried cargo is aged.
        both cargo_age_period, set_cargo_age_period: u16;
        /// `EngineInfo::base_intro`: basic date of engine introduction (without random parts).
        @public both base_intro, set_base_intro: CalendarDate as base;
        /// `EngineInfo::base_life`: basic duration of engine availability (without random parts).
        /// `0xFF` = infinite life.
        both base_life, set_base_life: CalendarYear as base;
        both decay_speed, set_decay_speed: u8;
        /// `EngineInfo::retire_early`: vehicle will be retired this many years early.
        both retire_early, set_retire_early: i8;
        both extra_flags, set_extra_flags: ExtraEngineFlags as base;
        /// `EngineInfo::variant_id`: engine variant ID. If set, will be treated specially in
        /// purchase lists.
        @public both variant_id, set_variant_id: EngineID;
        both cargo_label, set_cargo_label: CargoLabelChoice;
    }
}

/// `VehInfo<RailVehicleInfo>()` of a live train engine, under [`EngineRef`]'s contract:
/// information about a rail vehicle.
#[derive(Clone, Copy, Debug)]
pub struct RailVehicleInfoRef(*const RailVehicleInfo);
impl RailVehicleInfoRef {
    record_accessors! {
        self => self.0.cast_mut();
        /// `RailVehicleInfo::image_index`: sprite index, or custom `NewGRF` sprite sentinel.
        @public both image_index, set_image_index: u8;
        @public both railveh_type, set_railveh_type: RailVehicleTypes as underlying;
        /// `RailVehicleInfo::cost_factor`: purchase cost factor; for multiheaded engines the sum
        /// of both engine prices.
        both cost_factor, set_cost_factor: u8;
        /// `RailVehicleInfo::railtypes`: railtypes, mangled if elrail is disabled.
        @public both railtypes, set_railtypes: RailTypes as base;
        /// `RailVehicleInfo::intended_railtypes`: intended railtypes, regardless of elrail being
        /// enabled or disabled.
        both intended_railtypes, set_intended_railtypes: RailTypes as base;
        /// `RailVehicleInfo::max_speed`: maximum speed (1 unit = 1/1.6 mph = 1 km-ish/h).
        both max_speed, set_max_speed: u16;
        /// `RailVehicleInfo::power`: power of engine (hp); for multiheaded engines the sum of both
        /// engine powers.
        both power, set_power: u16;
        /// `RailVehicleInfo::weight`: weight of vehicle (tons); for multiheaded engines the weight
        /// of each single engine.
        both weight, set_weight: u16;
        /// `RailVehicleInfo::running_cost`: running cost of engine; for multiheaded engines the
        /// sum of both running costs.
        both running_cost, set_running_cost: u8;
        @public both running_cost_class, set_running_cost_class: Price as underlying;
        /// `RailVehicleInfo::engclass`: class of engine for this vehicle.
        both engclass, set_engclass: EngineClass as underlying;
        /// `RailVehicleInfo::capacity`: cargo capacity of vehicle; for multiheaded engines the
        /// capacity of each single engine.
        both capacity, set_capacity: u8;
        /// `RailVehicleInfo::pow_wag_power`: extra power applied to consist if wagon should be
        /// powered.
        @public both pow_wag_power, set_pow_wag_power: u16;
        /// `RailVehicleInfo::pow_wag_weight`: extra weight applied to consist if wagon should be
        /// powered.
        @public both pow_wag_weight, set_pow_wag_weight: u8;
        /// `RailVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
        both visual_effect, set_visual_effect: u8;
        /// `RailVehicleInfo::shorten_factor`: length on main map for this type is 8 -
        /// `shorten_factor`.
        both shorten_factor, set_shorten_factor: u8;
        /// `RailVehicleInfo::tractive_effort`: tractive effort coefficient.
        both tractive_effort, set_tractive_effort: u8;
        /// `RailVehicleInfo::air_drag`: coefficient of air drag.
        both air_drag, set_air_drag: u8;
        /// `RailVehicleInfo::user_def_data`: property 0x25, "User-defined bit mask". Used only for
        /// (very few) `NewGRF` vehicles.
        both user_def_data, set_user_def_data: u8;
        /// `RailVehicleInfo::curve_speed_mod`: modifier to maximum speed in curves (fixed-point
        /// binary with 8 fractional bits).
        both curve_speed_mod, set_curve_speed_mod: i16;
        /// `RailVehicleInfo::ai_passenger_only`: bit value to tell AI that this engine is for
        /// passenger use only.
        both ai_passenger_only, set_ai_passenger_only: u8;
    }
}

/// `VehInfo<RoadVehicleInfo>()` of a live road vehicle engine, under [`EngineRef`]'s
/// contract: information about a road vehicle.
#[derive(Clone, Copy, Debug)]
pub struct RoadVehicleInfoRef(*const RoadVehicleInfo);
impl RoadVehicleInfoRef {
    record_accessors! {
        self => self.0.cast_mut();
        both image_index, set_image_index: u8;
        both cost_factor, set_cost_factor: u8;
        both running_cost, set_running_cost: u8;
        both running_cost_class, set_running_cost_class: Price as underlying;
        both sfx, set_sfx: SoundID as base;
        /// `RoadVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
        both max_speed, set_max_speed: u16;
        both capacity, set_capacity: u8;
        /// `RoadVehicleInfo::weight`: weight in 1/4t units.
        both weight, set_weight: u8;
        /// `RoadVehicleInfo::power`: power in 10hp units.
        both power, set_power: u8;
        /// `RoadVehicleInfo::tractive_effort`: coefficient of tractive effort.
        both tractive_effort, set_tractive_effort: u8;
        /// `RoadVehicleInfo::air_drag`: coefficient of air drag.
        both air_drag, set_air_drag: u8;
        /// `RoadVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
        both visual_effect, set_visual_effect: u8;
        /// `RoadVehicleInfo::shorten_factor`: length on main map for this type is 8 -
        /// `shorten_factor`.
        both shorten_factor, set_shorten_factor: u8;
        /// `RoadVehicleInfo::roadtype`: road type.
        @public both roadtype, set_roadtype: RoadType as underlying;
    }
}

/// `VehInfo<ShipVehicleInfo>()` of a live ship engine, under [`EngineRef`]'s contract:
/// information about a ship vehicle.
#[derive(Clone, Copy, Debug)]
pub struct ShipVehicleInfoRef(*const ShipVehicleInfo);
impl ShipVehicleInfoRef {
    record_accessors! {
        self => self.0.cast_mut();
        both image_index, set_image_index: u8;
        both cost_factor, set_cost_factor: u8;
        both running_cost, set_running_cost: u8;
        /// `ShipVehicleInfo::acceleration`: acceleration (1 unit = 1/3.2 mph per tick = 0.5
        /// km-ish/h per tick).
        both acceleration, set_acceleration: u8;
        /// `ShipVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
        both max_speed, set_max_speed: u16;
        both capacity, set_capacity: u16;
        /// `ShipVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
        both visual_effect, set_visual_effect: u8;
        /// `ShipVehicleInfo::ocean_speed_frac`: fraction of maximum speed for ocean tiles.
        @public both ocean_speed_frac, set_ocean_speed_frac: u8;
        /// `ShipVehicleInfo::canal_speed_frac`: fraction of maximum speed for canal/river tiles.
        @public both canal_speed_frac, set_canal_speed_frac: u8;
        /// `ShipVehicleInfo::old_refittable`: is ship refittable; only used during initialisation.
        /// Later use `EngineInfo::refit_mask`.
        both old_refittable, set_old_refittable: bool;
        both sfx, set_sfx: SoundID as base;
    }
}

/// `VehInfo<AircraftVehicleInfo>()` of a live aircraft engine, under [`EngineRef`]'s
/// contract: information about an aircraft vehicle.
#[derive(Clone, Copy)]
pub(crate) struct AircraftVehicleInfoRef(*const AircraftVehicleInfo);
impl AircraftVehicleInfoRef {
    record_accessors! {
        self => self.0.cast_mut();
        both image_index, set_image_index: u8;
        both cost_factor, set_cost_factor: u8;
        both running_cost, set_running_cost: u8;
        /// `AircraftVehicleInfo::subtype`: type of aircraft. @see `AircraftSubTypeBits`
        both subtype, set_subtype: u8;
        both sfx, set_sfx: SoundID as base;
        /// `AircraftVehicleInfo::max_speed`: maximum speed (1 unit = 8 mph = 12.8 km-ish/h).
        both max_speed, set_max_speed: u16;
        both acceleration, set_acceleration: u8;
        /// `AircraftVehicleInfo::mail_capacity`: mail capacity (bags).
        both mail_capacity, set_mail_capacity: u8;
        /// `AircraftVehicleInfo::passenger_capacity`: passenger capacity (persons).
        both passenger_capacity, set_passenger_capacity: u16;
        /// `AircraftVehicleInfo::max_range`: maximum range of this aircraft.
        both max_range, set_max_range: u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::records::VehicleInfo;

    extern "C" fn no_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}

    /// `VehInfo<RailVehicleInfo>()` of a road engine ends the game through the shared
    /// `bad_variant_access` leaf, as the original's `std::get` throws
    /// `std::bad_variant_access`, and returns no view of the road payload.
    #[test]
    #[allow(unsafe_code)] // The binder's map contract.
    fn a_view_of_another_vehicle_type_ends_through_bad_variant_access() {
        const CODE: i32 = 74;
        const MARKER: &str = "openttd-rust test: bad_variant_access";
        extern "C" fn exit_bad_variant_access() {
            eprintln!("{MARKER}");
            std::process::exit(CODE);
        }
        crate::services_assert::isolate_test!(isolate_test_ends, CODE, MARKER);
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                bad_variant_access: exit_bad_variant_access,
                map: crate::map_func::fixture::statics(),
                ..crate::test_tables::SHARED
            }));
        // SAFETY: The fixture's map statics live for the child process.
        unsafe {
            crate::services_assert::bind_test_policy(no_check, shared);
        }
        let mut record = Lifecycle::default();
        record.r#type = VehicleType::VEH_ROAD;
        record.vehicle_info_type = VehicleType::VEH_ROAD;
        record.vehicle_info = VehicleInfo {
            road: RoadVehicleInfo::default(),
        };
        let e = EngineRef::of(&raw const record);
        let _ = e.rail_veh_info();
        panic!("a view of another vehicle type returned");
    }
}
