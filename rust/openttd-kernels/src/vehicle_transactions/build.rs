/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Common build transaction, including speculative construction and RNG rollback.
use super::{construct, mass, rail, refit};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::command::PostedCommand;
use crate::command::with_costs;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::economy_type::ExpensesType;
use crate::endian_buffer::command_args;
use crate::engine_type::EngineID;
use crate::engine_type::RailVehicleTypes;
use crate::network_type::ClientID;
use crate::random_func;
use crate::services::{CommandCost, Cost};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_RAIL_VEHICLE_NOT_AVAILABLE, STR_ERROR_TOO_MANY_VEHICLES_IN_GAME,
};
use crate::tile_type::TileIndex;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::VehicleType;
#[repr(C)]
pub struct Result {
    pub id: u32,
    pub capacity: refit::Capacity,
}
impl Default for Result {
    fn default() -> Self {
        Self {
            id: crate::vehicle_type::VehicleID::Invalid.base(),
            capacity: refit::Capacity::default(),
        }
    }
}
crate::abi::service_table! {
    fn abi_service_table;
    "OpenTTDVehicleBuildServices" ["vehicle_build"] => pub struct Services {
        /// The construction table.
        pub construct: &'static construct::Services = &crate::test_tables::VEHICLE_CONSTRUCT,
        /// The vehicle mass table.
        pub mass: &'static mass::Services = &crate::test_tables::VEHICLE_MASS,
        /// The depot, company and autoreplace window updates of a built vehicle.
        pub presentation: extern "C" fn(*mut VehicleRecord, VehicleType),
        /// The rail construction table.
        pub rail: &'static rail::Services = &crate::test_tables::RAIL_CONSTRUCTION,
        /// The refit table.
        pub refit: &'static refit::Services = &refit::Services::TEST_TABLE,
    }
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

command_args!(CMD_BUILD_VEHICLE: CmdBuildVehicle {
    tile, eid, use_free_vehicles, cargo, client_id,
} -> (crate::vehicle_type::VehicleID, u32, u16, crate::cargo_type::CargoArray));
impl PostedCommand for CmdBuildVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let built = with_costs(out.1, |[temporary, refit_temporary]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_build_vehicle(
                    crate::command_post::vehicle_build(),
                    out.0,
                    temporary.0,
                    refit_temporary.0,
                    flags,
                    *self,
                )
            }
        });
        (
            crate::vehicle_type::VehicleID::from_base(built.id),
            built.capacity.total,
            built.capacity.mail,
            built.capacity.cargo,
        )
    }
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
    let tile = cmd.tile;
    let engine = cmd.eid;
    let cargo = cmd.cargo;
    let r = s.refit;
    let c = r.common;
    let b = c.base;
    let value = Cost(out, b.cost);
    let company = current_company();
    /* Elementary check for valid location. */
    let world = crate::map_func::World::new(b.shared);
    if !world.is_depot_tile(tile) || !world.is_tile_owner(tile, company) {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let kind = world.get_depot_vehicle_type(tile);
    /* Validate the engine type. */
    // SAFETY: The command table names the process-lifetime company and engine tables.
    let engines = unsafe { &*((*(b.commands.company)()).engines)() };
    if !crate::engine::is_engine_buildable(engines, engine, kind, company) {
        value.error(StringID::from_base(
            STR_ERROR_RAIL_VEHICLE_NOT_AVAILABLE
                .base()
                .wrapping_add(u32::from(kind.to_underlying())),
        ));
        return Result::default();
    }
    /* Validate the cargo type. */
    if cmd.cargo >= CargoType::NUM_CARGO && is_valid_cargo_type(cmd.cargo) {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let e = crate::engine_capabilities::get(r.capabilities, engine);
    (b.cost.expense_money)(
        out,
        ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(),
        crate::engine_capabilities::get_cost(r.capabilities, e),
    );
    /* Engines without valid cargo should not be available */
    let default_cargo = e.get_default_cargo_type();
    if !crate::cargo_type::is_valid_cargo_type(default_cargo) {
        value.error(StringID::INVALID_STRING_ID);
        return Result::default();
    }
    let refitting = crate::cargo_type::is_valid_cargo_type(cargo) && cargo != default_cargo;
    /* Check whether the number of vehicles we need to build can be built according to pool space. */
    let count = match kind {
        VehicleType::VEH_TRAIN => {
            u32::from(e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_MULTIHEAD)
                + 1
                + crate::engine_capabilities::count_articulated_parts(r.capabilities, engine, false)
        }
        VehicleType::VEH_ROAD => {
            1 + crate::engine_capabilities::count_articulated_parts(r.capabilities, engine, false)
        }
        VehicleType::VEH_SHIP => 1,
        VehicleType::VEH_AIRCRAFT => {
            if e.aircraft_veh_info().subtype()
                & crate::engine_type::AircraftSubTypeBits::AIR_CTOL.to_underlying()
                != 0
            {
                2
            } else {
                3
            }
        }
        _ => {
            crate::services_assert::not_reached_through(b.shared.not_reached); // Safe due to IsDepotTile()
            std::process::abort()
        }
    };
    if !crate::vehicle_base::can_allocate_item(b.shared, count as usize) {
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
        crate::vehicle_func::get_free_unit_number(b.shared, kind)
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
    let seeds = random_func::save_random_seeds();
    // The new vehicle, which an executed build has; the original dereferences it.
    let built = match kind {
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
            crate::services_assert::not_reached_through(b.shared.not_reached); // Safe due to IsDepotTile()
            std::process::abort()
        }
    };
    value.add_cost_from(Cost(temporary, b.cost));
    let record = || built.unwrap_or_else(|| crate::services_assert::not_reached());
    let mut result = Result::default();
    // This is deliberately one success test, before refitting. A failed refit
    // still follows the original accounting, temporary sale and restoration.
    if value.succeeded() {
        if subflags.test(DoCommandFlag::Execute) {
            let built = record();
            built.set_unitnumber(unit);
            built.set_value(value.get_cost());
            result.id = built.index().base();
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
                        veh_id: record().index(),
                        new_cargo_type: cmd.cargo,
                        new_subtype: 0,
                        auto_refit: false,
                        only_this: false,
                        num_vehicles: 1,
                    },
                )
            };
            value.add_cost_from(Cost(temporary, b.cost));
        } else if kind == VehicleType::VEH_TRAIN || kind == VehicleType::VEH_ROAD {
            /* Fill in non-refitted capacities */
            result.capacity.cargo = crate::engine_capabilities::get_capacity_of_articulated_parts(
                r.capabilities,
                engine,
            );
            result.capacity.total = result.capacity.cargo[usize::from(default_cargo.base())];
        } else {
            result.capacity.total = crate::engine_capabilities::get_display_default_capacity(
                r.capabilities,
                e,
                Some(std::ptr::NonNull::from(&mut result.capacity.mail)),
            );
            result.capacity.cargo[usize::from(default_cargo.base())] = result.capacity.total;
            let mail = crate::cargo_registry::get_cargo_type_by_label(
                crate::cargo_type::CargoLabel::CT_MAIL,
            )
            .base();
            if crate::cargo_type::is_valid_cargo_type(crate::cargo_type::CargoType::from_base(mail))
            {
                result.capacity.cargo[usize::from(mail)] = u32::from(result.capacity.mail);
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            if kind == VehicleType::VEH_TRAIN
                && cmd.use_free_vehicles
                && !flags.test(DoCommandFlag::AutoReplace)
                && crate::train::Handle::from_vehicle(record()).is_engine()
            {
                /* Move any free wagons to the new vehicle. */
                // The speculative-build result in `temporary` was consumed above.
                unsafe { rail::normalize_train_veh_in_depot(s, temporary, record()) };
            }
            (s.presentation)(record().0.as_ptr(), kind);
        }
        if subflags.test(DoCommandFlag::Execute) {
            let record = record();
            crate::fleet::count_engine(b.groups, record, 1);
            crate::fleet::update_autoreplace(b.groups, current_company());
            if record.is_primary_vehicle() {
                crate::fleet::count_vehicle(b.groups, record, 1);
                if !subflags.test(DoCommandFlag::AutoReplace) {
                    crate::orders::order_backup_restore(
                        record,
                        cmd.client_id.to_underlying(),
                        c.orders,
                    );
                }
            }
            crate::company::CompanyRef::get(b.shared, record.owner())
                .freeunits(record.r#type())
                .use_id(record.unitnumber());
        }
        /* If we are not in DoCommandFlag::Execute undo everything */
        if flags != subflags {
            let id = record().index();
            crate::command::command_do(
                b.commands,
                Cost(temporary, b.cost),
                crate::tile_type::TileIndex::from_base(0),
                crate::command_type::DoCommandFlags::from_element(DoCommandFlag::Execute),
                |nested_flags| unsafe {
                    super::cmd_sell_vehicle(
                        c,
                        temporary,
                        nested_flags,
                        super::CmdSellVehicle {
                            v_id: id,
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
        random_func::restore_random_seeds(&seeds);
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
            DoCommandFlags::from_base(flags),
            CmdBuildVehicle {
                tile: TileIndex::from_base(tile),
                eid: EngineID::from_base(engine),
                use_free_vehicles: use_free,
                cargo: CargoType::from_base(cargo),
                client_id: ClientID::from_underlying(client),
            },
        )
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleBuildResult" ["probe"] => Result { id, capacity, };
}
