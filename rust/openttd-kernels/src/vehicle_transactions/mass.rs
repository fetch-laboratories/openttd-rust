/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Depot and list command dispatch with retained, transaction-local selection.
use super::{CommonServices, SelectionServices, depot_list, generate_list};
use crate::command::PostedCommand;
use crate::command::with_costs;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::economy_type::ExpensesType;
use crate::endian_buffer::command_args;
use crate::network_type::ClientID;
use crate::services::{CommandCost, Cost};
use crate::tile_type::TileIndex;
use crate::vehicle_type::{DepotCommandFlag, DepotCommandFlags, VehicleID, VehicleType};
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};

/// The native `VehicleListIdentifier`, with the native `Valid()` result the
/// typed identifier recomputes.
#[repr(C)]
pub struct ListId {
    pub kind: u8,
    pub vehicle_type: u8,
    pub company: u8,
    pub index: u32,
    pub valid: bool,
}
#[repr(C)]
pub struct Services {
    pub common: &'static CommonServices,
    pub selection: &'static SelectionServices,
}
impl ListId {
    /// The typed identifier.
    fn identifier(&self) -> VehicleListIdentifier {
        VehicleListIdentifier {
            r#type: VehicleListType::from_underlying(self.kind),
            vtype: VehicleType::from_underlying(self.vehicle_type),
            company: CompanyID::from_base(self.company),
            index: self.index,
        }
    }
}
/// The command's local `VehicleList`.
struct List(Vec<crate::vehicle::VehicleRef>);
/// `GenerateVehicleSortList` into the transaction-local list.
unsafe fn generate(s: &Services, list: &mut List, vli: VehicleListIdentifier) -> bool {
    generate_list(s.selection, vli, |v| list.0.push(v))
}
/// `IsDepotTile(tile) && IsTileOwner(tile, _current_company)`.
fn depot(s: &Services, tile: TileIndex) -> bool {
    let world = crate::map_func::World::new(s.common.base.shared);
    world.is_depot_tile(tile) && world.is_tile_owner(tile, current_company())
}
/// `Command<CMD_START_STOP_VEHICLE>::Do(flags, v->index, false)`.
unsafe fn nested_start(s: &Services, cost: *mut CommandCost, flags: DoCommandFlags, id: VehicleID) {
    let b = s.common.base;
    crate::command::command_do(
        b.commands,
        Cost(cost, b.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |flags| unsafe {
            super::cmd_start_stop_vehicle(
                s.common,
                cost,
                flags,
                super::CmdStartStopVehicle {
                    veh_id: id,
                    evaluate_startstop_cb: false,
                },
            );
        },
    );
}
/// `Command<CMD_SELL_VEHICLE>::Do(flags, v->index, true, false, INVALID_CLIENT_ID)`.
unsafe fn nested_sell(s: &Services, cost: *mut CommandCost, flags: DoCommandFlags, id: VehicleID) {
    let b = s.common.base;
    crate::command::command_do(
        b.commands,
        Cost(cost, b.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |flags| unsafe {
            super::cmd_sell_vehicle(
                s.common,
                cost,
                flags,
                super::CmdSellVehicle {
                    v_id: id,
                    sell_chain: true,
                    backup_order: false,
                    client_id: ClientID::INVALID_CLIENT_ID,
                },
            );
        },
    );
}
/// `CmdMassStartStopVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdMassStartStopVehicle {
    /// Tile of the depot where the vehicles are started/stopped (only used for depots).
    pub(crate) tile: TileIndex,
    /// Set = start vehicles, unset = stop vehicles.
    pub(crate) do_start: bool,
    /// If set, then it's a vehicle list window, not a depot and Tile is ignored in this case.
    pub(crate) vehicle_list_window: bool,
    /// `VehicleListIdentifier`.
    pub(crate) vli: VehicleListIdentifier,
}

command_args!(CMD_MASS_START_STOP: CmdMassStartStopVehicle {
    tile, do_start, vehicle_list_window, vli,
});
impl PostedCommand for CmdMassStartStopVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        with_costs(out.1, |[item]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_mass_start_stop_vehicle(
                    crate::command_post::vehicle_build().mass,
                    out.0,
                    item.0,
                    flags,
                    *self,
                )
            };
        });
    }
}
/// `CmdMassStartStopVehicle`: starts or stops a lot of vehicles.
///
/// # Safety
/// Live immutable services and distinct caller-owned stack costs. Selection is
/// frozen before commands; no list or owner borrow survives command reentry.
pub(crate) unsafe fn cmd_mass_start_stop_vehicle(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdMassStartStopVehicle,
) {
    let b = s.common.base;
    let mut list = List(Vec::new());
    if !cmd.vli.valid() || !crate::vehicle_func::is_company_buildable_vehicle_type(cmd.vli.vtype) {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return;
    }
    if cmd.vehicle_list_window {
        if !unsafe { generate(s, &mut list, cmd.vli) } {
            crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
            return;
        }
    } else {
        if !depot(s, cmd.tile) {
            crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
            return;
        }
        /* Get the list of vehicles in the depot */
        unsafe {
            depot_list(
                s.selection,
                cmd.vli.vtype,
                cmd.tile,
                false,
                false,
                |v, _| {
                    list.0.push(v);
                },
            );
        }
    }
    for i in 0..list.0.len() {
        let v = list.0[i];
        if v.vehstatus().test(crate::vehicle_base::VehState::Stopped) != cmd.do_start {
            continue;
        }
        if !cmd.vehicle_list_window
            && !crate::vehicle_base::is_chain_in_depot(
                v,
                (s.common.transactions.build)().refit.train.physics,
            )
        {
            continue;
        }
        /* Just try and don't care if some vehicle's can't be stopped. */
        unsafe {
            nested_start(s, item, flags, v.index());
        }
    }
    (b.cost.zero)(cost);
}
/// # Safety
/// As `cmd_mass_start_stop_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_mass_start(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    flags: u16,
    tile: u32,
    start: bool,
    window: bool,
    id: &ListId,
) {
    unsafe {
        cmd_mass_start_stop_vehicle(
            s,
            cost,
            item,
            DoCommandFlags::from_base(flags),
            CmdMassStartStopVehicle {
                tile: TileIndex::from_base(tile),
                do_start: start,
                vehicle_list_window: window,
                vli: id.identifier(),
            },
        );
    }
}
/// `CmdDepotSellAllVehicles`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdDepotSellAllVehicles {
    /// Tile of the depot where the vehicles are.
    pub(crate) tile: TileIndex,
    /// Type of vehicle.
    pub(crate) vehicle_type: VehicleType,
}
command_args!(CMD_DEPOT_SELL_ALL_VEHICLES: CmdDepotSellAllVehicles { tile, vehicle_type });
impl PostedCommand for CmdDepotSellAllVehicles {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        with_costs(out.1, |[item, last_error]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_depot_sell_all_vehicles(
                    crate::command_post::vehicle_build().mass,
                    out.0,
                    item.0,
                    last_error.0,
                    flags,
                    *self,
                )
            };
        });
    }
}
/// `CmdDepotSellAllVehicles`: sells all vehicles in a depot.
///
/// # Safety
/// Native stack costs and selection services remain live through deletion.
pub(crate) unsafe fn cmd_depot_sell_all_vehicles(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    last_error: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdDepotSellAllVehicles,
) {
    let b = s.common.base;
    let mut list = List(Vec::new());
    (b.cost.expense_money)(cost, ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(), 0);
    if !crate::vehicle_func::is_company_buildable_vehicle_type(cmd.vehicle_type)
        || !depot(s, cmd.tile)
    {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return;
    }
    /* Get the list of vehicles in the depot */
    unsafe {
        depot_list(
            s.selection,
            cmd.vehicle_type,
            cmd.tile,
            true,
            false,
            |v, _| {
                list.0.push(v);
            },
        );
    }
    crate::command_func::cmd_error(crate::services::Cost(last_error, b.cost));
    let mut had_success = false;
    for i in 0..list.0.len() {
        let v = list.0[i];
        unsafe {
            nested_sell(s, item, flags, v.index());
        }
        if (b.cost.success)(item) {
            (b.cost.amount)(cost, (b.cost.money)(item));
            had_success = true;
        } else {
            (b.cost.move_cost)(last_error, item);
        }
    }
    if !had_success {
        (b.cost.move_cost)(cost, last_error);
    }
}
/// # Safety
/// As `cmd_depot_sell_all_vehicles`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_depot_sell(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    last_error: *mut CommandCost,
    flags: u16,
    tile: u32,
    kind: u8,
) {
    unsafe {
        cmd_depot_sell_all_vehicles(
            s,
            cost,
            item,
            last_error,
            DoCommandFlags::from_base(flags),
            CmdDepotSellAllVehicles {
                tile: TileIndex::from_base(tile),
                vehicle_type: VehicleType::from_underlying(kind),
            },
        );
    }
}
/// `CmdDepotMassAutoReplace`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdDepotMassAutoReplace {
    /// Tile of the depot where the vehicles are.
    pub(crate) tile: TileIndex,
    /// Type of vehicle.
    pub(crate) vehicle_type: VehicleType,
}
command_args!(CMD_DEPOT_MASS_AUTOREPLACE: CmdDepotMassAutoReplace { tile, vehicle_type });
impl PostedCommand for CmdDepotMassAutoReplace {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe {
            cmd_depot_mass_auto_replace(
                crate::command_post::vehicle_build().mass,
                out.0,
                flags,
                *self,
            )
        };
    }
}
/// `CmdDepotMassAutoReplace`: autoreplace all vehicles in the depot.
///
/// # Safety
/// `cost` is the caller's live native result.
pub(crate) unsafe fn cmd_depot_mass_auto_replace(
    s: &Services,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdDepotMassAutoReplace,
) {
    let b = s.common.base;
    let mut list = List(Vec::new());
    (b.cost.expense_money)(cost, ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(), 0);
    if !crate::vehicle_func::is_company_buildable_vehicle_type(cmd.vehicle_type)
        || !depot(s, cmd.tile)
    {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return;
    }
    /* Get the list of vehicles in the depot */
    unsafe {
        depot_list(
            s.selection,
            cmd.vehicle_type,
            cmd.tile,
            true,
            true,
            |v, _| {
                list.0.push(v);
            },
        );
    }
    let w = s.common.transactions;
    let physics = (w.build)().refit.train.physics;
    for i in 0..list.0.len() {
        let v = list.0[i];
        /* Ensure that the vehicle completely in the depot */
        if !crate::vehicle_base::is_chain_in_depot(v, physics) {
            continue;
        }
        let veh_id = v.index();
        // SAFETY: The body uses the temporary only within its call and hands its pointer only to
        // synchronous command bodies, as `with_cost` requires.
        unsafe {
            crate::command::with_cost(b.cost, |ret| {
                crate::fleet::transactions::command(
                    b,
                    ret,
                    TileIndex::from_base(0),
                    flags,
                    |flags| {
                        crate::fleet::transactions::cmd_autoreplace_vehicle(
                            w,
                            ret,
                            flags,
                            crate::fleet::transactions::CmdAutoreplaceVehicle { veh_id },
                        );
                    },
                );
                if ret.succeeded() {
                    (b.cost.amount)(cost, ret.get_cost());
                }
            });
        };
    }
}
/// # Safety
/// As `cmd_depot_mass_auto_replace`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_depot_replace(
    s: &Services,
    cost: *mut CommandCost,
    flags: u16,
    tile: u32,
    kind: u8,
) {
    unsafe {
        cmd_depot_mass_auto_replace(
            s,
            cost,
            DoCommandFlags::from_base(flags),
            CmdDepotMassAutoReplace {
                tile: TileIndex::from_base(tile),
                vehicle_type: VehicleType::from_underlying(kind),
            },
        );
    }
}
/// `CmdSendVehicleToDepot` for one vehicle: `v->SendToDepot(flags, depot_cmd)`
/// after `Vehicle::GetIfValid` and `IsPrimaryVehicle`.
unsafe fn send_one(
    s: &Services,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    veh_id: VehicleID,
    depot_cmd: DepotCommandFlags,
) {
    let b = s.common.base;
    let v = crate::orders::vehicle_get_if_valid(veh_id, b.groups.vehicles.orders());
    let Some(v) = v.filter(|v| v.is_primary_vehicle()) else {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return;
    };
    crate::vehicle::lifecycle::send_to_depot(
        v,
        crate::vehicle::lifecycle::SendToDepot {
            flags,
            command: depot_cmd,
        },
        Cost(cost, b.cost),
        b.commands,
        s.common.vehicles,
    );
}
/// `SendAllVehiclesToDepot`: send all vehicles of type to depots.
unsafe fn send_all_vehicles_to_depot(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    flags: DoCommandFlags,
    service: bool,
    vli: &VehicleListIdentifier,
) {
    let b = s.common.base;
    let mut list = List(Vec::new());
    if !unsafe { generate(s, &mut list, *vli) } {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
        return;
    }
    /* Send all the vehicles to a depot */
    let mut had_success = false;
    let depot_cmd = if service {
        DepotCommandFlags::from_element(DepotCommandFlag::Service)
    } else {
        DepotCommandFlags::EMPTY
    }
    .with(DepotCommandFlags::from_element(
        DepotCommandFlag::DontCancel,
    ));
    for i in 0..list.0.len() {
        let id = list.0[i].index();
        crate::command::command_do(
            b.commands,
            Cost(item, b.cost),
            crate::tile_type::TileIndex::from_base(0),
            flags,
            |flags| unsafe {
                send_one(s, item, flags, id, depot_cmd);
            },
        );
        if (b.cost.success)(item) {
            had_success = true;
            /* Return 0 if DoCommandFlag::Execute is not set this is a valid goto depot command)
             * In this case we know that at least one vehicle can be sent to a depot
             * and we will issue the command. We can now safely quit the loop, knowing
             * it will succeed at least once. With DoCommandFlag::Execute we really need to send them to the depot */
            if !flags.test(DoCommandFlag::Execute) {
                break;
            }
        }
    }
    if had_success {
        (b.cost.zero)(cost);
    } else {
        crate::command_func::cmd_error(crate::services::Cost(cost, b.cost));
    }
}
/// `CmdSendVehicleToDepot`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSendVehicleToDepot {
    /// Vehicle ID to send to the depot.
    pub(crate) veh_id: VehicleID,
    /// The depot command flags.
    pub(crate) depot_cmd: DepotCommandFlags,
    /// The vehicle list, for a mass send.
    pub(crate) vli: VehicleListIdentifier,
}

command_args!(CMD_SEND_VEHICLE_TO_DEPOT: CmdSendVehicleToDepot { veh_id, depot_cmd, vli });
impl PostedCommand for CmdSendVehicleToDepot {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        with_costs(out.1, |[item]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_send_vehicle_to_depot(
                    crate::command_post::vehicle_build().mass,
                    out.0,
                    item.0,
                    flags,
                    *self,
                )
            };
        });
    }
}

/// `CmdSendVehicleToDepot`: send a vehicle to the depot.
///
/// # Safety
/// All Rust selection borrows end before `SendToDepot` and the canonical nested protocol.
pub(crate) unsafe fn cmd_send_vehicle_to_depot(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdSendVehicleToDepot,
) {
    if cmd.depot_cmd.test(DepotCommandFlag::MassSend) {
        /* Mass goto depot requested */
        if !cmd.vli.valid() {
            crate::command_func::cmd_error(crate::services::Cost(cost, s.common.base.cost));
            return;
        }
        unsafe {
            send_all_vehicles_to_depot(
                s,
                cost,
                item,
                flags,
                cmd.depot_cmd.test(DepotCommandFlag::Service),
                &cmd.vli,
            );
        }
        return;
    }
    unsafe {
        send_one(s, cost, flags, cmd.veh_id, cmd.depot_cmd);
    }
}
/// # Safety
/// As `cmd_send_vehicle_to_depot`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_send(
    s: &Services,
    cost: *mut CommandCost,
    item: *mut CommandCost,
    flags: u16,
    id: u32,
    command: u8,
    list_id: &ListId,
) {
    unsafe {
        cmd_send_vehicle_to_depot(
            s,
            cost,
            item,
            DoCommandFlags::from_base(flags),
            CmdSendVehicleToDepot {
                veh_id: VehicleID::from_base(id),
                depot_cmd: DepotCommandFlags::from_base(command),
                vli: list_id.identifier(),
            },
        );
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleListId" ["probe"] => ListId { kind, vehicle_type, company, index, valid, };
    "OpenTTDVehicleMassServices" ["probe"] => crate::vehicle_transactions::mass::Services { common, selection, };
}
