/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Common vehicle transactions. Vehicle shells and stack costs stay native;
//! Rust owns policy and transaction scratch. All accesses end before callbacks.
#![allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]
pub(crate) mod articulated;
pub(crate) mod build;
pub(crate) mod clone;
mod clone_name;
pub(crate) mod construct;
pub(crate) mod mass;
pub(crate) mod rail;
pub(crate) mod refit;
use crate::aircraft::AirVehicleFlags;
use crate::airport::AirportMovementStates;
use crate::bitmath_func::has_bit;
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::company_service_interval;
use crate::company_type::CompanyID;
use crate::economy_type::ExpensesType;
use crate::endian_buffer::command_args;
use crate::fleet::GroupServices;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::group_type::GroupID;
use crate::network_type::ClientID;
use crate::newgrf_text_type::GRFStringID;
use crate::order_func::get_service_interval_clamped;
use crate::order_type::{OrderDepotActionFlag, OrderType};
use crate::services::Cost;
use crate::services::{ByteSpan, CommandCost, CommandCostServices, CommandServices, Services};
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_AIRCRAFT_IS_IN_FLIGHT, STR_ERROR_INCOMPATIBLE_RAIL_TYPES,
    STR_ERROR_NAME_MUST_BE_UNIQUE, STR_ERROR_TRAIN_MUST_BE_STOPPED_INSIDE_DEPOT,
    STR_ERROR_TRAIN_START_NO_POWER, STR_ERROR_VEHICLE_IS_DESTROYED, STR_NULL,
};
use crate::tile_type::TileIndex;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehState;
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::VehicleID;
use crate::vehicle_type::VehicleType;
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::widgets::vehicle_widget::VehicleViewWidgets;
use crate::window_func::{
    invalidate_window_classes_data, invalidate_window_data, set_window_classes_dirty,
    set_window_dirty, set_window_widget_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::service_table! {
    fn abi_service_table;
    "OpenTTDVehicleTransactionServices" ["vehicle_transaction"] => pub struct TransactionServices {
        pub commands: &'static CommandServices = &crate::test_tables::COMMANDS,
        pub cost: &'static CommandCostServices = &crate::test_tables::COMMAND_COSTS,
        pub groups: &'static GroupServices = &crate::test_tables::FLEET_GROUPS,
        pub max_name: usize,
        pub shared: &'static Services = &crate::test_tables::SHARED,
    }
}

/// `IsUniqueVehicleName`: test if a name is unique among vehicle names.
///
/// # Safety
/// The tables and the readable name span live for this synchronous call.
pub(crate) unsafe fn unique_name(s: &TransactionServices, name: ByteSpan) -> bool {
    for v in crate::vehicle_base::vehicles(s.shared) {
        let current = v.name();
        if current.size != 0 && current.same_bytes(name) {
            return false;
        }
    }
    true
}
/// `Vehicle::GetIfValid`, `IsPrimaryVehicle` and `CheckOwnership(v->owner)`:
/// resolve once, preserving the original primary check before ownership.
unsafe fn owned_primary(
    s: &TransactionServices,
    cost: *mut CommandCost,
    id: VehicleID,
) -> Option<(VehicleRef, CompanyID)> {
    let Some(handle) = crate::orders::vehicle_get_if_valid(id, s.groups.vehicles.orders()) else {
        crate::command_func::cmd_error(crate::services::Cost(cost, s.cost));
        return None;
    };
    if !handle.is_primary_vehicle() {
        crate::command_func::cmd_error(crate::services::Cost(cost, s.cost));
        return None;
    }
    let owner = handle.owner();
    unsafe { s.commands.ownership(cost, owner, TileIndex::from_base(0)) };
    if !(s.cost.success)(cost) {
        return None;
    }
    Some((handle, owner))
}
/// `CmdRenameVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRenameVehicle<T = ByteSpan> {
    /// Vehicle ID to name.
    pub(crate) veh_id: VehicleID,
    /// The new name or an empty string when resetting to the default.
    pub(crate) text: T,
}

command_args!(CMD_RENAME_VEHICLE: for<'a> CmdRenameVehicle<&'a [u8]> { veh_id, text });

impl PostedCommand for CmdRenameVehicle<&[u8]> {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let cmd = CmdRenameVehicle {
            veh_id: self.veh_id,
            text: ByteSpan::of(self.text),
        };
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe { cmd_rename_vehicle(crate::command_post::vehicles().base, out.0, flags, cmd) };
    }
}

/// `CmdRenameVehicle`: give a custom name to your vehicle.
///
/// # Safety
/// Tables, caller-owned native cost and readable text remain live. No mutable
/// native name view or Rust owner borrow survives a service call.
pub(crate) unsafe fn cmd_rename_vehicle(
    s: &TransactionServices,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdRenameVehicle,
) {
    let Some((v, _)) = (unsafe { owned_primary(s, cost, cmd.veh_id) }) else {
        return;
    };
    let text = cmd.text;
    let reset = text.size == 0;
    if !reset {
        if (s.shared.utf8_length)(text.data, text.size) >= s.max_name {
            return crate::command_func::cmd_error(crate::services::Cost(cost, s.cost));
        }
        if !flags.test(DoCommandFlag::AutoReplace) && !unsafe { unique_name(s, text) } {
            return (s.cost.error)(cost, STR_ERROR_NAME_MUST_BE_UNIQUE.base());
        }
    }
    if flags.test(DoCommandFlag::Execute) {
        v.set_name(if reset { ByteSpan::EMPTY } else { text });
        invalidate_window_classes_data(get_window_class_for_vehicle_type(v.r#type()), 1, false);
        mark_whole_screen_dirty();
    }
    (s.cost.zero)(cost);
}
/// # Safety
/// As `cmd_rename_vehicle`. Panics abort.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_rename(
    s: &TransactionServices,
    cost: *mut CommandCost,
    flags: u16,
    id: u32,
    text: ByteSpan,
) {
    unsafe {
        cmd_rename_vehicle(
            s,
            cost,
            DoCommandFlags::from_base(flags),
            CmdRenameVehicle {
                veh_id: VehicleID::from_base(id),
                text,
            },
        );
    }
}
/// `CmdChangeServiceInt`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeServiceInt {
    /// Vehicle ID that is being service-interval-changed.
    pub(crate) veh_id: VehicleID,
    /// New service interval.
    pub(crate) serv_int: u16,
    /// Service interval is custom flag.
    pub(crate) is_custom: bool,
    /// Service interval is percentage flag.
    pub(crate) is_percent: bool,
}

command_args!(CMD_CHANGE_SERVICE_INT: CmdChangeServiceInt {
    veh_id, serv_int, is_custom, is_percent,
});

impl PostedCommand for CmdChangeServiceInt {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe {
            cmd_change_service_int(crate::command_post::vehicles().base, out.0, flags, *self);
        };
    }
}

/// `CmdChangeServiceInt`: change the service interval of a vehicle.
///
/// # Safety
/// Immutable tables, native cost and resolved vehicle remain live for this call.
/// Setter and presentation leaves may reenter; no owner borrow spans them.
pub(crate) unsafe fn cmd_change_service_int(
    s: &TransactionServices,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdChangeServiceInt,
) {
    let CmdChangeServiceInt {
        veh_id,
        mut serv_int,
        is_custom,
        mut is_percent,
    } = cmd;
    let Some((handle, owner)) = (unsafe { owned_primary(s, cost, veh_id) }) else {
        return;
    };
    // The original resolves the company once, after ownership succeeds.
    let company = s.owner_company(owner);
    if !is_custom {
        is_percent = TransactionServices::interval_is_percent_of(company);
    }
    if is_custom {
        if serv_int != get_service_interval_clamped(i32::from(serv_int), is_percent) {
            return crate::command_func::cmd_error(crate::services::Cost(cost, s.cost));
        }
    } else {
        serv_int = company_service_interval(Some(company), handle.r#type()) as u16;
    }
    if flags.test(DoCommandFlag::Execute) {
        handle.set_service_interval(serv_int);
        handle.set_service_interval_is_custom(is_custom);
        handle.set_service_interval_is_percent(is_percent);
        set_window_dirty(WindowClass::WC_VEHICLE_DETAILS, WindowNumber::from(veh_id));
    }
    (s.cost.zero)(cost);
}
/// # Safety
/// As `cmd_change_service_int`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_service_interval(
    s: &TransactionServices,
    cost: *mut CommandCost,
    flags: u16,
    id: u32,
    interval: u16,
    custom: bool,
    percent: bool,
) {
    unsafe {
        cmd_change_service_int(
            s,
            cost,
            DoCommandFlags::from_base(flags),
            CmdChangeServiceInt {
                veh_id: VehicleID::from_base(id),
                serv_int: interval,
                is_custom: custom,
                is_percent: percent,
            },
        );
    }
}

#[repr(C)]
pub struct SelectionServices {
    pub groups: &'static GroupServices,
    pub transactions: &'static crate::fleet::transactions::Services,
    pub vehicles: &'static crate::vehicle::VehicleServices,
    /// The shared table, whose map descriptor the depot tile walk hashes with.
    pub shared: &'static Services,
    pub list_clear: extern "C" fn(*mut ()),
    pub list_push: extern "C" fn(*mut (), VehicleRef),
}

/// `GetVehicleSet`: calculates the set of vehicles that will be affected by a
/// given selection, emitting each vehicle's index.
fn vehicle_set(v: VehicleRef, mut num_vehicles: u8, mut emit: impl FnMut(VehicleID)) {
    if v.r#type() != VehicleType::VEH_TRAIN {
        return;
    }
    /* Only include whole vehicles, so start with the first articulated part */
    let mut v = Some(v.first_engine_part());
    /* Include num_vehicles vehicles, not counting articulated parts */
    while let Some(mut u) = v {
        if num_vehicles == 0 {
            break;
        }
        loop {
            /* Include current vehicle in the selection. */
            emit(u.index());
            /* If the vehicle is multiheaded, add the other part too. */
            if crate::ground_vehicle::is_multiheaded(u.subtype()) {
                let other = u
                    .other_multiheaded_part()
                    .unwrap_or_else(|| crate::services_assert::not_reached());
                emit(other.index());
            }
            v = u.next();
            match v {
                Some(next) if next.is_articulated_part() => u = next,
                _ => break,
            }
        }
        num_vehicles -= 1;
    }
}
/// # Safety
/// A live vehicle and native selection set, with a synchronous include callback.
/// The callback may allocate the native set but cannot mutate vehicles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_selection_set(
    v: VehicleRef,
    count: u8,
    set: *mut (),
    include: extern "C" fn(*mut (), u32),
) {
    vehicle_set(v, count, |id| {
        include(set, id.base());
    });
}

/// `BuildDepotVehicleList`'s selection: each vehicle of `vehicle_type` in the
/// depot at `tile`, emitted with whether it belongs to the wagon list.
unsafe fn depot_list<F: FnMut(VehicleRef, bool)>(
    s: &SelectionServices,
    vehicle_type: VehicleType,
    tile: TileIndex,
    wagons: bool,
    individual_wagons: bool,
    mut emit: F,
) {
    struct Visit<F> {
        vehicle_type: VehicleType,
        wagons: bool,
        individual_wagons: bool,
        emit: F,
    }
    unsafe extern "C" fn visit<F: FnMut(VehicleRef, bool)>(
        ctx: *mut std::ffi::c_void,
        handle: crate::vehicle::VehicleRef,
    ) {
        // Callback runs synchronously; emit mutates only caller-local selection.
        let c = unsafe { &mut *ctx.cast::<Visit<F>>() };
        if handle.r#type() != c.vehicle_type || !crate::vehicle_base::is_in_depot(handle) {
            return;
        }
        if c.vehicle_type == VehicleType::VEH_TRAIN {
            if handle.is_articulated_part()
                || crate::ground_vehicle::is_rear_dualheaded(handle.subtype())
            {
                return;
            }
            let free_wagon = |w: VehicleRef| crate::ground_vehicle::is_free_wagon(w.subtype());
            if c.wagons && free_wagon(handle.first()) {
                if c.individual_wagons || free_wagon(handle) {
                    (c.emit)(handle, true);
                }
                return;
            }
        }
        if handle.is_primary_vehicle() {
            (c.emit)(handle, false);
        }
    }
    let mut ctx = Visit {
        vehicle_type,
        wagons,
        individual_wagons,
        emit: &mut emit,
    };
    unsafe {
        crate::vehicle_func::vehicles_on_tile(s.shared.map(), tile, |v| {
            visit::<&mut F>(std::ptr::from_mut(&mut ctx).cast(), v);
        });
    };
}
/// `BuildDepotVehicleList`: generate a list of vehicles inside a depot.
///
/// # Safety
/// Native engine/wagon vectors remain live; they may alias exactly as in the
/// original depot-sale path. Presentation vectors own their native allocations.
unsafe fn build_depot_vehicle_list(
    s: &SelectionServices,
    vehicle_type: VehicleType,
    tile: TileIndex,
    engines: *mut (),
    wagons: *mut (),
    individual_wagons: bool,
) {
    (s.list_clear)(engines);
    if !wagons.is_null() && engines != wagons {
        (s.list_clear)(wagons);
    }
    unsafe {
        depot_list(
            s,
            vehicle_type,
            tile,
            !wagons.is_null(),
            individual_wagons,
            |v, wagon| {
                (s.list_push)(if wagon { wagons } else { engines }, v);
            },
        );
    };
}
/// # Safety
/// As `build_depot_vehicle_list`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_depot_list(
    s: &SelectionServices,
    kind: u8,
    tile: u32,
    engines: *mut (),
    wagons: *mut (),
    individual: bool,
) {
    unsafe {
        build_depot_vehicle_list(
            s,
            VehicleType::from_underlying(kind),
            TileIndex::from_base(tile),
            engines,
            wagons,
            individual,
        );
    }
}

/// `GenerateVehicleSortList`'s selection, after its `list->clear()`: each vehicle of the list
/// `vli` describes, in the original order; whether the identifier was valid.
pub(crate) fn generate_list<F: FnMut(VehicleRef)>(
    s: &SelectionServices,
    vli: VehicleListIdentifier,
    mut emit: F,
) -> bool {
    let vehicles = || crate::vehicle_base::vehicles(s.shared);

    match vli.r#type {
        VehicleListType::VL_STATION_LIST => {
            crate::vehiclelist_func::find_vehicles_with_order(
                s.vehicles.orders(),
                |v| v.r#type() == vli.vtype,
                |order: crate::orders::OrderView<'_>| {
                    (order.is_type(OrderType::OT_GOTO_STATION)
                        || order.is_type(OrderType::OT_GOTO_WAYPOINT)
                        || order.is_type(OrderType::OT_IMPLICIT))
                        && order.get_destination() == vli.to_station_id()
                },
                &mut emit,
            );
        }

        VehicleListType::VL_SHARED_ORDERS => {
            /* Add all vehicles from this vehicle's shared order list */
            let orders = s.vehicles.orders();
            let v = crate::orders::vehicle_get_if_valid(vli.to_vehicle_id(), orders);
            let Some(v) = v.filter(|v| v.r#type() == vli.vtype && v.is_primary_vehicle()) else {
                return false;
            };

            let mut v = Some(v);
            while let Some(u) = v {
                emit(u);
                v = crate::orders::next_shared(u);
            }
        }

        VehicleListType::VL_GROUP_LIST if vli.to_group_id() != GroupID::ALL_GROUP => {
            for v in vehicles() {
                if v.r#type() == vli.vtype
                    && v.is_primary_vehicle()
                    && v.owner() == vli.company
                    && crate::fleet::group_is_in_group(v.group_id(), vli.to_group_id())
                {
                    emit(v);
                }
            }
        }

        VehicleListType::VL_GROUP_LIST | VehicleListType::VL_STANDARD => {
            for v in vehicles() {
                if v.r#type() == vli.vtype && v.owner() == vli.company && v.is_primary_vehicle() {
                    emit(v);
                }
            }
        }

        VehicleListType::VL_DEPOT_LIST => {
            crate::vehiclelist_func::find_vehicles_with_order(
                s.vehicles.orders(),
                |v| v.r#type() == vli.vtype,
                |order: crate::orders::OrderView<'_>| {
                    order.is_type(OrderType::OT_GOTO_DEPOT)
                        && !order
                            .get_depot_action_type()
                            .test(OrderDepotActionFlag::NearestDepot)
                        && order.get_destination() == vli.to_destination_id()
                },
                &mut emit,
            );
        }

        _ => return false,
    }

    true
}
/// `GenerateVehicleSortList`: generate a list of vehicles based on window type.
///
/// # Safety
/// The native presentation list is live and remains valid across append leaves.
unsafe fn generate_vehicle_sort_list(
    s: &SelectionServices,
    list: *mut (),
    vli: &VehicleListIdentifier,
) -> bool {
    (s.list_clear)(list);
    generate_list(s, *vli, |v| {
        (s.list_push)(list, v);
    })
}
/// # Safety
/// As `generate_vehicle_sort_list`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_generate_list_abi(
    s: &SelectionServices,
    list: *mut (),
    kind: u8,
    vehicle_type: u8,
    company: u8,
    index: u32,
) -> u8 {
    u8::from(unsafe {
        generate_vehicle_sort_list(
            s,
            list,
            &VehicleListIdentifier {
                r#type: VehicleListType::from_underlying(kind),
                vtype: VehicleType::from_underlying(vehicle_type),
                company: CompanyID::from_base(company),
                index,
            },
        )
    })
}

#[repr(C)]
pub struct CommonServices {
    pub base: &'static TransactionServices,
    pub transactions: &'static crate::fleet::transactions::Services,
    pub vehicles: &'static crate::vehicle::VehicleServices,
    pub orders: &'static crate::orders::Leaves,
}
/// `CmdSellVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSellVehicle {
    /// Vehicle ID being sold.
    pub(crate) v_id: VehicleID,
    /// Sell the vehicle and all vehicles following it in the chain.
    pub(crate) sell_chain: bool,
    /// Make a backup of the vehicle's order (if an engine).
    pub(crate) backup_order: bool,
    /// User.
    pub(crate) client_id: ClientID,
}

command_args!(CMD_SELL_VEHICLE: CmdSellVehicle {
    v_id, sell_chain, backup_order, client_id,
}, location);

impl PostedCommand for CmdSellVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe { cmd_sell_vehicle(crate::command_post::vehicles(), out.0, flags, *self) };
    }
}

/// `CmdSellVehicle`: sell a vehicle.
///
/// # Safety
/// Immutable service tables and native stack cost remain live; shell ownership
/// follows the original command preconditions. No borrow survives deletion/reentry.
pub(crate) unsafe fn cmd_sell_vehicle(
    s: &CommonServices,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdSellVehicle,
) {
    let CmdSellVehicle {
        v_id,
        sell_chain,
        backup_order,
        client_id,
    } = cmd;
    let b = s.base;
    let Some(v) = crate::orders::vehicle_get_if_valid(v_id, b.groups.vehicles.orders()) else {
        return crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
    };
    let front = v.first();
    unsafe {
        b.commands
            .ownership(cost, front.owner(), TileIndex::from_base(0));
    }
    if !(b.cost.success)(cost) {
        return;
    }
    if front.vehstatus().test(VehState::Crashed) {
        return (b.cost.error)(cost, STR_ERROR_VEHICLE_IS_DESTROYED.base());
    }
    // The build root is late-bound through the fleet table, as autoreplace does.
    let root = (s.transactions.build)();
    if !crate::vehicle_base::is_stopped_in_depot(front, root.refit.train.physics) {
        return (b.cost.error)(
            cost,
            STR_ERROR_TRAIN_MUST_BE_STOPPED_INSIDE_DEPOT.base()
                + u32::from(front.r#type().to_underlying()),
        );
    }
    if v.r#type() == VehicleType::VEH_TRAIN {
        unsafe {
            rail::cmd_sell_rail_wagon(
                root,
                cost,
                flags,
                rail::CmdSellRailWagon {
                    t: v,
                    sell_chain,
                    backup_order,
                    user: client_id,
                },
            );
        };
        return;
    }
    (b.cost.expense_money)(
        cost,
        ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(),
        front.value().saturating_neg(),
    );
    if flags.test(DoCommandFlag::Execute) {
        if front.is_primary_vehicle() && backup_order {
            crate::orders::order_backup_backup(front, client_id.to_underlying(), s.orders);
        }
        crate::vehicle::lifecycle::delete_vehicle(front, s.vehicles);
    }
}
/// `CmdStartStopVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdStartStopVehicle {
    /// Vehicle to start/stop.
    pub(crate) veh_id: VehicleID,
    /// Shall the start/stop newgrf callback be evaluated (only valid with
    /// `DoCommandFlag::AutoReplace` for network safety).
    pub(crate) evaluate_startstop_cb: bool,
}

command_args!(CMD_START_STOP_VEHICLE: CmdStartStopVehicle {
    veh_id, evaluate_startstop_cb,
}, location);

impl PostedCommand for CmdStartStopVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe { cmd_start_stop_vehicle(crate::command_post::vehicles(), out.0, flags, *self) };
    }
}

/// `CmdStartStopVehicle`: start/stop a vehicle.
///
/// # Safety
/// Immutable service tables and stack cost remain live for this synchronous entry.
/// Register 100 follows the original successful `NewGRF` callback preconditions.
#[allow(clippy::too_many_lines)] // The complete CmdStartStopVehicle body.
pub(crate) unsafe fn cmd_start_stop_vehicle(
    s: &CommonServices,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdStartStopVehicle,
) {
    let CmdStartStopVehicle {
        veh_id,
        mut evaluate_startstop_cb,
    } = cmd;
    /* Disable the effect of evaluate_startstop_cb, when DoCommandFlag::AutoReplace is not set */
    if !flags.test(DoCommandFlag::AutoReplace) {
        evaluate_startstop_cb = true;
    }
    let b = s.base;
    let Some((handle, _)) = (unsafe { owned_primary(b, cost, veh_id) }) else {
        return;
    };
    let status = (handle).vehstatus();
    if status.test(VehState::Crashed) {
        return (b.cost.error)(cost, STR_ERROR_VEHICLE_IS_DESTROYED.base());
    }
    match handle.r#type() {
        VehicleType::VEH_TRAIN => {
            if status.test(VehState::Stopped) && handle.gcache().cached_power() == 0 {
                return (b.cost.error)(cost, STR_ERROR_TRAIN_START_NO_POWER.base());
            }
        }
        VehicleType::VEH_ROAD | VehicleType::VEH_SHIP => (),
        VehicleType::VEH_AIRCRAFT => {
            /* cannot stop airplane when in flight, or when taking off / landing */
            // `Aircraft::From(v)`'s type assertion comes before either condition.
            native_assert!(handle.r#type() == VehicleType::VEH_AIRCRAFT);
            let a = crate::aircraft::Vehicle::of(handle);
            let state = a.state();
            if (AirportMovementStates::STARTTAKEOFF.to_underlying()
                ..AirportMovementStates::TERM7.to_underlying())
                .contains(&state)
                || has_bit(
                    a.flags(),
                    AirVehicleFlags::VAF_HELI_DIRECT_DESCENT.to_underlying(),
                )
            {
                return (b.cost.error)(cost, STR_ERROR_AIRCRAFT_IS_IN_FLIGHT.base());
            }
        }
        _ => return crate::command_func::cmd_error(crate::services::Cost(cost, b.cost)),
    }
    if evaluate_startstop_cb {
        /* Check if this vehicle can be started/stopped. Failure means 'allow'. */
        let mut register100 = std::mem::MaybeUninit::<i32>::uninit();
        let callback = crate::newgrf_vehicle::get_vehicle_callback(
            s.vehicles.newgrf(),
            crate::newgrf_callbacks::CallbackID::CBID_VEHICLE_START_STOP_CHECK,
            0,
            0,
            handle.engine_type(),
            Some(handle),
            crate::newgrf_spritegroup::RegisterSpan::from(core::slice::from_mut(&mut register100)),
        );
        let mut error = STR_NULL;
        if callback != crate::newgrf_callbacks::CALLBACK_FAILED {
            if s.engine_grf_version(handle) < 8 {
                /* 8 bit result 0xFF means 'allow' */
                if callback < 0x400 && callback & 0xff != 0xff {
                    error = s.grf_text(
                        handle,
                        GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback),
                    );
                }
            } else if callback < 0x400 {
                error = s.grf_text(
                    handle,
                    GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback),
                );
            } else {
                match callback {
                    0x400 => (), // allow
                    0x40f => {
                        // The original reads register 100 only for this result.
                        error = s.grf_text(
                            handle,
                            GRFStringID::from_base(unsafe { register100.assume_init() } as u32),
                        );
                    }
                    _ => error = STR_ERROR_INCOMPATIBLE_RAIL_TYPES, // unknown reason -> disallow
                }
            }
        }
        if error != STR_NULL {
            return (b.cost.error)(cost, error.base());
        }
    }
    if flags.test(DoCommandFlag::Execute) {
        if crate::vehicle_base::is_stopped_in_depot(
            handle,
            (s.transactions.build)().refit.train.physics,
        ) && !flags.test(DoCommandFlag::AutoReplace)
        {
            crate::news_func::delete_vehicle_news(
                veh_id,
                crate::news_type::AdviceType::VehicleWaiting,
            );
        }
        // The stopped bit is read again here, after the news and callback above.
        handle.set_vehstatus(handle.vehstatus().flip(VehState::Stopped));
        if handle.r#type() != VehicleType::VEH_TRAIN {
            (handle).set_cur_speed(0); // trains can stop 'slowly'
        }
        /* Unbunching data is no longer valid. */
        crate::orders::reset_depot_unbunching(handle);
        crate::vehicle_base::mark_dirty(handle, s.vehicles.scheduler());
        set_window_widget_dirty(
            WindowClass::WC_VEHICLE_VIEW,
            WindowNumber::from(veh_id),
            VehicleViewWidgets::WID_VV_START_STOP.to_underlying(),
        );
        set_window_dirty(
            WindowClass::WC_VEHICLE_DEPOT,
            WindowNumber::from(handle.tile()),
        );
        set_window_classes_dirty(get_window_class_for_vehicle_type(handle.r#type()));
        invalidate_window_data(
            WindowClass::WC_VEHICLE_VIEW,
            WindowNumber::from(veh_id),
            0,
            false,
        );
    }
    (b.cost.zero)(cost);
}
/// # Safety
/// As `cmd_sell_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_sell(
    s: &CommonServices,
    cost: *mut CommandCost,
    flags: u16,
    id: u32,
    chain: bool,
    backup: bool,
    client: u32,
) {
    unsafe {
        cmd_sell_vehicle(
            s,
            cost,
            DoCommandFlags::from_base(flags),
            CmdSellVehicle {
                v_id: VehicleID::from_base(id),
                sell_chain: chain,
                backup_order: backup,
                client_id: ClientID::from_underlying(client),
            },
        );
    }
}
/// # Safety
/// As `cmd_start_stop_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_startstop(
    s: &CommonServices,
    cost: *mut CommandCost,
    flags: u16,
    id: u32,
    evaluate: bool,
) {
    unsafe {
        cmd_start_stop_vehicle(
            s,
            cost,
            DoCommandFlags::from_base(flags),
            CmdStartStopVehicle {
                veh_id: VehicleID::from_base(id),
                evaluate_startstop_cb: evaluate,
            },
        );
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleCommonServices" ["probe"] => CommonServices {
        base, transactions, vehicles, orders,
    };
    "OpenTTDVehicleSelectionServices" ["probe"] => SelectionServices {
        groups, transactions, vehicles, shared, list_clear, list_push,
    };
}

impl CommonServices {
    /// `v->GetGRF()->grf_version`, which its callers dereference untested after the
    /// vehicle's `NewGRF` answered a callback.
    #[allow(unsafe_code)] // The file's liveness contract.
    fn engine_grf_version(&self, v: crate::vehicle::VehicleRef) -> u8 {
        // SAFETY: The engine's file is live: the loader rebuilds the engines before it
        // frees their files.
        unsafe {
            crate::newgrf::GRFFileRef::of(
                self.base.shared,
                v.get_engine(self.vehicles).grf_prop().grffile(),
            )
        }
        .grf_version()
    }
    /// `GetGRFStringID(v->GetGRFID(), string)`.
    fn grf_text(&self, v: VehicleRef, string: GRFStringID) -> StringID {
        let grfid = crate::engine_capabilities::get_grfid(
            self.vehicles.newgrf().capabilities,
            v.get_engine(self.vehicles),
        );
        crate::newgrf_text::get_grf_string_id(grfid, string)
    }
}

impl TransactionServices {
    /// The company table.
    fn company_table(&self) -> &crate::company::Services {
        // SAFETY: The command table names the process-lifetime company table.
        unsafe { &*(self.commands.company)() }
    }
    /// `Company::Get(owner)`.
    pub(crate) fn owner_company(&self, owner: CompanyID) -> crate::company::CompanyRef {
        crate::company::CompanyRef::get(self.company_table(), owner)
    }
    /// `company->settings.vehicle.servint_ispercent` of a resolved company.
    #[expect(unsafe_code, reason = "a field-sized load of the live company record")]
    pub(crate) fn interval_is_percent_of(company: crate::company::CompanyRef) -> bool {
        crate::raw_field::read_field!(company.vehicle_defaults(), servint_ispercent)
    }
    /// `Company::Get(owner)->settings.vehicle.servint_ispercent`.
    pub(crate) fn interval_is_percent(&self, owner: CompanyID) -> bool {
        Self::interval_is_percent_of(self.owner_company(owner))
    }
    /// `GetServiceIntervalForType`'s default: the owner's service interval for
    /// vehicles of `kind`.
    pub(crate) fn interval_default(&self, owner: CompanyID, kind: VehicleType) -> i32 {
        company_service_interval(Some(self.owner_company(owner)), kind)
    }
}
