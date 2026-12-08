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
use crate::company_type::CompanyMask;
use crate::economy_type::Price;
use crate::engine::Lifecycle;
use crate::engine::records::{
    AircraftVehicleInfo, EngineInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo,
};
use crate::engine_type::{EngineClass, EngineFlags, EngineMiscFlags, RailVehicleTypes};
use crate::landscape_type::LandscapeTypes;
use crate::newgrf_callbacks::VehicleCallbackMasks;
use crate::rail_type::RailTypes;
use crate::raw_field::read_field;
use crate::road_type::RoadType;
use crate::sound_type::SoundID;
use crate::strings_type::StringID;
use crate::timer_game_calendar::CalendarYear;
use crate::vehicle::{EngineRef, VehicleType};
use std::ptr::NonNull;

#[allow(unsafe_code)] // Field-sized loads and field addresses of the live record.
impl EngineRef {
    /// The handle of a record the original dereferences without a test (`Engine::Get`,
    /// `v->GetEngine()`, a member function's `this`).
    pub(crate) fn of(record: *const Lifecycle) -> Self {
        // SAFETY: The record is live, as the type's contract states, so it is not null.
        Self(unsafe { NonNull::new_unchecked(record.cast_mut()) })
    }

    /// `Engine::type`: vehicle type, ie `VEH_ROAD`, `VEH_TRAIN`, etc.
    pub(crate) fn r#type(self) -> VehicleType {
        read_field!(self.0.as_ptr(), r#type)
    }

    /// `Engine::flags`: flags of the engine. @see `EngineFlags`
    pub(crate) fn flags(self) -> EngineFlags {
        EngineFlags(read_field!(self.0.as_ptr(), flags))
    }

    /// `Engine::company_avail`: bit for each company whether the engine is available for
    /// that company.
    pub(crate) fn company_avail(self) -> CompanyMask {
        CompanyMask(read_field!(self.0.as_ptr(), company_avail))
    }

    /// `Engine::reliability`: current reliability of the engine.
    pub(crate) fn reliability(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability)
    }

    /// `Engine::reliability_spd_dec`: speed of reliability decay between services (per day).
    pub(crate) fn reliability_spd_dec(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability_spd_dec)
    }

    /// `Engine::info`.
    pub(crate) fn info(self) -> EngineInfoRef {
        // SAFETY: The record is live (the type's contract); this takes its address only.
        EngineInfoRef(unsafe { &raw const (*self.0.as_ptr()).info })
    }

    /// `VehInfo<RailVehicleInfo>()`, as `RailVehInfo` reads it.
    pub(crate) fn rail_veh_info(self) -> RailVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RailVehicleInfoRef(unsafe { Lifecycle::rail(self.0.as_ptr()) })
    }

    /// `VehInfo<RoadVehicleInfo>()`, as `RoadVehInfo` reads it.
    pub(crate) fn road_veh_info(self) -> RoadVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RoadVehicleInfoRef(unsafe { Lifecycle::road(self.0.as_ptr()) })
    }

    /// `VehInfo<ShipVehicleInfo>()`, as `ShipVehInfo` reads it.
    pub(crate) fn ship_veh_info(self) -> ShipVehicleInfoRef {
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
    pub(crate) fn badges(self) -> crate::newgrf_specs::BadgeSpan {
        // SAFETY: The record is live (the type's contract); the view ends before any write
        // to the vector.
        unsafe { &(*self.0.as_ptr()).bindings.badges }.badge_view()
    }

    /// `Engine::GetGRF`: the `NewGRF` the engine is tied to, the GRF providing the Action 3;
    /// `None` where it is null.
    pub(crate) fn get_grf(
        self,
        shared: &crate::services::Services,
    ) -> Option<crate::newgrf::GRFFileRef<'_>> {
        // SAFETY: A non-null `grf_prop.grffile` is a live file: engines are rebuilt before
        // the loader frees the files they name.
        unsafe { crate::newgrf::GRFFileRef::new(shared, self.grf_prop().grffile()) }
    }
}

impl EngineRef {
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
    pub(crate) fn get_default_cargo_type(self) -> CargoType {
        self.info().cargo_type()
    }

    /// `Engine::IsGroundVehicle`: true iff the engine is a train or a road vehicle.
    pub(crate) fn is_ground_vehicle(self) -> bool {
        self.r#type() == VehicleType::TRAIN || self.r#type() == VehicleType::ROAD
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
        Self::holds(record, VehicleType::TRAIN);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.rail }
    }

    /// `VehInfo<RoadVehicleInfo>()` of a live record: its road payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn road(record: *const Self) -> *mut RoadVehicleInfo {
        Self::holds(record, VehicleType::ROAD);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.road }
    }

    /// `VehInfo<ShipVehicleInfo>()` of a live record: its ship payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn ship(record: *const Self) -> *mut ShipVehicleInfo {
        Self::holds(record, VehicleType::SHIP);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.ship }
    }

    /// `VehInfo<AircraftVehicleInfo>()` of a live record: its aircraft payload, never retained
    /// across a mutation or the record's destruction.
    pub(crate) unsafe fn aircraft(record: *const Self) -> *mut AircraftVehicleInfo {
        Self::holds(record, VehicleType::AIRCRAFT);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.aircraft }
    }
}

/// `Engine::info` of a live engine, under [`EngineRef`]'s contract.
#[derive(Clone, Copy)]
pub(crate) struct EngineInfoRef(*const EngineInfo);
#[allow(unsafe_code)] // Field-sized loads of the live record.
impl EngineInfoRef {
    /// `EngineInfo::lifelength`: lifetime of a single vehicle.
    pub(crate) fn lifelength(self) -> CalendarYear {
        CalendarYear(read_field!(self.0, lifelength))
    }
    /// `EngineInfo::load_amount`.
    pub(crate) fn load_amount(self) -> u8 {
        read_field!(self.0, load_amount)
    }
    /// `EngineInfo::climates`: climates supported by the engine.
    pub(crate) fn climates(self) -> LandscapeTypes {
        LandscapeTypes(read_field!(self.0, climates))
    }
    /// `EngineInfo::cargo_type`.
    pub(crate) fn cargo_type(self) -> CargoType {
        CargoType(read_field!(self.0, cargo_type))
    }
    /// `EngineInfo::refit_mask`.
    pub(crate) fn refit_mask(self) -> CargoTypes {
        CargoTypes(read_field!(self.0, refit_mask))
    }
    /// `EngineInfo::refit_cost`.
    pub(crate) fn refit_cost(self) -> u8 {
        read_field!(self.0, refit_cost)
    }
    /// `EngineInfo::misc_flags`: miscellaneous flags. @see `EngineMiscFlags`
    pub(crate) fn misc_flags(self) -> EngineMiscFlags {
        EngineMiscFlags(read_field!(self.0, misc_flags))
    }
    /// `EngineInfo::callback_mask`: bitmask of vehicle callbacks that have to be called.
    pub(crate) fn callback_mask(self) -> VehicleCallbackMasks {
        VehicleCallbackMasks(read_field!(self.0, callback_mask))
    }
    /// `EngineInfo::string_id`: default name of engine.
    pub(crate) fn string_id(self) -> StringID {
        StringID(read_field!(self.0, string_id))
    }
    /// `EngineInfo::cargo_age_period`: number of ticks before carried cargo is aged.
    pub(crate) fn cargo_age_period(self) -> u16 {
        read_field!(self.0, cargo_age_period)
    }
}

/// `VehInfo<RailVehicleInfo>()` of a live train engine, under [`EngineRef`]'s contract:
/// information about a rail vehicle.
#[derive(Clone, Copy)]
pub(crate) struct RailVehicleInfoRef(*const RailVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads of the live record.
impl RailVehicleInfoRef {
    /// `RailVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `RailVehicleInfo::railveh_type`.
    pub(crate) fn railveh_type(self) -> RailVehicleTypes {
        RailVehicleTypes(read_field!(self.0, railveh_type))
    }
    /// `RailVehicleInfo::cost_factor`: purchase cost factor; for multiheaded engines the sum
    /// of both engine prices.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `RailVehicleInfo::railtypes`: railtypes, mangled if elrail is disabled.
    pub(crate) fn railtypes(self) -> RailTypes {
        RailTypes(read_field!(self.0, railtypes))
    }
    /// `RailVehicleInfo::max_speed`: maximum speed (1 unit = 1/1.6 mph = 1 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `RailVehicleInfo::power`: power of engine (hp); for multiheaded engines the sum of
    /// both engine powers.
    pub(crate) fn power(self) -> u16 {
        read_field!(self.0, power)
    }
    /// `RailVehicleInfo::weight`: weight of vehicle (tons); for multiheaded engines the
    /// weight of each single engine.
    pub(crate) fn weight(self) -> u16 {
        read_field!(self.0, weight)
    }
    /// `RailVehicleInfo::running_cost`: running cost of engine; for multiheaded engines the
    /// sum of both running costs.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `RailVehicleInfo::running_cost_class`.
    pub(crate) fn running_cost_class(self) -> Price {
        Price(read_field!(self.0, running_cost_class))
    }
    /// `RailVehicleInfo::engclass`: class of engine for this vehicle.
    pub(crate) fn engclass(self) -> EngineClass {
        EngineClass(read_field!(self.0, engclass))
    }
    /// `RailVehicleInfo::capacity`: cargo capacity of vehicle; for multiheaded engines the
    /// capacity of each single engine.
    pub(crate) fn capacity(self) -> u8 {
        read_field!(self.0, capacity)
    }
    /// `RailVehicleInfo::pow_wag_power`: extra power applied to consist if wagon should be
    /// powered.
    pub(crate) fn pow_wag_power(self) -> u16 {
        read_field!(self.0, pow_wag_power)
    }
    /// `RailVehicleInfo::pow_wag_weight`: extra weight applied to consist if wagon should be
    /// powered.
    pub(crate) fn pow_wag_weight(self) -> u8 {
        read_field!(self.0, pow_wag_weight)
    }
    /// `RailVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `RailVehicleInfo::shorten_factor`: length on main map for this type is
    /// 8 - `shorten_factor`.
    pub(crate) fn shorten_factor(self) -> u8 {
        read_field!(self.0, shorten_factor)
    }
    /// `RailVehicleInfo::tractive_effort`: tractive effort coefficient.
    pub(crate) fn tractive_effort(self) -> u8 {
        read_field!(self.0, tractive_effort)
    }
    /// `RailVehicleInfo::air_drag`: coefficient of air drag.
    pub(crate) fn air_drag(self) -> u8 {
        read_field!(self.0, air_drag)
    }
    /// `RailVehicleInfo::user_def_data`: property 0x25, "User-defined bit mask". Used only
    /// for (very few) `NewGRF` vehicles.
    pub(crate) fn user_def_data(self) -> u8 {
        read_field!(self.0, user_def_data)
    }
    /// `RailVehicleInfo::curve_speed_mod`: modifier to maximum speed in curves (fixed-point
    /// binary with 8 fractional bits).
    pub(crate) fn curve_speed_mod(self) -> i16 {
        read_field!(self.0, curve_speed_mod)
    }
}

/// `VehInfo<RoadVehicleInfo>()` of a live road vehicle engine, under [`EngineRef`]'s
/// contract: information about a road vehicle.
#[derive(Clone, Copy)]
pub(crate) struct RoadVehicleInfoRef(*const RoadVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads of the live record.
impl RoadVehicleInfoRef {
    /// `RoadVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `RoadVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `RoadVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `RoadVehicleInfo::running_cost_class`.
    pub(crate) fn running_cost_class(self) -> Price {
        Price(read_field!(self.0, running_cost_class))
    }
    /// `RoadVehicleInfo::sfx`.
    pub(crate) fn sfx(self) -> SoundID {
        SoundID(read_field!(self.0, sfx))
    }
    /// `RoadVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `RoadVehicleInfo::capacity`.
    pub(crate) fn capacity(self) -> u8 {
        read_field!(self.0, capacity)
    }
    /// `RoadVehicleInfo::weight`: weight in 1/4t units.
    pub(crate) fn weight(self) -> u8 {
        read_field!(self.0, weight)
    }
    /// `RoadVehicleInfo::power`: power in 10hp units.
    pub(crate) fn power(self) -> u8 {
        read_field!(self.0, power)
    }
    /// `RoadVehicleInfo::tractive_effort`: coefficient of tractive effort.
    pub(crate) fn tractive_effort(self) -> u8 {
        read_field!(self.0, tractive_effort)
    }
    /// `RoadVehicleInfo::air_drag`: coefficient of air drag.
    pub(crate) fn air_drag(self) -> u8 {
        read_field!(self.0, air_drag)
    }
    /// `RoadVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `RoadVehicleInfo::shorten_factor`: length on main map for this type is
    /// 8 - `shorten_factor`.
    pub(crate) fn shorten_factor(self) -> u8 {
        read_field!(self.0, shorten_factor)
    }
    /// `RoadVehicleInfo::roadtype`: road type.
    pub(crate) fn roadtype(self) -> RoadType {
        RoadType(read_field!(self.0, roadtype))
    }
}

/// `VehInfo<ShipVehicleInfo>()` of a live ship engine, under [`EngineRef`]'s contract:
/// information about a ship vehicle.
#[derive(Clone, Copy)]
pub(crate) struct ShipVehicleInfoRef(*const ShipVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads of the live record.
impl ShipVehicleInfoRef {
    /// `ShipVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `ShipVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `ShipVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `ShipVehicleInfo::acceleration`: acceleration (1 unit = 1/3.2 mph per tick =
    /// 0.5 km-ish/h per tick).
    pub(crate) fn acceleration(self) -> u8 {
        read_field!(self.0, acceleration)
    }
    /// `ShipVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `ShipVehicleInfo::capacity`.
    pub(crate) fn capacity(self) -> u16 {
        read_field!(self.0, capacity)
    }
    /// `ShipVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `ShipVehicleInfo::ocean_speed_frac`: fraction of maximum speed for ocean tiles.
    pub(crate) fn ocean_speed_frac(self) -> u8 {
        read_field!(self.0, ocean_speed_frac)
    }
    /// `ShipVehicleInfo::canal_speed_frac`: fraction of maximum speed for canal/river tiles.
    pub(crate) fn canal_speed_frac(self) -> u8 {
        read_field!(self.0, canal_speed_frac)
    }
}

/// `VehInfo<AircraftVehicleInfo>()` of a live aircraft engine, under [`EngineRef`]'s
/// contract: information about an aircraft vehicle.
#[derive(Clone, Copy)]
pub(crate) struct AircraftVehicleInfoRef(*const AircraftVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads of the live record.
impl AircraftVehicleInfoRef {
    /// `AircraftVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `AircraftVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `AircraftVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `AircraftVehicleInfo::subtype`: type of aircraft. @see `AircraftSubTypeBits`
    pub(crate) fn subtype(self) -> u8 {
        read_field!(self.0, subtype)
    }
    /// `AircraftVehicleInfo::sfx`.
    pub(crate) fn sfx(self) -> SoundID {
        SoundID(read_field!(self.0, sfx))
    }
    /// `AircraftVehicleInfo::max_speed`: maximum speed (1 unit = 8 mph = 12.8 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `AircraftVehicleInfo::acceleration`.
    pub(crate) fn acceleration(self) -> u8 {
        read_field!(self.0, acceleration)
    }
    /// `AircraftVehicleInfo::mail_capacity`: mail capacity (bags).
    pub(crate) fn mail_capacity(self) -> u8 {
        read_field!(self.0, mail_capacity)
    }
    /// `AircraftVehicleInfo::passenger_capacity`: passenger capacity (persons).
    pub(crate) fn passenger_capacity(self) -> u16 {
        read_field!(self.0, passenger_capacity)
    }
    /// `AircraftVehicleInfo::max_range`: maximum range of this aircraft.
    pub(crate) fn max_range(self) -> u16 {
        read_field!(self.0, max_range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::records::{RoadVehicleInfo, VehicleInfo};

    extern "C" fn no_check(_: bool) {}

    /// `VehInfo<RailVehicleInfo>()` of a road engine ends the game through the shared
    /// `bad_variant_access` leaf, as the original's `std::get` throws
    /// `std::bad_variant_access`, and returns no view of the road payload.
    #[test]
    #[allow(unsafe_code)] // The binder's map contract.
    fn a_view_of_another_vehicle_type_ends_through_bad_variant_access() {
        const NAME: &str =
            "engine::access::tests::a_view_of_another_vehicle_type_ends_through_bad_variant_access";
        const CODE: i32 = 74;
        const MARKER: &str = "openttd-rust test: bad_variant_access";
        extern "C" fn exit_bad_variant_access() {
            eprintln!("{MARKER}");
            std::process::exit(CODE);
        }
        if crate::services_assert::isolate_test_ends(NAME, CODE, MARKER) {
            return;
        }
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
        record.r#type = VehicleType::ROAD;
        record.vehicle_info_type = VehicleType::ROAD;
        record.vehicle_info = VehicleInfo {
            road: RoadVehicleInfo::default(),
        };
        let e = EngineRef::of(&raw const record);
        let _ = e.rail_veh_info();
        panic!("a view of another vehicle type returned");
    }
}
