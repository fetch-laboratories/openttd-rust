/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Deferred refit computation and commit. Active frames are owned by their stack
//! transaction; only cleared inactive frames remain in process-wide scratch.
#![allow(clippy::too_many_lines, clippy::many_single_char_names)]
use super::{CommonServices, vehicle_set};
use crate::cargo_type::CargoType;
use crate::command::PostedCommand;
use crate::command::with_costs;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::economy_func::get_price;
use crate::economy_type::{ExpensesType, Price};
use crate::endian_buffer::command_args;
use crate::engine_type::EngineID;
use crate::engine_type::RailVehicleTypes;
use crate::services::CommandCost;
use crate::services::Cost;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::table::strings::{
    STR_ERROR_TRAIN_MUST_BE_STOPPED_INSIDE_DEPOT, STR_ERROR_VEHICLE_IS_DESTROYED,
};
use crate::tile_type::TileIndex;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::VehicleID;
use crate::vehicle_type::VehicleType;
use crate::window_func::{invalidate_window_classes_data, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Capacity {
    pub total: u32,
    pub mail: u16,
    pub cargo: crate::cargo_type::CargoArray,
}
impl Default for Capacity {
    fn default() -> Self {
        Self {
            total: 0,
            mail: 0,
            cargo: [0; crate::cargo_type::CargoType::NUM_CARGO.base() as usize],
        }
    }
}
// Canonical vehicle-table slots for refit callers; no refit copy is bound.
crate::abi::service_table! {
    fn abi_service_table;
    "OpenTTDVehicleRefitServices" ["vehicle_refit"] => pub struct Services {
        pub aircraft: &'static crate::aircraft::Leaves = &crate::test_tables::AIRCRAFT_LEAVES,
        pub capabilities: &'static crate::engine_capabilities::Services = &crate::engine_capabilities::TEST_TABLE,
        pub cargo: &'static crate::cargo_storage::Services = &crate::test_tables::CARGO_STORAGE,
        pub common: &'static CommonServices = &crate::test_tables::VEHICLE_COMMON,
        pub road: &'static crate::road::Leaves = &crate::test_tables::ROAD_LEAVES,
        pub road_ground: &'static crate::vehicle::GroundServices = &crate::test_tables::ROAD_GROUND,
        pub ship: &'static crate::ship_control::Leaves = &crate::test_tables::SHIP_LEAVES,
        pub train: &'static crate::train::Leaves = &crate::test_tables::TRAIN_LEAVES,
    }
}
impl Services {
    /// `NOT_REACHED()`: the native fatal error, reporting its caller's file and line; it does
    /// not return.
    #[track_caller]
    fn not_reached(&self) -> ! {
        crate::services_assert::not_reached_through(self.common.base.shared.not_reached);
        std::process::abort()
    }
    /// `v->GetEngine()`.
    pub(crate) fn vehicle_engine(&self, v: *mut VehicleRecord) -> crate::vehicle::EngineRef {
        crate::vehicle::VehicleRef::of(v).get_engine(self.common.vehicles)
    }
}
#[derive(Clone, Copy)]
/// `RefitResult`: helper structure for `RefitVehicle()`.
struct RefitResult {
    /// Vehicle to refit
    v: VehicleRef,
    /// New capacity of vehicle
    capacity: u32,
    /// New mail capacity of aircraft
    mail_capacity: u32,
    /// cargo subtype to refit to
    subtype: u8,
}
/// `GetRefitCostFactor`: helper to run the refit cost callback. `v` can be
/// null. Returns the price factor and whether the refit is allowed as an
/// auto-refit.
unsafe fn get_refit_cost_factor(
    s: &Services,
    v: Option<VehicleRef>,
    engine_type: EngineID,
    new_cargo_type: CargoType,
    new_subtype: u8,
) -> (i32, bool) {
    let (cargo, subtype) = (new_cargo_type.base(), new_subtype);
    /* Prepare callback param with info about the new cargo type. */
    let e = crate::engine_capabilities::get(s.capabilities, engine_type);
    /* Is this vehicle a NewGRF vehicle? */
    if let Some(grffile) = e.get_grf(s.common.base.shared) {
        let cs = crate::cargotype::cargo_spec_get(new_cargo_type);
        let local = grffile.cargo_map(new_cargo_type);
        let param =
            (u32::from(cs.classes().base()) << 16) | (u32::from(subtype) << 8) | u32::from(local);
        let result = crate::newgrf_vehicle::get_vehicle_callback(
            s.common.vehicles.newgrf(),
            crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_REFIT_COST,
            param,
            0,
            engine_type,
            v,
            crate::newgrf_spritegroup::RegisterSpan::EMPTY,
        );
        if result != crate::newgrf_callbacks::CALLBACK_FAILED {
            let mut factor = i32::from(result & 0x3fff);
            if factor >= 0x2000 {
                factor -= 0x4000; // Treat as signed integer.
            }
            return (factor, result & (1 << 14) != 0);
        }
    }
    let factor = e.info().refit_cost();
    let changed = v.is_none_or(|v| v.cargo_type().base() != cargo);
    (if changed { i32::from(factor) } else { 0 }, factor == 0)
}
/// `GetRefitCost`: learn the price of refitting a certain engine. `v` can be
/// null. The price is added to `out`; returns whether the refit is allowed as
/// an auto-refit.
pub(super) unsafe fn get_refit_cost(
    s: &Services,
    out: *mut CommandCost,
    v: Option<VehicleRef>,
    engine_type: EngineID,
    new_cargo_type: CargoType,
    new_subtype: u8,
) -> bool {
    let e = crate::engine_capabilities::get(s.capabilities, engine_type);
    let (mut factor, automatic) =
        unsafe { get_refit_cost_factor(s, v, engine_type, new_cargo_type, new_subtype) };
    let (price, expense) = match e.r#type() {
        VehicleType::VEH_SHIP => (
            Price::PR_BUILD_VEHICLE_SHIP,
            ExpensesType::EXPENSES_SHIP_RUN,
        ),
        VehicleType::VEH_ROAD => (
            Price::PR_BUILD_VEHICLE_ROAD,
            ExpensesType::EXPENSES_ROADVEH_RUN,
        ),
        VehicleType::VEH_AIRCRAFT => (
            Price::PR_BUILD_VEHICLE_AIRCRAFT,
            ExpensesType::EXPENSES_AIRCRAFT_RUN,
        ),
        VehicleType::VEH_TRAIN => {
            let price = if e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON {
                Price::PR_BUILD_VEHICLE_WAGON
            } else {
                Price::PR_BUILD_VEHICLE_TRAIN
            };
            factor = factor.wrapping_mul(2);
            (price, ExpensesType::EXPENSES_TRAIN_RUN)
        }
        _ => s.not_reached(),
    };
    let negative = factor < 0;
    let amount = get_price(
        s.capabilities.shared,
        price,
        factor.unsigned_abs(),
        e.get_grf(s.capabilities.shared),
        -10,
    );
    (s.common.base.cost.expense_money)(
        out,
        expense.to_underlying(),
        if negative {
            amount.saturating_neg()
        } else {
            amount
        },
    );
    automatic
}
/// `if (v->cargo.TotalCount() > cap) v->cargo.Truncate(v->cargo.TotalCount() - cap)`.
unsafe fn truncate(v: VehicleRef, cap: u16) {
    let owner = v.cargo();
    if unsafe { (*owner).total_count() } > u32::from(cap) {
        let amount = unsafe { (*owner).total_count() }.wrapping_sub(u32::from(cap));
        unsafe {
            crate::cargo_storage::VehicleCargoList::truncate(owner, amount);
        }
    }
}
/// `RefitVehicle`'s arguments.
#[derive(Clone, Copy)]
struct RefitVehicleArgs {
    /// The vehicle to refit.
    v: crate::vehicle::VehicleRef,
    /// Whether to only refit this vehicle, or to check the rest of them.
    only_this: bool,
    /// Number of vehicles to refit (not counting articulated parts). Zero means the whole chain.
    num_vehicles: u8,
    /// Cargotype to refit to.
    new_cargo_type: CargoType,
    /// Cargo subtype to refit to. 0xFF means to try keeping the same subtype
    /// according to `GetBestFittingSubType()`.
    new_subtype: u8,
    /// Command flags.
    flags: DoCommandFlags,
    /// Refitting is done as automatic refitting outside a depot.
    auto_refit: bool,
}
/// `RefitVehicle`: refits a vehicle (chain). This is the vehicle-type
/// independent part of the `CmdRefitXXX` functions. `num_vehicles` zero means
/// the whole chain; `new_subtype` 0xFF means to try keeping the same subtype
/// according to `GetBestFittingSubType()`. Adds the refit cost to `cost` and
/// returns the refitted capacity and mail capacity (aircraft).
unsafe fn refit_vehicle(
    s: &Services,
    cost: *mut CommandCost,
    temp: *mut CommandCost,
    args: RefitVehicleArgs,
) -> Capacity {
    let RefitVehicleArgs {
        v: handle,
        only_this,
        num_vehicles,
        new_cargo_type,
        new_subtype,
        flags,
        auto_refit,
    } = args;
    let (only, count, cargo, subtype, automatic) = (
        only_this,
        num_vehicles,
        new_cargo_type.base(),
        new_subtype,
        auto_refit,
    );
    let c = s.common;
    let b = c.base;
    (b.cost.expense_money)(cost, handle.get_expense_type(false).to_underlying(), 0);
    let mut total = Capacity::default();
    let mut mail_total = 0_u32;
    let mut vehicles_to_refit = Vec::new();
    let mut v = handle;
    if !only {
        vehicle_set(handle, if count == 0 { u8::MAX } else { count }, |id| {
            crate::container_func::include(&mut vehicles_to_refit, &id);
        });
        /* In this case, we need to check the whole chain. */
        v = v.first();
    }
    let mut refit_result: Vec<RefitResult> = Vec::new();
    crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(v);
    let mut actual_subtype = subtype;
    let mut visit = Some(v);
    while let Some(v) = visit {
        'visit: {
            /* Reset actual_subtype for every new vehicle */
            if !v.is_articulated_part() {
                actual_subtype = subtype;
            }
            if v.r#type() == VehicleType::VEH_TRAIN
                && !vehicles_to_refit.contains(&v.index())
                && !only
            {
                break 'visit;
            }
            let e = s.vehicle_engine(v.0.as_ptr());
            if !crate::engine_capabilities::can_carry_cargo(e) {
                break 'visit;
            }
            /* If the vehicle is not refittable, or does not allow automatic refitting,
             * count its capacity nevertheless if the cargo matches */
            let refittable = e.info().refit_mask().has_bit(CargoType::from_base(cargo))
                && (!automatic
                    || e.info()
                        .misc_flags()
                        .test(crate::engine_type::EngineMiscFlag::AutoRefit));
            if !refittable && v.cargo_type().base() != cargo {
                let amount = crate::engine_capabilities::determine_capacity(
                    s.capabilities,
                    e,
                    Some(v),
                    None,
                );
                if amount > 0 {
                    let original = v.cargo_type().base();
                    total.cargo[usize::from(original)] =
                        total.cargo[usize::from(original)].wrapping_add(amount);
                }
                break 'visit;
            }
            /* Determine best fitting subtype if requested */
            if actual_subtype == 0xff {
                actual_subtype = (c.transactions.get_best_fitting_sub_type)(
                    v,
                    v,
                    crate::cargo_type::CargoType::from_base(cargo),
                );
            }
            /* Back up the vehicle's cargo type */
            let temp_cargo_type = v.cargo_type();
            let temp_subtype = v.cargo_subtype();
            if refittable {
                v.set_cargo_type(CargoType::from_base(cargo));
                v.set_cargo_subtype(actual_subtype);
            }
            let mut mail = 0_u16;
            let amount = crate::engine_capabilities::determine_capacity(
                s.capabilities,
                e,
                Some(v),
                Some(std::ptr::NonNull::from(&mut mail)),
            );
            total.total = total.total.wrapping_add(amount);
            /* mail_capacity will always be zero if the vehicle is not an aircraft. */
            mail_total = mail_total.wrapping_add(u32::from(mail));
            total.cargo[usize::from(cargo)] = total.cargo[usize::from(cargo)].wrapping_add(amount);
            let mail_cargo = crate::cargo_registry::get_cargo_type_by_label(
                crate::cargo_type::CargoLabel::CT_MAIL,
            );
            if crate::cargo_type::is_valid_cargo_type(mail_cargo) {
                total.cargo[usize::from(mail_cargo.base())] =
                    total.cargo[usize::from(mail_cargo.base())].wrapping_add(u32::from(mail));
            }
            if !refittable {
                break 'visit;
            }
            /* Restore the original cargo type */
            v.set_cargo_type(temp_cargo_type);
            v.set_cargo_subtype(temp_subtype);
            let allowed = unsafe {
                get_refit_cost(
                    s,
                    temp,
                    Some(v),
                    v.engine_type(),
                    new_cargo_type,
                    actual_subtype,
                )
            };
            if automatic && !flags.test(DoCommandFlag::QueryCost) && !allowed {
                /* Sorry, auto-refitting not allowed, subtract the cargo amount again from the total.
                 * When querrying cost/capacity (for example in order refit GUI), we always assume 'allowed'.
                 * It is not predictable. */
                total.total = total.total.wrapping_sub(amount);
                mail_total = mail_total.wrapping_sub(u32::from(mail));
                if v.cargo_type().base() == cargo {
                    /* Add the old capacity nevertheless, if the cargo matches */
                    total.total = total.total.wrapping_add(u32::from(v.cargo_cap()));
                    if v.r#type() == VehicleType::VEH_AIRCRAFT {
                        // The original dereferences the shadow `Next()` untested.
                        mail_total = mail_total.wrapping_add(u32::from(
                            v.next().expect("aircraft has a mail shadow").cargo_cap(),
                        ));
                    }
                }
                break 'visit;
            }
            (b.cost.add)(cost, temp);
            /* Record the refitting.
             * Do not execute the refitting immediately, so DetermineCapacity and GetRefitCost do the same in test and exec run.
             * (weird NewGRFs)
             * Note:
             *  - If the capacity of vehicles depends on other vehicles in the chain, the actual capacity is
             *    set after RefitVehicle() via ConsistChanged() and friends. The estimation via _returned_refit_capacity will be wrong.
             *  - We have to call the refit cost callback with the pre-refit configuration of the chain because we want refit and
             *    autorefit to behave the same, and we need its result for auto_refit_allowed.
             */
            refit_result.push(RefitResult {
                v,
                capacity: amount,
                mail_capacity: u32::from(mail),
                subtype: actual_subtype,
            });
        }
        visit = if only { None } else { v.next() };
    }
    if flags.test(DoCommandFlag::Execute) {
        /* Store the result */
        for result in &refit_result {
            let u = result.v;
            u.set_refit_cap(if u.cargo_type().base() == cargo {
                (result.capacity as u16).min(u.refit_cap())
            } else {
                0
            });
            unsafe { truncate(u, u.refit_cap()) };
            u.set_cargo_type(CargoType::from_base(cargo));
            u.set_cargo_cap(result.capacity as u16);
            u.set_cargo_subtype(result.subtype);
            if u.r#type() == VehicleType::VEH_AIRCRAFT {
                let w = u.next();
                native_assert!(w.is_some());
                // The assertion above, or the original's dereference, guards the shadow.
                let w = w.expect("aircraft has a mail shadow");
                w.set_refit_cap(w.refit_cap().min(result.mail_capacity as u16));
                w.set_cargo_cap(result.mail_capacity as u16);
                unsafe { truncate(w, w.refit_cap()) };
            }
        }
    }
    total.mail = mail_total as u16;
    total
}
/// `CmdRefitVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRefitVehicle {
    /// Vehicle ID to refit.
    pub(crate) veh_id: VehicleID,
    /// New cargo type to refit to.
    pub(crate) new_cargo_type: CargoType,
    /// New cargo subtype to refit to. 0xFF means to try keeping the same
    /// subtype according to `GetBestFittingSubType()`.
    pub(crate) new_subtype: u8,
    /// Automatic refitting.
    pub(crate) auto_refit: bool,
    /// Refit only this vehicle. Used only for cloning vehicles.
    pub(crate) only_this: bool,
    /// Number of vehicles to refit (not counting articulated parts). Zero means
    /// all vehicles. Only used if "refit only this vehicle" is false.
    pub(crate) num_vehicles: u8,
}

command_args!(CMD_REFIT_VEHICLE: CmdRefitVehicle {
    veh_id, new_cargo_type, new_subtype, auto_refit, only_this, num_vehicles,
}, location -> (u32, u16, crate::cargo_type::CargoArray));
impl PostedCommand for CmdRefitVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let refit = with_costs(out.1, |[temporary]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_refit_vehicle(
                    crate::command_post::vehicle_build().refit,
                    out.0,
                    temporary.0,
                    flags,
                    *self,
                )
            }
        });
        (refit.total, refit.mail, refit.cargo)
    }
}

/// `CmdRefitVehicle`: refits a vehicle to the specified cargo type.
///
/// # Safety
/// Immutable tables and distinct native stack cost slots remain live. The
/// serialized owner and callback preconditions match the original commands.
pub(crate) unsafe fn cmd_refit_vehicle(
    s: &Services,
    cost: *mut CommandCost,
    temp: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdRefitVehicle,
) -> Capacity {
    let CmdRefitVehicle {
        veh_id,
        new_cargo_type,
        new_subtype,
        auto_refit,
        mut only_this,
        num_vehicles,
    } = cmd;
    let c = s.common;
    let b = c.base;
    let Some(record) = crate::orders::vehicle_get_if_valid(veh_id, b.groups.vehicles.orders())
    else {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return Capacity::default();
    };
    /* Don't allow disasters and sparks and such to be refitted.
     * We cannot check for IsPrimaryVehicle as autoreplace also refits in free wagon chains. */
    let kind = record.r#type();
    if !crate::vehicle_func::is_company_buildable_vehicle_type(kind) {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return Capacity::default();
    }
    let front_handle = record.first();
    unsafe {
        b.commands
            .ownership(cost, front_handle.owner(), TileIndex::from_base(0));
    }
    if !(b.cost.success)(cost) {
        return Capacity::default();
    }
    // used by autoreplace/renew
    let free_wagon = kind == VehicleType::VEH_TRAIN
        && crate::ground_vehicle::is_free_wagon(front_handle.subtype());
    /* Don't allow shadows and such to be refitted. */
    if record != front_handle && matches!(kind, VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT) {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return Capacity::default();
    }
    let loading = || {
        if auto_refit {
            front_handle
                .current_order()
                .is_type(crate::order_type::OrderType::OT_LOADING)
        } else {
            false
        }
    };
    /* Allow auto-refitting only during loading and normal refitting only in a depot. */
    if !flags.test(DoCommandFlag::QueryCost) // used by the refit GUI, including the order refit GUI.
        && !free_wagon // used by autoreplace/renew
        && (!auto_refit || !loading()) // refit inside stations
        // refit inside depots
        && !crate::vehicle_base::is_stopped_in_depot(front_handle, s.train.physics)
    {
        (b.cost.error)(
            cost,
            STR_ERROR_TRAIN_MUST_BE_STOPPED_INSIDE_DEPOT.base()
                + u32::from(front_handle.r#type().to_underlying()),
        );
        return Capacity::default();
    }
    if front_handle
        .vehstatus()
        .test(crate::vehicle_base::VehState::Crashed)
    {
        (b.cost.error)(cost, STR_ERROR_VEHICLE_IS_DESTROYED.base());
        return Capacity::default();
    }
    /* Check cargo */
    if new_cargo_type >= CargoType::NUM_CARGO {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return Capacity::default();
    }
    /* For ships and aircraft there is always only one. */
    only_this |= matches!(
        front_handle.r#type(),
        VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT
    );
    let result = unsafe {
        refit_vehicle(
            s,
            cost,
            temp,
            RefitVehicleArgs {
                v: record,
                only_this,
                num_vehicles,
                new_cargo_type,
                new_subtype,
                flags,
                auto_refit,
            },
        )
    };
    if flags.test(DoCommandFlag::Execute) {
        /* Update the cached variables */
        match record.r#type() {
            VehicleType::VEH_TRAIN => crate::train::consist_changed(
                s.train,
                b.shared,
                crate::train::Handle::from_vehicle(front_handle),
                if auto_refit {
                    crate::train::CCF_AUTOREFIT
                } else {
                    crate::train::CCF_REFIT
                },
            ),
            VehicleType::VEH_ROAD => {
                unsafe {
                    crate::road::road_veh_update_cache(s.road, front_handle, auto_refit);
                }
                if settings_game().vehicle.roadveh_acceleration_model.get()
                    != crate::vehicle_type::AccelerationModel::AM_ORIGINAL
                {
                    crate::ground_vehicle::cargo_changed(
                        s.road_ground.physics,
                        front_handle.first(),
                    );
                }
            }
            VehicleType::VEH_SHIP => {
                crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(record);
                crate::ship_control::update_cache(
                    &crate::ship_control::Tables::new(s.ship, b.shared),
                    crate::ship_control::Ship::from_vehicle(record),
                );
            }
            VehicleType::VEH_AIRCRAFT => {
                crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(record);
                unsafe {
                    crate::aircraft::update_aircraft_cache(
                        s.aircraft,
                        crate::aircraft::Vehicle::from_vehicle(record),
                        true,
                    );
                }
            }
            _ => s.not_reached(),
        }
        crate::vehicle_base::mark_dirty(front_handle, c.vehicles.scheduler());
        if !free_wagon {
            invalidate_window_data(
                WindowClass::WC_VEHICLE_DETAILS,
                WindowNumber::from(front_handle.index()),
                0,
                false,
            );
            invalidate_window_classes_data(
                get_window_class_for_vehicle_type(record.r#type()),
                0,
                false,
            );
        }
        crate::window_func::set_window_dirty(
            crate::window_type::WindowClass::WC_VEHICLE_DEPOT,
            crate::window_type::WindowNumber::from(front_handle.tile()),
        );
    } else {
        /* Always invalidate the cache; querycost might have filled it. */
        crate::newgrf_vehicle::invalidate_newgrf_cache_of_chain(record);
    }
    result
}
/// # Safety
/// As `cmd_refit_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_refit(
    s: &Services,
    cost: *mut CommandCost,
    temp: *mut CommandCost,
    flags: u16,
    id: u32,
    cargo: u8,
    subtype: u8,
    automatic: bool,
    only: bool,
    count: u8,
) -> Capacity {
    unsafe {
        cmd_refit_vehicle(
            s,
            cost,
            temp,
            DoCommandFlags::from_base(flags),
            CmdRefitVehicle {
                veh_id: VehicleID::from_base(id),
                new_cargo_type: CargoType::from_base(cargo),
                new_subtype: subtype,
                auto_refit: automatic,
                only_this: only,
                num_vehicles: count,
            },
        )
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleRefitCapacity" ["probe"] => Capacity {
        total, mail, cargo,
    };
}

#[cfg(test)]
mod tests;
