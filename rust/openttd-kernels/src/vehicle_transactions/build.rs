/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Common build transaction, including speculative construction and RNG rollback.
use super::{construct, mass, rail, refit};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::economy_type::ExpensesType;
use crate::engine_type::EngineID;
use crate::engine_type::RailVehicleTypes;
use crate::network_type::ClientID;
use crate::services::{CommandCost, Cost, RandomServices};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_RAIL_VEHICLE_NOT_AVAILABLE, STR_ERROR_TOO_MANY_VEHICLES_IN_GAME,
};
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleType;
#[repr(C)]
pub struct Result {
    pub id: u32,
    pub capacity: refit::Capacity,
}
impl Default for Result {
    fn default() -> Self {
        Self {
            id: crate::vehicle_type::VehicleID::INVALID.0,
            capacity: refit::Capacity::default(),
        }
    }
}
#[repr(C)]
pub struct Services {
    pub refit: &'static refit::Services,
    pub mass: &'static mass::Services,
    pub random: &'static RandomServices,
    pub free_unit: extern "C" fn(VehicleType) -> u16,
    pub construct: &'static construct::Services,
    pub rail: &'static rail::Services,
    pub new_ship: extern "C" fn() -> *mut (),
    pub set_purchase: extern "C" fn(*mut (), u16, i64),
    pub is_engine: extern "C" fn(*mut ()) -> bool,
    pub presentation: extern "C" fn(*mut (), VehicleType),
    pub use_unit: extern "C" fn(*mut ()),
}

/// `CmdBuildVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildVehicle {
    /// Tile of depot where the vehicle is built.
    pub(crate) tile: TileIndex,
    /// Vehicle type being built.
    pub(crate) eid: EngineID,
    /// Use free vehicles when building the vehicle.
    pub(crate) use_free_vehicles: bool,
    /// Refit cargo type.
    pub(crate) cargo: CargoType,
    /// User.
    pub(crate) client_id: ClientID,
}
/// `CmdBuildVehicle`: build a vehicle. Returns the new vehicle ID and the
/// refitted capacity, mail capacity (aircraft) and cargo capacities; the cost
/// or error is in `out`.
///
/// # Safety
/// All tables and three distinct constructed native costs live through the call.
/// Native allocations produce live shells. Every owner access ends before any
/// callback; speculative destruction leaves only the original returned ID value.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
pub(crate) unsafe fn cmd_build_vehicle(
    s: &'static Services,
    out: *mut CommandCost,
    temporary: *mut CommandCost,
    refit_temporary: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdBuildVehicle,
) -> Result {
    let tile = cmd.tile.0;
    let engine = cmd.eid.0;
    let cargo = cmd.cargo.0;
    let r = s.refit;
    let c = r.common;
    let b = c.base;
    let value = Cost(out, b.cost);
    let company = (b.shared.current_company)();
    /* Elementary check for valid location. */
    let world = crate::map_func::World::new(b.shared);
    if !world.is_depot_tile(TileIndex(tile))
        || !world.is_tile_owner(TileIndex(tile), crate::company_type::CompanyID(company))
    {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let kind = world.get_depot_vehicle_type(TileIndex(tile));
    /* Validate the engine type. */
    // SAFETY: The command table names the process-lifetime company and engine tables.
    let engines = unsafe { &*((*(b.commands.company)()).engines)() };
    if !crate::engine::is_engine_buildable(
        engines,
        crate::engine_type::EngineID(engine),
        kind,
        crate::company_type::CompanyID(company),
    ) {
        value.error(StringID(
            STR_ERROR_RAIL_VEHICLE_NOT_AVAILABLE
                .0
                .wrapping_add(u32::from(kind.0)),
        ));
        return Result::default();
    }
    /* Validate the cargo type. */
    if cmd.cargo >= CargoType::NUM_CARGO && is_valid_cargo_type(cmd.cargo) {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let e = crate::engine_capabilities::get(r.capabilities, EngineID(engine));
    (b.cost.expense_money)(
        out,
        ExpensesType::EXPENSES_NEW_VEHICLES.0,
        crate::engine_capabilities::get_cost(r.capabilities, e),
    );
    /* Engines without valid cargo should not be available */
    let default_cargo = e.get_default_cargo_type().0;
    if !crate::cargo_type::is_valid_cargo_type(crate::cargo_type::CargoType(default_cargo)) {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let refitting = crate::cargo_type::is_valid_cargo_type(crate::cargo_type::CargoType(cargo))
        && cargo != default_cargo;
    /* Check whether the number of vehicles we need to build can be built according to pool space. */
    let count = match kind {
        VehicleType::VEH_TRAIN => {
            u32::from(e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD)
                + 1
                + crate::engine_capabilities::count_articulated_parts(
                    r.capabilities,
                    EngineID(engine),
                    false,
                )
        }
        VehicleType::VEH_ROAD => {
            1 + crate::engine_capabilities::count_articulated_parts(
                r.capabilities,
                EngineID(engine),
                false,
            )
        }
        VehicleType::VEH_SHIP => 1,
        VehicleType::VEH_AIRCRAFT => {
            if e.aircraft_veh_info().subtype() & crate::engine_type::AircraftSubTypeBits::AIR_CTOL.0
                != 0
            {
                2
            } else {
                3
            }
        }
        _ => {
            (b.shared.not_reached)(); // Safe due to IsDepotTile()
            std::process::abort()
        }
    };
    if !(s.refit.common.vehicles.can_allocate)(count as usize) {
        value.error(STR_ERROR_TOO_MANY_VEHICLES_IN_GAME);
        return Result::default();
    }
    /* Check whether we can allocate a unit number. Autoreplace does not allocate
     * an unit number as it will (always) reuse the one of the replaced vehicle
     * and (train) wagons don't have an unit number in any scenario. */
    let unit = if flags.test(DoCommandFlag::QueryCost)
        || flags.test(DoCommandFlag::AutoReplace)
        || (kind == VehicleType::VEH_TRAIN
            && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON)
    {
        0
    } else {
        (s.free_unit)(kind)
    };
    if unit == u16::MAX {
        value.error(STR_ERROR_TOO_MANY_VEHICLES_IN_GAME);
        return Result::default();
    }
    /* If we are refitting we need to temporarily purchase the vehicle to be able to
     * test it. */
    let subflags = if refitting && !flags.test(DoCommandFlag::Execute) {
        flags
            .with(DoCommandFlags::from_element(DoCommandFlag::Execute))
            .with(DoCommandFlags::from_element(DoCommandFlag::AutoReplace))
    } else {
        flags
    };
    /* Vehicle construction needs random bits, so we have to save the random
     * seeds to prevent desyncs. */
    let seeds = unsafe { (s.random.save)() };
    let v = match kind {
        VehicleType::VEH_TRAIN => unsafe {
            rail::cmd_build_rail_vehicle(
                s,
                temporary,
                subflags,
                rail::CmdBuildRailVehicle {
                    tile: cmd.tile,
                    e: e.as_ptr(),
                },
            )
        },
        VehicleType::VEH_ROAD => unsafe {
            construct::cmd_build_road_vehicle(
                s,
                temporary,
                subflags,
                construct::CmdBuildRoadVehicle {
                    tile: cmd.tile,
                    e: e.as_ptr(),
                },
            )
        },
        VehicleType::VEH_SHIP => unsafe {
            crate::ship_control::cmd_build_ship(
                s,
                temporary,
                subflags,
                crate::ship_control::CmdBuildShip {
                    tile: cmd.tile,
                    e: e.as_ptr(),
                },
            )
        },
        VehicleType::VEH_AIRCRAFT => unsafe {
            construct::cmd_build_aircraft(
                s,
                temporary,
                subflags,
                construct::CmdBuildAircraft {
                    tile: cmd.tile,
                    e: e.as_ptr(),
                },
            )
        },
        _ => {
            (b.shared.not_reached)(); // Safe due to IsDepotTile()
            std::process::abort()
        }
    };
    value.add(Cost(temporary, b.cost));
    let mut result = Result::default();
    // This is deliberately one success test, before refitting. A failed refit
    // still follows the original accounting, temporary sale and restoration.
    if value.ok() {
        if subflags.test(DoCommandFlag::Execute) {
            (s.set_purchase)(v, unit, value.money());
            result.id = crate::fleet::record(b.groups, v)
                .index(b.groups.vehicles.newgrf())
                .0;
        }
        if refitting {
            /* Refit only one vehicle. If we purchased an engine, it may have gained free wagons. */
            result.capacity = unsafe {
                refit::cmd_refit_vehicle(
                    r,
                    temporary,
                    refit_temporary,
                    flags,
                    refit::CmdRefitVehicle {
                        veh_id: crate::vehicle_type::VehicleID(
                            crate::fleet::record(b.groups, v)
                                .index(b.groups.vehicles.newgrf())
                                .0,
                        ),
                        new_cargo_type: cmd.cargo,
                        new_subtype: 0,
                        auto_refit: false,
                        only_this: false,
                        num_vehicles: 1,
                    },
                )
            };
            value.add(Cost(temporary, b.cost));
        } else if kind == VehicleType::VEH_TRAIN || kind == VehicleType::VEH_ROAD {
            /* Fill in non-refitted capacities */
            result.capacity.cargo = crate::engine_capabilities::get_capacity_of_articulated_parts(
                r.capabilities,
                EngineID(engine),
            );
            result.capacity.total = result.capacity.cargo[usize::from(default_cargo)];
        } else {
            result.capacity.total = crate::engine_capabilities::get_display_default_capacity(
                r.capabilities,
                e,
                Some(std::ptr::NonNull::from(&mut result.capacity.mail)),
            );
            result.capacity.cargo[usize::from(default_cargo)] = result.capacity.total;
            let mail = crate::cargo_registry::get_cargo_type_by_label(
                crate::cargo_type::CargoLabel::CT_MAIL,
            )
            .0;
            if crate::cargo_type::is_valid_cargo_type(crate::cargo_type::CargoType(mail)) {
                result.capacity.cargo[usize::from(mail)] = u32::from(result.capacity.mail);
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            if kind == VehicleType::VEH_TRAIN
                && cmd.use_free_vehicles
                && !flags.test(DoCommandFlag::AutoReplace)
                && (s.is_engine)(v)
            {
                /* Move any free wagons to the new vehicle. */
                // The speculative-build result in `temporary` was consumed above.
                unsafe { rail::normalize_train_veh_in_depot(s, temporary, v) };
            }
            (s.presentation)(v, kind);
        }
        if subflags.test(DoCommandFlag::Execute) {
            // `v` is the live new vehicle's shell.
            let record = crate::fleet::record(b.groups, v);
            crate::fleet::count_engine(b.groups, record, 1);
            crate::fleet::update_autoreplace(
                b.groups,
                crate::company_type::CompanyID((b.shared.current_company)()),
            );
            if record.is_primary_vehicle() {
                crate::fleet::count_vehicle(b.groups, record, 1);
                if !subflags.test(DoCommandFlag::AutoReplace) {
                    crate::orders::order_backup_restore(record, cmd.client_id.0, c.orders);
                }
            }
            (s.use_unit)(v);
        }
        /* If we are not in DoCommandFlag::Execute undo everything */
        if flags != subflags {
            let id = {
                crate::fleet::record(b.groups, v)
                    .index(b.groups.vehicles.newgrf())
                    .0
            };
            crate::command::command_do(
                b.commands,
                Cost(temporary, b.cost),
                crate::tile_type::TileIndex(0),
                crate::command_type::DoCommandFlags::from_element(DoCommandFlag::Execute),
                |nested_flags| unsafe {
                    super::cmd_sell_vehicle(
                        c,
                        temporary,
                        nested_flags,
                        super::CmdSellVehicle {
                            v_id: crate::vehicle_type::VehicleID(id),
                            sell_chain: false,
                            backup_order: false,
                            client_id: ClientID::INVALID_CLIENT_ID,
                        },
                    );
                },
            );
        }
    }
    /* Only restore if we actually did some refitting */
    if flags != subflags {
        crate::witness::hit(crate::witness::VT_RESTORE);
        unsafe { (s.random.restore)(seeds) };
    }
    result
}

/// # Safety
/// As `cmd_build_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_build(
    s: &'static Services,
    out: *mut CommandCost,
    temporary: *mut CommandCost,
    refit_temporary: *mut CommandCost,
    flags: u16,
    tile: u32,
    engine: u16,
    use_free: bool,
    cargo: u8,
    client: u32,
) -> Result {
    unsafe {
        cmd_build_vehicle(
            s,
            out,
            temporary,
            refit_temporary,
            DoCommandFlags(flags),
            CmdBuildVehicle {
                tile: TileIndex(tile),
                eid: EngineID(engine),
                use_free_vehicles: use_free,
                cargo: CargoType(cargo),
                client_id: ClientID(client),
            },
        )
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleBuildResult" ["probe"] => Result { id, capacity, };
    "OpenTTDVehicleBuildServices" ["probe"] => Services {
        refit, mass, random,
        free_unit, construct, rail, new_ship, set_purchase,
        is_engine, presentation, use_unit,
    };
}
