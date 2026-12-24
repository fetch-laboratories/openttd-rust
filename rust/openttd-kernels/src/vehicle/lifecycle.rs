/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! A vehicle's deletion, crash and depot orders (`vehicle.cpp`): `Vehicle::PreDestructor` and
//! `~Vehicle`, `Vehicle::Crash`, `Vehicle::HandlePathfindingResult`, `Vehicle::SendToDepot` and
//! the yearly vehicle timer.
//!
//! Rust deletes a vehicle through [`delete_vehicle`]. C++ still allocates the shell a record
//! belongs to, so [`VehicleServices::destroy`] frees both at the end of a deletion, and the
//! handle names nothing afterwards. Cleaning the pool deletes the shells in C++ without these
//! bodies, as the original's destructors return early there.
//!
//! Every body reaches its tables through the base vehicle table, whose links live for the
//! process. No borrow of a record, station, order list or other vehicle spans a call.

use super::{VehicleRef, VehicleServices, maintenance, visits};
use crate::aircraft;
use crate::base_consist::VehicleFlag;
use crate::base_station_base::Station;
use crate::cargo_payment::CargoPayment;
use crate::cargo_storage::VehicleCargoList;
use crate::cargo_type::CargoType;
use crate::cargotype::{CargoClass, CargoClasses, is_cargo_in_class};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::math::is_inside_mm;
use crate::newgrf_debug::{delete_newgrf_inspect_window, get_grf_spec_feature};
use crate::news_func::{add_vehicle_advice_news_item, delete_vehicle_news};
use crate::news_type::AdviceType;
use crate::order_type::{
    DestinationID, OrderDepotActionFlag, OrderDepotActionFlags, OrderDepotTypeFlag,
    OrderDepotTypeFlags, OrderNonStopFlag, OrderNonStopFlags, OrderType,
};
use crate::roadveh::RoadVehicleStates;
use crate::script_event_types::ScriptEvent;
use crate::services::{CommandServices, Cost};
use crate::services_assert::native_assert;
use crate::station_type::StationID;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_ERROR_CAN_T_SEND_AIRCRAFT_TO_HANGAR, STR_ERROR_UNABLE_TO_FIND_LOCAL_DEPOT,
    STR_ERROR_UNABLE_TO_FIND_ROUTE_TO, STR_NEWS_VEHICLE_IS_LOST,
    STR_NEWS_VEHICLE_UNPROFITABLE_PERIOD, STR_NEWS_VEHICLE_UNPROFITABLE_YEAR,
};
use crate::tile_type::TileIndex;
use crate::vehicle_base::VehState;
use crate::vehicle_func::{VEHICLE_PROFIT_MIN_AGE, is_company_buildable_vehicle_type};
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::{DepotCommandFlag, DepotCommandFlags, VehicleID, VehicleType};
use crate::widgets::vehicle_widget::VehicleViewWidgets;
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
    set_window_classes_dirty, set_window_dirty, set_window_widget_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};

/// `SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP)`.
fn set_start_stop_dirty(v: VehicleRef) {
    set_window_widget_dirty(
        WindowClass::WC_VEHICLE_VIEW,
        WindowNumber::from(v.index()),
        VehicleViewWidgets::WID_VV_START_STOP.to_underlying(),
    );
}

/// `v->owner == _local_company`.
fn owner_is_local_company(v: VehicleRef, shared: &crate::services::Services) -> bool {
    v.owner() == (shared.local_company)()
}

/// `delete v`: `PreDestructor`, which the destructors of the company vehicle types call, then
/// the body of `~Vehicle`, then the shell and its record. `v` and the vehicles after it are
/// gone afterwards.
#[expect(unsafe_code, reason = "unlinks the live vehicle from its chain")]
pub(crate) fn delete_vehicle(v: VehicleRef, vs: &VehicleServices) {
    if is_company_buildable_vehicle_type(v.r#type()) {
        pre_destructor(v, vs);
    }

    /* sometimes, eg. for disaster vehicles, when company bankrupts, when removing crashed/flooded vehicles,
     * it may happen that vehicle chain is deleted when visible */
    if !v.vehstatus().test(VehState::Hidden) {
        (vs.mark_all_viewports_dirty)(v);
    }

    let next = v.next();
    // SAFETY: `v` and its next vehicle are live until their shells are freed below.
    unsafe { crate::vehicle_base::set_next(v.0.as_ptr(), std::ptr::null_mut()) };

    if let Some(next) = next {
        delete_vehicle(next, vs);
    }

    super::occupancy::update_vehicle_tile_hash(v, std::ptr::null_mut());
    (vs.remove_from_viewport_hash)(v);
    if v.r#type() != VehicleType::VEH_EFFECT {
        delete_vehicle_news(v.index(), AdviceType::Invalid);
        delete_newgrf_inspect_window(get_grf_spec_feature(v.r#type()), v.index().base());
    }

    (vs.destroy)(v);
}

/// `Vehicle::PreDestructor`: destroy all stuff that (still) needs the virtual functions to work
/// properly.
#[expect(
    unsafe_code,
    reason = "the live station's queue, the vehicle's payment, road owner and cargo list"
)]
fn pre_destructor(v: VehicleRef, vs: &VehicleServices) {
    let visits = vs.visits();
    let maintenance = maintenance::Services::of(vs);

    if Station::is_valid_id(visits.shared, v.last_station_visited()) {
        let st = Station::get(visits.shared, v.last_station_visited());
        // SAFETY: The live station's queue, whose removed node nothing uses again.
        unsafe { crate::station_service::loading_vehicles_remove(st, v.0.as_ptr()) };

        (visits.hide_filling_percent)(v);
        visits::cancel_reservation(v, StationID::Invalid, st, visits);
        delete_cargo_payment(v, visits);
    }

    let groups = maintenance.group();
    if v.is_engine_countable() {
        crate::fleet::count_engine(groups, v, -1);
        if v.is_primary_vehicle() {
            crate::fleet::count_vehicle(groups, v, -1);
        }
        crate::fleet::update_autoreplace(groups, v.owner());

        if owner_is_local_company(v, visits.shared) {
            (maintenance.transaction().invalidate_autoreplace_window)(
                v.engine_type().base(),
                v.group_id().base(),
            );
        }
        (vs.delete_group_highlight)(v);
    }

    CompanyRef::get(maintenance.company(), v.owner())
        .freeunits(v.r#type())
        .release_id(v.unitnumber());

    if v.r#type() == VehicleType::VEH_AIRCRAFT && v.is_primary_vehicle() {
        aircraft::release_aircraft_airport_blocks(
            vs.scheduler().aircraft(),
            aircraft::Vehicle::of(v),
        );
    }

    if v.r#type() == VehicleType::VEH_ROAD && v.is_primary_vehicle() {
        let road = v.road();
        // SAFETY, for the block: the live road vehicle's owner; each read ends before a call.
        unsafe {
            if !v.vehstatus().test(VehState::Crashed)
                && is_inside_mm(
                    usize::from(crate::road::state(road)),
                    usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP.to_underlying()),
                    usize::from(RoadVehicleStates::RVSB_IN_DT_ROAD_STOP_END.to_underlying()),
                )
            {
                /* Leave the drive through roadstop, when you have not already left it. */
                crate::road_stop::leave_vehicle(visits.shared, v, road);
            }

            if crate::road::disaster_vehicle(road) != VehicleID::Invalid {
                crate::disaster::release_disaster_vehicle(
                    vs.scheduler(),
                    crate::road::disaster_vehicle(road),
                );
            }
        }
    }

    if v.previous().is_none() {
        invalidate_window_data(
            WindowClass::WC_VEHICLE_DEPOT,
            WindowNumber::from(v.tile()),
            0,
            false,
        );
    }

    if v.is_primary_vehicle() {
        let index = WindowNumber::from(v.index());
        close_window_by_id(WindowClass::WC_VEHICLE_VIEW, index, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_ORDERS, index, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_REFIT, index, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_DETAILS, index, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_TIMETABLE, index, true, 0);
        set_window_dirty(WindowClass::WC_COMPANY, WindowNumber::from(v.owner()));
        crate::orders::order_backup_clear_vehicle(v);
    }
    invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);

    // SAFETY: The live vehicle's cargo list, which nothing else borrows.
    unsafe { VehicleCargoList::truncate(v.cargo(), u32::MAX) };
    crate::orders::delete_vehicle_orders(v, false, true, vs.orders());
    (vs.delete_depot_highlight)(v);

    (vs.stop_global_follow)(v);
}

/// `delete this->cargo_payment`, with the assertion that follows it.
#[expect(unsafe_code, reason = "deletes the vehicle's live payment")]
fn delete_cargo_payment(v: VehicleRef, visits: &visits::Services) {
    // SAFETY: The vehicle's payment, null or live, whose deletion clears the vehicle's link.
    unsafe { CargoPayment::delete(v.cargo_payment(), visits.loading.storage().payment()) };
    native_assert!(v.cargo_payment().is_null()); // cleared by ~CargoPayment
}

/// [`delete_vehicle`] for the C++ that deletes a vehicle.
///
/// # Safety
/// `v` is live, and its shell is of the class that belongs to its record's type.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol over the process-lifetime table"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_delete(v: VehicleRef, vs: *const VehicleServices) {
    // SAFETY: The caller's process-lifetime table.
    delete_vehicle(v, unsafe { &*vs });
}

/// `Vehicle::Crash`: crash the (whole) vehicle chain. Returns the number of lost souls.
///
/// The original's `flooded` parameter is unnamed here: only the overrides read it.
#[expect(unsafe_code, reason = "reads a live vehicle's cargo list")]
pub(crate) fn crash(this: VehicleRef, vs: &VehicleServices) -> u32 {
    native_assert!(!this.vehstatus().test(VehState::Crashed));
    native_assert!(this.previous().is_none()); // IsPrimaryVehicle fails for free-wagon-chains

    let mut pass = 0_u32;
    /* Stop the vehicle. */
    if this.is_primary_vehicle() {
        this.set_vehstatus(this.vehstatus().set(VehState::Stopped));
    }
    /* crash all wagons, and count passengers */
    let mut part = Some(this);
    while let Some(v) = part {
        /* We do not transfer reserver cargo back, so TotalCount() instead of StoredCount() */
        if is_cargo_in_class(
            v.cargo_type(),
            CargoClasses::from_element(CargoClass::Passengers),
        ) {
            // SAFETY: The live vehicle's list; the borrow ends with the read.
            pass = pass.wrapping_add(unsafe { (*v.cargo()).total_count() });
        }
        v.set_vehstatus(v.vehstatus().set(VehState::Crashed));
        (vs.mark_all_viewports_dirty)(v);
        part = v.next();
    }

    /* Dirty some windows */
    invalidate_window_classes_data(get_window_class_for_vehicle_type(this.r#type()), 0, false);
    set_start_stop_dirty(this);
    set_window_dirty(
        WindowClass::WC_VEHICLE_DETAILS,
        WindowNumber::from(this.index()),
    );
    set_window_dirty(
        WindowClass::WC_VEHICLE_DEPOT,
        WindowNumber::from(this.tile()),
    );

    let visits = vs.visits();
    delete_cargo_payment(this, visits);

    visits.shared.random_range(pass.wrapping_add(1)) // Randomise deceased passengers.
}

/// `Vehicle::HandlePathfindingResult`: handle the pathfinding result, especially the lost
/// status. If the vehicle is now lost and wasn't previously fire an event to the AIs and a news
/// message to the user. If the vehicle is not lost anymore remove the news message.
/// `path_found` is whether the vehicle has a path to its destination.
pub(crate) fn handle_pathfinding_result(v: VehicleRef, path_found: bool, vs: &VehicleServices) {
    if path_found {
        /* Route found, is the vehicle marked with "lost" flag? */
        if !v.vehicle_flags().test(VehicleFlag::PathfinderLost) {
            return;
        }

        /* Clear the flag as the PF's problem was solved. */
        v.set_vehicle_flag(VehicleFlag::PathfinderLost, false);
        set_start_stop_dirty(v);
        invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);
        /* Delete the news item. */
        delete_vehicle_news(v.index(), AdviceType::VehicleLost);
        return;
    }

    /* Were we already lost? */
    if v.vehicle_flags().test(VehicleFlag::PathfinderLost) {
        return;
    }

    /* It is first time the problem occurred, set the "lost" flag. */
    v.set_vehicle_flag(VehicleFlag::PathfinderLost, true);
    set_start_stop_dirty(v);
    invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 0, false);

    /* Unbunching data is no longer valid. */
    crate::orders::reset_depot_unbunching(v);

    /* Notify user about the event. */
    crate::ai::new_event(v.owner(), &ScriptEvent::vehicle_lost(v.index()));
    let shared = vs.visits().shared;
    if shared.settings().lost_vehicle_warn() && owner_is_local_company(v, shared) {
        add_vehicle_advice_news_item(
            AdviceType::VehicleLost,
            &get_encoded_string(
                STR_NEWS_VEHICLE_IS_LOST,
                &[Integer(u64::from(v.index().base()))],
            ),
            v.index(),
        );
    }
}

/// Arguments of `Vehicle::SendToDepot`.
#[derive(Clone, Copy)]
pub(crate) struct SendToDepot {
    /// The command flags (like execute and such).
    pub(crate) flags: DoCommandFlags,
    /// The command to execute.
    pub(crate) command: DepotCommandFlags,
}

/// `Vehicle::SendToDepot`: send this vehicle to the depot using the given command(s). `cost`
/// receives the cost of the depot action.
pub(crate) fn send_to_depot(
    v: VehicleRef,
    args: SendToDepot,
    cost: Cost<'_>,
    commands: &CommandServices,
    vs: &VehicleServices,
) {
    let SendToDepot { flags, command } = args;
    cost.ownership(commands, v.owner(), TileIndex::from_base(0));
    if cost.failed() {
        return;
    }

    let s = vs.scheduler();
    if v.vehstatus().test(VehState::Crashed) {
        return crate::command_func::cmd_error(cost);
    }
    if crate::vehicle_base::is_stopped_in_depot(v, s.train().physics) {
        return crate::command_func::cmd_error(cost);
    }

    /* No matter why we're headed to the depot, unbunching data is no longer valid. */
    if flags.test(DoCommandFlag::Execute) {
        crate::orders::reset_depot_unbunching(v);
    }

    let halt = OrderDepotActionFlags::from_element(OrderDepotActionFlag::Halt);
    if v.current_order().is_type(OrderType::OT_GOTO_DEPOT) {
        let halt_in_depot = v
            .current_order()
            .get_depot_action_type()
            .test(OrderDepotActionFlag::Halt);
        if command.test(DepotCommandFlag::Service) == halt_in_depot {
            /* We called with a different DEPOT_SERVICE setting.
             * Now we change the setting to apply the new one and let the vehicle head for the same depot.
             * Note: the if is (true for requesting service == true for ordered to stop in depot)          */
            if flags.test(DoCommandFlag::Execute) {
                let order = crate::orders::current_order(v);
                order.set_depot_order_type(OrderDepotTypeFlags::EMPTY);
                order.set_depot_action_type(if halt_in_depot {
                    OrderDepotActionFlags::EMPTY
                } else {
                    halt
                });
                set_start_stop_dirty(v);
            }
            return cost.zero();
        }

        if command.test(DepotCommandFlag::DontCancel) {
            return crate::command_func::cmd_error(cost); // Requested no cancellation of depot orders
        }
        if flags.test(DoCommandFlag::Execute) {
            /* If the orders to 'goto depot' are in the orders list (forced servicing),
             * then skip to the next order; effectively cancelling this forced service */
            if v.current_order()
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::PartOfOrders)
            {
                crate::orders::increment_real_order_index(v, vs.orders());
            }

            if crate::vehicle_base::is_ground_vehicle(v.r#type()) {
                crate::orders::assign_suppress_implicit_orders(v, true);
            }

            crate::orders::make_dummy(v);
            set_start_stop_dirty(v);
        }
        return cost.zero();
    }

    let closest_depot = crate::vehicle_base::find_closest_depot(v, s);
    if !closest_depot.found {
        return cost.error(no_depot(v.r#type()));
    }

    if flags.test(DoCommandFlag::Execute) {
        if v.current_order().is_type(OrderType::OT_LOADING) {
            visits::leave_station(v, vs.visits());
        }

        if crate::vehicle_base::is_ground_vehicle(v.r#type())
            && crate::orders::num_manual_orders(crate::orders::order_list(v)).base() > 0
        {
            crate::orders::assign_suppress_implicit_orders(v, true);
        }

        crate::vehicle_base::set_dest_tile(v, closest_depot.location);
        crate::orders::current_order(v).make_go_to_depot(
            DestinationID::from_base(closest_depot.destination.to_depot_id().base()),
            OrderDepotTypeFlags::EMPTY,
            OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate),
            OrderDepotActionFlags::EMPTY,
            CargoType::CARGO_NO_REFIT,
        );
        if !command.test(DepotCommandFlag::Service) {
            crate::orders::current_order(v).set_depot_action_type(halt);
        }
        set_start_stop_dirty(v);

        /* If there is no depot in front and the train is not already reversing, reverse automatically (trains only) */
        if v.r#type() == VehicleType::VEH_TRAIN
            && (closest_depot.reverse
                ^ crate::train::Handle::from_vehicle(v)
                    .flags()
                    .test(crate::train::VehicleRailFlag::Reversing))
        {
            crate::orders::reverse_train_direction(v, vs.orders());
        }

        if v.r#type() == VehicleType::VEH_AIRCRAFT {
            let a = aircraft::Vehicle::of(v);
            if a.state() == crate::airport::AirportMovementStates::FLYING.to_underlying()
                && closest_depot.destination != a.targetairport()
            {
                /* The aircraft is now heading for a different hangar than the next in the orders */
                aircraft::aircraft_next_airport_pos_and_order(s.aircraft(), a);
            }
        }
    }

    cost.zero();
}

/// `SendToDepot`'s `no_depot[type]`: why a vehicle of the type found no depot.
fn no_depot(kind: VehicleType) -> StringID {
    const NO_DEPOT: [StringID; 4] = [
        STR_ERROR_UNABLE_TO_FIND_ROUTE_TO,
        STR_ERROR_UNABLE_TO_FIND_LOCAL_DEPOT,
        STR_ERROR_UNABLE_TO_FIND_LOCAL_DEPOT,
        STR_ERROR_CAN_T_SEND_AIRCRAFT_TO_HANGAR,
    ];
    NO_DEPOT[usize::from(kind.to_underlying())]
}

/// `_economy_vehicles_yearly`: warn about the vehicles that lose money and start each vehicle's
/// new year of profit.
pub(crate) fn economy_vehicles_yearly(vs: &VehicleServices) {
    let maintenance = maintenance::Services::of(vs);
    let shared = maintenance.shared();
    for v in crate::vehicle_base::vehicles(shared) {
        if v.is_primary_vehicle() {
            /* show warning if vehicle is not generating enough income last 2 years (corresponds to a red icon in the vehicle list) */
            let profit = v.get_display_profit_this_year();
            if v.economy_age() >= VEHICLE_PROFIT_MIN_AGE && profit < 0 {
                if shared.settings().vehicle_income_warn() && owner_is_local_company(v, shared) {
                    let str = if crate::timer_game_economy::using_wallclock_units(
                        maintenance.clock(),
                        false,
                    ) {
                        STR_NEWS_VEHICLE_UNPROFITABLE_PERIOD
                    } else {
                        STR_NEWS_VEHICLE_UNPROFITABLE_YEAR
                    };
                    add_vehicle_advice_news_item(
                        AdviceType::VehicleUnprofitable,
                        &get_encoded_string(
                            str,
                            &[
                                Integer(u64::from(v.index().base())),
                                Integer(profit.cast_unsigned()),
                            ],
                        ),
                        v.index(),
                    );
                }
                crate::ai::new_event(v.owner(), &ScriptEvent::vehicle_unprofitable(v.index()));
            }

            v.set_profit_last_year(v.profit_this_year());
            v.set_profit_this_year(0);
            set_window_dirty(
                WindowClass::WC_VEHICLE_DETAILS,
                WindowNumber::from(v.index()),
            );
        }
    }
    crate::fleet::update_profits(maintenance.group());
    set_window_classes_dirty(WindowClass::WC_TRAINS_LIST);
    set_window_classes_dirty(WindowClass::WC_SHIPS_LIST);
    set_window_classes_dirty(WindowClass::WC_ROADVEH_LIST);
    set_window_classes_dirty(WindowClass::WC_AIRCRAFT_LIST);
}

#[cfg(test)]
pub(crate) mod tests;
