/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Whole clone assembly, including partial construction and order/cash rollback.
use super::{build, refit};
use crate::cargo_type::CargoType;
use crate::command::PostedCommand;
use crate::command::with_costs;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::economy_type::ExpensesType;
use crate::endian_buffer::command_args;
use crate::network_type::ClientID;
use crate::order_type::CloneOptions;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::{STR_ERROR_TOO_MANY_VEHICLES_IN_GAME, STR_ERROR_VEHICLE_IS_DESTROYED};
use crate::tile_type::TileIndex;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleID;
use crate::vehicle_type::VehicleType;
use std::ffi::c_long;
#[repr(C)]
pub struct Services {
    pub build: &'static build::Services,
    pub parse_suffix: extern "C" fn(ByteSpan) -> c_long,
}
/// `Command<CMD_SELL_VEHICLE>::Do(flags, v->index, true, false, INVALID_CLIENT_ID)`.
unsafe fn sell(s: &Services, out: *mut CommandCost, flags: DoCommandFlags, v: VehicleRef) {
    let c = s.build.refit.common;
    let b = c.base;
    let id = v.index();
    crate::command::command_do(
        b.commands,
        Cost(out, b.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |flags| unsafe {
            super::cmd_sell_vehicle(
                c,
                out,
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
/// `Command<CMD_ADD_VEHICLE_GROUP>::Do(flags, old->group_id, new->index, false, {})`.
unsafe fn copy_group(
    s: &Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    old: VehicleRef,
    new: VehicleRef,
) {
    let b = s.build.refit.common.base;
    let group_id = old.group_id();
    let veh_id = new.index();
    crate::command::command_do(
        b.commands,
        Cost(out, b.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |flags| {
            let cost = Cost(out, b.cost);
            cost.zero();
            crate::fleet::cmd_add_vehicle_group(
                b.groups,
                cost,
                flags,
                crate::fleet::CmdAddVehicleGroup {
                    group_id,
                    veh_id,
                    add_shared: false,
                    vli: crate::vehiclelist::VehicleListIdentifier::default(),
                },
            );
        },
    );
}
/// `Command<CMD_CLONE_ORDER>::Do(flags, share_orders ? CO_SHARE : CO_COPY, new->index, old->index)`.
unsafe fn orders(
    s: &Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    share: bool,
    old: VehicleRef,
    new: VehicleRef,
) {
    let c = s.build.refit.common;
    let b = c.base;
    crate::command::command_do(
        b.commands,
        Cost(out, b.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |flags| {
            crate::orders::cmd_clone_order(
                c.orders,
                Cost(out, b.cost),
                flags,
                crate::orders::CmdCloneOrder {
                    action: if share {
                        CloneOptions::CO_SHARE
                    } else {
                        CloneOptions::CO_COPY
                    },
                    veh_dst: new.index(),
                    veh_src: old.index(),
                },
            );
        },
    );
}
/// `CmdCloneVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdCloneVehicle {
    /// Tile of the depot where the cloned vehicle is build.
    pub(crate) tile: TileIndex,
    /// The original vehicle's index.
    pub(crate) veh_id: VehicleID,
    /// Shared orders, else copied orders.
    pub(crate) share_orders: bool,
}

command_args!(CMD_CLONE_VEHICLE: CmdCloneVehicle { tile, veh_id, share_orders } -> (VehicleID,));
impl PostedCommand for CmdCloneVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let s = (crate::command_post::services().vehicle_clone)();
        let id = with_costs(out.1, |[part, temporary, refit_temporary]| {
            // SAFETY: The module's contract: live results and process-lifetime tables.
            unsafe {
                cmd_clone_vehicle(
                    s,
                    out.0,
                    part.0,
                    temporary.0,
                    refit_temporary.0,
                    flags,
                    *self,
                )
            }
        });
        (VehicleID::from_base(id),)
    }
}

/// `CmdCloneVehicle`: clone a vehicle. If it is a train, it will clone all the
/// cars too. Returns the new vehicle ID; the cost or error is in `out`.
///
/// # Safety
/// Four distinct stack-constructed native costs and immutable tables remain live.
/// Resolved shells follow original clone lifetimes. No borrow survives callbacks,
/// native rail commands, nested transactions, order attachment or deletion.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
unsafe fn cmd_clone_vehicle(
    s: &Services,
    out: *mut CommandCost,
    part: *mut CommandCost,
    temporary: *mut CommandCost,
    refit_temporary: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdCloneVehicle,
) -> u32 {
    let CmdCloneVehicle {
        tile,
        veh_id,
        share_orders: share,
    } = cmd;
    let r = s.build.refit;
    let c = r.common;
    let b = c.base;
    let total = Cost(out, b.cost);
    let invalid = VehicleID::Invalid.base();
    (b.cost.expense_money)(out, ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(), 0);
    let Some(handle) = crate::orders::vehicle_get_if_valid(veh_id, b.groups.vehicles.orders())
    else {
        total.error(StringID::INVALID_STRING_ID);
        return invalid;
    };
    if !handle.is_primary_vehicle() {
        total.error(StringID::INVALID_STRING_ID);
        return invalid;
    }
    let newgrf = b.groups.vehicles.newgrf();
    let v_front = handle;
    let mut v = v_front;
    /*
     * v_front is the front engine in the original vehicle
     * v is the car/vehicle of the original vehicle that is currently being copied
     * w_front is the front engine of the cloned vehicle
     * w is the car/vehicle currently being cloned
     * w_rear is the rear end of the cloned train. It's used to add more cars and is only used by trains
     */
    unsafe {
        b.commands
            .ownership(temporary, v.owner(), TileIndex::from_base(0));
    };
    if !(b.cost.success)(temporary) {
        total.take(Cost(temporary, b.cost));
        return invalid;
    }
    /* Crashed trains can only be cloned before cleanup begins. */
    if v.r#type() == VehicleType::VEH_TRAIN
        && (!v.is_front_engine() || crate::train::Handle::from_vehicle(v).crash_anim_pos() >= 4400)
    {
        total.error(STR_ERROR_VEHICLE_IS_DESTROYED);
        return invalid;
    }
    /* check that we can allocate enough vehicles */
    if !flags.test(DoCommandFlag::Execute) {
        let mut veh_counter = 0_i32;
        let mut part = Some(v);
        while let Some(v) = part {
            veh_counter += 1;
            part = v.next();
        }
        if !crate::vehicle_base::can_allocate_item(c.base.shared, veh_counter as usize) {
            total.error(STR_ERROR_TOO_MANY_VEHICLES_IN_GAME);
            return invalid;
        }
    }
    let mut w_front: Option<VehicleRef> = None;
    let mut w_rear: Option<VehicleRef> = None;
    let mut new_veh_id = invalid;
    loop {
        /* we build the rear ends of multiheaded trains with the front ones */
        if v.r#type() != VehicleType::VEH_TRAIN
            || !crate::ground_vehicle::is_rear_dualheaded(v.subtype())
        {
            /* In case we're building a multi headed vehicle and the maximum number of
             * vehicles is almost reached (e.g. max trains - 1) not all vehicles would
             * be cloned. When the non-primary engines were build they were seen as
             * 'new' vehicles whereas they would immediately be joined with a primary
             * engine. This caused the vehicle to be not build as 'the limit' had been
             * reached, resulting in partially build vehicles and such. */
            let build_flags = if flags.test(DoCommandFlag::Execute) && !v.is_primary_vehicle() {
                flags.with(DoCommandFlags::from_element(DoCommandFlag::AutoReplace))
            } else {
                flags
            };
            let engine = v.engine_type();
            let built = crate::command::command_do(
                b.commands,
                Cost(part, b.cost),
                tile,
                build_flags,
                |build_flags| unsafe {
                    build::cmd_build_vehicle(
                        s.build,
                        part,
                        temporary,
                        refit_temporary,
                        build_flags,
                        build::CmdBuildVehicle {
                            tile,
                            eid: engine,
                            use_free_vehicles: false,
                            cargo: CargoType::INVALID_CARGO,
                            client_id: ClientID::INVALID_CLIENT_ID,
                        },
                    )
                },
            );
            new_veh_id = built.id;
            if !(b.cost.success)(part) {
                /* Can't build a part, then sell the stuff we already made; clear up the mess */
                if let Some(w_front) = w_front {
                    crate::witness::hit(crate::witness::VT_CLONE_BUILD_SELL);
                    unsafe { sell(s, temporary, flags, w_front) };
                }
                total.take(Cost(part, b.cost));
                return invalid;
            }
            total.add_cost((b.cost.money)(part));
            if flags.test(DoCommandFlag::Execute) {
                let Some(w) = crate::vehicle_base::get_asserted(
                    &b.groups.vehicles.orders().scheduler().pool(),
                    VehicleID::from_base(new_veh_id),
                ) else {
                    crate::services_assert::not_reached()
                };
                if v.r#type() == VehicleType::VEH_TRAIN
                    && crate::train::Handle::from_vehicle(v)
                        .flags()
                        .test(crate::train::VehicleRailFlag::Flipped)
                {
                    /* Only copy the reverse state if neither old or new vehicle implements reverse-on-build probability callback. */
                    if crate::newgrf_vehicle::test_vehicle_build_probability(
                        newgrf,
                        Some(v),
                        v.engine_type(),
                        crate::newgrf_vehicle::BuildProbabilityType::Reversed,
                    )
                    .is_none()
                        && crate::newgrf_vehicle::test_vehicle_build_probability(
                            newgrf,
                            Some(w),
                            w.engine_type(),
                            crate::newgrf_vehicle::BuildProbabilityType::Reversed,
                        )
                        .is_none()
                    {
                        let w_train = crate::train::Handle::from_vehicle(w);
                        w_train
                            .set_flags(w_train.flags().set(crate::train::VehicleRailFlag::Flipped));
                    }
                }
                if v.r#type() == VehicleType::VEH_TRAIN && !v.is_front_engine() {
                    /* this s a train car
                     * add this unit to the end of the train */
                    let moved = unsafe {
                        super::rail::nested_move_rail_vehicle(
                            s.build,
                            part,
                            flags,
                            super::rail::CmdMoveRailVehicle {
                                src_veh: w.index(),
                                dest_veh: w_rear
                                    .unwrap_or_else(|| crate::services_assert::not_reached())
                                    .index(),
                                move_chain: true,
                            },
                        )
                    };
                    if !moved {
                        /* The train can't be joined to make the same consist as the original.
                         * Sell what we already made (clean up) and return an error.           */
                        crate::witness::hit(crate::witness::VT_CLONE_JOIN_SELL);
                        // A train car follows its front engine, which set `w_front`.
                        let w_front =
                            w_front.unwrap_or_else(|| crate::services_assert::not_reached());
                        unsafe {
                            sell(s, temporary, flags, w_front);
                            sell(s, temporary, flags, w);
                        }
                        // return error and the message returned from CMD_MOVE_RAIL_VEHICLE
                        total.take(Cost(part, b.cost));
                        return invalid;
                    }
                } else {
                    /* this is a front engine or not a train. */
                    w_front = Some(w);
                    w.set_service_interval(v.get_service_interval());
                    w.set_service_interval_is_custom(v.service_interval_is_custom());
                    w.set_service_interval_is_percent(v.service_interval_is_percent());
                }
                w_rear = Some(w); // trains needs to know the last car in the train, so they can add more in next loop
            }
        }
        if v.r#type() != VehicleType::VEH_TRAIN {
            break;
        }
        let Some(next) = v.next_vehicle() else {
            break;
        };
        v = next;
    }
    // Each execution built a front, which set `w_front`; a test run builds none.
    let built = |w_front: Option<VehicleRef>| {
        w_front.unwrap_or_else(|| crate::services_assert::not_reached())
    };
    if flags.test(DoCommandFlag::Execute) && v_front.r#type() == VehicleType::VEH_TRAIN {
        /* for trains this needs to be the front engine due to the callback function */
        new_veh_id = built(w_front).index().base();
    }
    if flags.test(DoCommandFlag::Execute) {
        /* Cloned vehicles belong to the same group */
        unsafe { copy_group(s, temporary, flags, v_front, built(w_front)) };
    }
    /* Take care of refitting. */
    let mut w = w_front;
    let mut v = v_front;
    /* Both building and refitting are influenced by newgrf callbacks, which
     * makes it impossible to accurately estimate the cloning costs. In
     * particular, it is possible for engines of the same type to be built with
     * different numbers of articulated parts, so when refitting we have to
     * loop over real vehicles first, and then the articulated parts of those
     * vehicles in a different loop. */
    loop {
        loop {
            if flags.test(DoCommandFlag::Execute) {
                native_assert!(w.is_some());
                // The assertion above, or the original's dereference, guards `w`.
                let cw = w.unwrap_or_else(|| crate::services_assert::not_reached());
                /* Find out what's the best sub type */
                let subtype = (c.transactions.get_best_fitting_sub_type)(v, cw, v.cargo_type());
                if cw.cargo_type() != v.cargo_type() || cw.cargo_subtype() != subtype {
                    let id = cw.index();
                    let cargo = v.cargo_type();
                    crate::command::command_do(
                        b.commands,
                        Cost(part, b.cost),
                        crate::tile_type::TileIndex::from_base(0),
                        flags,
                        |flags| unsafe {
                            refit::cmd_refit_vehicle(
                                r,
                                part,
                                temporary,
                                flags,
                                refit::CmdRefitVehicle {
                                    veh_id: id,
                                    new_cargo_type: cargo,
                                    new_subtype: subtype,
                                    auto_refit: false,
                                    only_this: true,
                                    num_vehicles: 0,
                                },
                            )
                        },
                    );
                    if (b.cost.success)(part) {
                        total.add_cost((b.cost.money)(part));
                    }
                }
                if crate::vehicle_base::is_ground_vehicle(cw.r#type()) && cw.has_articulated_part()
                {
                    w = cw.get_next_articulated_part();
                } else {
                    break;
                }
            } else {
                let e = r.vehicle_engine(v.0.as_ptr());
                let initial_cargo = if crate::engine_capabilities::can_carry_cargo(e) {
                    e.get_default_cargo_type()
                } else {
                    CargoType::INVALID_CARGO
                };
                if v.cargo_type() != initial_cargo
                    && crate::cargo_type::is_valid_cargo_type(initial_cargo)
                {
                    unsafe {
                        refit::get_refit_cost(
                            r,
                            part,
                            None,
                            v.engine_type(),
                            v.cargo_type(),
                            v.cargo_subtype(),
                        )
                    };
                    total.add_cost_from(Cost(part, b.cost));
                }
            }
            if crate::vehicle_base::is_ground_vehicle(v.r#type()) && v.has_articulated_part() {
                // `HasArticulatedPart()` has just found the part.
                v = v
                    .get_next_articulated_part()
                    .expect("has_articulated_part guarantees a next part");
            } else {
                break;
            }
        }
        if flags.test(DoCommandFlag::Execute) && v.r#type() == VehicleType::VEH_TRAIN {
            w = built(w).next_vehicle();
        }
        if v.r#type() != VehicleType::VEH_TRAIN {
            break;
        }
        let Some(next) = v.next_vehicle() else {
            break;
        };
        v = next;
    }
    if flags.test(DoCommandFlag::Execute) {
        let w_front = built(w_front);
        /*
         * Set the orders of the vehicle. Cannot do it earlier as we need
         * the vehicle refitted before doing this, otherwise the moved
         * cargo types might not match (passenger vs non-passenger)
         */
        unsafe { orders(s, part, flags, share, v_front, w_front) };
        if !(b.cost.success)(part) {
            /* The vehicle has already been bought, so now it must be sold again. */
            unsafe { sell(s, temporary, flags, w_front) };
            total.take(Cost(part, b.cost));
            return invalid;
        }
        /* Now clone the vehicle's name, if it has one. */
        if v_front.name().size != 0 {
            unsafe {
                super::clone_name::clone_name(c, s.parse_suffix, v_front, w_front);
            };
        }
        /* Since we can't estimate the cost of cloning a vehicle accurately we must
         * check whether the company has enough money manually. */
        if !crate::company::check_company_has_money(
            b.commands.shared,
            b.commands.finance,
            Cost(out, b.cost),
        ) {
            /* The vehicle has already been bought, so now it must be sold again. */
            unsafe { sell(s, temporary, flags, w_front) };
            return invalid;
        }
    }
    new_veh_id
}
/// # Safety
/// As `cmd_clone_vehicle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_vehicle_clone(
    s: &Services,
    out: *mut CommandCost,
    part: *mut CommandCost,
    temporary: *mut CommandCost,
    refit_temporary: *mut CommandCost,
    flags: u16,
    tile: u32,
    id: u32,
    share: bool,
) -> u32 {
    unsafe {
        cmd_clone_vehicle(
            s,
            out,
            part,
            temporary,
            refit_temporary,
            DoCommandFlags::from_base(flags),
            CmdCloneVehicle {
                tile: TileIndex::from_base(tile),
                veh_id: VehicleID::from_base(id),
                share_orders: share,
            },
        )
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleCloneServices" ["probe"] => Services {
        build, parse_suffix,
    };
}
