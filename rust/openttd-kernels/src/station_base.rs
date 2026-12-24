/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `station_base.h`: its constants, the `GoodsEntry` and `Airport` records nested in a station's
//! ([`BaseStation`]), `Station::GetPrimaryRoadStop`, and the spec and hangar bodies of
//! `struct Airport`.
//!
//! A station pointer is a live record under `base_station_base.rs`'s contract. An airport's spec is
//! a slot of `newgrf_airport.rs`'s static array or the dummy constant: both live for the
//! process, and what a slot holds changes only while GRFs load, so a spec read here is live
//! and unchanged for the entry. Its `depots` view a constant table of `table/airport_movement.h`.
use crate::airport::AirportBlocks;
use crate::base_station_base::{BaseStation, goods};
use crate::bitmath_func::{has_bit, set_bit};
use crate::cargo_flow::FlowStatMap;
use crate::cargo_storage::{CargoList, StationCargoList};
use crate::cargo_type::CargoType;
use crate::direction_func::{change_dir, dir_difference};
use crate::direction_type::Direction;
use crate::linkgraph_type::{LinkGraphID, NodeID};
use crate::map_type::TileIndexDiffC;
use crate::newgrf_airport::{AirportSpec, HangarTileTable};
use crate::newgrf_storage::PersistentStorage;
use crate::raw_field::{read_field, write_field};
use crate::roadstop_base::RoadStop;
use crate::services_assert::native_assert;
use crate::station_type::{RoadStopType, StationID};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;

/// `INITIAL_STATION_RATING`: the initial rating of a cargo at a station.
pub const INITIAL_STATION_RATING: u8 = 175;
/// `MAX_STATION_RATING`: the maximum rating of a cargo at a station.
pub const MAX_STATION_RATING: u8 = 255;

/// Original nested `GoodsEntry` status vocabulary.
pub mod goods_entry {
    /// `GoodsEntry::State` bit positions.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct State(u8);
    #[allow(non_upper_case_globals)]
    impl State {
        /// Currently accepts final deliveries; refreshed from surrounding-tile
        /// acceptance >= 8/8 every `STATION_ACCEPTANCE_TICKS`.
        pub const Acceptance: Self = Self(0);
        /// Has a rating because cargo has waited here, supplied by surrounding
        /// tiles or unloaded/transferred without final delivery. Cleared after
        /// 255 * `STATION_RATING_TICKS` without a pickup.
        pub const Rating: Self = Self(1);
        /// A vehicle has made a final delivery here. Never cleared.
        pub const EverAccepted: Self = Self(2);
        /// Final delivery last month; copied from `CurrentMonth` at month start.
        pub const LastMonth: Self = Self(3);
        /// Final delivery this month; reset at the beginning of each month.
        pub const CurrentMonth: Self = Self(4);
        /// Final delivery in the current `STATION_ACCEPTANCE_TICKS` interval;
        /// reset every `STATION_ACCEPTANCE_TICKS` ticks.
        pub const AcceptedBigtick: Self = Self(5);
    }

    /// `GoodsEntry::States`, retaining all bits in the saved status byte.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct States(u8);
    crate::strong_typedef_type::impl_base!(States, u8);
    crate::base_bitset_type::impl_enum_bitset!(States, State, u8; test, set_mut, set_to_mut, reset_mut);
    impl States {
        /// Native `EnumBitSet::Any`.
        #[must_use]
        pub const fn any(self) -> bool {
            self.0 != 0
        }
    }

    /// `GoodsEntry::ConvertState`: convert the `GoodsEntry` status to the
    /// format used by `NewGRF` variable 0x69.
    #[must_use]
    pub fn convert_state(status: States) -> u8 {
        let mut res = 0_u8;
        if status.test(State::EverAccepted) {
            crate::bitmath_func::set_bit8(&mut res, 0);
        }
        if status.test(State::LastMonth) {
            crate::bitmath_func::set_bit8(&mut res, 1);
        }
        if status.test(State::CurrentMonth) {
            crate::bitmath_func::set_bit8(&mut res, 2);
        }
        if status.test(State::AcceptedBigtick) {
            crate::bitmath_func::set_bit8(&mut res, 3);
        }
        res
    }

    /// `GoodsEntry::HasRating`: does this cargo have a rating at this station?
    /// True if the cargo has a rating, i.e. cargo has been moved to the station.
    #[must_use]
    pub const fn has_rating(status: States) -> bool {
        status.test(State::Rating)
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// `GoodsEntry`: stores station stats for a single cargo. A copy names the same `data`,
    /// which the station's record owns.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDGoodsEntry" ["base_station"] => pub struct GoodsEntry {
        /// Optional cargo packet and flow data: null until first needed.
        pub data: *mut GoodsEntryData => "struct OpenTTDGoodsEntryData *",
        /// Max cargo from this station waiting at any station.
        pub max_waiting_cargo: u32,
        /// ID of node in link graph referring to this goods entry.
        pub node: NodeID => "NodeID",
        /// Link graph this station belongs to.
        pub link_graph: LinkGraphID => "LinkGraphID",
        /// Status of this cargo, see [`goods_entry::State`].
        pub status: goods_entry::States => "GoodsEntryStates",
        /// Number of rating-intervals (up to 255) since the last vehicle tried to
        /// load this cargo. The unit used is `STATION_RATING_TICKS`. This does not
        /// imply there was any cargo to load.
        pub time_since_pickup: u8,
        /// Station rating for this cargo.
        pub rating: u8,
        /// Maximum speed (up to 255) of the last vehicle that tried to load this
        /// cargo. This does not imply there was any cargo to load. The unit used is
        /// a special vehicle-specific speed unit for station ratings.
        /// - Trains: km-ish/h
        /// - RV: km-ish/h
        /// - Ships: 0.5 * km-ish/h
        /// - Aircraft: 8 * mph
        pub last_speed: u8,
        /// Age in years (up to 255) of the last vehicle that tried to load this
        /// cargo. This does not imply there was any cargo to load.
        pub last_age: u8,
        /// Fractional part of the amount in the cargo list.
        pub amount_fract: u8,
    }
    /// `Airport`: all airport-related information. Only valid if `tile != INVALID_TILE`. Its
    /// base class `TileArea` is its first three members.
    #[derive(Debug)]
    "OpenTTDAirport" ["base_station"] => pub struct Airport {
        /// The base tile of the area.
        pub tile: TileIndex => "TileIndex",
        /// The width of the area.
        pub w: u16,
        /// The height of the area.
        pub h: u16,
        /// Stores which blocks on the airport are taken. was 16 bit earlier on, then 32.
        pub blocks: AirportBlocks => "AirportBlocks",
        /// Type of this airport, see `AirportTypes`.
        pub r#type: u8,
        /// Airport layout number.
        pub layout: u8,
        /// How this airport is rotated.
        pub rotation: Direction => "Direction",
        /// Persistent storage for `NewGRF` airports: its C++ pool item, or the reference number
        /// while a save loads.
        pub psa: *mut PersistentStorage => "PersistentStorage *",
    }
}

impl Default for GoodsEntry {
    /// The original's member initialisers.
    fn default() -> Self {
        Self {
            data: std::ptr::null_mut(),
            max_waiting_cargo: 0,
            node: NodeID::INVALID_NODE,
            link_graph: LinkGraphID::Invalid,
            status: goods_entry::States::from_base(0),
            time_since_pickup: 255,
            rating: INITIAL_STATION_RATING,
            last_speed: 0,
            last_age: 255,
            amount_fract: 0,
        }
    }
}

/// `GoodsEntry::GoodsEntryData`: the cargo packets and flows of a goods entry, in one allocation.
#[derive(Debug, Default)]
pub struct GoodsEntryData {
    /// The cargo packets of cargo waiting in this station
    cargo: StationCargoList,
    /// Planned flows through this station.
    flows: FlowStatMap,
}

/// The optional data of a live station's goods entry. A list or flow map returned here lives until
/// the entry's data is cleared; a borrow of it ends before any call that can create or clear that
/// data, or reroute its cargo.
#[expect(
    unsafe_code,
    reason = "reaches the live goods entry and the data it owns"
)]
impl GoodsEntry {
    /// `GoodsEntry::HasData`: test if this goods entry has optional cargo packet/flow data.
    pub(crate) fn has_data(ge: *const Self) -> bool {
        !read_field!(ge, data).is_null()
    }

    /// `GoodsEntry::ClearData`: clear optional cargo packet/flow data.
    ///
    /// # Safety
    /// No list or flow map of the entry is used again.
    pub(crate) unsafe fn clear_data(ge: *mut Self) {
        let data = read_field!(ge, data);
        write_field!(ge, data, std::ptr::null_mut());
        if !data.is_null() {
            // SAFETY: The entry owned the live allocation, which nothing names any more.
            unsafe {
                StationCargoList::delete_packets(&raw mut (*data).cargo);
                drop(Box::from_raw(data));
            }
        }
    }

    /// `&ge->GetData().cargo`, or null where the entry has no data.
    pub(crate) fn cargo(ge: *const Self) -> *mut StationCargoList {
        let data = read_field!(ge, data);
        if data.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: The entry's live allocation; no reference is created.
        unsafe { &raw mut (*data).cargo }
    }

    /// `&ge->GetData().flows`, or null where the entry has no data.
    pub(crate) fn flows(ge: *const Self) -> *mut FlowStatMap {
        let data = read_field!(ge, data);
        if data.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: The entry's live allocation; no reference is created.
        unsafe { &raw mut (*data).flows }
    }

    /// `GoodsEntry::GetOrCreateData`: get optional cargo packet/flow data. The data is created if
    /// it is not already present.
    fn get_or_create_data(ge: *mut Self) -> *mut GoodsEntryData {
        if !Self::has_data(ge) {
            write_field!(ge, data, Box::into_raw(Box::default()));
        }
        read_field!(ge, data)
    }

    /// `&ge->GetOrCreateData().cargo`.
    pub(crate) fn get_or_create_cargo(ge: *mut Self) -> *mut StationCargoList {
        // SAFETY: The entry's live allocation; no reference is created.
        unsafe { &raw mut (*Self::get_or_create_data(ge)).cargo }
    }

    /// `&ge->GetOrCreateData().flows`.
    pub(crate) fn get_or_create_flows(ge: *mut Self) -> *mut FlowStatMap {
        // SAFETY: The entry's live allocation; no reference is created.
        unsafe { &raw mut (*Self::get_or_create_data(ge)).flows }
    }

    /// `ge->GetData().IsEmpty()`.
    pub(crate) fn data_is_empty(ge: *const Self) -> bool {
        let data = read_field!(ge, data);
        native_assert!(!data.is_null());
        // SAFETY: The entry has data here; the borrow ends with the tests.
        let data = unsafe { &*data };
        data.cargo.total_count() == 0 && data.flows.is_empty()
    }

    /// `GoodsEntry::AvailableCount`: returns sum of cargo still available for loading at the
    /// station. (i.e. not counting cargo which is already reserved for loading)
    pub(crate) fn available_count(ge: *const Self) -> u32 {
        // SAFETY: Null or the entry's live list; the borrow ends with the read.
        unsafe { Self::cargo(ge).as_ref() }.map_or(0, StationCargoList::available_count)
    }

    /// `GoodsEntry::TotalCount`: returns total count of cargo at the station, including cargo
    /// which is already reserved for loading.
    pub(crate) fn total_count(ge: *const Self) -> u32 {
        // SAFETY: Null or the entry's live list; the borrow ends with the read.
        unsafe { Self::cargo(ge).as_ref() }.map_or(0, StationCargoList::total_count)
    }
}

/// `&ge->GetData().cargo`, for the C++ view of the list.
///
/// # Safety
/// `ge` is a live goods entry with data.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_goods_entry_cargo(ge: *const GoodsEntry) -> *mut CargoList {
    GoodsEntry::cargo(ge).cast()
}

/// `&ge->GetData().flows`, for the C++ view of the map.
///
/// # Safety
/// `ge` is a live goods entry with data.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_goods_entry_flows(ge: *const GoodsEntry) -> *mut FlowStatMap {
    GoodsEntry::flows(ge)
}

/// `ge->GetOrCreateData()`, for the console fixtures.
///
/// # Safety
/// `ge` is a live goods entry.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_goods_entry_create_data(ge: *mut GoodsEntry) {
    GoodsEntry::get_or_create_data(ge);
}

/// The members and methods of a live station's goods entry, each a field-sized load through the
/// entry's pointer.
impl GoodsEntry {
    /// `GoodsEntry::status`.
    #[expect(unsafe_code, reason = "a field-sized load of the live goods entry")]
    pub(crate) fn status(ge: *const Self) -> goods_entry::States {
        read_field!(ge, status)
    }

    /// `GoodsEntry::time_since_pickup`.
    #[expect(unsafe_code, reason = "a field-sized load of the live goods entry")]
    pub(crate) fn time_since_pickup(ge: *const Self) -> u8 {
        read_field!(ge, time_since_pickup)
    }

    /// `GoodsEntry::rating`.
    #[expect(unsafe_code, reason = "a field-sized load of the live goods entry")]
    pub(crate) fn rating(ge: *const Self) -> u8 {
        read_field!(ge, rating)
    }

    /// `GoodsEntry::last_speed`.
    #[expect(unsafe_code, reason = "a field-sized load of the live goods entry")]
    pub(crate) fn last_speed(ge: *const Self) -> u8 {
        read_field!(ge, last_speed)
    }

    /// `GoodsEntry::last_age`.
    #[expect(unsafe_code, reason = "a field-sized load of the live goods entry")]
    pub(crate) fn last_age(ge: *const Self) -> u8 {
        read_field!(ge, last_age)
    }

    /// `GoodsEntry::HasVehicleEverTriedLoading`.
    pub(crate) fn has_vehicle_ever_tried_loading(ge: *const Self) -> bool {
        has_vehicle_ever_tried_loading(Self::last_speed(ge))
    }

    /// `GoodsEntry::HasRating`.
    pub(crate) fn has_rating(ge: *const Self) -> bool {
        goods_entry::has_rating(Self::status(ge))
    }

    /// `GoodsEntry::ConvertState`.
    pub(crate) fn convert_state(ge: *const Self) -> u8 {
        goods_entry::convert_state(Self::status(ge))
    }
}

impl Default for Airport {
    /// `Airport()` and the member initialisers.
    fn default() -> Self {
        Self {
            tile: TileIndex::INVALID_TILE,
            w: 0,
            h: 0,
            blocks: AirportBlocks::from_base(0),
            r#type: 0,
            layout: 0,
            rotation: Direction::INVALID_DIR,
            psa: std::ptr::null_mut(),
        }
    }
}

/// The members of a live station's `airport`, each a field-sized access at the point of the call.
impl Airport {
    /// `st->airport.tile`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn tile(st: *const BaseStation) -> TileIndex {
        read_field!(st, members.airport.tile)
    }

    /// `st->airport`, as the `TileArea` it derives from.
    #[expect(unsafe_code, reason = "field-sized loads of the live record")]
    pub(crate) fn area(st: *const BaseStation) -> TileArea {
        TileArea {
            tile: read_field!(st, members.airport.tile),
            w: read_field!(st, members.airport.w),
            h: read_field!(st, members.airport.h),
        }
    }

    /// Store the `TileArea` part of `st->airport`; the other members keep their values.
    #[expect(unsafe_code, reason = "field-sized stores to the live record")]
    pub(crate) fn set_area(st: *mut BaseStation, value: TileArea) {
        write_field!(st, members.airport.tile, value.tile);
        write_field!(st, members.airport.w, value.w);
        write_field!(st, members.airport.h, value.h);
    }

    /// `st->airport.blocks`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn blocks(st: *const BaseStation) -> AirportBlocks {
        read_field!(st, members.airport.blocks)
    }

    /// `st->airport.blocks = value`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_blocks(st: *mut BaseStation, value: AirportBlocks) {
        write_field!(st, members.airport.blocks, value);
    }

    /// `st->airport.Clear()`, which is `TileArea::Clear`: the other members keep their values.
    pub(crate) fn clear(st: *mut BaseStation) {
        let mut area = Self::area(st);
        area.clear();
        Self::set_area(st, area);
    }

    /// `st->airport.blocks.Set(set)`.
    pub(crate) fn add_blocks(st: *const BaseStation, set: AirportBlocks) {
        Self::set_blocks(st.cast_mut(), *Self::blocks(st).set(set));
    }

    /// `st->airport.blocks.Reset(reset)`.
    pub(crate) fn reset_blocks(st: *const BaseStation, reset: AirportBlocks) {
        Self::set_blocks(st.cast_mut(), *Self::blocks(st).reset(reset));
    }

    /// `st->airport.type`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn r#type(st: *const BaseStation) -> u8 {
        read_field!(st, members.airport.r#type)
    }

    /// `st->airport.type = value`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_type(st: *mut BaseStation, value: u8) {
        write_field!(st, members.airport.r#type, value);
    }

    /// `st->airport.layout`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn layout(st: *const BaseStation) -> u8 {
        read_field!(st, members.airport.layout)
    }

    /// `st->airport.layout = value`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_layout(st: *mut BaseStation, value: u8) {
        write_field!(st, members.airport.layout, value);
    }

    /// `st->airport.rotation`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn rotation(st: *const BaseStation) -> Direction {
        read_field!(st, members.airport.rotation)
    }

    /// `st->airport.rotation = value`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_rotation(st: *mut BaseStation, value: Direction) {
        write_field!(st, members.airport.rotation, value);
    }

    /// `st->airport.psa`.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn psa(st: *const BaseStation) -> *mut PersistentStorage {
        read_field!(st, members.airport.psa)
    }

    /// `st->airport.psa = value`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_psa(st: *mut BaseStation, value: *mut PersistentStorage) {
        write_field!(st, members.airport.psa, value);
    }
}

/// `st->goods[cargo].node`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn goods_node(st: *mut BaseStation, cargo: CargoType) -> NodeID {
    read_field!(goods(st, cargo), node)
}

/// `st->goods[cargo].node = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_goods_node(st: *mut BaseStation, cargo: CargoType, value: NodeID) {
    write_field!(goods(st, cargo), node, value);
}

/// `st->goods[cargo].link_graph`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn goods_link_graph(st: *mut BaseStation, cargo: CargoType) -> LinkGraphID {
    read_field!(goods(st, cargo), link_graph)
}

/// `st->goods[cargo].link_graph = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_goods_link_graph(st: *mut BaseStation, cargo: CargoType, value: LinkGraphID) {
    write_field!(goods(st, cargo), link_graph, value);
}

/// `Station::GetPrimaryRoadStop(type)`: the first of the station's bus or truck stops.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn get_primary_road_stop(st: *const BaseStation, r#type: RoadStopType) -> *mut RoadStop {
    if r#type == RoadStopType::Bus {
        read_field!(st, members.bus_stops)
    } else {
        read_field!(st, members.truck_stops)
    }
}

/// `GoodsEntry::HasVehicleEverTriedLoading`: reports whether a vehicle has
/// ever tried to load the cargo at this station.
pub(crate) fn has_vehicle_ever_tried_loading(last_speed: u8) -> bool {
    last_speed != 0
}

/// `Airport::GetSpec`: get the `AirportSpec` from the airport type of this
/// airport. If there is no airport (`tile == INVALID_TILE`) then return the
/// dummy `AirportSpec`. `kind` reads the airport's type, which the original reads only
/// for an airport.
pub(crate) fn airport_get_spec(
    tile: TileIndex,
    kind: impl FnOnce() -> u8,
    s: &crate::newgrf_airport::Services,
) -> *const AirportSpec {
    if tile == TileIndex::INVALID_TILE {
        return s.dummy_spec;
    }
    AirportSpec::get(kind()).cast_const()
}

/// `st->airport.GetSpec()`: [`airport_get_spec`] of the airport of the station `st`.
pub(crate) fn station_airport_get_spec(
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> *const AirportSpec {
    airport_get_spec(Airport::tile(st), || Airport::r#type(st), s)
}

/// `st->airport.GetFTA()`: get the finite-state machine for this airport or the finite-state
/// machine for the dummy airport in case this isn't an airport.
#[expect(unsafe_code, reason = "a field-sized load of the airport's spec")]
pub(crate) fn station_airport_get_fta(
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> *const std::ffi::c_void {
    // SAFETY: The module's contract: a live spec; a field-sized load.
    unsafe { (*station_airport_get_spec(st, s)).fsm }
}

/// `st->airport.HasHangar()`: check if this airport has at least one hangar.
#[expect(unsafe_code, reason = "a field-sized load of the airport's spec")]
pub(crate) fn airport_has_hangar(
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> bool {
    // SAFETY: The module's contract: a live spec; a field-sized load.
    unsafe { (*station_airport_get_spec(st, s)).depots.len != 0 }
}

/// The members of `struct Airport` that its hangar bodies read besides the spec: the airport's
/// northern tile and its rotation. A body reads both once per entry, before it walks the depots
/// of a spec the module's contract describes.
#[derive(Clone, Copy)]
pub(crate) struct AirportHangars {
    /// The top-most tile of the airport.
    pub tile: TileIndex,
    /// How this airport is rotated.
    pub rotation: Direction,
    /// The map, for `TileDiffXY`.
    pub map: crate::map_func::Map,
}

impl AirportHangars {
    /// `st->airport`'s tile and rotation, with `st->airport.GetSpec()` selected from the same
    /// read of the tile: the airport's type is read only for an airport, as `GetSpec` reads it.
    pub(crate) fn of_station(
        st: *const BaseStation,
        s: &crate::newgrf_airport::Services,
    ) -> (Self, *const AirportSpec) {
        let tile = Airport::tile(st);
        let spec = airport_get_spec(tile, || Airport::r#type(st), s);
        let airport = Self {
            tile,
            rotation: Airport::rotation(st),
            map: s.shared().map(),
        };
        (airport, spec)
    }

    /// `Airport::GetRotatedTileFromOffset`: add the tileoffset to the base tile of this
    /// airport but rotate it first.
    /// @param tidc The tilediff to add to the airport tile.
    /// @return The tile of this airport plus the rotated offset.
    pub(crate) fn get_rotated_tile_from_offset(
        self,
        tidc: TileIndexDiffC,
        r#as: &AirportSpec,
    ) -> TileIndex {
        let (x, y) = (i32::from(tidc.x), i32::from(tidc.y));
        let (size_x, size_y) = (i32::from(r#as.size_x), i32::from(r#as.size_y));
        match self.rotation {
            Direction::DIR_N => self.tile + self.map.to_tile_index_diff(tidc),

            Direction::DIR_E => self.tile + self.map.diff(y, size_x - 1 - x),

            Direction::DIR_S => self.tile + self.map.diff(size_x - 1 - x, size_y - 1 - y),

            Direction::DIR_W => self.tile + self.map.diff(size_y - 1 - y, x),

            _ => crate::services_assert::not_reached(),
        }
    }

    /// `Airport::GetHangarTile`: get the first tile of the given hangar.
    /// @param `hangar_num` The hangar to get the location of.
    /// @pre `hangar_num < GetNumHangars()`.
    /// @return A tile with the given hangar.
    #[expect(unsafe_code, reason = "views the spec's constant depot table")]
    pub(crate) fn get_hangar_tile(self, hangar_num: u32, r#as: &AirportSpec) -> TileIndex {
        // SAFETY: The module's contract: a constant table.
        for depot in unsafe { r#as.depots.as_slice() } {
            if u32::from(depot.hangar_num) == hangar_num {
                return self.get_rotated_tile_from_offset(depot.ti, r#as);
            }
        }
        crate::services_assert::not_reached()
    }

    /// `Airport::GetHangarExitDirection`: get the exit direction of the hangar at a specific
    /// tile.
    /// @param tile The tile to query.
    /// @pre IsHangarTile(tile).
    /// @return The exit direction of the hangar, taking airport rotation into account.
    pub(crate) fn get_hangar_exit_direction(
        self,
        tile: TileIndex,
        r#as: &AirportSpec,
    ) -> Direction {
        let htt = self.get_hangar_data_by_tile(tile, r#as);
        change_dir(
            htt.dir,
            dir_difference(self.rotation, r#as.layouts[0].rotation),
        )
    }

    /// `Airport::GetHangarNum`: get the hangar number of the hangar at a specific tile.
    /// @param tile The tile to query.
    /// @pre IsHangarTile(tile).
    /// @return The hangar number of the hangar at the given tile.
    pub(crate) fn get_hangar_num(self, tile: TileIndex, r#as: &AirportSpec) -> u32 {
        let htt = self.get_hangar_data_by_tile(tile, r#as);
        u32::from(htt.hangar_num)
    }

    /// `Airport::GetNumHangars`: get the number of hangars on this airport.
    #[expect(unsafe_code, reason = "views the spec's constant depot table")]
    pub(crate) fn get_num_hangars(r#as: &AirportSpec) -> u32 {
        let mut num = 0;
        let mut counted = 0u32;
        // SAFETY: The module's contract: a constant table.
        for depot in unsafe { r#as.depots.as_slice() } {
            if !has_bit(counted, depot.hangar_num) {
                num += 1;
                set_bit(&mut counted, depot.hangar_num);
            }
        }
        num
    }

    /// `Airport::GetHangarDataByTile`: retrieve hangar information of a hangar at a given
    /// tile.
    /// @param tile %Tile containing the hangar.
    /// @return The requested hangar information.
    /// @pre The \a tile must be at a hangar tile at an airport.
    #[expect(unsafe_code, reason = "views the spec's constant depot table")]
    fn get_hangar_data_by_tile(self, tile: TileIndex, r#as: &AirportSpec) -> &HangarTileTable {
        // SAFETY: The module's contract: a constant table, which lives for the process.
        for depot in unsafe { r#as.depots.as_slice() } {
            if self.get_rotated_tile_from_offset(depot.ti, r#as) == tile {
                return depot;
            }
        }
        crate::services_assert::not_reached()
    }
}

/// `GoodsEntry::GetVia(source, excluded, excluded2)`: get the best next hop
/// for a cargo packet from station `source`, optionally excluding one or two
/// stations. Returns the chosen next hop or `StationID::Invalid()` if none was
/// found. `flows` is `&GetData().flows`, null where the entry has no data;
/// `random_range` is `RandomRange`.
/// # Safety
/// A non-null `flows` is live and serialized; `random_range` changes only the
/// random state.
#[expect(unsafe_code, reason = "the caller's live flow map")]
pub(crate) unsafe fn goods_get_via(
    flows: *mut crate::cargo_flow::FlowStatMap,
    source: StationID,
    excluded: StationID,
    excluded2: StationID,
    random_range: impl FnMut(u32) -> u32,
) -> StationID {
    if flows.is_null() {
        return StationID::Invalid;
    }
    // SAFETY: The caller's live flows.
    let Some(flow) = unsafe { &*flows }.find(source) else {
        return StationID::Invalid;
    };
    flow.get_via_excluded(excluded, excluded2, random_range)
}
/// `GoodsEntry::GetVia(source)`: get the best next hop for a cargo packet from station
/// `source`. Returns the chosen next hop or `StationID::Invalid()` if none was found. `flows`
/// and `random_range` are as in [`goods_get_via`].
/// # Safety
/// As [`goods_get_via`].
#[expect(unsafe_code, reason = "the caller's live flow map")]
pub(crate) unsafe fn goods_get_via_source(
    flows: *mut crate::cargo_flow::FlowStatMap,
    source: StationID,
    random_range: impl FnMut(u32) -> u32,
) -> StationID {
    if flows.is_null() {
        return StationID::Invalid;
    }
    // SAFETY: The caller's live flows.
    unsafe { &*flows }
        .find(source)
        .map_or(StationID::Invalid, |flow| flow.get_via(random_range))
}
/// `Station::TileBelongsToRailStation` and its `Waypoint` override: whether
/// `tile` is a rail station (or rail waypoint) tile of station `index`.
pub(crate) fn tile_belongs_to_rail_station(
    s: &crate::services::Services,
    waypoint: bool,
    index: StationID,
    tile: TileIndex,
) -> bool {
    tile_belongs_to_rail_station_in(&crate::map_func::World::new(s), waypoint, index, tile)
}
/// [`tile_belongs_to_rail_station`] within an enclosing entry's map descriptor `world`.
pub(crate) fn tile_belongs_to_rail_station_in(
    world: &crate::map_func::World<'_>,
    waypoint: bool,
    index: StationID,
    tile: TileIndex,
) -> bool {
    (if waypoint {
        world.is_rail_waypoint_tile(tile)
    } else {
        world.is_rail_station_tile(tile)
    }) && world.get_station_index(tile) == index
}
/// `Station::MarkTilesDirty(cargo_change)`: marks the tiles of the station as dirty.
pub(crate) fn mark_tiles_dirty(
    shared: &crate::services::Services,
    st: *mut BaseStation,
    cargo_change: bool,
) {
    let train_station = crate::base_station_base::train_station(st);
    if train_station.tile == TileIndex::INVALID_TILE {
        return;
    }

    /* cargo_change is set if we're refreshing the tiles due to cargo moving
     * around. */
    if cargo_change {
        /* Don't waste time updating if there are no custom station graphics
         * that might change. Even if there are custom graphics, they might
         * not change. Unfortunately we have no way of telling. */
        if crate::base_station_base::speclist(st).is_empty() {
            return;
        }
    }

    let world = crate::map_func::World::new(shared);
    let belongs = crate::newgrf_station::RailStationTiles::of(&world, st);
    for tile in train_station.tiles(shared.map()) {
        if belongs.tile_belongs_to_rail_station(tile) {
            (shared.mark_dirty)(tile.base());
        }
    }
}
/// `Station::TileBelongsToAirport`: whether `tile` is an airport tile of
/// station `index`.
pub(crate) fn tile_belongs_to_airport(
    world: &crate::map_func::World<'_>,
    index: StationID,
    tile: TileIndex,
) -> bool {
    airport_tile_of(world, index, tile).is_some()
}
/// `Station::TileBelongsToAirport`, with the tile's airport-tile proof for the
/// reads that follow it: `IsAirportTile(tile) && GetStationIndex(tile) == index`,
/// the index read through the proof.
#[inline]
pub(crate) fn airport_tile_of<'w>(
    world: &'w crate::map_func::World<'w>,
    index: StationID,
    tile: TileIndex,
) -> Option<crate::station_map::AirportTile<'w>> {
    world
        .airport_tile(tile)
        .filter(|airport_tile| airport_tile.station_index() == index)
}

/// `st->airport.GetSpec()`, for C++'s station and afterload code.
///
/// # Safety
/// `st` is a live station's record.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_get_spec(
    st: *const BaseStation,
) -> *const AirportSpec {
    station_airport_get_spec(st, crate::newgrf_airport::runtime())
}
/// `st->airport.GetHangarTile(hangar_num)`, for C++'s hangar window and scripts.
///
/// # Safety
/// As [`openttd_rust_station_airport_get_spec`].
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and borrows the airport's spec"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_get_hangar_tile(
    st: *const BaseStation,
    hangar_num: u32,
) -> u32 {
    let (airport, spec) = AirportHangars::of_station(st, crate::newgrf_airport::runtime());
    // SAFETY: The module's contract: a live spec, which nothing changes during the call.
    airport
        .get_hangar_tile(hangar_num, unsafe { &*spec })
        .base()
}
/// `st->airport.GetHangarNum(tile)`, for C++'s hangar window.
///
/// # Safety
/// As [`openttd_rust_station_airport_get_spec`].
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and borrows the airport's spec"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_get_hangar_num(
    st: *const BaseStation,
    tile: u32,
) -> u32 {
    let (airport, spec) = AirportHangars::of_station(st, crate::newgrf_airport::runtime());
    // SAFETY: As `openttd_rust_station_airport_get_hangar_tile`.
    airport.get_hangar_num(TileIndex::from_base(tile), unsafe { &*spec })
}
/// `st->airport.GetNumHangars()`, for the kept `vehicle-record-fixture.hpp` (#634).
///
/// # Safety
/// As [`openttd_rust_station_airport_get_spec`].
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and borrows the airport's spec"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_get_num_hangars(
    st: *const BaseStation,
) -> u32 {
    let spec = station_airport_get_spec(st, crate::newgrf_airport::runtime());
    // SAFETY: As `openttd_rust_station_airport_get_hangar_tile`.
    AirportHangars::get_num_hangars(unsafe { &*spec })
}

#[cfg(test)]
mod tests {
    use super::{StationID, TileIndex, airport_tile_of, tile_belongs_to_airport};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::services::Services;
    use crate::station_map::StationGfx;
    use crate::station_type::StationType;
    use crate::tile_type::TileType;

    /// Shared services over this thread's map whose native assertion records failures; every
    /// other leaf aborts.
    fn shared() -> &'static Services {
        let shared: &'static mut Services = Box::leak(Box::new(Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        }));
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            shared: std::ptr::from_ref(shared),
            ..crate::test_tables::MOVEMENT
        }));
        shared.movement = std::ptr::from_ref(movement);
        shared
    }

    /// `Station::TileBelongsToAirport` and `GetAirportGfx`'s map reads (`station_base.h`,
    /// `station_map.h`) on a 4x4 map whose arrays hold one more row, every tile of it an
    /// airport tile of station 9 with gfx 23. A tile inside the map takes the proof's single
    /// read and fails no assertion. The tile at `Map::Size()` is still stored as that airport
    /// tile, so the original reads it after each failed range assertion of `GetTileType`
    /// (`tile_map.h`): it belongs, after three (`IsTileType`'s, under `GetStationType`'s
    /// assertion, under `GetStationIndex`'s), and its gfx read adds two more (under
    /// `GetAirportGfx`'s `IsAirport`, under `GetStationGfx`'s).
    #[test]
    fn a_tile_outside_the_map_takes_every_assertion() {
        const COUNT: u32 = 16;
        if crate::services_assert::isolate_test_record(
            "station_base::tests::a_tile_outside_the_map_takes_every_assertion",
        ) {
            return;
        }
        let mut tiles: Vec<_> = (0..COUNT + 4)
            .map(|_| BaseTileLayout {
                r#type: TileType::MP_STATION.to_underlying() << 4,
                height: 0,
                m1: 0,
                m2: 9,
                m3: 0,
                m4: 0,
                m5: 23,
            })
            .collect();
        let extended: Vec<_> = (0..COUNT + 4)
            .map(|_| ExtendedTileLayout {
                m6: StationType::Airport.to_underlying() << 3,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: tiles.as_mut_ptr(),
                extended: extended.as_ptr(),
                count: COUNT,
                assertions: true,
            },
            2,
        );
        let world = World::new(shared());

        let inside = TileIndex::from_base(5);
        assert!(tile_belongs_to_airport(
            &world,
            StationID::from_base(9),
            inside
        ));
        assert!(!tile_belongs_to_airport(
            &world,
            StationID::from_base(8),
            inside
        ));
        let gfx = airport_tile_of(&world, StationID::from_base(9), inside)
            .map(crate::station_map::AirportTile::station_gfx);
        assert_eq!(
            (gfx, crate::services_assert::failure_count()),
            (Some(StationGfx::from_base(23)), 0)
        );

        let outside = TileIndex::from_base(COUNT);
        assert!(tile_belongs_to_airport(
            &world,
            StationID::from_base(9),
            outside
        ));
        assert_eq!(crate::services_assert::failure_count(), 3);
        crate::services_assert::clear_failures();
        let airport_tile =
            airport_tile_of(&world, StationID::from_base(9), outside).expect("belongs");
        assert_eq!(crate::services_assert::failure_count(), 3);
        assert_eq!(airport_tile.station_gfx(), StationGfx::from_base(23));
        assert_eq!(crate::services_assert::failure_count(), 5);
        drop((tiles, extended));
    }

    /// `Airport::GetRotatedTileFromOffset`, `GetHangarTile`, `GetHangarNum`,
    /// `GetHangarExitDirection` and `GetNumHangars` (`station_base.h`) on a rotated airport: the
    /// intercontinental airport's 9 by 11 extent and its two depots
    /// (`_airport_depots_intercontinental`: `{0, 5}` and `{8, 4}`, both exiting `DIR_SE`, hangars 0
    /// and 1) with a layout of rotation `DIR_N`, at tile (10, 10) of a 64-wide map. The
    /// expectations are the arithmetic of those bodies: `DIR_E` offsets by `(y, size_x - 1 - x)`,
    /// `DIR_S` by `(size_x - 1 - x, size_y - 1 - y)` and `DIR_W` by `(size_y - 1 - y, x)`, and the
    /// exit turns `DIR_SE` by the rotation's difference from the layout's.
    #[test]
    fn hangar_bodies_rotate_the_depots_of_an_airport() {
        use super::{AirportHangars, AirportSpec, HangarTileTable};
        use crate::direction_type::Direction;
        use crate::industrytype::{NativeSpan, NativeVec};
        use crate::map_type::TileIndexDiffC;
        use crate::newgrf_airport::AirportTileLayout;

        let depots = [
            HangarTileTable {
                ti: TileIndexDiffC { x: 0, y: 5 },
                dir: Direction::DIR_SE,
                hangar_num: 0,
            },
            HangarTileTable {
                ti: TileIndexDiffC { x: 8, y: 4 },
                dir: Direction::DIR_SE,
                hangar_num: 1,
            },
        ];
        let spec = AirportSpec {
            layouts: NativeVec::from_vec(vec![AirportTileLayout {
                tiles: NativeVec::new(),
                rotation: Direction::DIR_N,
            }]),
            depots: NativeSpan {
                data: depots.as_ptr(),
                len: depots.len(),
            },
            size_x: 9,
            size_y: 11,
            ..AirportSpec::DEFAULT
        };
        let map = crate::map_func::Map::from_log_x(6);
        let xy = |x: u32, y: u32| TileIndex::from_base(y * 64 + x);
        assert_eq!(AirportHangars::get_num_hangars(&spec), 2);
        for (rotation, hangars, exit) in [
            (
                Direction::DIR_E,
                [xy(15, 18), xy(14, 10)],
                Direction::DIR_SW,
            ),
            (
                Direction::DIR_S,
                [xy(18, 15), xy(10, 16)],
                Direction::DIR_NW,
            ),
            (
                Direction::DIR_W,
                [xy(15, 10), xy(16, 18)],
                Direction::DIR_NE,
            ),
        ] {
            let airport = AirportHangars {
                tile: xy(10, 10),
                rotation,
                map,
            };
            for (hangar, tile) in hangars.into_iter().enumerate() {
                let hangar = u32::try_from(hangar).expect("two hangars");
                assert_eq!(airport.get_hangar_tile(hangar, &spec), tile, "{rotation:?}");
                assert_eq!(airport.get_hangar_num(tile, &spec), hangar, "{rotation:?}");
                assert_eq!(
                    airport.get_hangar_exit_direction(tile, &spec),
                    exit,
                    "{rotation:?}"
                );
            }
        }
    }
}
