/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `vehicle_sl.cpp` and `compat/vehicle_sl_compat.h`: code handling saving and loading of
//! vehicles. Holds the `VEHS` chunk, the struct members of each vehicle type, their common
//! fields and the cached paths; the conversions after a load are still C++.
//!
//! Every handler's object is the vehicle's live record. A table addresses a member of the
//! record by its offset, and a member of a state the record points to through the address
//! function named after that pointer. What the codec cannot reach in place passes through the
//! process-wide [`Staging`]. Records and staging are read and written only between codec calls
//! or through the addresses the tables hand the codec, on the codec's serialized thread; no
//! borrow of either spans a codec call.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condarr,
    sle_condref, sle_condreflist, sle_condsstr, sle_condvar, sle_condvar_proc, sle_condvector,
    sle_ref, sle_savebyte, sle_var, sleg_condstructlist, sleg_struct, through,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::strings_sl::copy_from_old_name;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, read_byte, set_array_index, set_struct_list_length,
    shared_services, version_before,
};
use crate::aircraft::AircraftState;
use crate::bitmath_func::gb_u8;
use crate::cargo_storage::{CargoPacket, VehicleCargoList};
use crate::cargopacket::{CARGOPACKET_POOL, MoveToAction};
use crate::debug::debug;
use crate::disaster::DisasterState;
use crate::effect::EffectState;
use crate::game_state::GameState;
use crate::gfx_type::PalSpriteID;
use crate::ground_vehicle::GroundState;
use crate::group_type::GroupID;
use crate::industrytype::NativeVec;
use crate::orders::{Consist, VehicleOrders};
use crate::raw_field::{read_field, write_field};
use crate::road::{OpenTTDRoadState, PathElement, State as RoadState};
use crate::ship_control::ShipFields;
use crate::station_type::StationID;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::track_type::Trackdir;
use crate::train_state::TrainState;
use crate::vehicle::VehicleRef;
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::{VehicleRecord, get_if_valid, vehicles};
use crate::vehicle_func::is_company_buildable_vehicle_type;
use crate::vehicle_type::{VehicleID, VehicleType};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::offset_of;

/// The original's file statics, and the vehicle's two members the codec cannot reach in place.
struct Staging {
    /// `_cargo_periods`.
    cargo_periods: u8,
    /// `_cargo_source`.
    cargo_source: StationID,
    /// `_cargo_source_xy`.
    cargo_source_xy: TileIndex,
    /// `_cargo_count`.
    cargo_count: u16,
    /// `_cargo_paid_for`.
    cargo_paid_for: u16,
    /// `_cargo_feeder_share`.
    cargo_feeder_share: i64,
    /// `SlVehicleRoadVeh::rv_path_td`.
    road_path_td: Vec<u8>,
    /// `SlVehicleRoadVeh::rv_path_tile`.
    road_path_tile: Vec<u32>,
    /// `SlVehicleShip::ship_path_td`.
    ship_path_td: Vec<u8>,
    /// `cargo.packets` of the vehicle, whose list is an arena.
    cargo_packets: VecDeque<*mut CargoPacket>,
    /// `name` of the vehicle, whose bytes C++ shares.
    name: Vec<u8>,
    /// The string ID that `name` holds before `SLV_84`.
    name_id: u32,
}

static STAGING: GameState<Staging> = GameState::new(Staging {
    cargo_periods: 0,
    cargo_source: StationID::from_base(0),
    cargo_source_xy: TileIndex::from_base(0),
    cargo_count: 0,
    cargo_paid_for: 0,
    cargo_feeder_share: 0,
    road_path_td: Vec::new(),
    road_path_tile: Vec::new(),
    ship_path_td: Vec::new(),
    cargo_packets: VecDeque::new(),
    name: Vec::new(),
    name_id: 0,
});

/// Run `f` on the staging, which `f` may not reach another way: it calls no codec function.
#[expect(
    unsafe_code,
    reason = "the codec's serialized thread borrows the static"
)]
fn with_staging<R>(f: impl FnOnce(&mut Staging) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends when `f` returns.
    f(unsafe { &mut *STAGING.get() })
}

/// `SaveLoadAddrProc` of a member of [`Staging`], whatever the object.
extern "C" fn staging(_base: *mut c_void, extra: usize) -> *mut c_void {
    STAGING.get().cast::<c_void>().wrapping_byte_add(extra)
}

/// The address `extra` bytes into the state whose pointer lies `state` bytes into the record at
/// `base`.
#[expect(unsafe_code, reason = "reads the live record's state pointer")]
fn state_address(base: *mut c_void, state: usize, extra: usize) -> *mut c_void {
    // SAFETY: The module's contract: the codec passes a live record, and `state` is the offset
    // of one of its pointers.
    unsafe { base.wrapping_byte_add(state).cast::<*mut c_void>().read() }.wrapping_byte_add(extra)
}

/// A `SaveLoadAddrProc` for each named state pointer of the record: the address `extra` bytes
/// into that state.
macro_rules! state_addresses {
    ($($(#[$doc:meta])* $state:ident;)*) => {$(
        $(#[$doc])*
        extern "C" fn $state(base: *mut c_void, extra: usize) -> *mut c_void {
            state_address(base, offset_of!(VehicleRecord, $state), extra)
        }
    )*};
}
state_addresses! {
    /// In `VehicleRecord::aircraft`, an aircraft's.
    aircraft;
    /// In `VehicleRecord::consist`.
    consist;
    /// In `VehicleRecord::disaster`, a disaster vehicle's.
    disaster;
    /// In `VehicleRecord::effect`, an effect vehicle's.
    effect;
    /// In `VehicleRecord::ground`, a train's or road vehicle's.
    ground;
    /// In `VehicleRecord::orders`.
    orders;
    /// In `VehicleRecord::road`, a road vehicle's.
    road;
    /// In `VehicleRecord::ship`, a ship's, which begins with its scalar members.
    ship;
    /// In `VehicleRecord::train`, a train's.
    train;
}

/// `SaveLoadAddrProc` of `cargo.action_counts`.
extern "C" fn action_counts(base: *mut c_void, _extra: usize) -> *mut c_void {
    VehicleCargoList::action_counts_address(VehicleRef::of(base.cast()).cargo()).cast()
}

/// `SLE_CONDVAR` of a member of the record, or of `Type` through the address function
/// `address`: the name, the member, its file and memory types and its versions, which are all
/// versions where the row names none.
macro_rules! var {
    ($name:literal, $field:ident, $conv:ident $(| $var:ident)?) => {
        var!($name, $field, $conv $(| $var)?, SL_MIN_VERSION, SL_MAX_VERSION)
    };
    ($name:literal, $field:ident, $conv:ident $(| $var:ident)?, $from:ident, $to:ident) => {
        sle_condvar(
            $name,
            offset_of!(VehicleRecord, $field),
            VarTypes::$conv$(.or(VarTypes::$var))?,
            SaveLoadVersion::$from,
            SaveLoadVersion::$to,
        )
    };
    ($name:literal, $address:ident => $Type:ident.$($field:ident).+, $conv:ident $(| $var:ident)?) => {
        var!(
            $name, $address => $Type.$($field).+, $conv $(| $var)?, SL_MIN_VERSION, SL_MAX_VERSION
        )
    };
    (
        $name:literal, $address:ident => $Type:ident.$($field:ident).+,
        $conv:ident $(| $var:ident)?, $from:ident, $to:ident
    ) => {
        sle_condvar_proc(
            $name,
            $address,
            offset_of!($Type, $($field).+),
            VarTypes::$conv$(.or(VarTypes::$var))?,
            SaveLoadVersion::$from,
            SaveLoadVersion::$to,
        )
    };
}

/// `SlVehicleCommon::description`: the fields of a company vehicle.
static SL_VEHICLE_COMMON_DESC: [SaveLoad; 103] = [
    var!(b"subtype", subtype, SLE_UINT8),
    sle_ref(
        b"next",
        offset_of!(VehicleRecord, next),
        SLRefType::REF_VEHICLE_OLD,
    ),
    // `SLE_NAME`: the old custom name's ID, which the load converts after the row.
    var!(b"name", staging => Staging.name_id, SLE_STRINGID, SL_MIN_VERSION, SLV_84),
    through(
        staging,
        sle_condsstr(
            b"name",
            offset_of!(Staging, name),
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
            SaveLoadVersion::SLV_84,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ),
    var!(
        b"unitnumber",
        unitnumber,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_8
    ),
    var!(b"unitnumber", unitnumber, SLE_UINT16, SLV_8, SL_MAX_VERSION),
    var!(b"owner", owner, SLE_UINT8),
    var!(
        b"tile",
        tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"tile", tile, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"dest_tile",
        dest_tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"dest_tile", dest_tile, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"x_pos",
        x_pos,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"x_pos", x_pos, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"y_pos",
        y_pos,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"y_pos", y_pos, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"z_pos",
        z_pos,
        SLE_FILE_U8 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_164
    ),
    var!(b"z_pos", z_pos, SLE_INT32, SLV_164, SL_MAX_VERSION),
    var!(b"direction", direction, SLE_UINT8),
    var!(b"spritenum", spritenum, SLE_UINT8),
    var!(b"engine_type", engine_type, SLE_UINT16),
    var!(b"cur_speed", cur_speed, SLE_UINT16),
    var!(b"subspeed", subspeed, SLE_UINT8),
    var!(b"acceleration", acceleration, SLE_UINT8),
    var!(
        b"motion_counter",
        motion_counter,
        SLE_UINT32,
        SLV_VEH_MOTION_COUNTER,
        SL_MAX_VERSION
    ),
    var!(b"progress", progress, SLE_UINT8),
    var!(b"vehstatus", vehstatus, SLE_UINT8),
    var!(
        b"last_station_visited",
        last_station_visited,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_5
    ),
    var!(
        b"last_station_visited",
        last_station_visited,
        SLE_UINT16,
        SLV_5,
        SL_MAX_VERSION
    ),
    var!(
        b"last_loading_station",
        last_loading_station,
        SLE_UINT16,
        SLV_182,
        SL_MAX_VERSION
    ),
    var!(b"cargo_type", cargo_type, SLE_UINT8),
    var!(
        b"cargo_subtype",
        cargo_subtype,
        SLE_UINT8,
        SLV_35,
        SL_MAX_VERSION
    ),
    var!(b"cargo_days", staging => Staging.cargo_periods, SLE_UINT8, SL_MIN_VERSION, SLV_68),
    var!(
        b"cargo_source",
        staging => Staging.cargo_source,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_7
    ),
    var!(b"cargo_source", staging => Staging.cargo_source, SLE_UINT16, SLV_7, SLV_68),
    var!(b"cargo_source_xy", staging => Staging.cargo_source_xy, SLE_UINT32, SLV_44, SLV_68),
    var!(b"cargo_cap", cargo_cap, SLE_UINT16),
    var!(b"refit_cap", refit_cap, SLE_UINT16, SLV_182, SL_MAX_VERSION),
    var!(b"cargo_count", staging => Staging.cargo_count, SLE_UINT16, SL_MIN_VERSION, SLV_68),
    through(
        staging,
        sle_condreflist(
            b"cargo.packets",
            offset_of!(Staging, cargo_packets),
            SLRefType::REF_CARGO_PACKET,
            SaveLoadVersion::SLV_68,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ),
    through(
        action_counts,
        sle_condarr(
            b"cargo.action_counts",
            0,
            VarTypes::SLE_UINT32,
            MoveToAction::NUM_MOVE_TO_ACTION.to_underlying() as u16,
            SaveLoadVersion::SLV_181,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ),
    var!(
        b"cargo_age_counter",
        cargo_age_counter,
        SLE_UINT16,
        SLV_162,
        SL_MAX_VERSION
    ),
    var!(b"day_counter", day_counter, SLE_UINT8),
    var!(b"tick_counter", tick_counter, SLE_UINT8),
    var!(
        b"running_ticks",
        running_ticks,
        SLE_UINT8,
        SLV_88,
        SL_MAX_VERSION
    ),
    var!(b"cur_implicit_order_index", consist => Consist.cur_implicit_order_index, SLE_UINT8),
    var!(
        b"cur_real_order_index",
        consist => Consist.cur_real_order_index,
        SLE_UINT8,
        SLV_158,
        SL_MAX_VERSION
    ),
    // This next line is for version 4 and prior compatibility.. it temporarily reads
    // type and flags (which were both 4 bits) into type. Later on this is
    // converted correctly
    var!(
        b"current_order.type",
        orders => VehicleOrders.current_order.r#type,
        SLE_UINT8,
        SL_MIN_VERSION,
        SLV_5
    ),
    var!(
        b"current_order.dest",
        orders => VehicleOrders.current_order.dest,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_5
    ),
    // Orders for version 5 and on
    var!(
        b"current_order.type",
        orders => VehicleOrders.current_order.r#type,
        SLE_UINT8,
        SLV_5,
        SL_MAX_VERSION
    ),
    var!(
        b"current_order.flags",
        orders => VehicleOrders.current_order.flags,
        SLE_UINT8,
        SLV_5,
        SL_MAX_VERSION
    ),
    var!(
        b"current_order.dest",
        orders => VehicleOrders.current_order.dest,
        SLE_UINT16,
        SLV_5,
        SL_MAX_VERSION
    ),
    // Refit in current order
    var!(
        b"current_order.refit_cargo",
        orders => VehicleOrders.current_order.refit_cargo,
        SLE_UINT8,
        SLV_36,
        SL_MAX_VERSION
    ),
    // Timetable in current order
    var!(
        b"current_order.wait_time",
        orders => VehicleOrders.current_order.wait_time,
        SLE_UINT16,
        SLV_67,
        SL_MAX_VERSION
    ),
    var!(
        b"current_order.travel_time",
        orders => VehicleOrders.current_order.travel_time,
        SLE_UINT16,
        SLV_67,
        SL_MAX_VERSION
    ),
    var!(
        b"current_order.max_speed",
        orders => VehicleOrders.current_order.max_speed,
        SLE_UINT16,
        SLV_174,
        SL_MAX_VERSION
    ),
    var!(
        b"timetable_start",
        consist => Consist.timetable_start,
        SLE_FILE_I32 | SLE_VAR_U64,
        SLV_129,
        SLV_TIMETABLE_START_TICKS
    ),
    var!(
        b"timetable_start",
        consist => Consist.timetable_start,
        SLE_UINT64,
        SLV_TIMETABLE_START_TICKS,
        SL_MAX_VERSION
    ),
    var!(
        b"orders",
        orders => VehicleOrders.old_orders,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_69
    ),
    var!(b"orders", orders => VehicleOrders.old_orders, SLE_UINT32, SLV_69, SLV_105),
    through(
        orders,
        sle_condref(
            b"orders",
            offset_of!(VehicleOrders, orders),
            SLRefType::REF_ORDERLIST,
            SaveLoadVersion::SLV_105,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ),
    var!(
        b"age",
        age,
        SLE_FILE_U16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(b"age", age, SLE_INT32, SLV_31, SL_MAX_VERSION),
    var!(
        b"economy_age",
        economy_age,
        SLE_INT32,
        SLV_VEHICLE_ECONOMY_AGE,
        SL_MAX_VERSION
    ),
    var!(
        b"max_age",
        max_age,
        SLE_FILE_U16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(b"max_age", max_age, SLE_INT32, SLV_31, SL_MAX_VERSION),
    var!(
        b"date_of_last_service",
        date_of_last_service,
        SLE_FILE_U16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(
        b"date_of_last_service",
        date_of_last_service,
        SLE_INT32,
        SLV_31,
        SL_MAX_VERSION
    ),
    var!(
        b"date_of_last_service_newgrf",
        date_of_last_service_newgrf,
        SLE_INT32,
        SLV_NEWGRF_LAST_SERVICE,
        SL_MAX_VERSION
    ),
    var!(
        b"service_interval",
        consist => Consist.service_interval,
        SLE_UINT16,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(
        b"service_interval",
        consist => Consist.service_interval,
        SLE_FILE_U32 | SLE_VAR_U16,
        SLV_31,
        SLV_180
    ),
    var!(
        b"service_interval",
        consist => Consist.service_interval,
        SLE_UINT16,
        SLV_180,
        SL_MAX_VERSION
    ),
    var!(b"reliability", reliability, SLE_UINT16),
    var!(b"reliability_spd_dec", reliability_spd_dec, SLE_UINT16),
    var!(b"breakdown_ctr", breakdown_ctr, SLE_UINT8),
    var!(b"breakdown_delay", breakdown_delay, SLE_UINT8),
    var!(
        b"breakdowns_since_last_service",
        breakdowns_since_last_service,
        SLE_UINT8
    ),
    var!(b"breakdown_chance", breakdown_chance, SLE_UINT8),
    var!(
        b"build_year",
        build_year,
        SLE_FILE_U8 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(b"build_year", build_year, SLE_INT32, SLV_31, SL_MAX_VERSION),
    var!(b"load_unload_ticks", load_unload_ticks, SLE_UINT16),
    var!(b"cargo_paid_for", staging => Staging.cargo_paid_for, SLE_UINT16, SLV_45, SL_MAX_VERSION),
    var!(
        b"vehicle_flags",
        consist => Consist.vehicle_flags,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_40,
        SLV_180
    ),
    var!(b"vehicle_flags", consist => Consist.vehicle_flags, SLE_UINT16, SLV_180, SL_MAX_VERSION),
    var!(
        b"profit_this_year",
        profit_this_year,
        SLE_FILE_I32 | SLE_VAR_I64,
        SL_MIN_VERSION,
        SLV_65
    ),
    var!(
        b"profit_this_year",
        profit_this_year,
        SLE_INT64,
        SLV_65,
        SL_MAX_VERSION
    ),
    var!(
        b"profit_last_year",
        profit_last_year,
        SLE_FILE_I32 | SLE_VAR_I64,
        SL_MIN_VERSION,
        SLV_65
    ),
    var!(
        b"profit_last_year",
        profit_last_year,
        SLE_INT64,
        SLV_65,
        SL_MAX_VERSION
    ),
    var!(
        b"cargo_feeder_share",
        staging => Staging.cargo_feeder_share,
        SLE_FILE_I32 | SLE_VAR_I64,
        SLV_51,
        SLV_65
    ),
    var!(b"cargo_feeder_share", staging => Staging.cargo_feeder_share, SLE_INT64, SLV_65, SLV_68),
    var!(
        b"value",
        value,
        SLE_FILE_I32 | SLE_VAR_I64,
        SL_MIN_VERSION,
        SLV_65
    ),
    var!(b"value", value, SLE_INT64, SLV_65, SL_MAX_VERSION),
    var!(
        b"random_bits",
        random_bits,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_2,
        SLV_EXTEND_VEHICLE_RANDOM
    ),
    var!(
        b"random_bits",
        random_bits,
        SLE_UINT16,
        SLV_EXTEND_VEHICLE_RANDOM,
        SL_MAX_VERSION
    ),
    var!(
        b"waiting_triggers",
        waiting_random_triggers,
        SLE_UINT8,
        SLV_2,
        SL_MAX_VERSION
    ),
    through(
        orders,
        sle_condref(
            b"next_shared",
            offset_of!(VehicleOrders, next_shared),
            SLRefType::REF_VEHICLE,
            SaveLoadVersion::SLV_2,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ),
    var!(b"group_id", group_id, SLE_UINT16, SLV_60, SL_MAX_VERSION),
    var!(
        b"current_order_time",
        consist => Consist.current_order_time,
        SLE_FILE_U32 | SLE_VAR_I32,
        SLV_67,
        SLV_TIMETABLE_TICKS_TYPE
    ),
    var!(
        b"current_order_time",
        consist => Consist.current_order_time,
        SLE_INT32,
        SLV_TIMETABLE_TICKS_TYPE,
        SL_MAX_VERSION
    ),
    var!(
        b"last_loading_tick",
        last_loading_tick,
        SLE_UINT64,
        SLV_LAST_LOADING_TICK,
        SL_MAX_VERSION
    ),
    var!(
        b"lateness_counter",
        consist => Consist.lateness_counter,
        SLE_INT32,
        SLV_67,
        SL_MAX_VERSION
    ),
    var!(
        b"depot_unbunching_last_departure",
        consist => Consist.depot_unbunching_last_departure,
        SLE_UINT64,
        SLV_DEPOT_UNBUNCHING,
        SL_MAX_VERSION
    ),
    var!(
        b"depot_unbunching_next_departure",
        consist => Consist.depot_unbunching_next_departure,
        SLE_UINT64,
        SLV_DEPOT_UNBUNCHING,
        SL_MAX_VERSION
    ),
    var!(
        b"round_trip_time",
        consist => Consist.round_trip_time,
        SLE_INT32,
        SLV_DEPOT_UNBUNCHING,
        SL_MAX_VERSION
    ),
];

/// `_vehicle_common_sl_compat`: original field order for `SlVehicleCommon`.
static VEHICLE_COMMON_SL_COMPAT: [SaveLoadCompat; 79] = [
    slc_var(b"subtype"),
    slc_var(b"next"),
    slc_var(b"name"),
    slc_var(b"unitnumber"),
    slc_var(b"owner"),
    slc_var(b"tile"),
    slc_var(b"dest_tile"),
    slc_var(b"x_pos"),
    slc_var(b"y_pos"),
    slc_var(b"z_pos"),
    slc_var(b"direction"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_58),
    slc_var(b"spritenum"),
    slc_null(5, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_58),
    slc_var(b"engine_type"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_152),
    slc_var(b"cur_speed"),
    slc_var(b"subspeed"),
    slc_var(b"acceleration"),
    slc_var(b"motion_counter"),
    slc_var(b"progress"),
    slc_var(b"vehstatus"),
    slc_var(b"last_station_visited"),
    slc_var(b"last_loading_station"),
    slc_var(b"cargo_type"),
    slc_var(b"cargo_subtype"),
    slc_var(b"cargo_days"),
    slc_var(b"cargo_source"),
    slc_var(b"cargo_source_xy"),
    slc_var(b"cargo_cap"),
    slc_var(b"refit_cap"),
    slc_var(b"cargo_count"),
    slc_var(b"cargo.packets"),
    slc_var(b"cargo.action_counts"),
    slc_var(b"cargo_age_counter"),
    slc_var(b"day_counter"),
    slc_var(b"tick_counter"),
    slc_var(b"running_ticks"),
    slc_var(b"cur_implicit_order_index"),
    slc_var(b"cur_real_order_index"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_105),
    slc_var(b"current_order.type"),
    slc_var(b"current_order.flags"),
    slc_var(b"current_order.dest"),
    slc_var(b"current_order.refit_cargo"),
    slc_null(1, SaveLoadVersion::SLV_36, SaveLoadVersion::SLV_182),
    slc_var(b"current_order.wait_time"),
    slc_var(b"current_order.travel_time"),
    slc_var(b"current_order.max_speed"),
    slc_var(b"timetable_start"),
    slc_var(b"orders"),
    slc_var(b"age"),
    slc_var(b"max_age"),
    slc_var(b"date_of_last_service"),
    slc_var(b"service_interval"),
    slc_var(b"reliability"),
    slc_var(b"reliability_spd_dec"),
    slc_var(b"breakdown_ctr"),
    slc_var(b"breakdown_delay"),
    slc_var(b"breakdowns_since_last_service"),
    slc_var(b"breakdown_chance"),
    slc_var(b"build_year"),
    slc_var(b"load_unload_ticks"),
    slc_var(b"cargo_paid_for"),
    slc_var(b"vehicle_flags"),
    slc_var(b"profit_this_year"),
    slc_var(b"profit_last_year"),
    slc_var(b"cargo_feeder_share"),
    slc_null(4, SaveLoadVersion::SLV_51, SaveLoadVersion::SLV_68),
    slc_var(b"value"),
    slc_var(b"random_bits"),
    slc_var(b"waiting_triggers"),
    slc_var(b"next_shared"),
    slc_null(2, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_69),
    slc_null(4, SaveLoadVersion::SLV_69, SaveLoadVersion::SLV_101),
    slc_var(b"group_id"),
    slc_var(b"current_order_time"),
    slc_var(b"lateness_counter"),
    slc_null(10, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleCommon`: the `common` struct of a company vehicle. Each vehicle type has its own
/// instance, whose load description is that of its own header.
struct SlVehicleCommon {
    load_description: LoadDescription,
}
impl SlVehicleCommon {
    const fn new() -> Self {
        Self {
            load_description: LoadDescription::new(),
        }
    }
}
/// `SlVehicleTrain`'s.
static SL_TRAIN_COMMON: SlVehicleCommon = SlVehicleCommon::new();
/// `SlVehicleRoadVeh`'s.
static SL_ROADVEH_COMMON: SlVehicleCommon = SlVehicleCommon::new();
/// `SlVehicleShip`'s.
static SL_SHIP_COMMON: SlVehicleCommon = SlVehicleCommon::new();
/// `SlVehicleAircraft`'s.
static SL_AIRCRAFT_COMMON: SlVehicleCommon = SlVehicleCommon::new();

/// Copy the packets of `v`'s list to the staging. While a save loads they are reference
/// numbers.
#[expect(unsafe_code, reason = "reads the live vehicle's cargo list")]
fn export_packets(v: VehicleRef) {
    with_staging(|staging| {
        staging.cargo_packets.clear();
        // SAFETY: The live vehicle's list, which nothing changes while its packets are read.
        let cargo = unsafe { &*v.cargo() };
        staging.cargo_packets.extend(cargo.packets());
    });
}

/// Replace the packets of `v`'s list by the staging's.
#[expect(unsafe_code, reason = "fills the live vehicle's cargo list")]
fn import_packets(v: VehicleRef) {
    with_staging(|staging| {
        // SAFETY: The live vehicle's list, which nothing else borrows.
        let cargo = unsafe { &mut *v.cargo() };
        cargo.import_packets(staging.cargo_packets.drain(..));
    });
}

/// The name of `v`, by address.
#[expect(unsafe_code, reason = "addresses the live record's name")]
fn name_address(v: VehicleRef) -> *mut NativeVec<u8> {
    // SAFETY: The live record; no reference is formed.
    unsafe { &raw mut (*v.0.as_ptr()).name }
}

impl StructHandler for SlVehicleCommon {
    #[expect(unsafe_code, reason = "copies the live record's name")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let v = VehicleRef::of(object.cast());
        export_packets(v);
        with_staging(|staging| {
            staging.name.clear();
            // SAFETY: The live record's name, which nothing changes while it is copied.
            staging.name.extend_from_slice(unsafe { &*name_address(v) });
        });
        sl_object(services, object, self.description())
    }

    #[expect(unsafe_code, reason = "stores the live record's name")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let v = VehicleRef::of(object.cast());
        with_staging(|staging| {
            staging.cargo_packets.clear();
            staging.name.clear();
            staging.name_id = 0;
        });
        sl_object(services, object, self.load_description.get())?;
        import_packets(v);
        let name = if version_before(SaveLoadVersion::SLV_84) {
            copy_from_old_name(StringID::from_base(with_staging(|staging| staging.name_id)))
        } else {
            with_staging(|staging| std::mem::take(&mut staging.name))
        };
        // SAFETY: The live record's name; the assignment drops the empty name of a new vehicle.
        unsafe { *name_address(v) = NativeVec::from_vec(name) };
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let v = VehicleRef::of(object.cast());
        export_packets(v);
        sl_object(services, object, self.description())?;
        import_packets(v);
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        &SL_VEHICLE_COMMON_DESC
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &VEHICLE_COMMON_SL_COMPAT
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// `VectorSaveLoadHandler` over a vehicle's cached path of `T`.
struct SlVehiclePath<T: 'static> {
    load_description: LoadDescription,
    description: &'static [SaveLoad],
    /// `GetVector`: the path of a live vehicle of the type, by address.
    path: fn(VehicleRef) -> *mut Vec<T>,
    /// A default-constructed element.
    new: fn() -> T,
}

/// `SlVehicleRoadVehPath`.
static SL_VEHICLE_ROADVEH_PATH: SlVehiclePath<PathElement> = SlVehiclePath {
    load_description: LoadDescription::new(),
    description: &SL_VEHICLE_ROADVEH_PATH_DESC,
    path: road_path,
    new: || PathElement {
        trackdir: Trackdir::INVALID_TRACKDIR.to_underlying(),
        tile: TileIndex::INVALID_TILE.base(),
    },
};
/// `SlVehicleRoadVehPath::description`.
static SL_VEHICLE_ROADVEH_PATH_DESC: [SaveLoad; 2] = [
    sle_var(
        b"trackdir",
        offset_of!(PathElement, trackdir),
        VarTypes::SLE_UINT8,
    ),
    sle_var(b"tile", offset_of!(PathElement, tile), VarTypes::SLE_UINT32),
];

/// `SlVehicleShipPath`. The original's `ShipPathElement` holds only its trackdir.
static SL_VEHICLE_SHIP_PATH: SlVehiclePath<Trackdir> = SlVehiclePath {
    load_description: LoadDescription::new(),
    description: &SL_VEHICLE_SHIP_PATH_DESC,
    path: ship_path,
    new: || Trackdir::INVALID_TRACKDIR,
};
/// `SlVehicleShipPath::description`.
static SL_VEHICLE_SHIP_PATH_DESC: [SaveLoad; 1] = [sle_var(b"trackdir", 0, VarTypes::SLE_UINT8)];

/// `RoadVehicle::path` of the live road vehicle `v`, by address.
#[expect(unsafe_code, reason = "addresses the live road vehicle's path")]
fn road_path(v: VehicleRef) -> *mut Vec<PathElement> {
    // SAFETY: The live state its record holds; no reference is formed.
    unsafe { &raw mut (*v.road().cast::<RoadState>()).path }
}

/// `Ship::path` of the live ship `v`, by address.
#[expect(unsafe_code, reason = "addresses the live ship's path")]
fn ship_path(v: VehicleRef) -> *mut Vec<Trackdir> {
    // SAFETY: The live state its record holds; no reference is formed.
    unsafe { &raw mut (*v.ship()).path.0 }
}

impl<T> StructHandler for SlVehiclePath<T> {
    #[expect(unsafe_code, reason = "walks the saved vehicle's path in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let path = (self.path)(VehicleRef::of(object.cast()));
        // SAFETY: The saved vehicle's path, which nothing changes while it is saved; the
        // borrow ends before each codec call.
        let (items, length) = unsafe { ((*path).as_mut_ptr(), (*path).len()) };
        set_struct_list_length(services, length);
        for i in 0..length {
            sl_object(services, items.wrapping_add(i).cast(), self.description)?;
        }
        Ok(())
    }

    /// The original reserves the saved length first. A length past the chunk's data fails the
    /// load at the first missing element here, and there at the reservation or that element.
    #[expect(unsafe_code, reason = "appends to the loaded vehicle's path")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let path = (self.path)(VehicleRef::of(object.cast()));
        for _ in 0..get_struct_list_length(services, u32::MAX as usize)? {
            // SAFETY: The loaded vehicle's path; the borrow ends before the codec loads the
            // new element in place.
            let item = unsafe {
                let path = &mut *path;
                path.push((self.new)());
                path.as_mut_ptr().wrapping_add(path.len() - 1)
            };
            sl_object(services, item.cast(), self.load_description.get())?;
        }
        Ok(())
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.description
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &[]
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// The struct handler of one vehicle type, which passes over a vehicle of another.
struct SlVehicleType {
    load_description: LoadDescription,
    r#type: VehicleType,
    description: &'static [SaveLoad],
    compat_description: &'static [SaveLoadCompat],
    /// What `Load` does with the loaded vehicle.
    loaded: fn(VehicleRef),
}
impl SlVehicleType {
    const fn new(
        r#type: VehicleType,
        description: &'static [SaveLoad],
        compat_description: &'static [SaveLoadCompat],
        loaded: fn(VehicleRef),
    ) -> Self {
        Self {
            load_description: LoadDescription::new(),
            r#type,
            description,
            compat_description,
            loaded,
        }
    }
}

impl StructHandler for SlVehicleType {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if VehicleRef::of(object.cast()).r#type() != self.r#type {
            return Ok(());
        }
        sl_object(services, object, self.description)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let v = VehicleRef::of(object.cast());
        if v.r#type() != self.r#type {
            return Ok(());
        }
        sl_object(services, object, self.load_description.get())?;
        (self.loaded)(v);
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if VehicleRef::of(object.cast()).r#type() != self.r#type {
            return Ok(());
        }
        sl_object(services, object, self.description)
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.description
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        self.compat_description
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// `SlVehicleTrain::description`.
static SL_VEHICLE_TRAIN_DESC: [SaveLoad; 8] = [
    sleg_struct(b"common", &SL_TRAIN_COMMON),
    var!(b"crash_anim_pos", train => TrainState.crash_anim_pos, SLE_UINT16),
    var!(b"force_proceed", train => TrainState.force_proceed, SLE_UINT8),
    var!(b"track", train => TrainState.track, SLE_UINT8),
    var!(b"flags", train => TrainState.flags, SLE_FILE_U8 | SLE_VAR_U16, SLV_2, SLV_100),
    var!(b"flags", train => TrainState.flags, SLE_UINT16, SLV_100, SL_MAX_VERSION),
    var!(b"wait_counter", train => TrainState.wait_counter, SLE_UINT16, SLV_136, SL_MAX_VERSION),
    var!(b"gv_flags", ground => GroundState.flags, SLE_UINT16, SLV_139, SL_MAX_VERSION),
];

/// `_vehicle_train_sl_compat`: original field order for `SlVehicleTrain`.
static VEHICLE_TRAIN_SL_COMPAT: [SaveLoadCompat; 11] = [
    slc_var(b"common"),
    slc_var(b"crash_anim_pos"),
    slc_var(b"force_proceed"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_ENGINE_MULTI_RAILTYPE,
    ),
    slc_var(b"track"),
    slc_var(b"flags"),
    slc_null(2, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_60),
    slc_var(b"wait_counter"),
    slc_null(2, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_20),
    slc_var(b"gv_flags"),
    slc_null(11, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleTrain`.
static SL_VEHICLE_TRAIN: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_TRAIN,
    &SL_VEHICLE_TRAIN_DESC,
    &VEHICLE_TRAIN_SL_COMPAT,
    |_| {},
);

/// `SlVehicleRoadVeh::description`. Historical saves store the path's trackdirs and tiles in separate vectors.
static SL_VEHICLE_ROADVEH_DESC: [SaveLoad; 12] = [
    sleg_struct(b"common", &SL_ROADVEH_COMMON),
    var!(b"state", road => OpenTTDRoadState.state, SLE_UINT8),
    var!(b"frame", road => OpenTTDRoadState.frame, SLE_UINT8),
    var!(b"blocked_ctr", road => OpenTTDRoadState.blocked_ctr, SLE_UINT16),
    var!(b"overtaking", road => OpenTTDRoadState.overtaking, SLE_UINT8),
    var!(b"overtaking_ctr", road => OpenTTDRoadState.overtaking_ctr, SLE_UINT8),
    var!(b"crashed_ctr", road => OpenTTDRoadState.crashed_ctr, SLE_UINT16),
    var!(b"reverse_ctr", road => OpenTTDRoadState.reverse_ctr, SLE_UINT8),
    through(
        staging,
        sle_condvector(
            b"path.td",
            offset_of!(Staging, road_path_td),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_ROADVEH_PATH_CACHE,
            SaveLoadVersion::SLV_PATH_CACHE_FORMAT,
        ),
    ),
    through(
        staging,
        sle_condvector(
            b"path.tile",
            offset_of!(Staging, road_path_tile),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_ROADVEH_PATH_CACHE,
            SaveLoadVersion::SLV_PATH_CACHE_FORMAT,
        ),
    ),
    sleg_condstructlist(
        b"path",
        &SL_VEHICLE_ROADVEH_PATH,
        SaveLoadVersion::SLV_PATH_CACHE_FORMAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    var!(b"gv_flags", ground => GroundState.flags, SLE_UINT16, SLV_139, SL_MAX_VERSION),
];

/// `_vehicle_roadveh_sl_compat`: original field order for `SlVehicleRoadVeh`.
static VEHICLE_ROADVEH_SL_COMPAT: [SaveLoadCompat; 15] = [
    slc_var(b"common"),
    slc_var(b"state"),
    slc_var(b"frame"),
    slc_var(b"blocked_ctr"),
    slc_var(b"overtaking"),
    slc_var(b"overtaking_ctr"),
    slc_var(b"crashed_ctr"),
    slc_var(b"reverse_ctr"),
    slc_var(b"path.td"),
    slc_var(b"path.tile"),
    slc_null(2, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_69),
    slc_var(b"gv_flags"),
    slc_null(4, SaveLoadVersion::SLV_69, SaveLoadVersion::SLV_131),
    slc_null(2, SaveLoadVersion::SLV_6, SaveLoadVersion::SLV_131),
    slc_null(16, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleRoadVeh`.
static SL_VEHICLE_ROADVEH: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_ROAD,
    &SL_VEHICLE_ROADVEH_DESC,
    &VEHICLE_ROADVEH_SL_COMPAT,
    |rv| {
        if !version_before(SaveLoadVersion::SLV_ROADVEH_PATH_CACHE)
            && version_before(SaveLoadVersion::SLV_PATH_CACHE_FORMAT)
        {
            convert_path_cache(rv);
        }
    },
);

/// `SlVehicleRoadVeh::ConvertPathCache`.
#[expect(unsafe_code, reason = "fills the loaded road vehicle's path")]
fn convert_path_cache(rv: VehicleRef) {
    with_staging(|staging| {
        let (td, tile) = (&staging.road_path_td, &staging.road_path_tile);
        /* The two vectors should be the same size, but if not we can just ignore the cache and not cause more issues. */
        if td.len() != tile.len() {
            debug!(
                sl,
                1,
                "Found RoadVehicle {} with invalid path cache, ignoring.",
                rv.index().base()
            );
            return;
        }
        // SAFETY: The loaded vehicle's path, which nothing else borrows.
        let path = unsafe { &mut *road_path(rv) };
        /* Path cache is now taken from back instead of front, so needs reversing. */
        path.extend(
            td.iter()
                .zip(tile)
                .rev()
                .map(|(&trackdir, &tile)| PathElement { trackdir, tile }),
        );
    });
}

/// `SlVehicleShip::description`.
static SL_VEHICLE_SHIP_DESC: [SaveLoad; 5] = [
    sleg_struct(b"common", &SL_SHIP_COMMON),
    var!(b"state", ship => ShipFields.state, SLE_UINT8),
    through(
        staging,
        sle_condvector(
            b"path",
            offset_of!(Staging, ship_path_td),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_SHIP_PATH_CACHE,
            SaveLoadVersion::SLV_PATH_CACHE_FORMAT,
        ),
    ),
    sleg_condstructlist(
        b"path",
        &SL_VEHICLE_SHIP_PATH,
        SaveLoadVersion::SLV_PATH_CACHE_FORMAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    var!(b"rotation", ship => ShipFields.rotation, SLE_UINT8, SLV_SHIP_ROTATION, SL_MAX_VERSION),
];

/// `_vehicle_ship_sl_compat`: original field order for `SlVehicleShip`.
static VEHICLE_SHIP_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"common"),
    slc_var(b"state"),
    slc_var(b"path"),
    slc_var(b"rotation"),
    slc_null(16, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleShip`.
static SL_VEHICLE_SHIP: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_SHIP,
    &SL_VEHICLE_SHIP_DESC,
    &VEHICLE_SHIP_SL_COMPAT,
    |s| {
        if version_before(SaveLoadVersion::SLV_PATH_CACHE_FORMAT) {
            append_ship_path(s);
        }
    },
);

/// The conversion of the ship's path in `SlVehicleShip::Load`. A save before
/// `SLV_SHIP_PATH_CACHE` has no path, and the ship gets the one an earlier load left.
#[expect(unsafe_code, reason = "fills the loaded ship's path")]
fn append_ship_path(s: VehicleRef) {
    with_staging(|staging| {
        // SAFETY: The loaded vehicle's path, which nothing else borrows.
        let path = unsafe { &mut *ship_path(s) };
        /* Path cache is now taken from back instead of front, so needs reversing. */
        path.extend(
            staging
                .ship_path_td
                .iter()
                .rev()
                .map(|&trackdir| Trackdir::from_underlying(trackdir)),
        );
    });
}

/// `SlVehicleAircraft::description`.
static SL_VEHICLE_AIRCRAFT_DESC: [SaveLoad; 11] = [
    sleg_struct(b"common", &SL_AIRCRAFT_COMMON),
    var!(b"crashed_counter", aircraft => AircraftState.crashed_counter, SLE_UINT16),
    var!(b"pos", aircraft => AircraftState.pos, SLE_UINT8),
    var!(
        b"targetairport",
        aircraft => AircraftState.targetairport,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_5
    ),
    var!(
        b"targetairport",
        aircraft => AircraftState.targetairport,
        SLE_UINT16,
        SLV_5,
        SL_MAX_VERSION
    ),
    var!(b"state", aircraft => AircraftState.state, SLE_UINT8),
    var!(b"previous_pos", aircraft => AircraftState.previous_pos, SLE_UINT8, SLV_2, SL_MAX_VERSION),
    var!(
        b"last_direction",
        aircraft => AircraftState.last_direction,
        SLE_UINT8,
        SLV_2,
        SL_MAX_VERSION
    ),
    var!(
        b"number_consecutive_turns",
        aircraft => AircraftState.number_consecutive_turns,
        SLE_UINT8,
        SLV_2,
        SL_MAX_VERSION
    ),
    var!(
        b"turn_counter",
        aircraft => AircraftState.turn_counter,
        SLE_UINT8,
        SLV_136,
        SL_MAX_VERSION
    ),
    var!(b"flags", aircraft => AircraftState.flags, SLE_UINT8, SLV_167, SL_MAX_VERSION),
];

/// `_vehicle_aircraft_sl_compat`: original field order for `SlVehicleAircraft`.
static VEHICLE_AIRCRAFT_SL_COMPAT: [SaveLoadCompat; 11] = [
    slc_var(b"common"),
    slc_var(b"crashed_counter"),
    slc_var(b"pos"),
    slc_var(b"targetairport"),
    slc_var(b"state"),
    slc_var(b"previous_pos"),
    slc_var(b"last_direction"),
    slc_var(b"number_consecutive_turns"),
    slc_var(b"turn_counter"),
    slc_var(b"flags"),
    slc_null(13, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleAircraft`.
static SL_VEHICLE_AIRCRAFT: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_AIRCRAFT,
    &SL_VEHICLE_AIRCRAFT_DESC,
    &VEHICLE_AIRCRAFT_SL_COMPAT,
    |_| {},
);

/// `SlVehicleEffect::description`.
static SL_VEHICLE_EFFECT_DESC: [SaveLoad; 15] = [
    var!(b"subtype", subtype, SLE_UINT8),
    var!(
        b"tile",
        tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"tile", tile, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"x_pos",
        x_pos,
        SLE_FILE_I16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"x_pos", x_pos, SLE_INT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"y_pos",
        y_pos,
        SLE_FILE_I16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"y_pos", y_pos, SLE_INT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"z_pos",
        z_pos,
        SLE_FILE_U8 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_164
    ),
    var!(b"z_pos", z_pos, SLE_INT32, SLV_164, SL_MAX_VERSION),
    sle_var(
        b"sprite_cache.sprite_seq.seq[0].sprite",
        offset_of!(VehicleRecord, sprite_seq.seq) + offset_of!(PalSpriteID, sprite),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
    ),
    var!(b"progress", progress, SLE_UINT8),
    var!(b"vehstatus", vehstatus, SLE_UINT8),
    var!(b"animation_state", effect => EffectState.animation_state, SLE_UINT16),
    var!(b"animation_substate", effect => EffectState.animation_substate, SLE_UINT8),
    var!(b"spritenum", spritenum, SLE_UINT8, SLV_2, SL_MAX_VERSION),
];

/// `_vehicle_effect_sl_compat`: original field order for `SlVehicleEffect`.
static VEHICLE_EFFECT_SL_COMPAT: [SaveLoadCompat; 13] = [
    slc_var(b"subtype"),
    slc_var(b"tile"),
    slc_var(b"x_pos"),
    slc_var(b"y_pos"),
    slc_var(b"z_pos"),
    slc_var(b"sprite_cache.sprite_seq.seq[0].sprite"),
    slc_null(5, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_59),
    slc_var(b"progress"),
    slc_var(b"vehstatus"),
    slc_var(b"animation_state"),
    slc_var(b"animation_substate"),
    slc_var(b"spritenum"),
    slc_null(15, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleEffect`.
static SL_VEHICLE_EFFECT: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_EFFECT,
    &SL_VEHICLE_EFFECT_DESC,
    &VEHICLE_EFFECT_SL_COMPAT,
    |_| {},
);

/// `SlVehicleDisaster::description`.
static SL_VEHICLE_DISASTER_DESC: [SaveLoad; 27] = [
    sle_ref(
        b"next",
        offset_of!(VehicleRecord, next),
        SLRefType::REF_VEHICLE_OLD,
    ),
    var!(b"subtype", subtype, SLE_UINT8),
    var!(
        b"tile",
        tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"tile", tile, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"dest_tile",
        dest_tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"dest_tile", dest_tile, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"x_pos",
        x_pos,
        SLE_FILE_I16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"x_pos", x_pos, SLE_INT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"y_pos",
        y_pos,
        SLE_FILE_I16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"y_pos", y_pos, SLE_INT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"z_pos",
        z_pos,
        SLE_FILE_U8 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_164
    ),
    var!(b"z_pos", z_pos, SLE_INT32, SLV_164, SL_MAX_VERSION),
    var!(b"direction", direction, SLE_UINT8),
    var!(b"owner", owner, SLE_UINT8),
    var!(b"vehstatus", vehstatus, SLE_UINT8),
    var!(
        b"current_order.dest",
        disaster => DisasterState.state,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_5
    ),
    var!(
        b"current_order.dest",
        disaster => DisasterState.state,
        SLE_UINT16,
        SLV_5,
        SLV_DISASTER_VEH_STATE
    ),
    var!(
        b"state",
        disaster => DisasterState.state,
        SLE_UINT16,
        SLV_DISASTER_VEH_STATE,
        SL_MAX_VERSION
    ),
    sle_var(
        b"sprite_cache.sprite_seq.seq[0].sprite",
        offset_of!(VehicleRecord, sprite_seq.seq) + offset_of!(PalSpriteID, sprite),
        VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
    ),
    var!(
        b"age",
        age,
        SLE_FILE_U16 | SLE_VAR_I32,
        SL_MIN_VERSION,
        SLV_31
    ),
    var!(b"age", age, SLE_INT32, SLV_31, SL_MAX_VERSION),
    var!(b"tick_counter", tick_counter, SLE_UINT8),
    var!(
        b"image_override",
        disaster => DisasterState.image_override,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_191
    ),
    var!(
        b"image_override",
        disaster => DisasterState.image_override,
        SLE_UINT32,
        SLV_191,
        SL_MAX_VERSION
    ),
    var!(
        b"big_ufo_destroyer_target",
        disaster => DisasterState.big_ufo_destroyer_target,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_191
    ),
    var!(
        b"big_ufo_destroyer_target",
        disaster => DisasterState.big_ufo_destroyer_target,
        SLE_UINT32,
        SLV_191,
        SL_MAX_VERSION
    ),
    var!(b"flags", disaster => DisasterState.flags, SLE_UINT8, SLV_194, SL_MAX_VERSION),
];

/// `_vehicle_disaster_sl_compat`: original field order for `SlVehicleDisaster`.
static VEHICLE_DISASTER_SL_COMPAT: [SaveLoadCompat; 19] = [
    slc_var(b"next"),
    slc_var(b"subtype"),
    slc_var(b"tile"),
    slc_var(b"dest_tile"),
    slc_var(b"x_pos"),
    slc_var(b"y_pos"),
    slc_var(b"z_pos"),
    slc_var(b"direction"),
    slc_null(5, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_58),
    slc_var(b"owner"),
    slc_var(b"vehstatus"),
    slc_var(b"current_order.dest"),
    slc_var(b"sprite_cache.sprite_seq.seq[0].sprite"),
    slc_var(b"age"),
    slc_var(b"tick_counter"),
    slc_var(b"image_override"),
    slc_var(b"big_ufo_destroyer_target"),
    slc_var(b"flags"),
    slc_null(16, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `SlVehicleDisaster`.
static SL_VEHICLE_DISASTER: SlVehicleType = SlVehicleType::new(
    VehicleType::VEH_DISASTER,
    &SL_VEHICLE_DISASTER_DESC,
    &VEHICLE_DISASTER_SL_COMPAT,
    |_| {},
);

/// `_vehicle_desc`.
static VEHICLE_DESC: [SaveLoad; 7] = [
    sle_savebyte(b"type", offset_of!(VehicleRecord, r#type)),
    sleg_struct(b"train", &SL_VEHICLE_TRAIN),
    sleg_struct(b"roadveh", &SL_VEHICLE_ROADVEH),
    sleg_struct(b"ship", &SL_VEHICLE_SHIP),
    sleg_struct(b"aircraft", &SL_VEHICLE_AIRCRAFT),
    sleg_struct(b"effect", &SL_VEHICLE_EFFECT),
    sleg_struct(b"disaster", &SL_VEHICLE_DISASTER),
];

/// `_vehicle_sl_compat`: original field order for `_vehicle_desc`.
static VEHICLE_SL_COMPAT: [SaveLoadCompat; 7] = [
    slc_var(b"type"),
    slc_var(b"train"),
    slc_var(b"roadveh"),
    slc_var(b"ship"),
    slc_var(b"aircraft"),
    slc_var(b"effect"),
    slc_var(b"disaster"),
];

/// `new (index) T()` for the class of the vehicle type `kind`: the pool's two errors, as their
/// texts, before the native allocation, which cannot fail after them.
pub(super) fn new_vehicle_at(
    scheduler: &SchedulerServices,
    kind: VehicleType,
    index: VehicleID,
) -> Result<VehicleRef, String> {
    if index >= VehicleID::End {
        return Err(format!(
            "Vehicle index {} out of range ({})",
            index.base(),
            VehicleID::End.base()
        ));
    }
    if get_if_valid(scheduler.pool(), index).is_some() {
        return Err(format!("Vehicle index {} already in use", index.base()));
    }
    Ok(VehicleRef::of((scheduler.new_vehicle_at)(kind, index)))
}

/// What `VEHSChunkHandler::Load` converts in a vehicle once its row is read.
fn convert_loaded(services: &OpenTTDSaveLoadServices, v: VehicleRef) {
    let cargo_count = with_staging(|staging| staging.cargo_count);
    if cargo_count != 0
        && is_company_buildable_vehicle_type(v.r#type())
        && CARGOPACKET_POOL.can_allocate(1)
    {
        /* Don't construct the packet with station here, because that'll fail with old savegames */
        let cp = with_staging(|staging| {
            CargoPacket::create_loaded(
                shared_services(services),
                cargo_count,
                u16::from(staging.cargo_periods),
                staging.cargo_source,
                staging.cargo_source_xy,
                staging.cargo_feeder_share,
            )
        });
        append_packet(v, cp);
    }

    /* Old savegames used 'last_station_visited = 0xFF' */
    if version_before(SaveLoadVersion::SLV_5)
        && v.last_station_visited() == StationID::from_base(0xFF)
    {
        v.set_last_station_visited(StationID::Invalid);
    }

    if version_before(SaveLoadVersion::SLV_182) {
        v.set_last_loading_station(StationID::Invalid);
    }

    if version_before(SaveLoadVersion::SLV_5) {
        split_order_type(v);
    }

    /* Advanced vehicle lists got added */
    if version_before(SaveLoadVersion::SLV_60) {
        v.set_group_id(GroupID::DEFAULT_GROUP);
    }
}

/// Convert the `current_order.type` (which is a mix of type and flags, because in those
/// versions, they both were 4 bits big) to type and flags.
#[expect(unsafe_code, reason = "edits the loaded vehicle's current order")]
fn split_order_type(v: VehicleRef) {
    let order = v.current_order_pointer();
    let mixed = read_field!(order, r#type);
    write_field!(order, flags, gb_u8(mixed, 4, 4));
    write_field!(order, r#type, mixed & 0x0F);
}

/// `v->cargo.Append(cp)`.
#[expect(
    unsafe_code,
    reason = "adds the caller's new packet to the live vehicle's list"
)]
pub(super) fn append_packet(v: VehicleRef, cp: *mut CargoPacket) {
    // SAFETY: The live vehicle's list, and a new packet that no list holds.
    unsafe { VehicleCargoList::append(v.cargo(), cp, MoveToAction::MTA_KEEP) };
}

/// `VEHSChunkHandler`.
pub(super) struct VehsChunkHandler;

/// The chunk of the vehicles.
pub(super) static VEHS: VehsChunkHandler = VehsChunkHandler;

impl RustChunkHandler for VehsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"VEHS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_SPARSE_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &VEHICLE_DESC)?;

        /* Write the vehicles */
        for v in vehicles(shared_services(services)) {
            set_array_index(v.index().base());
            sl_object(services, v.0.as_ptr().cast(), &VEHICLE_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "`VehicleID(index)` converts the int to uint32_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &VEHICLE_DESC, &VEHICLE_SL_COMPAT)?;

        with_staging(|staging| staging.cargo_count = 0);

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let vtype = VehicleType::from_underlying(read_byte(services)?);
            if vtype >= VehicleType::VEH_END {
                // Savegame shouldn't contain invalid vehicles
                return Err(corrupt("Invalid vehicle type"));
            }
            let v = new_vehicle_at(
                super::order_sl::orders(services).scheduler(),
                vtype,
                VehicleID::from_base(index as u32),
            )
            .map_err(corrupt)?;

            sl_object(services, v.0.as_ptr().cast(), &slt)?;
            convert_loaded(services, v);
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        for v in vehicles(shared_services(services)) {
            sl_object(services, v.0.as_ptr().cast(), &VEHICLE_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests;
