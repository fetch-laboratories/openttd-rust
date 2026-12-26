/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Rail vehicle construction and depot consist transactions: the original `train_cmd.cpp`
//! bodies from `GetFreeWagonsInDepot` through `CmdSellRailWagon`. Records carry chain links
//! and moved fields; shells keep the rest. Rust owns control flow, the temporary backup lists
//! and the free-wagon order.
#![allow(clippy::many_single_char_names, clippy::too_many_lines)]
use super::{CommonServices, TransactionServices, build, construct, refit};
use crate::cargo_type::is_valid_cargo_type;
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_func::current_company;
use crate::direction_type::DiagDirection;
use crate::endian_buffer::command_args;
use crate::engine::Lifecycle;
use crate::engine_type::EngineID;
use crate::engine_type::RailVehicleTypes;
use crate::fleet::GroupServices;
use crate::ground_vehicle as gv;
use crate::network_type::ClientID;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_callbacks::CALLBACK_FAILED;
use crate::newgrf_debug::delete_newgrf_inspect_window;
use crate::newgrf_text_type::GRFStringID;
use crate::raw_field::{read_field, write_field};
use crate::services::{CommandCost, Cost};
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::station_type::StationID;
use crate::strings_type::StringID;
use crate::tile_type::TILE_SIZE;
use crate::tile_type::TileIndex;
use crate::track_type::TrackBits;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::{VehState, VehStates, VehicleRecord};
use crate::vehicle_func::get_free_unit_number;
use crate::vehicle_gui::VehicleInvalidateWindowData;
use crate::vehicle_type::VehicleID;
use crate::vehicle_type::VehicleType;
use crate::widgets::vehicle_widget::VehicleViewWidgets;
use crate::window_func::{
    close_window_by_id, invalidate_window_data, set_window_dirty, set_window_widget_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::mem::MaybeUninit;
use std::ptr;

/// A nullable canonical record.
type R = *mut VehicleRecord;

crate::abi::service_table! {
    fn abi_service_table;
    /// The native window calls of the rail vehicle commands.
    "OpenTTDRailConstructionServices" ["rail_construction"] => pub struct Services {
        /// `InvalidateWindowData(WC_VEHICLE_DEPOT, tile)` and
        /// `InvalidateWindowClassesData(WC_TRAINS_LIST, 0)`.
        pub depot_changed: extern "C" fn(u32),
    }
}

use crate::economy_type::ExpensesType;
use crate::random_func;
use crate::table::strings::{
    STR_ERROR_INCOMPATIBLE_RAIL_TYPES, STR_ERROR_NO_MORE_SPACE_FOR_ORDERS,
    STR_ERROR_REAR_ENGINE_FOLLOW_FRONT, STR_ERROR_TOO_MANY_VEHICLES_IN_GAME,
    STR_ERROR_TRAIN_TOO_LONG, STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT, STR_NULL,
};
use crate::train::CCF_ARRANGE;

/// Resolved immutable service tables; holds no world or owner borrow.
#[derive(Clone, Copy)]
struct Ctx {
    s: &'static Services,
    b: &'static build::Services,
    r: &'static refit::Services,
    c: &'static CommonServices,
    t: &'static TransactionServices,
    g: &'static GroupServices,
}
// Field reads keep the original member-call shape at each use.
#[allow(clippy::unused_self)]
impl Ctx {
    fn new(b: &'static build::Services) -> Self {
        let s = b.rail;
        let r = b.refit;
        let c = r.common;
        Self {
            s,
            b,
            r,
            c,
            t: c.base,
            g: c.base.groups,
        }
    }
    /// `new Train()`.
    fn new_train(self) -> VehicleRef {
        (self.c.vehicles.new_vehicle)(VehicleType::VEH_TRAIN)
    }
    fn subtype(self, v: R) -> u8 {
        read_field!(v, subtype)
    }
    fn set_subtype(self, v: R, f: fn(u8) -> u8) {
        write_field!(v, subtype, f(self.subtype(v)));
    }
    fn is_engine(self, v: R) -> bool {
        gv::is_engine(self.subtype(v))
    }
    fn is_front(self, v: R) -> bool {
        Self::vref(v).is_front_engine()
    }
    fn is_articulated(self, v: R) -> bool {
        Self::vref(v).is_articulated_part()
    }
    fn is_multiheaded(self, v: R) -> bool {
        gv::is_multiheaded(self.subtype(v))
    }
    fn is_rear(self, v: R) -> bool {
        gv::is_rear_dualheaded(self.subtype(v))
    }
    fn length(self, v: R) -> u8 {
        Self::vref(v).gcache().cached_veh_length()
    }
    fn next(self, v: R) -> R {
        read_field!(v, next)
    }
    fn previous(self, v: R) -> R {
        read_field!(v, previous)
    }
    fn first(self, v: R) -> R {
        read_field!(v, first)
    }
    /// `Vehicle::Last`.
    fn last(self, v: R) -> R {
        Self::vref(v).last().0.as_ptr()
    }
    /// `Vehicle::GetNextVehicle`.
    fn next_vehicle(self, v: R) -> R {
        Self::vref(v)
            .next_vehicle()
            .map_or(ptr::null_mut(), |v| v.0.as_ptr())
    }
    /// `GroundVehicle::GetLastEnginePart`.
    fn last_engine_part(self, v: R) -> R {
        Self::vref(v).last_engine_part().0.as_ptr()
    }
    /// `GroundVehicle::GetFirstEnginePart`.
    fn first_engine_part(self, v: R) -> R {
        Self::vref(v).first_engine_part().0.as_ptr()
    }
    /// `Train::other_multiheaded_part`.
    fn other_multiheaded_part(self, v: R) -> R {
        Self::vref(v)
            .other_multiheaded_part()
            .map_or(ptr::null_mut(), |v| v.0.as_ptr())
    }
    /// A non-null live record.
    fn vref(v: R) -> VehicleRef {
        VehicleRef(ptr::NonNull::new(v).expect("vehicle record pointer is non-null"))
    }
    fn set_next(self, v: R, next: R) {
        // SAFETY: The transaction retains every linked record until explicit deletion.
        unsafe { crate::vehicle_base::set_next(v, next) };
    }
    fn id(self, v: R) -> VehicleID {
        Self::vref(v).index()
    }
    fn engine(self, v: R) -> EngineID {
        Self::vref(v).engine_type()
    }
    fn tile(self, v: R) -> TileIndex {
        Self::vref(v).tile()
    }
    /// `Train::GetIfValid`.
    fn train(self, id: VehicleID) -> R {
        crate::train::get_if_valid(id, self.c.orders).record
    }
    fn consist_changed(self, v: R) {
        crate::train::consist_changed(
            self.r.train,
            self.t.shared,
            crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v)),
            CCF_ARRANGE,
        );
    }
    fn update_group(self, v: R) {
        crate::fleet::update_train_group_id(self.g, Self::vref(v));
    }
    fn count_vehicle(self, v: R, delta: i32) {
        crate::fleet::count_vehicle(self.g, Self::vref(v), delta);
    }
    /// `TestVehicleBuildProbability(v, v->engine_type, Reversed)` and its flag.
    fn reverse_on_build(self, v: R) {
        let prob = crate::newgrf_vehicle::test_vehicle_build_probability(
            self.c.vehicles.newgrf(),
            Some(crate::vehicle::VehicleRef::of(v)),
            self.engine(v),
            crate::newgrf_vehicle::BuildProbabilityType::Reversed,
        );
        if let Some(prob) = prob {
            let train = crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v));
            train.set_flags(if prob {
                train.flags().set(crate::train::VehicleRailFlag::Flipped)
            } else {
                train.flags().reset(crate::train::VehicleRailFlag::Flipped)
            });
        }
    }
}

/// `_vehicle_initial_x_fract[dir]` and `_vehicle_initial_y_fract[dir]`: where on its depot's
/// tile a new rail vehicle stands.
fn vehicle_initial_fract(dir: DiagDirection) -> (u32, u32) {
    const VEHICLE_INITIAL_X_FRACT: [u8; 4] = [10, 8, 4, 8];
    const VEHICLE_INITIAL_Y_FRACT: [u8; 4] = [8, 4, 8, 10];
    let dir = usize::from(dir.to_underlying());
    (
        u32::from(VEHICLE_INITIAL_X_FRACT[dir]),
        u32::from(VEHICLE_INITIAL_Y_FRACT[dir]),
    )
}

/// `GetFreeWagonsInDepot`: get a list of free wagons in a depot.
fn get_free_wagons_in_depot(x: Ctx, tile: TileIndex) -> Vec<VehicleID> {
    struct Visit {
        x: Ctx,
        free: Vec<VehicleID>,
    }
    unsafe extern "C" fn visit(ctx: *mut std::ffi::c_void, handle: VehicleRef) {
        // SAFETY: synchronous traversal; only the caller-local list is mutated.
        let c = unsafe { &mut *ctx.cast::<Visit>() };
        let v = handle.0.as_ptr();
        if handle.r#type() != crate::vehicle_type::VehicleType::VEH_TRAIN {
            return;
        }
        if handle
            .vehstatus()
            .test(crate::vehicle_base::VehState::Crashed)
        {
            return;
        }
        if !gv::is_free_wagon(c.x.subtype(v)) {
            return;
        }
        c.free.push(c.x.id(v));
    }
    let mut ctx = Visit {
        x,
        free: Vec::new(),
    };
    unsafe {
        crate::vehicle_func::vehicles_on_tile(x.t.shared.map(), tile, |v| {
            visit(ptr::from_mut(&mut ctx).cast(), v);
        });
    }
    /* Sort by vehicle index for consistency across clients. */
    ctx.free.sort_unstable();
    ctx.free
}

/// `Command<CMD_MOVE_RAIL_VEHICLE>::Do` from a Rust caller; whether it succeeded.
pub(crate) unsafe fn nested_move_rail_vehicle(
    b: &'static build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdMoveRailVehicle,
) -> bool {
    let t = b.refit.common.base;
    crate::command::command_do(
        t.commands,
        Cost(out, t.cost),
        crate::tile_type::TileIndex::from_base(0),
        flags,
        |f| unsafe {
            cmd_move_rail_vehicle(b, out, f, cmd);
        },
    );
    (t.cost.success)(out)
}

/// Arguments of `CmdBuildRailWagon`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRailWagon {
    pub tile: TileIndex,
    pub e: *const Lifecycle,
}

/// `CmdBuildRailWagon`: build a railroad wagon. `out` doubles as the scratch
/// result of the nested free-chain moves; the original returns a fresh zero
/// cost after them.
unsafe fn cmd_build_rail_wagon(
    x: Ctx,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdBuildRailWagon,
) -> R {
    let CmdBuildRailWagon { tile, e } = cmd;
    /* Check that the wagon can drive on the track in question */
    let railtypes = crate::vehicle::EngineRef::of(e).rail_veh_info().railtypes();
    let tiletype = crate::map_func::World::new(x.t.shared).get_rail_type(tile);
    if !crate::rail::is_compatible_rail_types(railtypes, tiletype) {
        crate::command_func::cmd_error(crate::services::Cost(out, x.t.cost));
        return ptr::null_mut();
    }
    let mut v = ptr::null_mut();
    if flags.test(DoCommandFlag::Execute) {
        let a = x.b.construct.articulated;
        let engine = crate::vehicle::EngineRef::of(e);
        let rvi = engine.rail_veh_info();
        let new = x.new_train();
        v = new.0.as_ptr();
        let train = crate::train::Handle::from_vehicle(new);
        new.set_spritenum(rvi.image_index());

        new.set_engine_type(engine.index());
        new.gcache().set_first_engine(EngineID::Invalid); // needs to be set before first callback

        let world = crate::map_func::World::new(x.t.shared);
        let dir = world.get_rail_depot_direction(tile);

        new.set_direction(crate::direction_func::diag_dir_to_dir(dir));
        new.set_tile(tile);

        let (x_fract, y_fract) = vehicle_initial_fract(dir);
        let x_pos = ((world.dimensions.tile_x(tile) * TILE_SIZE) | x_fract).cast_signed();
        let y_pos = ((world.dimensions.tile_y(tile) * TILE_SIZE) | y_fract).cast_signed();

        new.set_x_pos(x_pos);
        new.set_y_pos(y_pos);
        new.set_z_pos(crate::movement::get_slope_pixel_z(
            x.t.shared, x_pos, y_pos, true,
        ));
        new.set_owner(current_company());
        train.set_track(TrackBits::TRACK_BIT_DEPOT);
        new.set_vehstatus(
            VehStates::from_element(VehState::Hidden)
                .with(VehStates::from_element(VehState::DefaultPalette)),
        );

        x.set_subtype(v, gv::set_wagon);

        x.set_subtype(v, gv::set_free_wagon);
        invalidate_window_data(
            WindowClass::WC_VEHICLE_DEPOT,
            WindowNumber::from(new.tile()),
            0,
            false,
        );

        new.set_cargo_type(engine.get_default_cargo_type());
        native_assert!(is_valid_cargo_type(new.cargo_type()));
        new.set_cargo_cap(u16::from(rvi.capacity()));
        new.set_refit_cap(0);

        train.set_railtypes(rvi.railtypes());

        new.set_date_of_last_service(crate::timer_game_common::economy_date());
        new.set_date_of_last_service_newgrf(crate::timer_game_common::calendar_date());
        new.set_build_year(crate::timer_game_common::calendar_year());
        new.set_sprite_seq(crate::sprites::SPR_IMG_QUERY);
        Ctx::vref(v).set_random_bits(random_func::random() as u16);
        Ctx::vref(v).set_group_id(crate::group_type::GroupID::DEFAULT_GROUP);
        x.reverse_on_build(v);
        unsafe { super::articulated::add_articulated_parts(a, Ctx::vref(v)) };
        a.position(Ctx::vref(v));
        let first = x.first(v);
        x.consist_changed(first);
        x.update_group(x.first(v));
        unsafe { super::articulated::check_consistency_of_articulated_vehicle(a, Ctx::vref(v)) };
        /* Try to connect the vehicle to one of free chains of wagons. */
        for vehicle in get_free_wagons_in_depot(x, tile) {
            if vehicle == x.id(v) {
                continue;
            }
            let w = crate::vehicle_base::get_asserted(
                &x.g.vehicles.orders().scheduler().pool(),
                vehicle,
            )
            .map_or(ptr::null_mut(), |v| v.0.as_ptr());
            if x.engine(w) != x.engine(v) {
                continue; // Must be same type
            }
            if x.first(w) == v {
                continue; // Don't connect to ourself
            }
            let last = x.id(x.last(w));
            if unsafe {
                nested_move_rail_vehicle(
                    x.b,
                    out,
                    DoCommandFlags::from_element(DoCommandFlag::Execute),
                    CmdMoveRailVehicle {
                        src_veh: x.id(v),
                        dest_veh: last,
                        move_chain: true,
                    },
                )
            } {
                crate::witness::hit(crate::witness::VT_RAIL_WAGON_JOIN);
                break;
            }
        }
    }
    (x.t.cost.zero)(out);
    v
}

/// `NormalizeTrainVehInDepot`: move all free vehicles in the depot to the
/// train; `out` is a free caller-owned result.
pub(crate) unsafe fn normalize_train_veh_in_depot(
    b: &'static build::Services,
    out: *mut CommandCost,
    u: VehicleRef,
) {
    let x = Ctx::new(b);
    let u = u.0.as_ptr();
    native_assert!(x.is_engine(u));
    for vehicle in get_free_wagons_in_depot(x, x.tile(u)) {
        if !unsafe {
            nested_move_rail_vehicle(
                b,
                out,
                DoCommandFlags::from_element(DoCommandFlag::Execute),
                CmdMoveRailVehicle {
                    src_veh: vehicle,
                    dest_veh: x.id(u),
                    move_chain: true,
                },
            )
        } {
            break;
        }
        crate::witness::hit(crate::witness::VT_RAIL_NORMALIZE);
    }
}

/// `AddRearEngineToMultiheadedTrain`: build the rear engine of a multiheaded train.
fn add_rear_engine_to_multiheaded_train(x: Ctx, v: R) {
    let a = x.b.construct.articulated;
    let front = Ctx::vref(v);
    let new = x.new_train();
    let u = new.0.as_ptr();
    front.set_value(front.value() >> 1);
    new.set_value(front.value());
    new.set_direction(front.direction());
    new.set_owner(front.owner());
    new.set_tile(front.tile());
    new.set_x_pos(front.x_pos());
    new.set_y_pos(front.y_pos());
    new.set_z_pos(front.z_pos());
    let train = crate::train::Handle::from_vehicle(new);
    train.set_track(TrackBits::TRACK_BIT_DEPOT);
    new.set_vehstatus(front.vehstatus().reset(VehState::Stopped));
    new.set_spritenum(front.spritenum().wrapping_add(1));
    new.set_cargo_type(front.cargo_type());
    new.set_cargo_subtype(front.cargo_subtype());
    new.set_cargo_cap(front.cargo_cap());
    new.set_refit_cap(front.refit_cap());
    train.set_railtypes(crate::train::Handle::from_vehicle(front).railtypes());
    new.set_engine_type(front.engine_type());
    new.set_date_of_last_service(front.date_of_last_service());
    new.set_date_of_last_service_newgrf(front.date_of_last_service_newgrf());
    new.set_build_year(front.build_year());
    new.set_sprite_seq(crate::sprites::SPR_IMG_QUERY);
    Ctx::vref(u).set_random_bits(random_func::random() as u16);
    x.set_subtype(v, gv::set_multiheaded);
    x.set_subtype(u, gv::set_multiheaded);
    x.set_next(v, u);
    x.reverse_on_build(u);
    a.position(Ctx::vref(u));
    /* Now we need to link the front and rear engines together */
    Ctx::vref(v).set_other_multiheaded_part(Some(Ctx::vref(u)));
    Ctx::vref(u).set_other_multiheaded_part(Some(Ctx::vref(v)));
}

/// Arguments of `CmdBuildRailVehicle`.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRailVehicle {
    pub tile: TileIndex,
    pub e: *const Lifecycle,
}

/// `CmdBuildRailVehicle`: build a railroad vehicle at the depot `tile`; returns
/// the new vehicle, or null when only testing or on error.
///
/// # Safety
/// Live native result and engine; new shells stay live and no shell access
/// spans a callback.
pub(crate) unsafe fn cmd_build_rail_vehicle(
    b: &'static build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdBuildRailVehicle,
) -> Option<VehicleRef> {
    let CmdBuildRailVehicle { tile, e } = cmd;
    let x = Ctx::new(b);
    let kind = crate::vehicle::EngineRef::of(e)
        .rail_veh_info()
        .railveh_type();
    if kind == RailVehicleTypes::RAILVEH_WAGON {
        return VehicleRef::of_nullable(unsafe {
            cmd_build_rail_wagon(x, out, flags, CmdBuildRailWagon { tile, e })
        });
    }
    /* Check if depot and new engine uses the same kind of tracks *
     * We need to see if the engine got power on the tile to avoid electric engines in non-electric depots */
    let railtypes = crate::vehicle::EngineRef::of(e).rail_veh_info().railtypes();
    let tiletype = crate::map_func::World::new(x.t.shared).get_rail_type(tile);
    if !crate::rail::has_power_on_rail_types(railtypes, tiletype) {
        crate::command_func::cmd_error(crate::services::Cost(out, x.t.cost));
        return None;
    }
    let mut v = ptr::null_mut();
    if flags.test(DoCommandFlag::Execute) {
        let k: &construct::Services = x.b.construct;
        let a = k.articulated;
        let engine = crate::vehicle::EngineRef::of(e);
        let rvi = engine.rail_veh_info();
        let world = crate::map_func::World::new(x.t.shared);
        let dir = world.get_rail_depot_direction(tile);
        let (x_fract, y_fract) = vehicle_initial_fract(dir);
        let x_pos = (world.dimensions.tile_x(tile) * TILE_SIZE + x_fract).cast_signed();
        let y_pos = (world.dimensions.tile_y(tile) * TILE_SIZE + y_fract).cast_signed();

        let new = x.new_train();
        v = new.0.as_ptr();
        new.set_direction(crate::direction_func::diag_dir_to_dir(dir));
        new.set_tile(tile);
        let company = current_company();
        new.set_owner(company);
        new.set_x_pos(x_pos);
        new.set_y_pos(y_pos);
        new.set_z_pos(crate::movement::get_slope_pixel_z(
            x.t.shared, x_pos, y_pos, true,
        ));
        crate::train::Handle::from_vehicle(new).set_track(TrackBits::TRACK_BIT_DEPOT);
        new.set_vehstatus(
            VehStates::from_element(VehState::Hidden)
                .with(VehStates::from_element(VehState::Stopped))
                .with(VehStates::from_element(VehState::DefaultPalette)),
        );
        new.set_spritenum(rvi.image_index());
        new.set_cargo_type(engine.get_default_cargo_type());
        native_assert!(is_valid_cargo_type(new.cargo_type()));
        new.set_cargo_cap(u16::from(rvi.capacity()));
        new.set_refit_cap(0);
        new.set_last_station_visited(StationID::Invalid);
        new.set_last_loading_station(StationID::Invalid);

        new.set_engine_type(engine.index());
        new.gcache().set_first_engine(EngineID::Invalid); // needs to be set before first callback

        new.set_reliability(engine.reliability());
        new.set_reliability_spd_dec(engine.reliability_spd_dec());
        Ctx::vref(v).set_max_age(crate::engine_capabilities::get_life_length_in_days(engine));
        crate::train::Handle::from_record(v).set_railtypes(engine.rail_veh_info().railtypes());
        Ctx::vref(v)
            .set_service_interval(x.t.interval_default(company, VehicleType::VEH_TRAIN) as u16);
        Ctx::vref(v).set_date_of_last_service(crate::timer_game_common::economy_date());
        Ctx::vref(v).set_date_of_last_service_newgrf(crate::timer_game_common::calendar_date());
        Ctx::vref(v).set_build_year(crate::timer_game_common::calendar_year());
        Ctx::vref(v).set_sprite_seq(crate::sprites::SPR_IMG_QUERY);
        Ctx::vref(v).set_random_bits(random_func::random() as u16);
        if crate::vehicle::EngineRef::of(e)
            .flags()
            .test(crate::engine_type::EngineFlag::ExclusivePreview)
        {
            Ctx::vref(v).set_vehicle_flag(crate::base_consist::VehicleFlag::BuiltAsPrototype, true);
        }
        Ctx::vref(v).set_service_interval_is_percent(x.t.interval_is_percent(company));
        Ctx::vref(v).set_group_id(crate::group_type::GroupID::DEFAULT_GROUP);
        x.set_subtype(v, gv::set_front_engine);
        x.set_subtype(v, gv::set_engine);
        x.reverse_on_build(v);
        a.position(Ctx::vref(v));
        if kind == RailVehicleTypes::RAILVEH_MULTIHEAD {
            crate::witness::hit(crate::witness::VT_RAIL_MULTIHEAD);
            add_rear_engine_to_multiheaded_train(x, v);
        } else {
            unsafe { super::articulated::add_articulated_parts(a, Ctx::vref(v)) };
        }
        x.consist_changed(v);
        x.update_group(v);
        unsafe { super::articulated::check_consistency_of_articulated_vehicle(a, Ctx::vref(v)) };
    }
    (x.t.cost.zero)(out);
    VehicleRef::of_nullable(v)
}

/// `FindGoodVehiclePos`: find a free wagon chain in the depot whose engines
/// match `src`'s, to drag it onto.
fn find_good_vehicle_pos(x: Ctx, src: R) -> R {
    let eng = x.engine(src);
    for vehicle in get_free_wagons_in_depot(x, x.tile(src)) {
        let dst =
            crate::vehicle_base::get_asserted(&x.g.vehicles.orders().scheduler().pool(), vehicle)
                .map_or(ptr::null_mut(), |v| v.0.as_ptr());
        /* check so all vehicles in the line have the same engine. */
        let mut t = dst;
        while x.engine(t) == eng {
            t = x.next(t);
            if t.is_null() {
                return dst;
            }
        }
    }
    ptr::null_mut()
}

/// `MakeTrainBackup`: make a backup of a train into a train list; a local list,
/// as the original's `TrainList`.
fn make_train_backup(x: Ctx, mut t: R) -> Vec<R> {
    let mut list = Vec::new();
    while !t.is_null() {
        list.push(t);
        t = x.next(t);
    }
    list
}
/// `RestoreTrainBackup`: restore the train from the backup list.
fn restore_train_backup(x: Ctx, list: &[R]) {
    /* No train, nothing to do. */
    if list.is_empty() {
        return;
    }
    let mut prev: R = ptr::null_mut();
    /* Iterate over the list and rebuild it. */
    for &t in list {
        if prev.is_null() {
            /* Make sure the head of the train is always the first in the chain. */
            let previous = x.previous(t);
            if !previous.is_null() {
                x.set_next(previous, ptr::null_mut());
            }
        } else {
            x.set_next(prev, t);
        }
        prev = t;
    }
}
/// `RemoveFromConsist`: unlink a part, or the chain from it, from its train.
fn remove_from_consist(x: Ctx, part: R, chain: bool) {
    let tail = if chain {
        x.last(part)
    } else {
        x.last_engine_part(part)
    };
    /* Unlink at the front, but make it point to the next
     * vehicle after the to be remove part. */
    let previous = x.previous(part);
    if !previous.is_null() {
        x.set_next(previous, x.next(tail));
    }
    /* Unlink at the back */
    x.set_next(tail, ptr::null_mut());
}
/// `InsertInConsist`: inserts a chain into the train at dst.
fn insert_in_consist(x: Ctx, dst: R, chain: R) {
    /* We do not want to add something in the middle of an articulated part. */
    native_assert!(
        !dst.is_null() && {
            let next = x.next(dst);
            next.is_null() || !x.is_articulated(next)
        }
    );
    x.set_next(x.last(chain), x.next(dst));
    x.set_next(dst, chain);
}
/// `NormaliseDualHeads`: normalise the dual heads in the train, i.e. if one is
/// missing move that one to this train.
fn normalise_dual_heads(x: Ctx, mut t: R) {
    while !t.is_null() {
        if x.is_multiheaded(t) && x.is_engine(t) {
            /* Make sure that there are no free cars before next engine */
            let mut u = t;
            loop {
                let next = x.next(u);
                if next.is_null() || x.is_engine(next) {
                    break;
                }
                u = next;
            }
            let other = x.other_multiheaded_part(t);
            if u != other {
                /* Remove the part from the 'wrong' train */
                remove_from_consist(x, other, false);
                crate::witness::hit(crate::witness::VT_RAIL_DUAL_HEADS);
                /* And add it to the 'right' train */
                insert_in_consist(x, u, other);
            }
        }
        t = x.next_vehicle(t);
    }
}
/// `NormaliseSubtypes`: normalise the sub types of the parts in this chain.
fn normalise_subtypes(x: Ctx, chain: R) {
    /* Nothing to do */
    if chain.is_null() {
        return;
    }
    /* We must be the first in the chain. */
    native_assert!(x.previous(chain).is_null());
    /* Set the appropriate bits for the first in the chain. */
    if gv::is_wagon(x.subtype(chain)) {
        x.set_subtype(chain, gv::set_free_wagon);
    } else {
        native_assert!(x.is_engine(chain));
        x.set_subtype(chain, gv::set_front_engine);
    }
    /* Now clear the bits for the rest of the chain */
    let mut t = x.next(chain);
    while !t.is_null() {
        x.set_subtype(t, gv::clear_free_wagon);
        x.set_subtype(t, gv::clear_front_engine);
        t = x.next(t);
    }
}

/// `CheckNewTrain`: check/validate whether we may actually build a new train;
/// `Some` is the `CommandCost(StringID)` error.
/// All vehicles are/were heads of their chains.
fn check_new_train(x: Ctx, original_dst: R, dst: R, original_src: R, src: R) -> Option<StringID> {
    /* Just add 'new' engines and subtract the original ones.
     * If that's less than or equal to 0 we can be sure we did
     * not add any engines (read: trains) along the way. */
    let engine = |v: R| i32::from(!v.is_null() && x.is_engine(v));
    if engine(src) + engine(dst) - engine(original_src) - engine(original_dst) <= 0 {
        return None;
    }
    /* Get a free unit number and check whether it's within the bounds.
     * There will always be a maximum of one new train. */
    if get_free_unit_number(x.t.shared, VehicleType::VEH_TRAIN)
        <= settings_game().vehicle.max_trains.get()
    {
        return None;
    }
    Some(STR_ERROR_TOO_MANY_VEHICLES_IN_GAME)
}
/// `CheckTrainAttachment`: check whether the train parts can be attached. An
/// error leaves the chain split, exactly as the original; every caller
/// restores its backup.
fn check_train_attachment(x: Ctx, mut t: R) -> Option<StringID> {
    /* No multi-part train, no need to check. */
    if t.is_null() || x.next(t).is_null() {
        return None;
    }
    /* The maximum length for a train. For each part we decrease this by one
     * and if the result is negative the train is simply too long. */
    // Unsigned `uint8_t * uint` arithmetic, then the original's `int` conversion.
    let mut allowed_len = (u32::from(settings_game().vehicle.max_train_length.get()) * TILE_SIZE)
        .wrapping_sub(u32::from(x.length(t)))
        .cast_signed();
    /* For free-wagon chains, check if they are within the max_train_length limit. */
    if !x.is_engine(t) {
        t = x.next(t);
        while !t.is_null() {
            allowed_len -= i32::from(x.length(t));
            t = x.next(t);
        }
        if allowed_len < 0 {
            return Some(STR_ERROR_TRAIN_TOO_LONG);
        }
        return None;
    }
    let head = t;
    let mut prev = t;
    /* Break the prev -> t link so it always holds within the loop. */
    t = x.next(t);
    x.set_next(prev, ptr::null_mut());
    /* Make sure the cache is cleared. */
    crate::newgrf_vehicle::invalidate_newgrf_cache(Ctx::vref(head));
    while !t.is_null() {
        allowed_len -= i32::from(x.length(t));
        let next = x.next(t);
        /* Unlink the to-be-added piece; it is already unlinked from the previous
         * part due to the fact that the prev -> t link is broken. */
        x.set_next(t, ptr::null_mut());
        /* Don't check callback for articulated or rear dual headed parts */
        if !x.is_articulated(t) && !x.is_rear(t) {
            /* Back up and clear the first_engine data to avoid using wagon override group */
            let cache = Ctx::vref(t).gcache();
            let first_engine = cache.first_engine();
            cache.set_first_engine(crate::engine_type::EngineID::Invalid);
            /* We don't want the cache to interfere. head's cache is cleared before
             * the loop and after each callback does not need to be cleared here. */
            crate::newgrf_vehicle::invalidate_newgrf_cache(Ctx::vref(t));
            let mut regs100 = MaybeUninit::<i32>::uninit();
            let callback = crate::newgrf_vehicle::get_vehicle_callback_parent(
                x.c.vehicles.newgrf(),
                &crate::newgrf_vehicle::VehicleCallbackParent {
                    callback: crate::newgrf_callbacks::CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH,
                    param1: 0,
                    param2: 0,
                    engine: x.engine(head),
                    v: Some(Ctx::vref(t)),
                    parent: Some(Ctx::vref(head)),
                    regs100: crate::newgrf_spritegroup::RegisterSpan::from(core::slice::from_mut(
                        &mut regs100,
                    )),
                },
            );
            /* Restore original first_engine data */
            Ctx::vref(t).gcache().set_first_engine(first_engine);
            /* We do not want to remember any cached variables from the test run */
            crate::newgrf_vehicle::invalidate_newgrf_cache(Ctx::vref(t));
            crate::newgrf_vehicle::invalidate_newgrf_cache(Ctx::vref(head));
            if callback != CALLBACK_FAILED {
                /* A failing callback means everything is okay */
                let mut error = STR_NULL;
                let grf_text = |n: u32| {
                    x.c.grf_text(Ctx::vref(head), GRFStringID::GRFSTR_MISC_GRF_TEXT + n)
                };
                if x.c.engine_grf_version(Ctx::vref(head)) < 8 {
                    if callback == 0xFD {
                        error = STR_ERROR_INCOMPATIBLE_RAIL_TYPES;
                    }
                    if callback < 0xFD {
                        error = grf_text(u32::from(callback));
                    }
                    if callback >= 0x100 {
                        x.c.vehicles.unknown_callback_result(
                            Ctx::vref(head).get_engine(x.c.vehicles),
                            crate::newgrf_callbacks::CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH,
                            callback,
                        );
                    }
                } else if callback < 0x400 {
                    error = grf_text(u32::from(callback));
                } else {
                    match callback {
                        // 0x400: allow if railtypes match (always the case for OpenTTD); 0x401: allow
                        0x400 | 0x401 => (),
                        0x40F => {
                            // The original reads register 100 only for this result.
                            error = x.c.grf_text(
                                Ctx::vref(head),
                                GRFStringID::from_base(unsafe { regs100.assume_init() } as u32),
                            );
                        }
                        // unknown reason, or 0x402: disallow attaching
                        _ => error = STR_ERROR_INCOMPATIBLE_RAIL_TYPES,
                    }
                }
                if error != STR_NULL {
                    return Some(error);
                }
            }
        }
        /* And link it to the new part. */
        x.set_next(prev, t);
        prev = t;
        t = next;
    }
    if allowed_len < 0 {
        return Some(STR_ERROR_TRAIN_TOO_LONG);
    }
    None
}
/// `ValidateTrains`: validate whether we are going to create valid trains.
/// All vehicles are/were heads of their chains.
fn validate_trains(
    x: Ctx,
    original_dst: R,
    dst: R,
    original_src: R,
    src: R,
    check_limit: bool,
) -> Option<StringID> {
    /* Check whether we may actually construct the trains. */
    let error = check_train_attachment(x, src);
    if error.is_some() {
        return error;
    }
    let error = check_train_attachment(x, dst);
    if error.is_some() {
        return error;
    }
    /* Check whether we need to build a new train. */
    if check_limit {
        check_new_train(x, original_dst, dst, original_src, src)
    } else {
        None
    }
}
/// `ArrangeTrains`: arrange the trains in the wanted way.
fn arrange_trains(x: Ctx, dst_head: &mut R, dst: R, src_head: &mut R, src: R, move_chain: bool) {
    /* First determine the front of the two resulting trains */
    if *src_head == *dst_head {
        /* If we aren't moving part(s) to a new train, we are just moving the
         * front back and there is not destination head. */
        *dst_head = ptr::null_mut();
    } else if dst_head.is_null() {
        /* If we are moving to a new train the head of the move train would become
         * the head of the new vehicle. */
        *dst_head = src;
    }
    if src == *src_head {
        /* If we are moving the front of a train then we are, in effect, creating
         * a new head for the train. Point to that. Unless we are moving the whole
         * train in which case there is not 'source' train anymore.
         * In case we are a multiheaded part we want the complete thing to come
         * with us, so src->GetNextUnit(), however... when we are e.g. a wagon
         * that is followed by a rear multihead we do not want to include that. */
        *src_head = if move_chain {
            ptr::null_mut()
        } else if x.is_multiheaded(src) {
            Ctx::vref(src)
                .next_unit()
                .map_or(ptr::null_mut(), |v| v.0.as_ptr())
        } else {
            x.next_vehicle(src)
        };
    }
    /* Now it's just simply removing the part that we are going to move from the
     * source train and *if* the destination is a not a new train add the chain
     * at the destination location. */
    remove_from_consist(x, src, move_chain);
    if *dst_head != src {
        insert_in_consist(x, dst, src);
    }
    /* Now normalise the dual heads, that is move the dual heads around in such
     * a way that the head and rear of a dual head are in the same train */
    normalise_dual_heads(x, *src_head);
    normalise_dual_heads(x, *dst_head);
}
/// `NormaliseTrainHead`: normalise the head of the train again, i.e. that is
/// tell the world that we have changed and update all kinds of variables.
fn normalise_train_head(x: Ctx, head: R) {
    /* Not much to do! */
    if head.is_null() {
        return;
    }
    /* Tell the 'world' the train changed. */
    x.consist_changed(head);
    x.update_group(head);
    /* Not a front engine, i.e. a free wagon chain. No need to do more. */
    if !x.is_front(head) {
        return;
    }
    /* Update the refit button and window */
    let id = WindowNumber::from(x.id(head));
    invalidate_window_data(
        WindowClass::WC_VEHICLE_REFIT,
        id,
        VehicleInvalidateWindowData::VIWD_CONSIST_CHANGED.to_underlying(),
        false,
    );
    set_window_widget_dirty(
        WindowClass::WC_VEHICLE_VIEW,
        id,
        VehicleViewWidgets::WID_VV_REFIT.to_underlying(),
    );
    /* If we don't have a unit number yet, set one. */
    let head = Ctx::vref(head);
    if head.unitnumber() != 0 {
        return;
    }
    head.set_unitnumber(
        CompanyRef::get(x.t.shared, head.owner())
            .freeunits(head.r#type())
            .use_id(get_free_unit_number(x.t.shared, VehicleType::VEH_TRAIN)),
    );
}
/// `new_head->orders = old->orders`.
fn take_orders(new_head: R, old: R) {
    let orders = crate::vehicle_base::orders(old);
    let view = read_field!(new_head, orders);
    write_field!(view, orders, orders);
}
fn add_to_shared(x: Ctx, v: R, chain: R) {
    crate::orders::add_to_shared(
        crate::vehicle::VehicleRef::of(v),
        crate::vehicle::VehicleRef::of(chain),
        x.c.orders,
    );
}
/// `DeleteVehicleOrders(v)` with its default arguments.
fn delete_orders(x: Ctx, v: R) {
    crate::orders::delete_vehicle_orders(
        crate::vehicle::VehicleRef::of(v),
        false,
        true,
        x.c.orders,
    );
}
fn mark_dirty(x: Ctx, v: R) {
    crate::train::mark_dirty(
        x.r.train,
        x.t.shared,
        crate::train::Handle::from_vehicle(crate::vehicle::VehicleRef::of(v)),
    );
}

/// `CmdMoveRailVehicle`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdMoveRailVehicle {
    /// Source vehicle index.
    pub(crate) src_veh: VehicleID,
    /// What wagon to put the source wagon AFTER, `INVALID_VEHICLE` to make a new line.
    pub(crate) dest_veh: VehicleID,
    /// Move all vehicles following the source vehicle.
    pub(crate) move_chain: bool,
}

command_args!(CMD_MOVE_RAIL_VEHICLE: CmdMoveRailVehicle {
    src_veh, dest_veh, move_chain,
}, location);

impl PostedCommand for CmdMoveRailVehicle {
    #[expect(
        unsafe_code,
        reason = "the synchronous command over process-lifetime tables and live results"
    )]
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        // SAFETY: The module's contract: live results and process-lifetime tables.
        unsafe { cmd_move_rail_vehicle(crate::command_post::vehicle_build(), out.0, flags, *self) };
    }
}

/// `CmdMoveRailVehicle`: move a rail vehicle around inside the depot.
/// `DoCommandFlag::AutoReplace` is set when autoreplace tries to undo its
/// modifications or moves vehicles to temporary locations inside the depot.
///
/// # Safety
/// Live caller-owned native result; vehicles stay live through the command.
pub(crate) unsafe fn cmd_move_rail_vehicle(
    b: &'static build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdMoveRailVehicle,
) {
    let CmdMoveRailVehicle {
        src_veh,
        dest_veh,
        move_chain,
    } = cmd;
    let x = Ctx::new(b);
    let s = x.s;
    let cost = x.t.cost;
    let mut src = x.train(src_veh);
    if src.is_null() {
        return crate::command_func::cmd_error(crate::services::Cost(out, cost));
    }
    unsafe {
        x.t.commands
            .ownership(out, Ctx::vref(src).owner(), TileIndex::from_base(0));
    };
    if !(cost.success)(out) {
        return;
    }
    /* Do not allow moving crashed vehicles inside the depot, it is likely to cause asserts later */
    if Ctx::vref(src)
        .vehstatus()
        .test(crate::vehicle_base::VehState::Crashed)
    {
        return crate::command_func::cmd_error(crate::services::Cost(out, cost));
    }
    /* if nothing is selected as destination, try and find a matching vehicle to drag to. */
    let mut dst;
    if dest_veh == VehicleID::Invalid {
        dst = if x.is_engine(src) || flags.test(DoCommandFlag::AutoReplace) {
            ptr::null_mut()
        } else {
            find_good_vehicle_pos(x, src)
        };
    } else {
        dst = x.train(dest_veh);
        if dst.is_null() {
            return crate::command_func::cmd_error(crate::services::Cost(out, cost));
        }
        unsafe {
            x.t.commands
                .ownership(out, Ctx::vref(dst).owner(), TileIndex::from_base(0));
        };
        if !(cost.success)(out) {
            return;
        }
        /* Do not allow appending to crashed vehicles, too */
        if Ctx::vref(dst)
            .vehstatus()
            .test(crate::vehicle_base::VehState::Crashed)
        {
            return crate::command_func::cmd_error(crate::services::Cost(out, cost));
        }
    }
    /* if an articulated part is being handled, deal with its parent vehicle */
    src = x.first_engine_part(src);
    if !dst.is_null() {
        dst = x.first_engine_part(dst);
    }
    /* don't move the same vehicle.. */
    if src == dst {
        return (cost.zero)(out);
    }
    /* locate the head of the two chains */
    let mut src_head = x.first(src);
    let mut dst_head;
    if dst.is_null() {
        dst_head = ptr::null_mut();
    } else {
        dst_head = x.first(dst);
        if x.tile(dst_head) != x.tile(src_head) {
            return crate::command_func::cmd_error(crate::services::Cost(out, cost));
        }
        /* Now deal with articulated part of destination wagon */
        dst = x.last_engine_part(dst);
    }
    if x.is_rear(src) {
        return (cost.error)(out, STR_ERROR_REAR_ENGINE_FOLLOW_FRONT.base());
    }
    /* When moving all wagons, we can't have the same src_head and dst_head */
    if move_chain && src_head == dst_head {
        return (cost.zero)(out);
    }
    /* When moving a multiheaded part to be place after itself, bail out. */
    if !move_chain && !dst.is_null() && x.is_rear(dst) && src == x.other_multiheaded_part(dst) {
        return (cost.zero)(out);
    }
    /* Check if all vehicles in the source train are stopped inside a depot. */
    if !crate::vehicle_base::is_stopped_in_depot(Ctx::vref(src_head), x.r.train.physics) {
        return (cost.error)(
            out,
            STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT.base(),
        );
    }
    /* Check if all vehicles in the destination train are stopped inside a depot. */
    if !dst_head.is_null()
        && !crate::vehicle_base::is_stopped_in_depot(Ctx::vref(dst_head), x.r.train.physics)
    {
        return (cost.error)(
            out,
            STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT.base(),
        );
    }
    /* First make a backup of the order of the trains. That way we can do
     * whatever we want with the order and later on easily revert. */
    let original_src = make_train_backup(x, src_head);
    let original_dst = make_train_backup(x, dst_head);
    /* Also make backup of the original heads as ArrangeTrains can change them.
     * For the destination head we do not care if it is the same as the source
     * head because in that case it's just a copy. */
    let original_src_head = src_head;
    let original_dst_head = if dst_head == src_head {
        ptr::null_mut()
    } else {
        dst_head
    };
    /* We want this information from before the rearrangement, but execute this after the validation.
     * original_src_head can't be nullptr; src is by definition != nullptr, so src_head can't be nullptr as
     * src->GetFirst() always yields non-nullptr, so eventually original_src_head != nullptr as well. */
    let original_src_head_front_engine = x.is_front(original_src_head);
    let original_dst_head_front_engine =
        !original_dst_head.is_null() && x.is_front(original_dst_head);
    /* (Re)arrange the trains in the wanted arrangement. */
    arrange_trains(x, &mut dst_head, dst, &mut src_head, src, move_chain);
    /* If the autoreplace flag is set we do not need to test for the validity
     * because we are going to revert the train to its original state. As we
     * assume the original state was correct autoreplace can skip this. */
    if !flags.test(DoCommandFlag::AutoReplace)
        && let Some(error) = validate_trains(
            x,
            original_dst_head,
            dst_head,
            original_src_head,
            src_head,
            true,
        )
    {
        crate::witness::hit(crate::witness::VT_RAIL_MOVE_RESTORE);
        /* Restore the train we had. */
        restore_train_backup(x, &original_src);
        restore_train_backup(x, &original_dst);
        return (cost.error)(out, error.base());
    }
    /* do it? */
    if !flags.test(DoCommandFlag::Execute) {
        /* We don't want to execute what we're just tried. */
        restore_train_backup(x, &original_src);
        restore_train_backup(x, &original_dst);
        return (cost.zero)(out);
    }
    /* Remove old heads from the statistics */
    if original_src_head_front_engine {
        x.count_vehicle(original_src_head, -1);
    }
    if original_dst_head_front_engine {
        x.count_vehicle(original_dst_head, -1);
    }
    /* First normalise the sub types of the chains. */
    normalise_subtypes(x, src_head);
    normalise_subtypes(x, dst_head);
    /* There are 14 different cases:
     *  1) front engine gets moved to a new train, it stays a front engine.
     *     a) the 'next' part is a wagon that becomes a free wagon chain.
     *     b) the 'next' part is an engine that becomes a front engine.
     *     c) there is no 'next' part, nothing else happens
     *  2) front engine gets moved to another train, it is not a front engine anymore
     *     a) the 'next' part is a wagon that becomes a free wagon chain.
     *     b) the 'next' part is an engine that becomes a front engine.
     *     c) there is no 'next' part, nothing else happens
     *  3) front engine gets moved to later in the current train, it is not a front engine anymore.
     *     a) the 'next' part is a wagon that becomes a free wagon chain.
     *     b) the 'next' part is an engine that becomes a front engine.
     *  4) free wagon gets moved
     *     a) the 'next' part is a wagon that becomes a free wagon chain.
     *     b) the 'next' part is an engine that becomes a front engine.
     *     c) there is no 'next' part, nothing else happens
     *  5) non front engine gets moved and becomes a new train, nothing else happens
     *  6) non front engine gets moved within a train / to another train, nothing happens
     *  7) wagon gets moved, nothing happens
     */
    if src == original_src_head && x.is_engine(src) && !x.is_front(src) {
        /* Cases #2 and #3: the front engine gets trashed. */
        crate::witness::hit(crate::witness::VT_RAIL_FRONT_TRASHED);
        let id = x.id(src);
        let number = WindowNumber::from(id);
        close_window_by_id(WindowClass::WC_VEHICLE_VIEW, number, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_ORDERS, number, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_REFIT, number, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_DETAILS, number, true, 0);
        close_window_by_id(WindowClass::WC_VEHICLE_TIMETABLE, number, true, 0);
        delete_newgrf_inspect_window(GrfSpecFeature::GSF_TRAINS, id.base());
        set_window_dirty(
            WindowClass::WC_COMPANY,
            WindowNumber::from(current_company()),
        );
        if !src_head.is_null() && x.is_front(src_head) {
            /* Cases #?b: Transfer order, unit number and other stuff
             * to the new front engine. */
            crate::witness::hit(crate::witness::VT_RAIL_HEAD_TRANSFER);
            take_orders(src_head, src);
            if !crate::vehicle_base::orders(src_head).is_null() {
                add_to_shared(x, src_head, src);
            }
            Ctx::vref(src_head).copy_vehicle_config_and_statistics(Ctx::vref(src), x.t.shared);
        }
        /* Remove stuff not valid anymore for non-front engines. */
        delete_orders(x, src);
        Ctx::vref(src).release_unit_number(x.t.shared);
        Ctx::vref(src).set_name(crate::services::ByteSpan::EMPTY);
    }
    /* We weren't a front engine but are becoming one. So
     * we should be put in the default group. */
    if original_src_head != src && dst_head == src {
        crate::witness::hit(crate::witness::VT_RAIL_NEW_FRONT);
        crate::fleet::set_train_group_id(
            x.g,
            Ctx::vref(src),
            crate::group_type::GroupID::DEFAULT_GROUP,
        );
        set_window_dirty(
            WindowClass::WC_COMPANY,
            WindowNumber::from(current_company()),
        );
    }
    /* Handle 'new engine' part of cases #1b, #2b, #3b, #4b and #5 in NormaliseTrainHead. */
    normalise_train_head(x, src_head);
    normalise_train_head(x, dst_head);
    /* Add new heads to statistics.
     * This should be done after NormaliseTrainHead due to engine total limit checks in GetFreeUnitNumber. */
    if !src_head.is_null() && x.is_front(src_head) {
        x.count_vehicle(src_head, 1);
    }
    if !dst_head.is_null() && x.is_front(dst_head) {
        x.count_vehicle(dst_head, 1);
    }
    if !flags.test(DoCommandFlag::NoCargoCapacityCheck) {
        let newgrf = x.c.vehicles.newgrf();
        unsafe {
            crate::cargo_storage::check_cargo_capacity(
                ptr::NonNull::new(src_head).map(VehicleRef),
                newgrf,
            );
            crate::cargo_storage::check_cargo_capacity(
                ptr::NonNull::new(dst_head).map(VehicleRef),
                newgrf,
            );
        }
    }
    if !src_head.is_null() {
        mark_dirty(x, x.first(src_head));
    }
    if !dst_head.is_null() {
        mark_dirty(x, x.first(dst_head));
    }
    /* We are undoubtedly changing something in the depot and train list. */
    (s.depot_changed)(x.tile(src).base());
    (cost.zero)(out);
}

/// Arguments of `CmdSellRailWagon`.
#[derive(Clone, Copy)]
pub(crate) struct CmdSellRailWagon {
    pub t: VehicleRef,
    /// False sells only the dragged wagon/engine and any belonging rear engines.
    /// True sells the vehicle and all following vehicles; when dragging a wagon,
    /// do not delete a rear engine belonging to a preceding front engine.
    pub sell_chain: bool,
    pub backup_order: bool,
    pub user: ClientID,
}

/// `CmdSellRailWagon`: sell a (single) train wagon/engine, or the chain from
/// it when `sell_chain`.
///
/// # Safety
/// Live caller-owned native result and train shell; the sold chain is deleted
/// last, after every shell access.
pub(crate) unsafe fn cmd_sell_rail_wagon(
    b: &'static build::Services,
    out: *mut CommandCost,
    flags: DoCommandFlags,
    cmd: CmdSellRailWagon,
) {
    let CmdSellRailWagon {
        t,
        sell_chain,
        backup_order,
        user,
    } = cmd;
    let x = Ctx::new(b);
    let s = x.s;
    let cost = x.t.cost;
    let v = x.first_engine_part(t.0.as_ptr());
    let first = x.first(v);
    if x.is_rear(v) {
        return (cost.error)(out, STR_ERROR_REAR_ENGINE_FOLLOW_FRONT.base());
    }
    /* First make a backup of the order of the train. That way we can do
     * whatever we want with the order and later on easily revert. */
    let original = make_train_backup(x, first);
    /* We need to keep track of the new head and the head of what we're going to sell. */
    let mut new_head = first;
    let mut sell_head = ptr::null_mut();
    /* Split the train in the wanted way. */
    arrange_trains(
        x,
        &mut sell_head,
        ptr::null_mut(),
        &mut new_head,
        v,
        sell_chain,
    );
    /* We don't need to validate the second train; it's going to be sold. */
    if let Some(error) = validate_trains(
        x,
        ptr::null_mut(),
        ptr::null_mut(),
        first,
        new_head,
        !flags.test(DoCommandFlag::AutoReplace),
    ) {
        crate::witness::hit(crate::witness::VT_RAIL_SELL_RESTORE);
        /* Restore the train we had. */
        restore_train_backup(x, &original);
        return (cost.error)(out, error.base());
    }
    if crate::vehicle_base::orders(first).is_null() && !x.c.orders.can_allocate_list() {
        /* Restore the train we had. */
        restore_train_backup(x, &original);
        return (cost.error)(out, STR_ERROR_NO_MORE_SPACE_FOR_ORDERS.base());
    }
    (cost.expense_money)(out, ExpensesType::EXPENSES_NEW_VEHICLES.to_underlying(), 0);
    let mut part = sell_head;
    while !part.is_null() {
        (cost.amount)(out, Ctx::vref(part).value().saturating_neg());
        part = x.next(part);
    }
    /* do it? */
    if !flags.test(DoCommandFlag::Execute) {
        /* We don't want to execute what we're just tried. */
        restore_train_backup(x, &original);
        return;
    }
    /* First normalise the sub types of the chain. */
    normalise_subtypes(x, new_head);
    if v == first && !sell_chain && !new_head.is_null() && x.is_front(new_head) {
        if x.is_engine(v) {
            /* We are selling the front engine. In this case we want to
             * 'give' the order, unit number and such to the new head. */
            crate::witness::hit(crate::witness::VT_RAIL_SELL_TRANSFER);
            take_orders(new_head, first);
            add_to_shared(x, new_head, first);
            delete_orders(x, first);
            /* Copy other important data from the front engine */
            Ctx::vref(new_head).copy_vehicle_config_and_statistics(Ctx::vref(first), x.t.shared);
        }
        x.count_vehicle(new_head, 1); // after copying over the profit, if required
    } else if Ctx::vref(v).is_primary_vehicle() && backup_order {
        crate::orders::order_backup_backup(
            crate::vehicle::VehicleRef::of(v),
            user.to_underlying(),
            x.c.orders,
        );
    }
    /* We need to update the information about the train. */
    normalise_train_head(x, new_head);
    /* We are undoubtedly changing something in the depot and train list. */
    (s.depot_changed)(x.tile(v).base());
    /* Actually delete the sold 'goods' */
    crate::vehicle::lifecycle::delete_vehicle(Ctx::vref(sell_head), x.c.vehicles);
}

/// Command entry for `CmdMoveRailVehicle`.
/// # Safety
/// As `cmd_move_rail_vehicle`; the static table outlives the call. Panics abort.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_train_move(
    b: &'static build::Services,
    out: *mut CommandCost,
    flags: u16,
    src_veh: u32,
    dest_veh: u32,
    move_chain: bool,
) {
    unsafe {
        cmd_move_rail_vehicle(
            b,
            out,
            DoCommandFlags::from_base(flags),
            CmdMoveRailVehicle {
                src_veh: VehicleID::from_base(src_veh),
                dest_veh: VehicleID::from_base(dest_veh),
                move_chain,
            },
        );
    }
}

#[cfg(test)]
mod tests;
