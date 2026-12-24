/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Engine`'s cargo, capacity, cost and range queries from `engine.cpp`, `IsEngineRefittable`,
//! and the articulated vehicle queries of `articulated_vehicles.cpp`.
//!
//! The engine pool is a [`TypedPool`] over the native pool's descriptor, which the tables that
//! implement [`EnginePoolSource`] name; its shells, their allocation and their deletion stay
//! native. A record a lookup returns is live under [`EngineRef`]'s contract. No body keeps a reference into an engine or vehicle
//! record across a `NewGRF` callback or across the temporary vehicle's allocation and
//! destruction.
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_registry::get_cargo_type_by_label;
use crate::cargo_type::{CargoArray, CargoLabel, CargoType, CargoTypes, is_valid_cargo_type};
use crate::cargotype::{CargoClass, CargoClasses, cargo_spec_get, is_cargo_in_class};
use crate::economy_func::get_price;
use crate::economy_type::Price;
use crate::engine::Lifecycle;
use crate::engine_type::{EngineID, EngineMiscFlag, NativeEngine, RailVehicleTypes};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, VehicleCallbackMask};
use crate::newgrf_properties::PropertyID;
use crate::newgrf_vehicle::{get_engine_property, get_vehicle_callback};
use crate::pool::{PoolDescriptor, PoolId, TypedPool};
use crate::services_assert::{native_assert, not_reached};
use crate::timer_game_calendar::CalendarDate;
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::{GROUND_ACCELERATION, VehicleType};
use std::ptr::NonNull;

/// Maximum of articulated parts per vehicle, i.e. when to abort calling the articulated
/// vehicle callback.
pub(crate) const MAX_ARTICULATED_PARTS: u32 = 100;

/// The engine queries' table: the engine pool's lookups and the tables their callees use.
#[repr(C)]
pub struct Services {
    /// The vehicle owner's table: its `NewGRF` resolver, `CanAllocateItem`, the vehicle's
    /// engine and the temporary vehicle's destruction.
    pub(crate) vehicles: &'static crate::vehicle::VehicleServices,
    /// The engine loading table, for `GetNewEngineID` and `ErrorUnknownCallbackResult`.
    pub(crate) loading: extern "C" fn() -> *const crate::engine_loading::Services,
    /// `std::make_unique<Vehicle>()` of `CountArticulatedParts`, which the vehicle pool
    /// allocates in C++.
    new_temporary: extern "C" fn() -> *mut VehicleRecord,
    /// `&_engine_pool.descriptor`: the engine pool's descriptor, Rust's own record.
    pub(crate) pool: *const *const PoolDescriptor,
    /// The shared table.
    pub(crate) shared: &'static crate::services::Services,
}

impl PoolId for EngineID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// Typed view of the engine pool: its slots hold each engine's shell and record.
pub(crate) type Pool = TypedPool<EngineID, Lifecycle, NativeEngine>;

/// A table that reaches the engine pool's descriptor.
pub(crate) trait EnginePoolSource {
    /// `_engine_pool`, read in place.
    fn engine_pool(&self) -> Pool;
}

impl EnginePoolSource for Services {
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    fn engine_pool(&self) -> Pool {
        // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
        unsafe { Pool::from_descriptor(*self.pool) }
    }
}

impl EnginePoolSource for crate::vehicle::VehicleServices {
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    fn engine_pool(&self) -> Pool {
        // SAFETY: As the capabilities table's.
        unsafe { Pool::from_descriptor(*self.engine_pool) }
    }
}

#[cfg(test)]
impl EnginePoolSource for crate::test_kit::TestEngines {
    #[expect(unsafe_code, reason = "the fixture's stable descriptor slot")]
    fn engine_pool(&self) -> Pool {
        // SAFETY: The fixture outlives the lookup.
        unsafe { Pool::from_descriptor(*self.slot()) }
    }
}

/// `Engine::Get(index)`, whose index the pool asserts is below its extent.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get(s: &(impl EnginePoolSource + ?Sized), index: EngineID) -> EngineRef {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    EngineRef::of(unsafe { s.engine_pool().get(index) })
}

/// `Engine::Get(index)` where the original tests its result: the engine, or `None` for a free
/// slot. The lookup keeps `Engine::Get`'s index assertion.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get_or_null(
    s: &(impl EnginePoolSource + ?Sized),
    index: EngineID,
) -> Option<EngineRef> {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    EngineRef::new(unsafe { s.engine_pool().get(index) })
}

/// `Engine::GetIfValid(index)`: the engine, or `None` for an index with no engine.
#[expect(unsafe_code, reason = "reads the live pool descriptor slot")]
pub(crate) fn get_if_valid(
    s: &(impl EnginePoolSource + ?Sized),
    index: EngineID,
) -> Option<EngineRef> {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    EngineRef::new(unsafe { s.engine_pool().record(index) })
}

/// `Engine::IsValidID(index)`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn is_valid_id(s: &(impl EnginePoolSource + ?Sized), index: EngineID) -> bool {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.engine_pool().is_valid_id(index) }
}

/// `Engine::CanAllocateItem()`: whether one more engine fits, recording the assertion credit
/// in the descriptor as `RustPool::CanAllocate` does.
#[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
pub(crate) fn can_allocate_item(s: &(impl EnginePoolSource + ?Sized)) -> bool {
    // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
    unsafe { s.engine_pool().can_allocate(1) }
}

/// `Engine::GetNumItems()`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get_num_items(s: &(impl EnginePoolSource + ?Sized)) -> usize {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.engine_pool().num_items() }
}

/// `Engine::GetPoolSize()`.
#[expect(unsafe_code, reason = "reads the live pool descriptor")]
pub(crate) fn get_pool_size(s: &(impl EnginePoolSource + ?Sized)) -> usize {
    // SAFETY: The process-lifetime descriptor, under the module's contract.
    unsafe { s.engine_pool().pool_size() }
}

/// `Engine::Iterate()`: each engine in ascending ID order. Each step rereads the pool's
/// extent and slots after the previous item's body has run, as the pool's iterator steps.
#[expect(unsafe_code, reason = "iterates the live pool descriptor")]
pub(crate) fn iterate(s: &(impl EnginePoolSource + ?Sized)) -> impl Iterator<Item = EngineRef> {
    // SAFETY: The process-lifetime descriptor; each step's reads end before the body runs.
    unsafe { s.engine_pool().iter() }.map(|(_, _, e)| EngineRef::of(e))
}

/// `Engine::IterateType(vt)`: each engine of vehicle type `vt`, as [`iterate`] visits them.
pub(crate) fn iterate_type(s: &Services, vt: VehicleType) -> impl Iterator<Item = EngineRef> + '_ {
    iterate(s).filter(move |e| e.r#type() == vt)
}

/// `GetEngineProperty(index, property, orig_value, v)`, the unsigned form.
#[expect(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "`GetEngineProperty`'s `int` parameter and result, from and into `uint`"
)]
fn engine_property(
    s: &Services,
    index: EngineID,
    property: PropertyID,
    orig_value: u32,
    v: Option<VehicleRef>,
) -> u32 {
    get_engine_property(
        s.vehicles.newgrf(),
        index,
        property,
        orig_value as i32,
        v,
        false,
    ) as u32
}

/// `Engine::GetGRFID`: retrieve the GRF ID of the `NewGRF` the engine is tied to. This is the
/// GRF providing the Action 3.
pub(crate) fn get_grfid(s: &Services, e: EngineRef) -> u32 {
    match e.get_grf(s.shared) {
        None => 0,
        Some(file) => file.grfid(),
    }
}

/// `Engine::CanCarryCargo`: determines whether an engine can carry something. A vehicle cannot
/// carry anything if its capacity is zero, or none of the possible cargoes is available in
/// the climate.
pub(crate) fn can_carry_cargo(e: EngineRef) -> bool {
    /* For engines that can appear in a consist (i.e. rail vehicles and (articulated) road vehicles), a capacity
     * of zero is a special case, to define the vehicle to not carry anything. The default cargotype is still used
     * for livery selection etc.
     * Note: Only the property is tested. A capacity callback returning 0 does not have the same effect.
     */
    match e.r#type() {
        VehicleType::VEH_TRAIN => {
            if e.rail_veh_info().capacity() == 0 {
                return false;
            }
        }

        VehicleType::VEH_ROAD => {
            if e.road_veh_info().capacity() == 0 {
                return false;
            }
        }

        VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {}

        _ => not_reached(),
    }
    is_valid_cargo_type(e.get_default_cargo_type())
}

/// `Engine::DetermineCapacity`: determines capacity of a given vehicle from scratch. For
/// aircraft the main capacity is determined. Mail might be present as well.
///
/// `v` is the vehicle of interest, `None` in the purchase list; `mail_capacity` returns the
/// secondary cargo (mail) capacity of aircraft. It is a raw place, written at the original's
/// two stores and never read: C++ callers pass uninitialised outputs, and one caller passes
/// the live vehicle field that the callbacks between the two stores may read.
///
/// A `mail_capacity` is writable for the call.
#[expect(
    clippy::too_many_lines,
    reason = "the complete `Engine::DetermineCapacity` body"
)]
#[expect(unsafe_code, reason = "the caller's writable output place")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`GetEngineProperty`'s `int` result stored in `uint16_t *mail_capacity`"
)]
pub(crate) fn determine_capacity(
    s: &Services,
    e: EngineRef,
    v: Option<VehicleRef>,
    mail_capacity: Option<NonNull<u16>>,
) -> u32 {
    native_assert!(v.is_none_or(|v| e.index() == v.engine_type()));
    if let Some(mail_capacity) = mail_capacity {
        // SAFETY: The caller's writable output place.
        unsafe { mail_capacity.write(0) };
    }

    if !can_carry_cargo(e) {
        return 0;
    }

    let r = s.vehicles.newgrf();
    let new_multipliers = e
        .info()
        .misc_flags()
        .test(EngineMiscFlag::NoDefaultCargoMultiplier);
    let mut default_cargo = e.get_default_cargo_type();
    let cargo_type = match v {
        Some(v) => v.cargo_type(),
        None => default_cargo,
    };
    let passengers = CargoClasses::from_element(CargoClass::Passengers);

    if let Some(mail_capacity) = mail_capacity
        && e.r#type() == VehicleType::VEH_AIRCRAFT
        && is_cargo_in_class(cargo_type, passengers)
    {
        let value = engine_property(
            s,
            e.index(),
            PropertyID::PROP_AIRCRAFT_MAIL_CAPACITY,
            u32::from(e.aircraft_veh_info().mail_capacity()),
            v,
        ) as u16;
        // SAFETY: The caller's writable output place.
        unsafe { mail_capacity.write(value) };
    }

    /* Check the refit capacity callback if we are not in the default configuration, or if we are using the new multiplier algorithm. */
    if e.info()
        .callback_mask()
        .test(VehicleCallbackMask::RefitCapacity)
        && (new_multipliers
            || default_cargo != cargo_type
            || v.is_some_and(|v| v.cargo_subtype() != 0))
    {
        let callback = get_vehicle_callback(
            r,
            CallbackID::CBID_VEHICLE_REFIT_CAPACITY,
            0,
            0,
            e.index(),
            v,
            crate::newgrf_spritegroup::RegisterSpan::EMPTY,
        );
        if callback != CALLBACK_FAILED {
            return u32::from(callback);
        }
    }

    /* Get capacity according to property resp. CB */
    let mut capacity;
    let mut extra_mail_cap = 0_u32;
    match e.r#type() {
        VehicleType::VEH_TRAIN => {
            capacity = engine_property(
                s,
                e.index(),
                PropertyID::PROP_TRAIN_CARGO_CAPACITY,
                u32::from(e.rail_veh_info().capacity()),
                v,
            );

            /* In purchase list add the capacity of the second head. Always use the plain property for this. */
            if v.is_none()
                && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD
            {
                capacity = capacity.wrapping_add(u32::from(e.rail_veh_info().capacity()));
            }
        }

        VehicleType::VEH_ROAD => {
            capacity = engine_property(
                s,
                e.index(),
                PropertyID::PROP_ROADVEH_CARGO_CAPACITY,
                u32::from(e.road_veh_info().capacity()),
                v,
            );
        }

        VehicleType::VEH_SHIP => {
            capacity = engine_property(
                s,
                e.index(),
                PropertyID::PROP_SHIP_CARGO_CAPACITY,
                u32::from(e.ship_veh_info().capacity()),
                v,
            );
        }

        VehicleType::VEH_AIRCRAFT => {
            capacity = engine_property(
                s,
                e.index(),
                PropertyID::PROP_AIRCRAFT_PASSENGER_CAPACITY,
                u32::from(e.aircraft_veh_info().passenger_capacity()),
                v,
            );
            if !is_cargo_in_class(cargo_type, passengers) {
                extra_mail_cap = engine_property(
                    s,
                    e.index(),
                    PropertyID::PROP_AIRCRAFT_MAIL_CAPACITY,
                    u32::from(e.aircraft_veh_info().mail_capacity()),
                    v,
                );
            }
            if is_valid_cargo_type(get_cargo_type_by_label(CargoLabel::CT_MAIL))
                && !new_multipliers
                && cargo_type == get_cargo_type_by_label(CargoLabel::CT_MAIL)
            {
                return capacity.wrapping_add(extra_mail_cap);
            }
            default_cargo = get_cargo_type_by_label(CargoLabel::CT_PASSENGERS); // Always use 'passengers' wrt. cargo multipliers
        }

        _ => not_reached(),
    }

    if !new_multipliers {
        /* Use the passenger multiplier for mail as well */
        capacity = capacity.wrapping_add(extra_mail_cap);
        extra_mail_cap = 0;
    }

    /* Apply multipliers depending on cargo- and vehicletype. */
    if new_multipliers || (e.r#type() != VehicleType::VEH_SHIP && default_cargo != cargo_type) {
        let default_multiplier: u16 = if new_multipliers {
            0x100
        } else {
            multiplier(default_cargo)
        };
        let cargo_multiplier = multiplier(cargo_type);
        capacity = capacity.wrapping_mul(u32::from(cargo_multiplier));
        if extra_mail_cap > 0 && is_valid_cargo_type(get_cargo_type_by_label(CargoLabel::CT_MAIL)) {
            let mail_multiplier =
                u32::from(multiplier(get_cargo_type_by_label(CargoLabel::CT_MAIL)));
            capacity = capacity.wrapping_add(
                u32::from(default_multiplier)
                    .wrapping_mul(extra_mail_cap)
                    .wrapping_mul(u32::from(cargo_multiplier))
                    .wrapping_add(mail_multiplier / 2)
                    / mail_multiplier,
            );
        }
        capacity = capacity.wrapping_add(u32::from(default_multiplier / 2))
            / u32::from(default_multiplier);
    }

    capacity
}

/// `CargoSpec::Get(cargo)->multiplier`.
fn multiplier(cargo: CargoType) -> u16 {
    cargo_spec_get(cargo).multiplier()
}

/// `Engine::GetDisplayDefaultCapacity`: determines the default cargo capacity of an engine
/// for display purposes.
///
/// For planes carrying both passenger and mail this is the passenger capacity. For
/// multiheaded engines this is the capacity of both heads. For articulated engines use
/// [`get_capacity_of_articulated_parts`]. `mail_capacity` returns the secondary cargo (mail)
/// capacity of aircraft.
pub(crate) fn get_display_default_capacity(
    s: &Services,
    e: EngineRef,
    mail_capacity: Option<NonNull<u16>>,
) -> u32 {
    determine_capacity(s, e, None, mail_capacity)
}

/// `Engine::GetRunningCost`: return how much the running costs of this engine are. The
/// result is the yearly running cost of the engine.
pub(crate) fn get_running_cost(s: &Services, e: EngineRef) -> i64 {
    let base_price;
    let cost_factor;
    match e.r#type() {
        VehicleType::VEH_ROAD => {
            base_price = e.road_veh_info().running_cost_class();
            if base_price == Price::INVALID_PRICE {
                return 0;
            }
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_ROADVEH_RUNNING_COST_FACTOR,
                u32::from(e.road_veh_info().running_cost()),
                None,
            );
        }

        VehicleType::VEH_TRAIN => {
            base_price = e.rail_veh_info().running_cost_class();
            if base_price == Price::INVALID_PRICE {
                return 0;
            }
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_TRAIN_RUNNING_COST_FACTOR,
                u32::from(e.rail_veh_info().running_cost()),
                None,
            );
        }

        VehicleType::VEH_SHIP => {
            base_price = Price::PR_RUNNING_SHIP;
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_SHIP_RUNNING_COST_FACTOR,
                u32::from(e.ship_veh_info().running_cost()),
                None,
            );
        }

        VehicleType::VEH_AIRCRAFT => {
            base_price = Price::PR_RUNNING_AIRCRAFT;
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_AIRCRAFT_RUNNING_COST_FACTOR,
                u32::from(e.aircraft_veh_info().running_cost()),
                None,
            );
        }

        _ => not_reached(),
    }

    get_price(s.shared, base_price, cost_factor, e.get_grf(s.shared), -8)
}

/// `Engine::GetCost`: return how much a new engine costs.
pub(crate) fn get_cost(s: &Services, e: EngineRef) -> i64 {
    let base_price;
    let cost_factor;
    match e.r#type() {
        VehicleType::VEH_ROAD => {
            base_price = Price::PR_BUILD_VEHICLE_ROAD;
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_ROADVEH_COST_FACTOR,
                u32::from(e.road_veh_info().cost_factor()),
                None,
            );
        }

        VehicleType::VEH_TRAIN => {
            if e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON {
                base_price = Price::PR_BUILD_VEHICLE_WAGON;
                cost_factor = engine_property(
                    s,
                    e.index(),
                    PropertyID::PROP_TRAIN_COST_FACTOR,
                    u32::from(e.rail_veh_info().cost_factor()),
                    None,
                );
            } else {
                base_price = Price::PR_BUILD_VEHICLE_TRAIN;
                cost_factor = engine_property(
                    s,
                    e.index(),
                    PropertyID::PROP_TRAIN_COST_FACTOR,
                    u32::from(e.rail_veh_info().cost_factor()),
                    None,
                );
            }
        }

        VehicleType::VEH_SHIP => {
            base_price = Price::PR_BUILD_VEHICLE_SHIP;
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_SHIP_COST_FACTOR,
                u32::from(e.ship_veh_info().cost_factor()),
                None,
            );
        }

        VehicleType::VEH_AIRCRAFT => {
            base_price = Price::PR_BUILD_VEHICLE_AIRCRAFT;
            cost_factor = engine_property(
                s,
                e.index(),
                PropertyID::PROP_AIRCRAFT_COST_FACTOR,
                u32::from(e.aircraft_veh_info().cost_factor()),
                None,
            );
        }

        _ => not_reached(),
    }

    get_price(s.shared, base_price, cost_factor, e.get_grf(s.shared), -8)
}

/// `Engine::GetDisplayMaxSpeed`: returns max speed of the engine for display purposes, in
/// km-ish/h.
pub(crate) fn get_display_max_speed(s: &Services, e: EngineRef) -> u32 {
    match e.r#type() {
        VehicleType::VEH_TRAIN => engine_property(
            s,
            e.index(),
            PropertyID::PROP_TRAIN_SPEED,
            u32::from(e.rail_veh_info().max_speed()),
            None,
        ),

        VehicleType::VEH_ROAD => {
            let max_speed = engine_property(s, e.index(), PropertyID::PROP_ROADVEH_SPEED, 0, None);
            if max_speed != 0 {
                max_speed.wrapping_mul(2)
            } else {
                u32::from(e.road_veh_info().max_speed() / 2)
            }
        }

        VehicleType::VEH_SHIP => {
            engine_property(
                s,
                e.index(),
                PropertyID::PROP_SHIP_SPEED,
                u32::from(e.ship_veh_info().max_speed()),
                None,
            ) / 2
        }

        VehicleType::VEH_AIRCRAFT => {
            let max_speed = engine_property(s, e.index(), PropertyID::PROP_AIRCRAFT_SPEED, 0, None);
            if max_speed != 0 {
                return max_speed.wrapping_mul(128) / 10;
            }
            u32::from(e.aircraft_veh_info().max_speed())
        }

        _ => not_reached(),
    }
}

/// `Engine::GetPower`: returns the power of the engine for display and sorting purposes, in
/// display units hp. Only trains and road vehicles have power.
pub(crate) fn get_power(s: &Services, e: EngineRef) -> u32 {
    /* Only trains and road vehicles have 'power'. */
    match e.r#type() {
        VehicleType::VEH_TRAIN => engine_property(
            s,
            e.index(),
            PropertyID::PROP_TRAIN_POWER,
            u32::from(e.rail_veh_info().power()),
            None,
        ),
        VehicleType::VEH_ROAD => engine_property(
            s,
            e.index(),
            PropertyID::PROP_ROADVEH_POWER,
            u32::from(e.road_veh_info().power()),
            None,
        )
        .wrapping_mul(10),

        _ => not_reached(),
    }
}

/// `Engine::GetDisplayWeight`: returns the weight of the engine for display purposes, in
/// display units metric tons. For dual-headed train-engines this is the weight of both heads.
pub(crate) fn get_display_weight(s: &Services, e: EngineRef) -> u32 {
    /* Only trains and road vehicles have 'weight'. */
    match e.r#type() {
        VehicleType::VEH_TRAIN => {
            let weight = engine_property(
                s,
                e.index(),
                PropertyID::PROP_TRAIN_WEIGHT,
                u32::from(e.rail_veh_info().weight()),
                None,
            );
            weight
                << u32::from(
                    e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD,
                )
        }
        VehicleType::VEH_ROAD => {
            engine_property(
                s,
                e.index(),
                PropertyID::PROP_ROADVEH_WEIGHT,
                u32::from(e.road_veh_info().weight()),
                None,
            ) / 4
        }

        _ => not_reached(),
    }
}

/// `Engine::GetDisplayMaxTractiveEffort`: returns the tractive effort of the engine for display
/// purposes, in display units kN. For dual-headed train-engines this is the tractive effort of
/// both heads. The products wrap in the original's `uint`.
pub(crate) fn get_display_max_tractive_effort(s: &Services, e: EngineRef) -> u32 {
    /* Only trains and road vehicles have 'tractive effort'. */
    match e.r#type() {
        VehicleType::VEH_TRAIN => {
            GROUND_ACCELERATION
                .wrapping_mul(get_display_weight(s, e))
                .wrapping_mul(engine_property(
                    s,
                    e.index(),
                    PropertyID::PROP_TRAIN_TRACTIVE_EFFORT,
                    u32::from(e.rail_veh_info().tractive_effort()),
                    None,
                ))
                / 256
        }
        VehicleType::VEH_ROAD => {
            GROUND_ACCELERATION
                .wrapping_mul(get_display_weight(s, e))
                .wrapping_mul(engine_property(
                    s,
                    e.index(),
                    PropertyID::PROP_ROADVEH_TRACTIVE_EFFORT,
                    u32::from(e.road_veh_info().tractive_effort()),
                    None,
                ))
                / 256
        }

        _ => not_reached(),
    }
}

/// `Engine::GetLifeLengthInDays`: returns the vehicle's (not model's!) life length in days.
#[expect(
    unsafe_code,
    reason = "one load of the process-lifetime settings catalog's field"
)]
pub(crate) fn get_life_length_in_days(s: &Services, e: EngineRef) -> CalendarDate {
    // SAFETY: The shared table names the process-wide settings catalog.
    let extend_vehicle_life = unsafe { s.shared.settings().extend_vehicle_life.read() };
    /* Assume leap years; this gives the player a bit more than the given amount of years, but never less. */
    CalendarDate::from_base(
        e.info()
            .lifelength()
            .base()
            .wrapping_add(i32::from(extend_vehicle_life))
            .wrapping_mul(crate::timer_game_calendar::CalendarTime::DAYS_IN_LEAP_YEAR),
    )
}

/// `Engine::GetRange`: get the range of an aircraft type, in tiles, or 0 if unlimited range.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`GetRange` returns `GetEngineProperty`'s `int` as `uint16_t`"
)]
pub(crate) fn get_range(s: &Services, e: EngineRef) -> u16 {
    match e.r#type() {
        VehicleType::VEH_AIRCRAFT => engine_property(
            s,
            e.index(),
            PropertyID::PROP_AIRCRAFT_RANGE,
            u32::from(e.aircraft_veh_info().max_range()),
            None,
        ) as u16,

        _ => not_reached(),
    }
}

/// `IsEngineRefittable`: check if an engine is refittable.
/// Note: Likely you want to use [`is_articulated_vehicle_refittable`].
pub(crate) fn is_engine_refittable(s: &Services, engine: EngineID) -> bool {
    /* check if it's an engine that is in the engine array */
    let Some(e) = get_if_valid(s, engine) else {
        return false;
    };

    if !can_carry_cargo(e) {
        return false;
    }

    let ei = e.info();
    if ei.refit_mask().base() == 0 {
        return false;
    }

    /* Are there suffixes?
     * Note: This does not mean the suffixes are actually available for every consist at any time. */
    if ei.callback_mask().test(VehicleCallbackMask::CargoSuffix) {
        return true;
    }

    /* Is there any cargo except the default cargo? */
    let default_cargo = e.get_default_cargo_type();
    let mut default_cargo_mask = CargoTypes::from_base(0);
    default_cargo_mask.set_bit(default_cargo);
    is_valid_cargo_type(default_cargo) && ei.refit_mask() != default_cargo_mask
}

/// `GetNextArticulatedPart`: determines the next articulated part to attach, at position
/// `index` in the chain of the front engine type `front_type` and the front engine `front`.
/// `mirrored` returns whether the part shall be flipped. Returns the engine to add or
/// `EngineID::Invalid()`.
#[expect(
    unsafe_code,
    reason = "one borrow of the process-lifetime loading table"
)]
pub(crate) fn get_next_articulated_part(
    s: &Services,
    index: u32,
    front_type: EngineID,
    front: Option<VehicleRef>,
    mirrored: Option<&mut bool>,
) -> EngineID {
    native_assert!(front.is_none_or(|front| front.engine_type() == front_type));

    let front_engine = get(s, front_type);

    let mut callback = get_vehicle_callback(
        s.vehicles.newgrf(),
        CallbackID::CBID_VEHICLE_ARTIC_ENGINE,
        index,
        0,
        front_type,
        front,
        crate::newgrf_spritegroup::RegisterSpan::EMPTY,
    );
    if callback == CALLBACK_FAILED {
        return EngineID::Invalid;
    }

    let grf = grf_of(s, front_engine);
    if grf.grf_version() < 8 {
        /* 8 bits, bit 7 for mirroring */
        callback = gb_u16(callback, 0, 8);
        if callback == 0xFF {
            return EngineID::Invalid;
        }
        if let Some(mirrored) = mirrored {
            *mirrored = has_bit(callback, 7);
        }
        callback = gb_u16(callback, 0, 7);
    } else {
        /* 15 bits, bit 14 for mirroring */
        if callback == 0x7FFF {
            return EngineID::Invalid;
        }
        if let Some(mirrored) = mirrored {
            *mirrored = has_bit(callback, 14);
        }
        callback = gb_u16(callback, 0, 14);
    }

    // SAFETY: The table names the process-lifetime engine loading table.
    let loading = unsafe { &*(s.loading)() };
    crate::engine_loading::get_new_engine_id(
        loading,
        Some(grf_of(s, front_engine)),
        front_engine.r#type(),
        callback,
    )
}

/// `front_engine->GetGRF()`, which `GetNextArticulatedPart` dereferences untested: an engine
/// with the articulated callback has the `NewGRF` that answered it.
#[expect(unsafe_code, reason = "the file's liveness contract")]
fn grf_of(s: &Services, e: EngineRef) -> crate::newgrf::GRFFileRef<'static> {
    // SAFETY: The engine's file is live: the loader rebuilds the engines before it frees
    // their files.
    unsafe { crate::newgrf::GRFFileRef::of(s.shared, e.grf_prop().grffile()) }
}

/// `GB(callback, start, count)` of the `uint16_t` callback result.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`GB` of a `uint16_t`, stored back in the `uint16_t` callback"
)]
fn gb_u16(value: u16, start: u8, count: u8) -> u16 {
    gb(u32::from(value), start, count) as u16
}

/// `IsArticulatedEngine`: does a `NewGRF` report that this should be an articulated vehicle?
/// True iff the articulated engine callback flag is set.
pub(crate) fn is_articulated_engine(s: &Services, engine_type: EngineID) -> bool {
    get(s, engine_type)
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
}

/// `CountArticulatedParts`: count the number of articulated parts of an engine.
/// `purchase_window` is whether we are in the scope of the purchase window or not, i.e.
/// whether we cannot allocate vehicles.
pub(crate) fn count_articulated_parts(
    s: &Services,
    engine_type: EngineID,
    purchase_window: bool,
) -> u32 {
    if !get(s, engine_type)
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
    {
        return 0;
    }

    /* If we can't allocate a vehicle now, we can't allocate it in the command
     * either, so it doesn't matter how many articulated parts there are. */
    if !(s.vehicles.can_allocate)(1) {
        return 0;
    }

    let mut v = None;
    if !purchase_window {
        let temporary = VehicleRef::of((s.new_temporary)());
        temporary.set_engine_type(engine_type);
        temporary.set_owner(crate::company_type::CompanyID::from_base((s
            .shared
            .current_company)(
        )));
        v = Some(temporary);
    }

    let mut i = 1;
    while i < MAX_ARTICULATED_PARTS {
        if get_next_articulated_part(s, i, engine_type, v, None) == EngineID::Invalid {
            break;
        }
        i += 1;
    }

    if let Some(v) = v {
        (s.vehicles.destroy)(v);
    }
    i - 1
}

/// `GetVehicleDefaultCapacity`: returns the default (non-refitted) cargo and capacity of a
/// specific `EngineID`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the `uint` capacity in the `std::pair<CargoType, uint16_t>` result"
)]
fn get_vehicle_default_capacity(s: &Services, engine: EngineID) -> (CargoType, u16) {
    let e = get(s, engine);
    let cargo = if can_carry_cargo(e) {
        e.get_default_cargo_type()
    } else {
        CargoType::INVALID_CARGO
    };
    let capacity = if is_valid_cargo_type(cargo) {
        get_display_default_capacity(s, e, None) as u16
    } else {
        0
    };
    (cargo, capacity)
}

/// `GetAvailableVehicleCargoTypes`: returns all cargoes a vehicle can carry. If
/// `include_initial_cargo_type`, the default cargo type of the vehicle is included; if false
/// only the `refit_mask`.
pub(crate) fn get_available_vehicle_cargo_types(
    s: &Services,
    engine: EngineID,
    include_initial_cargo_type: bool,
) -> CargoTypes {
    let e = get(s, engine);
    if !can_carry_cargo(e) {
        return CargoTypes::from_base(0);
    }

    let mut cargoes = e.info().refit_mask();

    if include_initial_cargo_type {
        cargoes.set_bit(e.get_default_cargo_type());
    }

    cargoes
}

/// `GetCapacityOfArticulatedParts`: get the capacity of the parts of a given engine.
pub(crate) fn get_capacity_of_articulated_parts(s: &Services, engine: EngineID) -> CargoArray {
    let mut capacity: CargoArray = [0; CargoType::NUM_CARGO.base() as usize];
    let e = get(s, engine);

    let (cargo, cap) = get_vehicle_default_capacity(s, engine);
    if is_valid_cargo_type(cargo) {
        capacity[usize::from(cargo.base())] = u32::from(cap);
    }

    if !e.is_ground_vehicle() {
        return capacity;
    }

    if !e
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
    {
        return capacity;
    }

    for i in 1..MAX_ARTICULATED_PARTS {
        let artic_engine = get_next_articulated_part(s, i, engine, None, None);
        if artic_engine == EngineID::Invalid {
            break;
        }

        let (cargo, cap) = get_vehicle_default_capacity(s, artic_engine);
        if is_valid_cargo_type(cargo) {
            capacity[usize::from(cargo.base())] =
                capacity[usize::from(cargo.base())].wrapping_add(u32::from(cap));
        }
    }

    capacity
}

/// `GetCargoTypesOfArticulatedParts`: get the cargo mask of the parts of a given engine.
pub(crate) fn get_cargo_types_of_articulated_parts(s: &Services, engine: EngineID) -> CargoTypes {
    let mut cargoes = CargoTypes::from_base(0);
    let e = get(s, engine);

    let (cargo, cap) = get_vehicle_default_capacity(s, engine);
    if is_valid_cargo_type(cargo) && cap > 0 {
        cargoes.set_bit(cargo);
    }

    if !e.is_ground_vehicle() {
        return cargoes;
    }

    if !e
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
    {
        return cargoes;
    }

    for i in 1..MAX_ARTICULATED_PARTS {
        let artic_engine = get_next_articulated_part(s, i, engine, None, None);
        if artic_engine == EngineID::Invalid {
            break;
        }

        let (cargo, cap) = get_vehicle_default_capacity(s, artic_engine);
        if is_valid_cargo_type(cargo) && cap > 0 {
            cargoes.set_bit(cargo);
        }
    }

    cargoes
}

/// `IsArticulatedVehicleRefittable`: checks whether any of the articulated parts of the
/// first part `engine` is refittable.
pub(crate) fn is_articulated_vehicle_refittable(s: &Services, engine: EngineID) -> bool {
    if is_engine_refittable(s, engine) {
        return true;
    }

    let e = get(s, engine);
    if !e.is_ground_vehicle() {
        return false;
    }

    if !e
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
    {
        return false;
    }

    for i in 1..MAX_ARTICULATED_PARTS {
        let artic_engine = get_next_articulated_part(s, i, engine, None, None);
        if artic_engine == EngineID::Invalid {
            break;
        }

        if is_engine_refittable(s, artic_engine) {
            return true;
        }
    }

    false
}

/// `GetArticulatedRefitMasks`: merges the `refit_masks` of all articulated parts of the first
/// part `engine`. If `include_initial_cargo_type`, the default cargo type of the vehicle is
/// included; if false only the `refit_mask`. Returns the mask of `CargoTypes` which are a refit
/// option for at least one articulated part (`union_mask`), and the mask of those which are a
/// refit option for every articulated part with default capacity > 0 (`intersection_mask`).
pub(crate) fn get_articulated_refit_masks(
    s: &Services,
    engine: EngineID,
    include_initial_cargo_type: bool,
) -> (CargoTypes, CargoTypes) {
    let e = get(s, engine);
    let mut veh_cargoes = get_available_vehicle_cargo_types(s, engine, include_initial_cargo_type);
    let mut union_mask = veh_cargoes;
    let mut intersection_mask = if veh_cargoes == CargoTypes::from_base(0) {
        CargoTypes::ALL_CARGOTYPES
    } else {
        veh_cargoes
    };

    if !e.is_ground_vehicle() {
        return (union_mask, intersection_mask);
    }
    if !e
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::ArticEngine)
    {
        return (union_mask, intersection_mask);
    }

    for i in 1..MAX_ARTICULATED_PARTS {
        let artic_engine = get_next_articulated_part(s, i, engine, None, None);
        if artic_engine == EngineID::Invalid {
            break;
        }

        veh_cargoes =
            get_available_vehicle_cargo_types(s, artic_engine, include_initial_cargo_type);
        union_mask |= veh_cargoes;
        if veh_cargoes != CargoTypes::from_base(0) {
            intersection_mask &= veh_cargoes;
        }
    }

    (union_mask, intersection_mask)
}

/// `GetUnionOfArticulatedRefitMasks`: ors the `refit_masks` of all articulated parts of the
/// first part `engine`. If `include_initial_cargo_type`, the default cargo type of the
/// vehicle is included; if false only the `refit_mask`. Returns the mask of `CargoTypes` which
/// are a refit option for at least one articulated part.
pub(crate) fn get_union_of_articulated_refit_masks(
    s: &Services,
    engine: EngineID,
    include_initial_cargo_type: bool,
) -> CargoTypes {
    let (union_mask, _intersection_mask) =
        get_articulated_refit_masks(s, engine, include_initial_cargo_type);
    union_mask
}

/// `GetCargoTypesOfArticulatedVehicle`: get cargo mask of all cargoes carried by an
/// articulated vehicle. Note: vehicles not carrying anything are ignored.
///
/// `v` is the first vehicle in the chain. `cargo_type` returns the common `CargoType` if
/// needed (`INVALID_CARGO` if no part is carrying something or they are carrying different
/// things). The result may be 0 if no vehicle parts have cargo capacity.
pub(crate) fn get_cargo_types_of_articulated_vehicle(
    s: &Services,
    v: VehicleRef,
    mut cargo_type: Option<&mut CargoType>,
) -> CargoTypes {
    let mut cargoes = CargoTypes::from_base(0);
    let mut first_cargo = CargoType::INVALID_CARGO;

    let mut part = Some(v);
    while let Some(v) = part {
        let cargo = v.cargo_type();
        if is_valid_cargo_type(cargo) && can_carry_cargo(v.get_engine(s.vehicles)) {
            cargoes.set_bit(cargo);
            if !is_valid_cargo_type(first_cargo) {
                first_cargo = cargo;
            }
            if first_cargo != cargo
                && let Some(cargo_type) = cargo_type.take()
            {
                *cargo_type = CargoType::INVALID_CARGO;
            }
        }

        part = if v.has_articulated_part() {
            v.get_next_articulated_part()
        } else {
            None
        };
    }

    if let Some(cargo_type) = cargo_type {
        *cargo_type = first_cargo;
    }
    cargoes
}

/// [`get_grfid`] for `Engine::GetGRFID`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_grfid(s: &Services, e: *const Lifecycle) -> u32 {
    get_grfid(s, EngineRef::of(e))
}

/// [`can_carry_cargo`] for `Engine::CanCarryCargo`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_can_carry_abi(_s: &Services, e: *const Lifecycle) -> u8 {
    u8::from(can_carry_cargo(EngineRef::of(e)))
}

/// [`determine_capacity`] for `Engine::DetermineCapacity`; a null `v` is the purchase list,
/// and a null `mail_capacity` asks for no mail capacity.
///
/// # Safety
/// A non-null `mail_capacity` is writable.
#[expect(
    unsafe_code,
    reason = "export attribute and the caller's optional output"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_capacity(
    s: &Services,
    e: *const Lifecycle,
    v: *mut VehicleRecord,
    mail_capacity: *mut u16,
) -> u32 {
    determine_capacity(
        s,
        EngineRef::of(e),
        NonNull::new(v).map(VehicleRef),
        NonNull::new(mail_capacity),
    )
}

/// [`is_engine_refittable`] for `IsEngineRefittable`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_refittable_abi(s: &Services, engine: u16) -> u8 {
    u8::from(is_engine_refittable(s, EngineID::from_base(engine)))
}

/// [`get_running_cost`] for `Engine::GetRunningCost`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_running_cost(s: &Services, e: *const Lifecycle) -> i64 {
    get_running_cost(s, EngineRef::of(e))
}

/// [`get_cost`] for `Engine::GetCost`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_cost(s: &Services, e: *const Lifecycle) -> i64 {
    get_cost(s, EngineRef::of(e))
}

/// [`get_display_max_speed`] for `Engine::GetDisplayMaxSpeed`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_display_max_speed(s: &Services, e: *const Lifecycle) -> u32 {
    get_display_max_speed(s, EngineRef::of(e))
}

/// [`get_power`] for `Engine::GetPower`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_power(s: &Services, e: *const Lifecycle) -> u32 {
    get_power(s, EngineRef::of(e))
}

/// [`get_display_weight`] for `Engine::GetDisplayWeight`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_display_weight(s: &Services, e: *const Lifecycle) -> u32 {
    get_display_weight(s, EngineRef::of(e))
}

/// [`get_display_max_tractive_effort`] for `Engine::GetDisplayMaxTractiveEffort`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_display_max_te(s: &Services, e: *const Lifecycle) -> u32 {
    get_display_max_tractive_effort(s, EngineRef::of(e))
}

/// [`get_life_length_in_days`] for `Engine::GetLifeLengthInDays`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_life_days(s: &Services, e: *const Lifecycle) -> i32 {
    get_life_length_in_days(s, EngineRef::of(e)).base()
}

/// [`get_range`] for `Engine::GetRange`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_range(s: &Services, e: *const Lifecycle) -> u16 {
    get_range(s, EngineRef::of(e))
}

/// [`count_articulated_parts`] for `CountArticulatedParts`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_articulated_count(
    s: &Services,
    engine_type: u16,
    purchase_window: bool,
) -> u32 {
    count_articulated_parts(s, EngineID::from_base(engine_type), purchase_window)
}

/// [`get_capacity_of_articulated_parts`] for `GetCapacityOfArticulatedParts`, into the
/// caller's `CargoArray`.
///
/// # Safety
/// `capacity` is writable for `NUM_CARGO` elements.
#[expect(unsafe_code, reason = "export attribute and the caller's output array")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_articulated_capacity(
    s: &Services,
    engine: u16,
    capacity: *mut CargoArray,
) {
    let result = get_capacity_of_articulated_parts(s, EngineID::from_base(engine));
    // SAFETY: The caller's writable array (the caller's contract).
    unsafe { capacity.write(result) };
}

/// [`get_cargo_types_of_articulated_parts`] for `GetCargoTypesOfArticulatedParts`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_articulated_cargoes(s: &Services, engine: u16) -> u64 {
    get_cargo_types_of_articulated_parts(s, EngineID::from_base(engine)).base()
}

/// [`is_articulated_vehicle_refittable`] for `IsArticulatedVehicleRefittable`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_articulated_refittable_abi(s: &Services, engine: u16) -> u8 {
    u8::from(is_articulated_vehicle_refittable(
        s,
        EngineID::from_base(engine),
    ))
}

/// [`get_articulated_refit_masks`] for `GetArticulatedRefitMasks`.
///
/// # Safety
/// `union_mask` and `intersection_mask` are writable.
#[expect(unsafe_code, reason = "export attribute and the caller's outputs")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_articulated_refit_masks(
    s: &Services,
    engine: u16,
    include_initial_cargo_type: bool,
    union_mask: *mut u64,
    intersection_mask: *mut u64,
) {
    let (union, intersection) =
        get_articulated_refit_masks(s, EngineID::from_base(engine), include_initial_cargo_type);
    // SAFETY: The caller's writable outputs (the caller's contract).
    unsafe {
        union_mask.write(union.base());
        intersection_mask.write(intersection.base());
    }
}

/// [`get_union_of_articulated_refit_masks`] for `GetUnionOfArticulatedRefitMasks`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_articulated_refit_union(
    s: &Services,
    engine: u16,
    include_initial_cargo_type: bool,
) -> u64 {
    get_union_of_articulated_refit_masks(s, EngineID::from_base(engine), include_initial_cargo_type)
        .base()
}

/// [`get_cargo_types_of_articulated_vehicle`] for `GetCargoTypesOfArticulatedVehicle`; a null
/// `cargo_type` asks for no common cargo.
///
/// # Safety
/// `v` is a live vehicle; a non-null `cargo_type` is writable.
#[expect(
    unsafe_code,
    reason = "export attribute and the caller's optional output"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_articulated_live_cargoes(
    s: &Services,
    v: *mut VehicleRecord,
    cargo_type: *mut u8,
) -> u64 {
    // SAFETY: A non-null `cargo_type` is writable (the caller's contract).
    let cargo_type = unsafe { cargo_type.cast::<CargoType>().as_mut() };
    get_cargo_types_of_articulated_vehicle(s, VehicleRef::of(v), cargo_type).base()
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDEngineCapabilitiesServices" ["probe"] => Services {
        vehicles, loading, new_temporary, pool, shared,
    };
}

/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: crate::engine_capabilities::Services =
    crate::engine_capabilities::Services {
        vehicles: &crate::test_tables::VEHICLE,
        loading: crate::test_tables::unreachable0,
        new_temporary: crate::test_tables::unreachable0,
        pool: std::ptr::null(),
        shared: &crate::test_tables::SHARED,
    };
/// `TEST_TABLE` over another engine loading table and another shared table, for tests outside
/// this module.
#[cfg(test)]
pub(crate) const fn test_table_with_loading_and_shared(
    loading: extern "C" fn() -> *const crate::engine_loading::Services,
    shared: &'static crate::services::Services,
) -> crate::engine_capabilities::Services {
    crate::engine_capabilities::Services {
        loading,
        shared,
        ..TEST_TABLE
    }
}
#[cfg(test)]
impl crate::engine_capabilities::Services {
    /// This table over the engine pool whose descriptor slot is `pool`, for tests outside
    /// this module.
    pub(crate) const fn with_pool(self, pool: *const *const PoolDescriptor) -> Self {
        Self { pool, ..self }
    }
}
/// `TEST_TABLE` over another shared table, for tests outside this module.
#[cfg(test)]
pub(crate) const fn test_table_with_shared(
    shared: &'static crate::services::Services,
) -> crate::engine_capabilities::Services {
    crate::engine_capabilities::Services {
        shared,
        ..TEST_TABLE
    }
}

#[cfg(test)]
mod tests;
