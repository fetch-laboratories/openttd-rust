/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `station_sl.cpp` and `compat/station_sl_compat.h`: code handling saving and loading of
//! stations. Holds `STNS`, `STNN` and `ROAD`, and the station conversions of `AfterLoadGame`
//! the original keeps in this file.
//!
//! A handler's object is the live record of a station, a waypoint or a road stop, or a goods
//! entry in a station's record. A table addresses a member of the object by its offset. What
//! the codec cannot reach in place passes through the process-wide [`Staging`]. Records and
//! staging are read and written only between codec calls or through the addresses the tables
//! hand the codec, on the codec's serialized thread. No borrow of either spans a codec call
//! that loads or fixes pointers; a save borrows an entry's cargo and flows, which it only
//! reads.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_condarr,
    sle_condref, sle_condreflist, sle_condsstr, sle_condvar, sle_condvar_proc, sle_ref,
    sle_reflist, sle_savebyte, sle_var, sleg_condstructlist, sleg_struct, sleg_structlist, through,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::struct_vector::{load_items, load_vector, save_vector};
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    get_struct_list_length, iterate_array, read_byte, set_array_index, set_struct_list_length,
    shared_services, version_before,
};
use crate::base_station_base::{
    self, BaseStation, Members, RoadStopTileData, SpecMapping, Station, StationRectMode, Waypoint,
    goods, set_name,
};
use crate::bitmath_func::{gb_u16, has_bit, sb_u8};
use crate::cargo_flow::FlowStat;
use crate::cargo_storage::{CargoPacket, StationCargoList};
use crate::cargo_type::CargoType;
use crate::cargopacket::CARGOPACKET_POOL;
use crate::company_type::Owner;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::map_func::{Map, World};
use crate::math::is_inside_bs;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_roadstop::road_stop_update_cached_triggers;
use crate::newgrf_station::{commands, get_station_spec};
use crate::newgrf_storage::PersistentStorageRef;
use crate::order_type::OrderType;
use crate::orders::{Leaves, OrderRef, current_order, iterate_lists};
use crate::raw_field::read_field;
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::services::{ByteSpan, Services};
use crate::services_assert::native_assert;
use crate::station::Ctx;
use crate::station_association::{cache, rebind};
use crate::station_base::{Airport, GoodsEntry, get_primary_road_stop, goods_entry};
use crate::station_cmd::set_rail_station_tile_flags;
use crate::station_service::{
    loading_vehicles_begin, loading_vehicles_clear, loading_vehicles_next,
    loading_vehicles_push_back, loading_vehicles_value, set_goods_status,
};
use crate::station_type::{
    RoadStopID, RoadStopType, StationFacilities, StationFacility, StationHadVehicleOfType,
    StationID, StationType,
};
use crate::table::strings::{STR_SV_STNAME_BUOY, STR_SV_STNAME_WAYPOINT};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::{VehicleRecord, vehicles};
use crate::vehicle_type::VehicleType;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::offset_of;
use std::ops::Bound::{Excluded, Unbounded};

/// `NUM_CARGO`, as a list length.
const NUM_CARGO: usize = CargoType::NUM_CARGO.base() as usize;

/// The original's file statics and handler statics, and the members of a station the codec
/// cannot reach in place.
struct Staging {
    /// `_waiting_acceptance`.
    waiting_acceptance: u16,
    /// `_old_num_flows`.
    old_num_flows: u32,
    /// `_cargo_source`.
    cargo_source: StationID,
    /// `_cargo_source_xy`.
    cargo_source_xy: TileIndex,
    /// `_cargo_periods`.
    cargo_periods: u8,
    /// `_cargo_feeder_share`.
    cargo_feeder_share: i64,
    /// `_packets`.
    packets: VecDeque<*mut CargoPacket>,
    /// `_old_num_dests`.
    old_num_dests: u32,
    /// `_old_st_persistent_storage.storage`.
    old_storage: [i32; 16],
    /// `SlStationSpecList<StationSpec>::last_num_specs`: number of specs of the last loaded
    /// station.
    last_num_station_specs: u8,
    /// `SlStationSpecList<RoadStopSpec>::last_num_specs`, which no table loads.
    last_num_road_stop_specs: u8,
    /// `SlStationGoods::cargo_reserved_count`.
    cargo_reserved_count: u32,
    /// `loading_vehicles` of the station, whose entries keep their addresses.
    loading_vehicles: VecDeque<*mut VehicleRecord>,
    /// `name` of the station, whose bytes C++ shares.
    name: Vec<u8>,
}

static STAGING: GameState<Staging> = GameState::new(Staging {
    waiting_acceptance: 0,
    old_num_flows: 0,
    cargo_source: StationID::from_base(0),
    cargo_source_xy: TileIndex::from_base(0),
    cargo_periods: 0,
    cargo_feeder_share: 0,
    packets: VecDeque::new(),
    old_num_dests: 0,
    old_storage: [0; 16],
    last_num_station_specs: 0,
    last_num_road_stop_specs: 0,
    cargo_reserved_count: 0,
    loading_vehicles: VecDeque::new(),
    name: Vec::new(),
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

/// `SLE_CONDVAR` of a member of the `repr(C)` record `Type`, or `SLEG_CONDVAR` of a member of
/// [`Staging`]: the name, the member, its file and memory types and its versions, which are all
/// versions where the row names none.
macro_rules! var {
    ($name:literal, $Type:ident.$($field:ident).+, $conv:ident $(| $var:ident)?) => {
        var!($name, $Type.$($field).+, $conv $(| $var)?, SL_MIN_VERSION, SL_MAX_VERSION)
    };
    (
        $name:literal, Staging.$field:ident, $conv:ident $(| $var:ident)?,
        $from:ident, $to:ident
    ) => {
        sle_condvar_proc(
            $name,
            staging,
            offset_of!(Staging, $field),
            VarTypes::$conv$(.or(VarTypes::$var))?,
            SaveLoadVersion::$from,
            SaveLoadVersion::$to,
        )
    };
    (
        $name:literal, $Type:ident.$($field:ident).+, $conv:ident $(| $var:ident)?,
        $from:ident, $to:ident
    ) => {
        sle_condvar(
            $name,
            offset_of!($Type, $($field).+),
            VarTypes::$conv$(.or(VarTypes::$var))?,
            SaveLoadVersion::$from,
            SaveLoadVersion::$to,
        )
    };
}

/// `SLE_CONDREF` of a member of the station's record, saved in every version where the row names
/// none.
macro_rules! reference {
    ($name:literal, $($field:ident).+, $rt:ident) => {
        reference!($name, $($field).+, $rt, SL_MIN_VERSION, SL_MAX_VERSION)
    };
    ($name:literal, $($field:ident).+, $rt:ident, $from:ident, $to:ident) => {
        sle_condref(
            $name,
            offset_of!(Members, $($field).+),
            SLRefType::$rt,
            SaveLoadVersion::$from,
            SaveLoadVersion::$to,
        )
    };
}

/// The row of the station's name, through the staging.
const fn name_row(from: SaveLoadVersion) -> SaveLoad {
    through(
        staging,
        sle_condsstr(
            b"name",
            offset_of!(Staging, name),
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
            from,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    )
}

/// The row of `loading_vehicles`, through the staging.
const fn loading_vehicles_row(from: SaveLoadVersion) -> SaveLoad {
    through(
        staging,
        sle_condreflist(
            b"loading_vehicles",
            offset_of!(Staging, loading_vehicles),
            SLRefType::REF_VEHICLE,
            from,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    )
}

/// `SlObject(st, slt)` that saves the station's name.
fn save_with_name(
    services: &OpenTTDSaveLoadServices,
    st: *mut BaseStation,
    slt: &[SaveLoad],
) -> Status {
    with_staging(|staging| base_station_base::copy_name(st, &mut staging.name));
    sl_object(services, st.cast(), slt)
}

/// `SlObject(st, slt)` that loads the station's name, and stores what a failed load read of it.
fn load_with_name(
    services: &OpenTTDSaveLoadServices,
    st: *mut BaseStation,
    slt: &[SaveLoad],
) -> Status {
    with_staging(|staging| base_station_base::copy_name(st, &mut staging.name));
    let status = sl_object(services, st.cast(), slt);
    with_staging(|staging| set_name(st, ByteSpan::of(&staging.name)));
    status
}

/// Copy the entries of the station's loading queue to the staging. While a save loads they are
/// reference numbers, which nothing reads through.
#[expect(unsafe_code, reason = "walks the live station's queue")]
fn export_loading_vehicles(st: *mut BaseStation) {
    with_staging(|staging| {
        staging.loading_vehicles.clear();
        // SAFETY: The module's contract: a live station's queue, which nothing changes here.
        unsafe {
            let mut entry = loading_vehicles_begin(st);
            while !entry.is_null() {
                staging
                    .loading_vehicles
                    .push_back(loading_vehicles_value(entry));
                entry = loading_vehicles_next(entry);
            }
        }
    });
}

/// `SlObject(st, slt)` that loads or fixes the station's loading queue. A failure keeps the
/// entries read so far, as the original's list does.
#[expect(unsafe_code, reason = "refills the live station's queue")]
fn sl_object_with_queue(
    services: &OpenTTDSaveLoadServices,
    st: *mut BaseStation,
    slt: &[SaveLoad],
) -> Status {
    export_loading_vehicles(st);
    let status = sl_object(services, st.cast(), slt);
    with_staging(|staging| {
        // SAFETY: The module's contract: a live station, none of whose queue nodes is borrowed.
        unsafe {
            loading_vehicles_clear(st);
            for v in staging.loading_vehicles.drain(..) {
                loading_vehicles_push_back(st, v);
            }
        }
    });
    status
}

/// `UpdateWaypointOrder`: update the buoy orders to be waypoint orders.
fn update_waypoint_order(s: &Services, o: OrderRef) {
    if !o.view().is_type(OrderType::OT_GOTO_STATION) {
        return;
    }

    let destination = o.view().get_destination().to_station_id();
    if !is_old_buoy(Station::get(s, destination)) {
        return;
    }

    o.make_go_to_waypoint(destination);
}

/// `(st->had_vehicle_of_type & HVOT_WAYPOINT) != 0`.
fn is_old_buoy(st: *const BaseStation) -> bool {
    let seen = base_station_base::had_vehicle_of_type(st);
    seen & StationHadVehicleOfType::HVOT_WAYPOINT != StationHadVehicleOfType::HVOT_NONE
}

/// `MoveBuoysToWaypoints`: perform all steps to upgrade from the old station buoys to the new
/// version that uses waypoints. This includes some old saveload mechanics.
#[expect(
    unsafe_code,
    reason = "reads the station table and extends the new waypoint's rectangle"
)]
fn move_buoys_to_waypoints(orders: &Leaves) {
    let s = orders.shared();
    let uses_waypoints = |v: VehicleRef| {
        let vt = v.r#type();
        vt == VehicleType::VEH_SHIP || vt == VehicleType::VEH_TRAIN
    };

    /* Buoy orders become waypoint orders */
    for ol in iterate_lists(orders) {
        if !uses_waypoints(ol.first_shared_unchecked()) {
            continue;
        }

        let orders = ol.orders();
        for i in 0..orders.len() {
            // SAFETY: The live list's order, which nothing else borrows.
            update_waypoint_order(s, unsafe { OrderRef::of(orders.order_address(i)) });
        }
    }

    for v in vehicles(s) {
        if !uses_waypoints(v) {
            continue;
        }

        update_waypoint_order(s, current_order(v));
    }

    /* Now make the stations waypoints */
    let table = commands(s);
    let w = World::new(s);
    let ctx = Ctx::from_shared(s);
    let add_tile = |wp: *mut BaseStation, t: TileIndex| {
        // SAFETY: The live waypoint's rectangle, which `BeforeAddTile` alone reaches.
        unsafe { &mut *base_station_base::rect(wp) }.before_add_tile(
            t,
            StationRectMode::ADD_FORCE,
            &ctx,
        );
    };
    for st in Station::iterate(s) {
        if !is_old_buoy(st) {
            continue;
        }

        let index = base_station_base::index(st);
        let xy = base_station_base::xy(st);
        let town = base_station_base::town(st);
        let string_id = base_station_base::string_id(st);
        let mut name = Vec::new();
        base_station_base::copy_name(st, &mut name);
        let build_date = base_station_base::build_date(st);
        /* TTDPatch could use "buoys with rail station" for rail waypoints */
        let train_st = base_station_base::train_station(st);
        let train = train_st.tile != TileIndex::INVALID_TILE;

        /* Delete the station, so we can make it a real waypoint. */
        // SAFETY: The command table names the process-lifetime station table.
        (unsafe { &*table.station }.delete_station)(st);

        /* Stations and waypoints are in the same pool, so if a station
         * is deleted there must be place for a Waypoint. */
        native_assert!(BaseStation::can_allocate_item(s));
        let wp = (table.new_waypoint_at)(index, xy);
        base_station_base::set_town(wp, town);
        base_station_base::set_string_id(
            wp,
            if train {
                STR_SV_STNAME_WAYPOINT
            } else {
                STR_SV_STNAME_BUOY
            },
        );
        set_name(wp, ByteSpan::of(&name));
        base_station_base::set_delete_ctr(wp, 0); // Just reset delete counter for once.
        base_station_base::set_build_date(wp, build_date);
        base_station_base::set_owner(
            wp,
            if train {
                w.owner(xy)
            } else {
                Owner::OWNER_NONE
            },
        );

        let (id, buoy) = (string_id.base(), STR_SV_STNAME_BUOY.base());
        if is_inside_bs(id as usize, buoy as usize, 9) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the original stores the difference in the uint16_t `town_cn`"
            )]
            base_station_base::set_town_cn(wp, (id - buoy) as u16);
        }

        if train {
            /* When we make a rail waypoint of the station, convert the map as well. */
            for t in train_st.tiles(s.map()) {
                if !w.is_tile_type(t, TileType::MP_STATION) || w.get_station_index(t) != index {
                    continue;
                }

                let mut m6 = World::byte(w.types.m6(t));
                sb_u8(&mut m6, 3, 3, StationType::RailWaypoint.to_underlying());
                let _ = w.types.set_m6(t, m6);
                add_tile(wp, t);
            }

            base_station_base::set_train_station(wp, train_st);
            base_station_base::add_facilities(
                wp,
                StationFacilities::from_element(StationFacility::Train),
            );
        } else if w.is_buoy_tile(xy) && w.get_station_index(xy) == index {
            add_tile(wp, xy);
            base_station_base::add_facilities(
                wp,
                StationFacilities::from_element(StationFacility::Dock),
            );
        }
    }
}

/// [`move_buoys_to_waypoints`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_move_buoys_to_waypoints(orders: &Leaves) {
    move_buoys_to_waypoints(orders);
}

/// `area.Add(rs->xy)` for each stop of the list at `rs`.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the live road stops, and a store to the live station's area"
)]
fn add_road_stops(map: Map, area: *mut TileArea, mut rs: *const RoadStop) {
    while !rs.is_null() {
        // SAFETY: The module's contract: a member of a live station; the borrow ends here.
        unsafe { &mut *area }.add(read_field!(rs, xy), map);
        rs = read_field!(rs, next);
    }
}

/// `AfterLoadStations`.
fn after_load_stations(s: &Services) {
    /* Update the speclists of all stations to point to the currently loaded custom stations. */
    for st in BaseStation::iterate(s) {
        rebind(st);

        if Station::is_expected(st) {
            for (area, stops) in [
                (base_station_base::bus_station(st), RoadStopType::Bus),
                (base_station_base::truck_station(st), RoadStopType::Truck),
            ] {
                add_road_stops(s.map(), area, get_primary_road_stop(st, stops));
            }
        }

        cache(st);
        road_stop_update_cached_triggers(st);
    }

    /* Station blocked, wires and pylon flags need to be stored in the map. This is effectively cached data, so no
     * version check is necessary. */
    let w = World::new(s);
    let table = commands(s);
    for t in Map::iterate(w.types.count()) {
        if w.has_station_tile_rail(t) {
            set_rail_station_tile_flags(table, t, get_station_spec(s, t));
        }
    }
}

/// [`after_load_stations`]'s export: `AfterLoadGame` runs it twice, and a GRF reload once.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_after_load_stations(s: &Services) {
    after_load_stations(s);
}

/// The free pool index a save names, with the station pool's two errors, as their texts. The
/// native allocation at the index cannot fail after them.
fn free_index(shared: &Services, index: StationID) -> Result<StationID, String> {
    if index >= StationID::End {
        return Err(format!(
            "Station index {} out of range ({})",
            index.base(),
            StationID::End.base()
        ));
    }
    if !BaseStation::get_if_valid(shared, index).is_null() {
        return Err(format!("Station index {} already in use", index.base()));
    }
    Ok(index)
}

/// `new (index) Station()`, or the pool's error.
pub(super) fn new_station_at(
    shared: &Services,
    index: StationID,
) -> Result<*mut BaseStation, String> {
    let index = free_index(shared, index)?;
    Ok((commands(shared).new_station_at)(
        index,
        TileIndex::INVALID_TILE,
    ))
}

/// `new (index) Waypoint()`, or the pool's error.
pub(super) fn new_waypoint_at(
    shared: &Services,
    index: StationID,
) -> Result<*mut BaseStation, String> {
    let index = free_index(shared, index)?;
    Ok((commands(shared).new_waypoint_at)(
        index,
        TileIndex::INVALID_TILE,
    ))
}

/// `StationCargoPair`: a next hop and the packets for it.
#[repr(C)]
struct StationCargoPair {
    first: StationID,
    second: VecDeque<*mut CargoPacket>,
}

/// `FlowSaveLoad`.
#[repr(C)]
struct FlowSaveLoad {
    source: StationID,
    via: StationID,
    share: u32,
    restricted: u8,
}

/// `SwapPackets`: swap the temporary packets with the packets without specific destination in
/// the given goods entry. Assert that at least one of those is empty.
#[expect(unsafe_code, reason = "borrows the live goods entry's cargo")]
fn swap_packets(ge: *mut GoodsEntry) {
    // SAFETY: The module's contract; the borrow ends here.
    let ge_packets = unsafe { &mut *GoodsEntry::get_or_create_cargo(ge) };
    with_staging(|staging| {
        if staging.packets.is_empty() {
            if !ge_packets.has_key(StationID::Invalid) {
                return;
            }
        } else {
            native_assert!(!ge_packets.has_packets_for(StationID::Invalid));
        }
        ge_packets.swap_packets(StationID::Invalid, &mut staging.packets);
    });
}

/// The three methods of a [`StructHandler`] that name its tables, and its load description's
/// member.
macro_rules! tables {
    ($description:expr, $compat:expr) => {
        fn description(&self) -> &'static [SaveLoad] {
            $description
        }

        fn compat_description(&self) -> &'static [SaveLoadCompat] {
            $compat
        }

        fn load_description(&self) -> &LoadDescription {
            &self.0
        }
    };
}

/// `SlStationSpecList<T>::description`.
macro_rules! spec_list_desc {
    ($Spec:ty) => {
        [
            sle_condvar(
                b"grfid",
                offset_of!(SpecMapping<$Spec>, grfid),
                VarTypes::SLE_UINT32,
                SaveLoadVersion::SLV_27,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
            sle_condvar(
                b"localidx",
                offset_of!(SpecMapping<$Spec>, localidx),
                VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
                SaveLoadVersion::SLV_27,
                SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
            ),
            sle_condvar(
                b"localidx",
                offset_of!(SpecMapping<$Spec>, localidx),
                VarTypes::SLE_UINT16,
                SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
                SaveLoadVersion::SL_MAX_VERSION,
            ),
        ]
    };
}
static STATION_SPEC_LIST_DESC: [SaveLoad; 3] = spec_list_desc!(crate::newgrf_station::StationSpec);
static ROAD_STOP_SPEC_LIST_DESC: [SaveLoad; 3] =
    spec_list_desc!(crate::newgrf_roadstop::RoadStopSpec);

/// `_station_spec_list_sl_compat`: original field order for `SlStationSpecList`.
static STATION_SPEC_LIST_SL_COMPAT: [SaveLoadCompat; 2] = [slc_var(b"grfid"), slc_var(b"localidx")];

/// `SlStationSpecList<T>`, over the member of the station's record `offset` bytes into it.
struct SlStationSpecList<T> {
    load_description: LoadDescription,
    description: &'static [SaveLoad; 3],
    offset: usize,
    /// `last_num_specs`.
    last_num_specs: fn(&Staging) -> u8,
    spec: std::marker::PhantomData<fn() -> T>,
}
impl<T> SlStationSpecList<T> {
    /// The station's list.
    fn vector(&self, object: *mut c_void) -> *mut NativeVec<SpecMapping<T>> {
        object.wrapping_byte_add(self.offset).cast()
    }
}
static SL_STATION_SPEC_LIST: SlStationSpecList<crate::newgrf_station::StationSpec> =
    SlStationSpecList {
        load_description: LoadDescription::new(),
        description: &STATION_SPEC_LIST_DESC,
        offset: offset_of!(Members, speclist),
        last_num_specs: |staging| staging.last_num_station_specs,
        spec: std::marker::PhantomData,
    };
static SL_ROAD_STOP_SPEC_LIST: SlStationSpecList<crate::newgrf_roadstop::RoadStopSpec> =
    SlStationSpecList {
        load_description: LoadDescription::new(),
        description: &ROAD_STOP_SPEC_LIST_DESC,
        offset: offset_of!(Members, roadstop_speclist),
        last_num_specs: |staging| staging.last_num_road_stop_specs,
        spec: std::marker::PhantomData,
    };

impl<T> StructHandler for SlStationSpecList<T> {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_vector(services, self.vector(object), self.description)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let length = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            usize::from(with_staging(|staging| (self.last_num_specs)(staging)))
        } else {
            get_struct_list_length(services, usize::from(u8::MAX))?
        };
        load_items(
            services,
            self.vector(object),
            length,
            || SpecMapping::NONE,
            self.load_description.get(),
        )
    }

    fn description(&self) -> &'static [SaveLoad] {
        self.description
    }

    fn compat_description(&self) -> &'static [SaveLoadCompat] {
        &STATION_SPEC_LIST_SL_COMPAT
    }

    fn load_description(&self) -> &LoadDescription {
        &self.load_description
    }
}

/// `SlStationCargo::description`.
static STATION_CARGO_DESC: [SaveLoad; 2] = [
    var!(b"first", StationCargoPair.first, SLE_UINT16),
    sle_reflist(
        b"second",
        offset_of!(StationCargoPair, second),
        SLRefType::REF_CARGO_PACKET,
    ),
];

/// `_station_cargo_sl_compat`: original field order for `SlStationCargo`.
static STATION_CARGO_SL_COMPAT: [SaveLoadCompat; 2] = [slc_var(b"first"), slc_var(b"second")];

/// `SlStationCargo`.
struct SlStationCargo(LoadDescription);
static SL_STATION_CARGO: SlStationCargo = SlStationCargo(LoadDescription::new());

impl StructHandler for SlStationCargo {
    #[expect(unsafe_code, reason = "borrows the saved entry's cargo")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        // SAFETY: The module's contract: null or the live entry's list, which a save only reads.
        let Some(cargo) = (unsafe { GoodsEntry::cargo(object.cast()).as_ref() }) else {
            set_struct_list_length(services, 0);
            return Ok(());
        };

        set_struct_list_length(services, cargo.map_size());
        let mut pair = StationCargoPair {
            first: StationID::Invalid,
            second: VecDeque::new(),
        };
        for next in cargo.keys() {
            pair.first = next;
            pair.second.clear();
            pair.second.extend(cargo.packets_for(next));
            sl_object(services, (&raw mut pair).cast(), self.description())?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "fills the loaded entry's cargo")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let num_dests = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            with_staging(|staging| staging.old_num_dests) as usize
        } else {
            get_struct_list_length(services, u32::MAX as usize)?
        };
        if num_dests == 0 {
            return Ok(());
        }

        let cargo = GoodsEntry::get_or_create_cargo(object.cast());
        let mut pair = StationCargoPair {
            first: StationID::Invalid,
            second: VecDeque::new(),
        };
        for _ in 0..num_dests {
            sl_object(services, (&raw mut pair).cast(), self.0.get())?;
            // SAFETY: The module's contract: the live entry's list; the borrow ends here.
            unsafe { &mut *cargo }.swap_packets(pair.first, &mut pair.second);
            native_assert!(pair.second.is_empty());
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "refills the live entry's cargo")]
    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let cargo: *mut StationCargoList = GoodsEntry::cargo(object.cast());
        if cargo.is_null() {
            return Ok(());
        }

        let mut pair = StationCargoPair {
            first: StationID::Invalid,
            second: VecDeque::new(),
        };
        // SAFETY: The module's contract: the live entry's list; each borrow ends before the
        // codec call.
        let mut next = unsafe { &*cargo }.next_key(Unbounded);
        while let Some(first) = next {
            pair.first = first;
            // SAFETY: As above.
            unsafe { &mut *cargo }.swap_packets(first, &mut pair.second);
            let status = sl_object(services, (&raw mut pair).cast(), self.description());
            // SAFETY: As above.
            unsafe { &mut *cargo }.swap_packets(first, &mut pair.second);
            status?;
            // SAFETY: As above.
            next = unsafe { &*cargo }.next_key(Excluded(first));
        }
        Ok(())
    }

    tables!(&STATION_CARGO_DESC, &STATION_CARGO_SL_COMPAT);
}

/// `SlStationFlow::description`.
static STATION_FLOW_DESC: [SaveLoad; 4] = [
    var!(b"source", FlowSaveLoad.source, SLE_UINT16),
    var!(b"via", FlowSaveLoad.via, SLE_UINT16),
    var!(b"share", FlowSaveLoad.share, SLE_UINT32),
    var!(
        b"restricted",
        FlowSaveLoad.restricted,
        SLE_BOOL,
        SLV_187,
        SL_MAX_VERSION
    ),
];

/// `_station_flow_sl_compat`: original field order for `SlStationFlow`.
static STATION_FLOW_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"source"),
    slc_var(b"via"),
    slc_var(b"share"),
    slc_var(b"restricted"),
];

/// `SlStationFlow`.
struct SlStationFlow(LoadDescription);
static SL_STATION_FLOW: SlStationFlow = SlStationFlow(LoadDescription::new());

impl StructHandler for SlStationFlow {
    #[expect(unsafe_code, reason = "borrows the saved entry's flows")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        // SAFETY: The module's contract: null or the live entry's map, which a save only reads.
        let Some(flows) = (unsafe { GoodsEntry::flows(object.cast()).as_ref() }) else {
            set_struct_list_length(services, 0);
            return Ok(());
        };

        let num_flows = flows.iter().map(|(_, fs)| fs.get_shares().len()).sum();
        set_struct_list_length(services, num_flows);

        for (source, fs) in flows.iter() {
            let mut sum_shares = 0;
            for (&share, &via) in fs.get_shares() {
                let mut flow = FlowSaveLoad {
                    source,
                    via,
                    share: share - sum_shares,
                    restricted: u8::from(share > fs.get_unrestricted()),
                };
                sum_shares = share;
                native_assert!(flow.share > 0);
                sl_object(services, (&raw mut flow).cast(), self.description())?;
            }
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "fills the loaded entry's flows")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let num_flows = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            with_staging(|staging| staging.old_num_flows) as usize
        } else {
            get_struct_list_length(services, u32::MAX as usize)?
        };
        if num_flows == 0 {
            return Ok(());
        }

        let flows = GoodsEntry::get_or_create_flows(object.cast());
        let mut flow = FlowSaveLoad {
            source: StationID::from_base(0),
            via: StationID::from_base(0),
            share: 0,
            restricted: 0,
        };
        let mut prev_source = None;
        for _ in 0..num_flows {
            sl_object(services, (&raw mut flow).cast(), self.0.get())?;
            let restricted = flow.restricted != 0;
            // SAFETY: The module's contract: the live entry's map; the borrow ends in this step.
            let flows = unsafe { &mut *flows };
            // The shares of one source follow each other. A source that comes back keeps the
            // flow it has, and drops this share.
            if prev_source == Some(flow.source) {
                flows
                    .find_mut(flow.source)
                    .expect("the previous share's flow is in the map")
                    .append_share(flow.via, flow.share, restricted);
            } else {
                flows.emplace(flow.source, FlowStat::new(flow.via, flow.share, restricted));
            }
            prev_source = Some(flow.source);
        }
        Ok(())
    }

    tables!(&STATION_FLOW_DESC, &STATION_FLOW_SL_COMPAT);
}

/// `SlStationGoods::description`.
static STATION_GOODS_DESC: [SaveLoad; 22] = [
    var!(
        b"waiting_acceptance",
        Staging.waiting_acceptance,
        SLE_UINT16,
        SL_MIN_VERSION,
        SLV_68
    ),
    var!(
        b"status",
        GoodsEntry.status,
        SLE_UINT8,
        SLV_68,
        SL_MAX_VERSION
    ),
    var!(
        b"time_since_pickup",
        GoodsEntry.time_since_pickup,
        SLE_UINT8
    ),
    var!(b"rating", GoodsEntry.rating, SLE_UINT8),
    var!(
        b"cargo_source",
        Staging.cargo_source,
        SLE_FILE_U8 | SLE_VAR_U16,
        SL_MIN_VERSION,
        SLV_7
    ),
    var!(
        b"cargo_source",
        Staging.cargo_source,
        SLE_UINT16,
        SLV_7,
        SLV_68
    ),
    var!(
        b"cargo_source_xy",
        Staging.cargo_source_xy,
        SLE_UINT32,
        SLV_44,
        SLV_68
    ),
    var!(
        b"cargo_days",
        Staging.cargo_periods,
        SLE_UINT8,
        SL_MIN_VERSION,
        SLV_68
    ),
    var!(b"last_speed", GoodsEntry.last_speed, SLE_UINT8),
    var!(b"last_age", GoodsEntry.last_age, SLE_UINT8),
    var!(
        b"cargo_feeder_share",
        Staging.cargo_feeder_share,
        SLE_FILE_U32 | SLE_VAR_I64,
        SLV_14,
        SLV_65
    ),
    var!(
        b"cargo_feeder_share",
        Staging.cargo_feeder_share,
        SLE_INT64,
        SLV_65,
        SLV_68
    ),
    var!(
        b"amount_fract",
        GoodsEntry.amount_fract,
        SLE_UINT8,
        SLV_150,
        SL_MAX_VERSION
    ),
    through(
        staging,
        sle_condreflist(
            b"packets",
            offset_of!(Staging, packets),
            SLRefType::REF_CARGO_PACKET,
            SaveLoadVersion::SLV_68,
            SaveLoadVersion::SLV_183,
        ),
    ),
    var!(
        b"old_num_dests",
        Staging.old_num_dests,
        SLE_UINT32,
        SLV_183,
        SLV_SAVELOAD_LIST_LENGTH
    ),
    var!(
        b"cargo.reserved_count",
        Staging.cargo_reserved_count,
        SLE_UINT32,
        SLV_181,
        SL_MAX_VERSION
    ),
    var!(
        b"link_graph",
        GoodsEntry.link_graph,
        SLE_UINT16,
        SLV_183,
        SL_MAX_VERSION
    ),
    var!(
        b"node",
        GoodsEntry.node,
        SLE_UINT16,
        SLV_183,
        SL_MAX_VERSION
    ),
    var!(
        b"old_num_flows",
        Staging.old_num_flows,
        SLE_UINT32,
        SLV_183,
        SLV_SAVELOAD_LIST_LENGTH
    ),
    var!(
        b"max_waiting_cargo",
        GoodsEntry.max_waiting_cargo,
        SLE_UINT32,
        SLV_183,
        SL_MAX_VERSION
    ),
    sleg_condstructlist(
        b"flow",
        &SL_STATION_FLOW,
        SaveLoadVersion::SLV_183,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_condstructlist(
        b"cargo",
        &SL_STATION_CARGO,
        SaveLoadVersion::SLV_183,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `_station_goods_sl_compat`: original field order for `SlStationGoods`.
static STATION_GOODS_SL_COMPAT: [SaveLoadCompat; 21] = [
    slc_var(b"waiting_acceptance"),
    slc_var(b"status"),
    slc_null(2, SaveLoadVersion::SLV_51, SaveLoadVersion::SLV_68),
    slc_var(b"time_since_pickup"),
    slc_var(b"rating"),
    slc_var(b"cargo_source"),
    slc_var(b"cargo_source_xy"),
    slc_var(b"cargo_days"),
    slc_var(b"last_speed"),
    slc_var(b"last_age"),
    slc_var(b"cargo_feeder_share"),
    slc_var(b"amount_fract"),
    slc_var(b"packets"),
    slc_var(b"old_num_dests"),
    slc_var(b"cargo.reserved_count"),
    slc_var(b"link_graph"),
    slc_var(b"node"),
    slc_var(b"old_num_flows"),
    slc_var(b"max_waiting_cargo"),
    slc_var(b"flow"),
    slc_var(b"cargo"),
];

/// `SlStationGoods`.
struct SlStationGoods(LoadDescription);
static SL_STATION_GOODS: SlStationGoods = SlStationGoods(LoadDescription::new());

/// `GetNumCargo`'s lengths by version: the number of cargoes used by this savegame version, or
/// none where the savegame holds the length.
fn num_cargo_by_version() -> Option<usize> {
    if version_before(SaveLoadVersion::SLV_55) {
        return Some(12);
    }
    if version_before(SaveLoadVersion::SLV_EXTEND_CARGOTYPES) {
        return Some(32);
    }
    version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH).then_some(NUM_CARGO)
}

/// The goods entries of the station `object` for its first `count` cargoes.
fn goods_entries(object: *mut c_void, count: usize) -> impl Iterator<Item = *mut GoodsEntry> {
    let st = Station::from(object.cast());
    let first = goods(st, CargoType::from_base(0));
    (0..count.min(NUM_CARGO)).map(move |cargo| first.wrapping_add(cargo))
}

/// What a save before `SLV_68` holds in place of the goods entry's status and packets.
#[expect(unsafe_code, reason = "adds a new packet to the loaded entry's cargo")]
fn convert_waiting_acceptance(services: &OpenTTDSaveLoadServices, ge: *mut GoodsEntry) {
    let waiting_acceptance = with_staging(|staging| staging.waiting_acceptance);
    let mut status = GoodsEntry::status(ge);
    status.set_to(
        goods_entry::State::Acceptance,
        has_bit(waiting_acceptance, 15),
    );
    set_goods_status(ge, status);
    let count = gb_u16(waiting_acceptance, 0, 12);
    if count == 0 {
        return;
    }

    /* Make sure we can allocate the CargoPacket. This is safe
     * as there can only be ~64k stations and 32 cargoes in these
     * savegame versions. As the CargoPacketPool has more than
     * 16 million entries; it fits by an order of magnitude. */
    native_assert!(CARGOPACKET_POOL.can_allocate(1));

    /* Don't construct the packet with station here, because that'll fail with old savegames */
    let cp = with_staging(|staging| {
        /* In old versions, enroute_from used 0xFF as StationID::Invalid() */
        let old_invalid = version_before(SaveLoadVersion::SLV_7)
            && staging.cargo_source == StationID::from_base(0xFF);
        CargoPacket::create_loaded(
            shared_services(services),
            count,
            u16::from(staging.cargo_periods),
            if old_invalid {
                StationID::Invalid
            } else {
                staging.cargo_source
            },
            staging.cargo_source_xy,
            staging.cargo_feeder_share,
        )
    });
    // SAFETY: The live entry's list, and a new packet that no list holds.
    unsafe {
        StationCargoList::append(GoodsEntry::get_or_create_cargo(ge), cp, StationID::Invalid)
    };
    status.set(goods_entry::State::Rating);
    set_goods_status(ge, status);
}

impl StructHandler for SlStationGoods {
    #[expect(unsafe_code, reason = "reads the saved entry's cargo")]
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        set_struct_list_length(services, NUM_CARGO);

        for ge in goods_entries(object, NUM_CARGO) {
            // SAFETY: The module's contract: null or the live entry's list; the borrow ends here.
            let reserved = unsafe { GoodsEntry::cargo(ge).as_ref() }
                .map_or(0, StationCargoList::reserved_count);
            with_staging(|staging| staging.cargo_reserved_count = reserved);
            sl_object(services, ge.cast(), self.description())?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "fills the loaded entry's cargo")]
    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        let st: *mut BaseStation = Station::from(object.cast());

        /* Before savegame version 161, persistent storages were not stored in a pool. */
        if version_before(SaveLoadVersion::SLV_161)
            && !version_before(SaveLoadVersion::SLV_145)
            && base_station_base::facilities(st).test(StationFacility::Airport)
        {
            /* Store the old persistent storage. The GRFID will be added later. */
            let storage = shared_services(services).sprite_groups().storage();
            native_assert!(PersistentStorageRef::can_allocate_item(storage));
            let psa = PersistentStorageRef::new(
                storage,
                0,
                GrfSpecFeature::GSF_INVALID,
                TileIndex::from_base(0),
            );
            Airport::set_psa(st, psa.shell());
            psa.set_first_values(with_staging(|staging| staging.old_storage));
        }

        let count = match num_cargo_by_version() {
            Some(count) => count,
            /* Read from the savegame how long the list is. */
            None => get_struct_list_length(services, NUM_CARGO)?,
        };
        for ge in goods_entries(object, count) {
            sl_object(services, ge.cast(), self.0.get())?;
            let reserved = with_staging(|staging| staging.cargo_reserved_count);
            if !version_before(SaveLoadVersion::SLV_181) && reserved != 0 {
                // SAFETY: The module's contract: the live entry's list; the borrow ends here.
                unsafe { &mut *GoodsEntry::get_or_create_cargo(ge) }.set_reserved_count(reserved);
            }
            if version_before(SaveLoadVersion::SLV_183) {
                swap_packets(ge);
            }
            if version_before(SaveLoadVersion::SLV_68) {
                convert_waiting_acceptance(services, ge);
            }
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        // The versions that hold the length hold every cargo.
        for ge in goods_entries(object, num_cargo_by_version().unwrap_or(NUM_CARGO)) {
            if version_before(SaveLoadVersion::SLV_183) {
                swap_packets(ge); // We have to swap back again to be in the format pre-183 expects.
                sl_object(services, ge.cast(), self.description())?;
                swap_packets(ge);
            } else {
                sl_object(services, ge.cast(), self.description())?;
            }
        }
        Ok(())
    }

    tables!(&STATION_GOODS_DESC, &STATION_GOODS_SL_COMPAT);
}

/// `_old_station_desc`.
static OLD_STATION_DESC: [SaveLoad; 34] = [
    var!(
        b"xy",
        Members.xy,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(b"xy", Members.xy, SLE_UINT32, SLV_6, SL_MAX_VERSION),
    var!(
        b"train_station.tile",
        Members.train_station.tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(
        b"train_station.tile",
        Members.train_station.tile,
        SLE_UINT32,
        SLV_6,
        SL_MAX_VERSION
    ),
    var!(
        b"airport.tile",
        Members.airport.tile,
        SLE_FILE_U16 | SLE_VAR_U32,
        SL_MIN_VERSION,
        SLV_6
    ),
    var!(
        b"airport.tile",
        Members.airport.tile,
        SLE_UINT32,
        SLV_6,
        SL_MAX_VERSION
    ),
    reference!(b"town", town, REF_TOWN),
    var!(
        b"train_station.w",
        Members.train_station.w,
        SLE_FILE_U8 | SLE_VAR_U16
    ),
    var!(
        b"train_station.h",
        Members.train_station.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_2,
        SL_MAX_VERSION
    ),
    var!(b"string_id", Members.string_id, SLE_STRINGID),
    name_row(SaveLoadVersion::SLV_84),
    var!(
        b"indtype",
        Members.indtype,
        SLE_UINT8,
        SLV_103,
        SL_MAX_VERSION
    ),
    var!(
        b"had_vehicle_of_type",
        Members.had_vehicle_of_type,
        SLE_FILE_U16 | SLE_VAR_U8,
        SL_MIN_VERSION,
        SLV_122
    ),
    var!(
        b"had_vehicle_of_type",
        Members.had_vehicle_of_type,
        SLE_UINT8,
        SLV_122,
        SL_MAX_VERSION
    ),
    var!(b"time_since_load", Members.time_since_load, SLE_UINT8),
    var!(b"time_since_unload", Members.time_since_unload, SLE_UINT8),
    var!(b"delete_ctr", Members.delete_ctr, SLE_UINT8),
    var!(b"owner", Members.owner, SLE_UINT8),
    var!(b"facilities", Members.facilities, SLE_UINT8),
    var!(b"airport.type", Members.airport.r#type, SLE_UINT8),
    var!(
        b"airport.flags",
        Members.airport.blocks,
        SLE_FILE_U16 | SLE_VAR_U64,
        SL_MIN_VERSION,
        SLV_3
    ),
    var!(
        b"airport.flags",
        Members.airport.blocks,
        SLE_FILE_U32 | SLE_VAR_U64,
        SLV_3,
        SLV_46
    ),
    var!(
        b"airport.flags",
        Members.airport.blocks,
        SLE_UINT64,
        SLV_46,
        SL_MAX_VERSION
    ),
    var!(
        b"last_vehicle_type",
        Members.last_vehicle_type,
        SLE_UINT8,
        SLV_26,
        SL_MAX_VERSION
    ),
    var!(
        b"build_date",
        Members.build_date,
        SLE_FILE_U16 | SLE_VAR_I32,
        SLV_3,
        SLV_31
    ),
    var!(
        b"build_date",
        Members.build_date,
        SLE_INT32,
        SLV_31,
        SL_MAX_VERSION
    ),
    reference!(
        b"bus_stops",
        bus_stops,
        REF_ROADSTOPS,
        SLV_6,
        SL_MAX_VERSION
    ),
    reference!(
        b"truck_stops",
        truck_stops,
        REF_ROADSTOPS,
        SLV_6,
        SL_MAX_VERSION
    ),
    /* Used by newstations for graphic variations */
    var!(
        b"random_bits",
        Members.random_bits,
        SLE_UINT16,
        SLV_27,
        SL_MAX_VERSION
    ),
    var!(
        b"waiting_triggers",
        Members.waiting_random_triggers,
        SLE_UINT8,
        SLV_27,
        SL_MAX_VERSION
    ),
    var!(
        b"num_specs",
        Staging.last_num_station_specs,
        SLE_UINT8,
        SLV_27,
        SL_MAX_VERSION
    ),
    loading_vehicles_row(SaveLoadVersion::SLV_57),
    sleg_structlist(b"goods", &SL_STATION_GOODS),
    sleg_condstructlist(
        b"speclist",
        &SL_STATION_SPEC_LIST,
        SaveLoadVersion::SLV_27,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `_old_station_sl_compat`: original field order for `_old_station_desc`.
static OLD_STATION_SL_COMPAT: [SaveLoadCompat; 36] = [
    slc_var(b"xy"),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_var(b"train_station.tile"),
    slc_var(b"airport.tile"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(
        4,
        SaveLoadVersion::SLV_6,
        SaveLoadVersion::SLV_MULTITILE_DOCKS,
    ),
    slc_var(b"town"),
    slc_var(b"train_station.w"),
    slc_var(b"train_station.h"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_4),
    slc_var(b"string_id"),
    slc_var(b"name"),
    slc_var(b"indtype"),
    slc_var(b"had_vehicle_of_type"),
    slc_var(b"time_since_load"),
    slc_var(b"time_since_unload"),
    slc_var(b"delete_ctr"),
    slc_var(b"owner"),
    slc_var(b"facilities"),
    slc_var(b"airport.type"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_6),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_5),
    slc_var(b"airport.flags"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_26),
    slc_var(b"last_vehicle_type"),
    slc_null(2, SaveLoadVersion::SLV_3, SaveLoadVersion::SLV_26),
    slc_var(b"build_date"),
    slc_var(b"bus_stops"),
    slc_var(b"truck_stops"),
    slc_var(b"random_bits"),
    slc_var(b"waiting_triggers"),
    slc_var(b"num_specs"),
    slc_var(b"loading_vehicles"),
    slc_null(32, SaveLoadVersion::SLV_2, SaveLoadVersion::SL_MAX_VERSION),
    slc_var(b"goods"),
    slc_var(b"speclist"),
];

/// `STNSChunkHandler`.
pub(super) struct StnsChunkHandler;

/// The chunk of the stations of saves before `SLV_123`.
pub(super) static STNS: StnsChunkHandler = StnsChunkHandler;

impl RustChunkHandler for StnsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"STNS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`StationID(index)` converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &OLD_STATION_DESC, &OLD_STATION_SL_COMPAT)?;

        with_staging(|staging| {
            staging.cargo_source_xy = TileIndex::from_base(0);
            staging.cargo_periods = 0;
            staging.cargo_feeder_share = 0;
        });

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let st = new_station_at(
                shared_services(services),
                StationID::from_base(index as u16),
            )
            .map_err(corrupt)?;

            with_staging(|staging| {
                staging.waiting_acceptance = 0;
                base_station_base::copy_name(st, &mut staging.name);
            });
            let status = sl_object_with_queue(services, st, &slt);
            with_staging(|staging| set_name(st, ByteSpan::of(&staging.name)));
            status?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* From SLV_123 we store stations in STNN; before that in STNS. So do not
         * fix pointers when the version is SLV_123 or up, as that would fix
         * pointers twice: once in STNN chunk and once here. */
        if !version_before(SaveLoadVersion::SLV_123) {
            return Ok(());
        }

        for st in Station::iterate(shared_services(services)) {
            sl_object_with_queue(services, st, &OLD_STATION_DESC)?;
        }
        Ok(())
    }
}

/// `SlRoadStopTileData::description`.
static ROAD_STOP_TILE_DATA_DESC: [SaveLoad; 3] = [
    var!(b"tile", RoadStopTileData.tile, SLE_UINT32),
    var!(b"random_bits", RoadStopTileData.random_bits, SLE_UINT8),
    var!(
        b"animation_frame",
        RoadStopTileData.animation_frame,
        SLE_UINT8
    ),
];

/// `SlRoadStopTileData`, whose compatibility table is empty.
struct SlRoadStopTileData(LoadDescription);
/// `SlStationNormal`'s, under the name `speclist`.
static SL_NORMAL_ROAD_STOP_TILE_DATA: SlRoadStopTileData =
    SlRoadStopTileData(LoadDescription::new());
/// `STNN`'s.
static SL_ROAD_STOP_TILE_DATA: SlRoadStopTileData = SlRoadStopTileData(LoadDescription::new());
impl SlRoadStopTileData {
    /// `st->custom_roadstop_tile_data`.
    fn vector(object: *mut c_void) -> *mut NativeVec<RoadStopTileData> {
        object
            .wrapping_byte_add(offset_of!(Members, custom_roadstop_tile_data))
            .cast()
    }
}

impl StructHandler for SlRoadStopTileData {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_vector(services, Self::vector(object), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        load_vector(
            services,
            Self::vector(object),
            u32::MAX as usize,
            || RoadStopTileData {
                tile: TileIndex::INVALID_TILE,
                random_bits: 0,
                animation_frame: 0,
            },
            self.0.get(),
        )
    }

    tables!(&ROAD_STOP_TILE_DATA_DESC, &[]);
}

/// `SlStationBase::description`.
static STATION_BASE_DESC: [SaveLoad; 11] = [
    var!(b"xy", Members.xy, SLE_UINT32),
    reference!(b"town", town, REF_TOWN),
    var!(b"string_id", Members.string_id, SLE_STRINGID),
    name_row(SaveLoadVersion::SL_MIN_VERSION),
    var!(b"delete_ctr", Members.delete_ctr, SLE_UINT8),
    var!(b"owner", Members.owner, SLE_UINT8),
    var!(b"facilities", Members.facilities, SLE_UINT8),
    var!(b"build_date", Members.build_date, SLE_INT32),
    /* Used by newstations for graphic variations */
    var!(b"random_bits", Members.random_bits, SLE_UINT16),
    var!(
        b"waiting_triggers",
        Members.waiting_random_triggers,
        SLE_UINT8
    ),
    var!(
        b"num_specs",
        Staging.last_num_station_specs,
        SLE_UINT8,
        SL_MIN_VERSION,
        SLV_SAVELOAD_LIST_LENGTH
    ),
];

/// `_station_base_sl_compat`: original field order for `SlStationBase`.
static STATION_BASE_SL_COMPAT: [SaveLoadCompat; 11] = [
    slc_var(b"xy"),
    slc_var(b"town"),
    slc_var(b"string_id"),
    slc_var(b"name"),
    slc_var(b"delete_ctr"),
    slc_var(b"owner"),
    slc_var(b"facilities"),
    slc_var(b"build_date"),
    slc_var(b"random_bits"),
    slc_var(b"waiting_triggers"),
    slc_var(b"num_specs"),
];

/// `SlStationBase`: the handler for the `BaseStation`, which all other stations / waypoints make
/// use of.
struct SlStationBase(LoadDescription);
/// `SlStationNormal`'s.
static SL_NORMAL_BASE: SlStationBase = SlStationBase(LoadDescription::new());
/// `SlStationWaypoint`'s.
static SL_WAYPOINT_BASE: SlStationBase = SlStationBase(LoadDescription::new());

impl StructHandler for SlStationBase {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        save_with_name(services, object.cast(), self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        load_with_name(services, object.cast(), self.0.get())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        sl_object(services, object, self.description())
    }

    tables!(&STATION_BASE_DESC, &STATION_BASE_SL_COMPAT);
}

/// `SlStationNormal::description`.
static STATION_NORMAL_DESC: [SaveLoad; 31] = [
    sleg_struct(b"base", &SL_NORMAL_BASE),
    var!(
        b"train_station.tile",
        Members.train_station.tile,
        SLE_UINT32
    ),
    var!(
        b"train_station.w",
        Members.train_station.w,
        SLE_FILE_U8 | SLE_VAR_U16
    ),
    var!(
        b"train_station.h",
        Members.train_station.h,
        SLE_FILE_U8 | SLE_VAR_U16
    ),
    reference!(b"bus_stops", bus_stops, REF_ROADSTOPS),
    reference!(b"truck_stops", truck_stops, REF_ROADSTOPS),
    var!(
        b"ship_station.tile",
        Members.ship_station.tile,
        SLE_UINT32,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(
        b"ship_station.w",
        Members.ship_station.w,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(
        b"ship_station.h",
        Members.ship_station.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(
        b"docking_station.tile",
        Members.docking_station.tile,
        SLE_UINT32,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(
        b"docking_station.w",
        Members.docking_station.w,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(
        b"docking_station.h",
        Members.docking_station.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_MULTITILE_DOCKS,
        SL_MAX_VERSION
    ),
    var!(b"airport.tile", Members.airport.tile, SLE_UINT32),
    var!(
        b"airport.w",
        Members.airport.w,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_140,
        SL_MAX_VERSION
    ),
    var!(
        b"airport.h",
        Members.airport.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_140,
        SL_MAX_VERSION
    ),
    var!(b"airport.type", Members.airport.r#type, SLE_UINT8),
    var!(
        b"airport.layout",
        Members.airport.layout,
        SLE_UINT8,
        SLV_145,
        SL_MAX_VERSION
    ),
    var!(b"airport.flags", Members.airport.blocks, SLE_UINT64),
    var!(
        b"airport.rotation",
        Members.airport.rotation,
        SLE_UINT8,
        SLV_145,
        SL_MAX_VERSION
    ),
    through(
        staging,
        sle_condarr(
            b"storage",
            offset_of!(Staging, old_storage),
            VarTypes::SLE_UINT32,
            16,
            SaveLoadVersion::SLV_145,
            SaveLoadVersion::SLV_161,
        ),
    ),
    reference!(
        b"airport.psa",
        airport.psa,
        REF_STORAGE,
        SLV_161,
        SL_MAX_VERSION
    ),
    var!(b"indtype", Members.indtype, SLE_UINT8),
    var!(b"time_since_load", Members.time_since_load, SLE_UINT8),
    var!(b"time_since_unload", Members.time_since_unload, SLE_UINT8),
    var!(b"last_vehicle_type", Members.last_vehicle_type, SLE_UINT8),
    var!(
        b"had_vehicle_of_type",
        Members.had_vehicle_of_type,
        SLE_UINT8
    ),
    loading_vehicles_row(SaveLoadVersion::SL_MIN_VERSION),
    var!(
        b"always_accepted",
        Members.always_accepted,
        SLE_FILE_U32 | SLE_VAR_U64,
        SLV_127,
        SLV_EXTEND_CARGOTYPES
    ),
    var!(
        b"always_accepted",
        Members.always_accepted,
        SLE_UINT64,
        SLV_EXTEND_CARGOTYPES,
        SL_MAX_VERSION
    ),
    sleg_condstructlist(
        b"speclist",
        &SL_NORMAL_ROAD_STOP_TILE_DATA,
        SaveLoadVersion::SLV_NEWGRF_ROAD_STOPS,
        SaveLoadVersion::SLV_ROAD_STOP_TILE_DATA,
    ),
    sleg_structlist(b"goods", &SL_STATION_GOODS),
];

/// `_station_normal_sl_compat`: original field order for `SlStationNormal`.
static STATION_NORMAL_SL_COMPAT: [SaveLoadCompat; 30] = [
    slc_var(b"base"),
    slc_var(b"train_station.tile"),
    slc_var(b"train_station.w"),
    slc_var(b"train_station.h"),
    slc_var(b"bus_stops"),
    slc_var(b"truck_stops"),
    slc_null(
        4,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_MULTITILE_DOCKS,
    ),
    slc_var(b"ship_station.tile"),
    slc_var(b"ship_station.w"),
    slc_var(b"ship_station.h"),
    slc_var(b"docking_station.tile"),
    slc_var(b"docking_station.w"),
    slc_var(b"docking_station.h"),
    slc_var(b"airport.tile"),
    slc_var(b"airport.w"),
    slc_var(b"airport.h"),
    slc_var(b"airport.type"),
    slc_var(b"airport.layout"),
    slc_var(b"airport.flags"),
    slc_var(b"airport.rotation"),
    slc_var(b"storage"),
    slc_var(b"airport.psa"),
    slc_var(b"indtype"),
    slc_var(b"time_since_load"),
    slc_var(b"time_since_unload"),
    slc_var(b"last_vehicle_type"),
    slc_var(b"had_vehicle_of_type"),
    slc_var(b"loading_vehicles"),
    slc_var(b"always_accepted"),
    slc_var(b"goods"),
];

/// `SlStationNormal`: the handler for a normal station (read: not a waypoint).
struct SlStationNormal(LoadDescription);
static SL_STATION_NORMAL: SlStationNormal = SlStationNormal(LoadDescription::new());

impl StructHandler for SlStationNormal {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        export_loading_vehicles(object.cast());
        sl_object(services, object, self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        sl_object_with_queue(services, object.cast(), self.0.get())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        sl_object_with_queue(services, object.cast(), self.description())
    }

    tables!(&STATION_NORMAL_DESC, &STATION_NORMAL_SL_COMPAT);
}

/// `SlStationWaypoint::description`.
static STATION_WAYPOINT_DESC: [SaveLoad; 9] = [
    sleg_struct(b"base", &SL_WAYPOINT_BASE),
    var!(b"town_cn", Members.town_cn, SLE_UINT16),
    var!(
        b"train_station.tile",
        Members.train_station.tile,
        SLE_UINT32,
        SLV_124,
        SL_MAX_VERSION
    ),
    var!(
        b"train_station.w",
        Members.train_station.w,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_124,
        SL_MAX_VERSION
    ),
    var!(
        b"train_station.h",
        Members.train_station.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_124,
        SL_MAX_VERSION
    ),
    var!(
        b"waypoint_flags",
        Members.waypoint_flags,
        SLE_UINT16,
        SLV_ROAD_WAYPOINTS,
        SL_MAX_VERSION
    ),
    var!(
        b"road_waypoint_area.tile",
        Members.road_waypoint_area.tile,
        SLE_UINT32,
        SLV_ROAD_WAYPOINTS,
        SL_MAX_VERSION
    ),
    var!(
        b"road_waypoint_area.w",
        Members.road_waypoint_area.w,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_ROAD_WAYPOINTS,
        SL_MAX_VERSION
    ),
    var!(
        b"road_waypoint_area.h",
        Members.road_waypoint_area.h,
        SLE_FILE_U8 | SLE_VAR_U16,
        SLV_ROAD_WAYPOINTS,
        SL_MAX_VERSION
    ),
];

/// `_station_waypoint_sl_compat`: original field order for `SlStationWaypoint`.
static STATION_WAYPOINT_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"base"),
    slc_var(b"town_cn"),
    slc_var(b"train_station.tile"),
    slc_var(b"train_station.w"),
    slc_var(b"train_station.h"),
];

/// `SlStationWaypoint`.
struct SlStationWaypoint(LoadDescription);
static SL_STATION_WAYPOINT: SlStationWaypoint = SlStationWaypoint(LoadDescription::new());

impl StructHandler for SlStationWaypoint {
    fn save(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if !Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        sl_object(services, object, self.description())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if !Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        sl_object(services, object, self.0.get())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices, object: *mut c_void) -> Status {
        if !Waypoint::is_expected(object.cast()) {
            return Ok(());
        }
        sl_object(services, object, self.description())
    }

    tables!(&STATION_WAYPOINT_DESC, &STATION_WAYPOINT_SL_COMPAT);
}

/// `_station_desc`.
static STATION_DESC: [SaveLoad; 6] = [
    sle_savebyte(b"facilities", offset_of!(Members, facilities)),
    sleg_struct(b"normal", &SL_STATION_NORMAL),
    sleg_struct(b"waypoint", &SL_STATION_WAYPOINT),
    sleg_condstructlist(
        b"speclist",
        &SL_STATION_SPEC_LIST,
        SaveLoadVersion::SLV_27,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_condstructlist(
        b"roadstopspeclist",
        &SL_ROAD_STOP_SPEC_LIST,
        SaveLoadVersion::SLV_NEWGRF_ROAD_STOPS,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sleg_condstructlist(
        b"roadstoptiledata",
        &SL_ROAD_STOP_TILE_DATA,
        SaveLoadVersion::SLV_ROAD_STOP_TILE_DATA,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// `_station_sl_compat`: original field order for `_station_desc`.
static STATION_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"facilities"),
    slc_var(b"normal"),
    slc_var(b"waypoint"),
    slc_var(b"speclist"),
];

/// `STNNChunkHandler`.
pub(super) struct StnnChunkHandler;

/// The chunk of the stations and waypoints.
pub(super) static STNN: StnnChunkHandler = StnnChunkHandler;

impl RustChunkHandler for StnnChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"STNN")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &STATION_DESC)?;

        /* Write the stations */
        for st in BaseStation::iterate(shared_services(services)) {
            set_array_index(u32::from(base_station_base::index(st).base()));
            sl_object(services, st.cast(), &STATION_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`StationID(index)` converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &STATION_DESC, &STATION_SL_COMPAT)?;

        with_staging(|staging| staging.old_num_flows = 0);

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let waypoint =
                StationFacilities::from_base(read_byte(services)?).test(StationFacility::Waypoint);

            let shared = shared_services(services);
            let index = StationID::from_base(index as u16);
            let bst = if waypoint {
                new_waypoint_at(shared, index)
            } else {
                new_station_at(shared, index)
            }
            .map_err(corrupt)?;
            sl_object(services, bst.cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* From SLV_123 we store stations in STNN; before that in STNS. So do not
         * fix pointers when the version is below SLV_123, as that would fix
         * pointers twice: once in STNS chunk and once here. */
        if version_before(SaveLoadVersion::SLV_123) {
            return Ok(());
        }

        for bst in BaseStation::iterate(shared_services(services)) {
            sl_object(services, bst.cast(), &STATION_DESC)?;
        }
        Ok(())
    }
}

/// `_roadstop_desc`.
static ROADSTOP_DESC: [SaveLoad; 3] = [
    sle_var(b"xy", offset_of!(RoadStop, xy), VarTypes::SLE_UINT32),
    sle_var(b"status", offset_of!(RoadStop, status), VarTypes::SLE_UINT8),
    sle_ref(
        b"next",
        offset_of!(RoadStop, next),
        SLRefType::REF_ROADSTOPS,
    ),
];

/// Original field order for `_roadstop_desc`.
static ROADSTOP_SL_COMPAT: [SaveLoadCompat; 10] = [
    slc_var(b"xy"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_var(b"status"),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_9),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_26),
    slc_var(b"next"),
    slc_null(2, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_25),
    slc_null(1, SaveLoadVersion::SLV_25, SaveLoadVersion::SLV_26),
];

/// `ROADChunkHandler`.
pub(super) struct RoadChunkHandler;

/// The chunk of the road stops.
pub(super) static ROAD: RoadChunkHandler = RoadChunkHandler;

impl RustChunkHandler for RoadChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ROAD")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "reads each live road stop's index")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ROADSTOP_DESC)?;

        for rs in ROADSTOP_POOL.iter() {
            set_array_index(u32::from(read_field!(rs, index).base()));
            sl_object(services, rs.cast(), &ROADSTOP_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "RoadStopID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ROADSTOP_DESC, &ROADSTOP_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let rs = ROADSTOP_POOL
                .allocate_at(RoadStopID::from_base(index as u16), |index| {
                    RoadStop::new(index, TileIndex::INVALID_TILE)
                })
                .map_err(corrupt)?;

            sl_object(services, rs.cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        for rs in ROADSTOP_POOL.iter() {
            sl_object(services, rs.cast(), &ROADSTOP_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
