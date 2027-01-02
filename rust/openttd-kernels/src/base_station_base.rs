/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The base station record of `base_station_base.h` and the station pool (`STATION_POOL`).
//!
//! [`BaseStation`] is its own pool item in [`STATION_POOL`] (`RecordPool<BaseStation>`, no C++
//! shell): its declared prefix (`Members` / `OpenTTDBaseStation`) holds the members of
//! `BaseStation`, `Station` and `Waypoint` that both languages read in place, followed by
//! Rust-only state (the loading queue, catchment, and private construction kind `is_waypoint`).
//! It owns its strings and vectors and each cargo's packets and flows (`GoodsEntry::data`).
//! `PoolRecord::on_clean` empties every `StationCargoList` on `CleanPool()` strictly before
//! `Drop` clears goods data so `CleanPool()` never reads freed `CargoPacket`s.
//!
//! A record pointer is a live record, serialized by the game-state mutex for the synchronous
//! call. Each member access is one field-sized load or store at the original's observation
//! point; no Rust reference to a record is kept across a call that can rename, delete or
//! reenter. One pool serves stations and waypoints: [`BaseStation`]'s statics take both,
//! [`Station`]'s and [`Waypoint`]'s only their own kind.

use crate::cargo_type::{CargoType, CargoTypes};
use crate::company_type::{CompanyID, Owner};
use crate::industry::Industry;
use crate::industry_type::IndustryType;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::newgrf_roadstop::RoadStopSpec;
use crate::newgrf_station::StationSpec;
use crate::pool::{PoolCore, RecordPool};
use crate::raw_field::{record_accessors, write_field};
use crate::roadstop_base::RoadStop;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::station::{Catchment, StationRect};
use crate::station_base::{Airport, GoodsEntry};
use crate::station_service::QueueEntry;
use crate::station_type::{
    StationAnimationTriggers, StationFacilities, StationFacility, StationHadVehicleOfType,
    StationID, StationRandomTriggers,
};
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::timer_game_calendar::CalendarDate;
use crate::town::Town;
use crate::vehicle_type::VehicleType;
use crate::viewport_type::TrackedViewportSign;

/// `NUM_CARGO`, as the bound of `Station::goods`.
pub(crate) const NUM_CARGO: usize = CargoType::NUM_CARGO.base() as usize;

/// Native `StationRect::StationRectMode`, retaining the original byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationRectMode(u8);
crate::enum_type::impl_underlying!(StationRectMode, u8; from_underlying);
impl StationRectMode {
    /// Test the spread without changing the rectangle.
    pub const ADD_TEST: Self = Self(0);
    /// Try to extend the rectangle within the station spread limit.
    pub const ADD_TRY: Self = Self(1);
    /// Extend the rectangle regardless of the station spread limit.
    pub const ADD_FORCE: Self = Self(2);
}

/// `SpecMapping<T>`: a slot of a station's list of custom specs.
#[repr(C)]
pub struct SpecMapping<T> {
    /// Custom spec: null or live.
    pub spec: *const T,
    /// GRF ID of this custom spec.
    pub grfid: u32,
    /// Local ID within GRF of this custom spec.
    pub localidx: u16,
}

impl<T> SpecMapping<T> {
    /// The member initialisers, of a slot no spec uses.
    pub(crate) const NONE: Self = Self {
        spec: std::ptr::null(),
        grfid: 0,
        localidx: 0,
    };
}

impl<T> Clone for SpecMapping<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for SpecMapping<T> {}

impl<T> std::fmt::Debug for SpecMapping<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpecMapping")
            .field("spec", &self.spec)
            .field("grfid", &self.grfid)
            .field("localidx", &self.localidx)
            .finish()
    }
}

// The C++ declaration is a template, which `shared_records!` cannot generate.
crate::abi::layouts! {
    fn abi_layout;
    "SpecMapping<RoadStopSpec>" ["station_service"] => SpecMapping<RoadStopSpec> { spec, grfid, localidx };
    "SpecMapping<StationSpec>" ["station_service"] => SpecMapping<StationSpec> { spec, grfid, localidx };
}

crate::abi::shared_records! {
    fn abi_record;
    /// `RoadStopTileData`: the random bits and the animation frame of a custom road stop tile.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "RoadStopTileData" ["base_station"] => pub struct RoadStopTileData {
        /// The tile.
        pub tile: TileIndex => "TileIndex",
        /// The random bits of the tile.
        pub random_bits: u8,
        /// The animation frame of the tile.
        pub animation_frame: u8,
    }
    /// The members of `BaseStation`, `Station` and `Waypoint` that both languages access in
    /// place: the prefix of [`BaseStation`]. A waypoint leaves `Station`'s at their defaults, and
    /// a station `Waypoint`'s.
    #[derive(Debug)]
    "OpenTTDBaseStation" ["base_station"] => pub struct Members {
        /// `BaseStation::index`, the item's slot in `STATION_POOL`.
        pub index: StationID => "StationID",
        /// Base tile of the station.
        pub xy: TileIndex => "TileIndex",
        /// Default name (town area) of station.
        pub string_id: StringID => "StringID",
        /// The town this station is associated with. While a save loads it
        /// holds the reference number until pointer fixing.
        pub town: *mut Town => "Town *",
        /// Custom name
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// NOSAVE: Cache of the resolved name of the station, if not using a custom name
        pub cached_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// NOSAVE: Dimensions of sign
        pub sign: TrackedViewportSign => "TrackedViewportSign",
        /// The owner of this station.
        pub owner: Owner => "Owner",
        /// The facilities that this station has.
        pub facilities: StationFacilities => "StationFacilities",
        /// List of rail station specs of this station.
        pub speclist: NativeVec<SpecMapping<StationSpec>> => "RustVector<SpecMapping<StationSpec>>",
        /// List of road stop specs of this station
        pub roadstop_speclist: NativeVec<SpecMapping<RoadStopSpec>> => "RustVector<SpecMapping<RoadStopSpec>>",
        /// List of custom road stop tile data
        pub custom_roadstop_tile_data: NativeVec<RoadStopTileData> => "RustVector<RoadStopTileData>",
        /// Date of construction.
        pub build_date: CalendarDate => "TimerGameCalendar::Date",
        /// Tile area the train 'station' part covers.
        pub train_station: TileArea => "TileArea",
        /// Delete counter. If greater than 0 then it is decremented until it reaches 0; the
        /// waypoint is then is deleted.
        pub delete_ctr: u8,
        /// NOSAVE: Station spread out rectangle maintained by `StationRect::xxx()` functions.
        pub rect: StationRect => "StationRect",
        /// Random bits assigned to this station
        pub random_bits: u16,
        /// Waiting triggers (`NewGRF`), shared by all station parts/tiles, road stops, ...
        /// essentially useless and broken by design.
        pub waiting_random_triggers: StationRandomTriggers => "StationRandomTriggers",
        /// NOSAVE: Combined animation trigger bitmask, used to determine if trigger processing
        /// should happen.
        pub cached_anim_triggers: StationAnimationTriggers => "StationAnimationTriggers",
        /// NOSAVE: Combined animation trigger bitmask for road stops, used to determine if
        /// trigger processing should happen.
        pub cached_roadstop_anim_triggers: StationAnimationTriggers => "StationAnimationTriggers",
        /// NOSAVE: Combined cargo trigger bitmask
        pub cached_cargo_triggers: CargoTypes => "CargoTypes",
        /// NOSAVE: Combined cargo trigger bitmask for road stops
        pub cached_roadstop_cargo_triggers: CargoTypes => "CargoTypes",
        /// `Station::bus_stops`: all the road stops. While a save loads it holds the reference
        /// number until pointer fixing.
        pub bus_stops: *mut RoadStop => "RoadStop *",
        /// `Station::bus_station`: tile area the bus 'station' part covers.
        pub bus_station: TileArea => "TileArea",
        /// `Station::truck_stops`: all the truck stops, as `bus_stops`.
        pub truck_stops: *mut RoadStop => "RoadStop *",
        /// `Station::truck_station`: tile area the truck 'station' part covers.
        pub truck_station: TileArea => "TileArea",
        /// `Station::airport`: tile area the airport covers.
        pub airport: Airport,
        /// `Station::ship_station`: tile area the ship 'station' part covers.
        pub ship_station: TileArea => "TileArea",
        /// `Station::docking_station`: tile area the docking tiles cover.
        pub docking_station: TileArea => "TileArea",
        /// `Station::indtype`: industry type to get the name from.
        pub indtype: IndustryType => "IndustryType",
        /// `Station::had_vehicle_of_type`.
        pub had_vehicle_of_type: StationHadVehicleOfType => "StationHadVehicleOfType",
        /// `Station::time_since_load`.
        pub time_since_load: u8,
        /// `Station::time_since_unload`.
        pub time_since_unload: u8,
        /// `Station::last_vehicle_type`.
        pub last_vehicle_type: u8,
        /// `Station::always_accepted`: bitmask of always accepted cargo types (by houses, HQs,
        /// industry tiles when industry doesn't accept cargo).
        pub always_accepted: CargoTypes => "CargoTypes",
        /// `Station::goods`: goods at this station. The record owns each entry's `data`.
        pub goods: [GoodsEntry; NUM_CARGO],
        /// `Station::industry`: NOSAVE: associated industry for neutral stations. (Rebuilt on
        /// load from Industry->st)
        pub industry: *mut Industry => "Industry *",
        /// `Waypoint::town_cn`: the N-1th waypoint for this town (consecutive number).
        pub town_cn: u16,
        /// `Waypoint::waypoint_flags`: waypoint flags, see `WaypointFlags`.
        pub waypoint_flags: u16,
        /// `Waypoint::road_waypoint_area`: tile area the road waypoint part covers.
        pub road_waypoint_area: TileArea => "TileArea",
    }
}

/// `BaseStation`: the record of a station or a waypoint. C++ reads its declared prefix.
#[derive(Debug)]
#[repr(C)]
pub struct BaseStation {
    pub(crate) members: Members,
    /// `Station::loading_vehicles`. Each entry is raw-owned: native iterators retain raw
    /// pointers, so even a temporary `Box` or `&mut` reborrow on a surviving entry would
    /// invalidate them.
    pub(crate) queue: Vec<*mut QueueEntry>,
    /// The catchment and the delivery list.
    pub(crate) catchment: Catchment,
    /// Concrete construction kind (`false` for `Station`, `true` for `Waypoint`), matching
    /// original C++ virtual destructor dispatch (`~Station()` vs `~Waypoint()`) even if a
    /// damaged or partial save mutates `facilities`. Outside `declared_prefix!`.
    is_waypoint: bool,
}
crate::abi::declared_prefix!(BaseStation { members: Members });

impl Default for BaseStation {
    /// The original's member initialisers, with the invalid index and `Station` kind.
    fn default() -> Self {
        let no_area = TileArea::new(TileIndex::INVALID_TILE, 0, 0);
        Self {
            members: Members {
                index: StationID::Invalid,
                xy: TileIndex::INVALID_TILE,
                string_id: StringID::INVALID_STRING_ID,
                town: std::ptr::null_mut(),
                name: NativeVec::new(),
                cached_name: NativeVec::new(),
                sign: TrackedViewportSign::new(),
                owner: Owner::INVALID_OWNER,
                facilities: StationFacilities::EMPTY,
                speclist: NativeVec::new(),
                roadstop_speclist: NativeVec::new(),
                custom_roadstop_tile_data: NativeVec::new(),
                build_date: CalendarDate::from_base(0),
                train_station: no_area,
                delete_ctr: 0,
                rect: StationRect::default(),
                random_bits: 0,
                waiting_random_triggers: StationRandomTriggers::EMPTY,
                cached_anim_triggers: StationAnimationTriggers::EMPTY,
                cached_roadstop_anim_triggers: StationAnimationTriggers::EMPTY,
                cached_cargo_triggers: CargoTypes::from_base(0),
                cached_roadstop_cargo_triggers: CargoTypes::from_base(0),
                bus_stops: std::ptr::null_mut(),
                bus_station: no_area,
                truck_stops: std::ptr::null_mut(),
                truck_station: no_area,
                airport: Airport::default(),
                ship_station: no_area,
                docking_station: no_area,
                indtype: IndustryType::IT_INVALID,
                had_vehicle_of_type: StationHadVehicleOfType::HVOT_NONE,
                time_since_load: 255,
                time_since_unload: 255,
                last_vehicle_type: VehicleType::VEH_INVALID.to_underlying(),
                always_accepted: CargoTypes::from_base(0),
                goods: [GoodsEntry::default(); NUM_CARGO],
                industry: std::ptr::null_mut(),
                town_cn: 0,
                waypoint_flags: 0,
                road_waypoint_area: no_area,
            },
            queue: Vec::new(),
            catchment: Catchment::default(),
            is_waypoint: false,
        }
    }
}

impl BaseStation {
    /// `Station::Station(tile)` at `index`, with original member initialisers.
    pub(crate) fn new_station(index: StationID, tile: TileIndex) -> Self {
        let mut st = Self::default();
        st.members.index = index;
        st.members.xy = tile;
        st.is_waypoint = false;
        /* this->random_bits is set in Station::AddFacility() */
        st
    }

    /// `Waypoint::Waypoint(tile)` at `index`, with `StationFacility::Waypoint` set.
    pub(crate) fn new_waypoint(index: StationID, tile: TileIndex) -> Self {
        let mut wp = Self::default();
        wp.members.index = index;
        wp.members.xy = tile;
        wp.members.facilities = StationFacilities::from_element(StationFacility::Waypoint);
        wp.is_waypoint = true;
        wp
    }
}

impl Drop for BaseStation {
    #[expect(
        unsafe_code,
        reason = "frees the raw-owned queue nodes and the goods entries' data"
    )]
    fn drop(&mut self) {
        for ge in &mut self.members.goods {
            // SAFETY: The record owns each entry's data. Ordinary destruction has truncated
            // packets and `on_clean_base_station` has emptied each `StationCargoList` on
            // `CleanPool()`, so no freed packet is reached here.
            unsafe { GoodsEntry::clear_data(ge) };
        }
        for entry in self.queue.drain(..) {
            // SAFETY: The record uniquely owns each live, individually allocated entry. Native
            // aliases have ended before destruction.
            unsafe { drop(Box::from_raw(entry)) };
        }
    }
}

record_accessors! {
    st: BaseStation => st;
    /// Concrete construction kind (`true` for `Waypoint`, `false` for `Station`).
    get is_waypoint: bool;
}

record_accessors! {
    st: BaseStation => st, members;
    get index: StationID;
    both xy, set_xy: TileIndex;
    both string_id, set_string_id: StringID;
    both owner, set_owner: CompanyID;
    both facilities, set_facilities: StationFacilities;
    both sign, set_sign: TrackedViewportSign;
    both build_date, set_build_date: CalendarDate;
    both train_station, set_train_station: TileArea;
    both delete_ctr, set_delete_ctr: u8;
    both town_cn, set_town_cn: u16;
    get town: *const Town;
    both random_bits, set_random_bits: u16;
    both waiting_random_triggers, set_waiting_random_triggers: StationRandomTriggers;
    both cached_anim_triggers, set_cached_anim_triggers: StationAnimationTriggers;
    both cached_roadstop_anim_triggers, set_cached_roadstop_anim_triggers: StationAnimationTriggers;
    both cached_cargo_triggers, set_cached_cargo_triggers: CargoTypes;
    both cached_roadstop_cargo_triggers, set_cached_roadstop_cargo_triggers: CargoTypes;
    set bus_stops, set_bus_stops: *mut RoadStop;
    set truck_stops, set_truck_stops: *mut RoadStop;
    both indtype, set_indtype: IndustryType;
    both had_vehicle_of_type, set_had_vehicle_of_type: StationHadVehicleOfType;
    both industry, set_industry: *mut Industry;
    both waypoint_flags, set_waypoint_flags: u16;
}

/// `st->facilities.Set(facilities)`.
pub(crate) fn add_facilities(st: *mut BaseStation, value: StationFacilities) {
    set_facilities(st, facilities(st).with(value));
}

/// `st->facilities.Reset(facilities)`.
pub(crate) fn reset_facilities(st: *mut BaseStation, value: StationFacilities) {
    let kept = facilities(st).base() & !value.base();
    set_facilities(st, StationFacilities::from_base(kept));
}

/// `st->town = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_town(st: *mut BaseStation, value: *const Town) {
    write_field!(st, members.town, value.cast_mut());
}

/// `&st->rect`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn rect(st: *mut BaseStation) -> *mut StationRect {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.rect }
}

/// `&st->bus_station`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn bus_station(st: *mut BaseStation) -> *mut TileArea {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.bus_station }
}

/// `&st->truck_station`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn truck_station(st: *mut BaseStation) -> *mut TileArea {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.truck_station }
}

/// `&st->ship_station`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn ship_station(st: *mut BaseStation) -> *mut TileArea {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.ship_station }
}

/// `&st->docking_station`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn docking_station(st: *mut BaseStation) -> *mut TileArea {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.docking_station }
}

/// `&st->road_waypoint_area`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn road_waypoint_area(st: *mut BaseStation) -> *mut TileArea {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.road_waypoint_area }
}

/// `&st->goods[cargo]`, for immediate access only.
#[expect(
    unsafe_code,
    reason = "the address of a member of the live record, at a cargo below `NUM_CARGO`"
)]
pub(crate) fn goods(st: *mut BaseStation, cargo: CargoType) -> *mut GoodsEntry {
    // SAFETY: The module's contract: a live record; no reference is created. As the original's,
    // the callers' cargoes are below `NUM_CARGO`.
    unsafe {
        (&raw mut (*st).members.goods)
            .cast::<GoodsEntry>()
            .add(usize::from(cargo.base()))
    }
}

/// A `std::vector` member of a live record. Each call borrows the vector for itself alone, so a
/// caller rereads the size and the elements where the original does.
pub(crate) struct VectorMember<T>(*mut NativeVec<T>);

impl<T> Clone for VectorMember<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for VectorMember<T> {}

#[expect(
    unsafe_code,
    reason = "borrows a member of the live record for one operation"
)]
impl<T: Copy> VectorMember<T> {
    /// `size()`.
    pub(crate) fn size(self) -> usize {
        // SAFETY: The module's contract: a live record; field-sized loads.
        unsafe { NativeVec::raw_parts(self.0) }.1
    }

    /// `[index]`, which the original's callers keep below the size.
    pub(crate) fn get(self, index: usize) -> T {
        // SAFETY: The module's contract; the borrow ends with the copy.
        unsafe { &*self.0 }.as_slice()[index]
    }

    /// `[index] = value`.
    pub(crate) fn set(self, index: usize, value: T) {
        // SAFETY: The module's contract; the borrow ends with the store.
        let items: &mut [T] = unsafe { &mut *self.0 };
        items[index] = value;
    }

    /// `push_back(value)`.
    pub(crate) fn push(self, value: T) {
        // SAFETY: The module's contract; the borrow ends with the call.
        unsafe { &mut *self.0 }.push(value);
    }

    /// `back()`, then `pop_back()`.
    pub(crate) fn pop(self) -> Option<T> {
        // SAFETY: The module's contract; the borrow ends with the call.
        unsafe { &mut *self.0 }.pop()
    }

    /// `resize(size)`, whose new elements are `value`.
    pub(crate) fn resize(self, size: usize, value: T) {
        // SAFETY: The module's contract; the borrow ends with the call.
        unsafe { &mut *self.0 }.resize(size, value);
    }

    /// `clear()`.
    pub(crate) fn clear(self) {
        // SAFETY: The module's contract; the borrow ends with the call.
        unsafe { &mut *self.0 }.clear();
    }
}

impl<T: Copy> VectorMember<T> {
    /// `empty()`.
    pub(crate) fn is_empty(self) -> bool {
        self.size() == 0
    }
}

impl<T> VectorMember<SpecMapping<T>> {
    /// Store the member `spec` of the slot `index`.
    pub(crate) fn set_spec(self, index: usize, spec: *const T) {
        self.set(
            index,
            SpecMapping {
                spec,
                ..self.get(index)
            },
        );
    }
}

/// `st->speclist`.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn speclist(st: *const BaseStation) -> VectorMember<SpecMapping<StationSpec>> {
    // SAFETY: The module's contract: a live record; no reference is created.
    VectorMember(unsafe { &raw const (*st).members.speclist }.cast_mut())
}

/// `st->roadstop_speclist`.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn roadstop_speclist(st: *const BaseStation) -> VectorMember<SpecMapping<RoadStopSpec>> {
    // SAFETY: The module's contract: a live record; no reference is created.
    VectorMember(unsafe { &raw const (*st).members.roadstop_speclist }.cast_mut())
}

/// `st->custom_roadstop_tile_data`.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn custom_roadstop_tile_data(st: *const BaseStation) -> VectorMember<RoadStopTileData> {
    // SAFETY: The module's contract: a live record; no reference is created.
    VectorMember(unsafe { &raw const (*st).members.custom_roadstop_tile_data }.cast_mut())
}

/// The data of the custom road stop tile `tile` with its index, if the station has any.
fn road_stop_tile_data(
    st: *const BaseStation,
    tile: TileIndex,
) -> Option<(usize, RoadStopTileData)> {
    let list = custom_roadstop_tile_data(st);
    (0..list.size())
        .map(|i| (i, list.get(i)))
        .find(|(_, tile_data)| tile_data.tile == tile)
}

/// `BaseStation::GetRoadStopRandomBits(tile)`.
pub(crate) fn get_road_stop_random_bits(st: *const BaseStation, tile: TileIndex) -> u8 {
    road_stop_tile_data(st, tile).map_or(0, |(_, tile_data)| tile_data.random_bits)
}

/// `BaseStation::GetRoadStopAnimationFrame(tile)`.
pub(crate) fn get_road_stop_animation_frame(st: *const BaseStation, tile: TileIndex) -> u8 {
    road_stop_tile_data(st, tile).map_or(0, |(_, tile_data)| tile_data.animation_frame)
}

/// `BaseStation::SetRoadStopTileData(tile, data, animation)`: whether the value changed.
fn set_road_stop_tile_data(
    st: *mut BaseStation,
    tile: TileIndex,
    data: u8,
    animation: bool,
) -> bool {
    let list = custom_roadstop_tile_data(st);
    if let Some((i, mut tile_data)) = road_stop_tile_data(st, tile) {
        let v = if animation {
            &mut tile_data.animation_frame
        } else {
            &mut tile_data.random_bits
        };
        if *v == data {
            return false;
        }
        *v = data;
        list.set(i, tile_data);
        return true;
    }
    list.push(RoadStopTileData {
        tile,
        animation_frame: if animation { data } else { 0 },
        random_bits: if animation { 0 } else { data },
    });
    data != 0
}

/// `BaseStation::SetRoadStopRandomBits(tile, random_bits)`.
pub(crate) fn set_road_stop_random_bits(st: *mut BaseStation, tile: TileIndex, random_bits: u8) {
    set_road_stop_tile_data(st, tile, random_bits, false);
}

/// `BaseStation::SetRoadStopAnimationFrame(tile, frame)`: whether the frame changed.
pub(crate) fn set_road_stop_animation_frame(
    st: *mut BaseStation,
    tile: TileIndex,
    frame: u8,
) -> bool {
    set_road_stop_tile_data(st, tile, frame, true)
}

/// `BaseStation::RemoveRoadStopTileData(tile)`.
pub(crate) fn remove_road_stop_tile_data(st: *mut BaseStation, tile: TileIndex) {
    let list = custom_roadstop_tile_data(st);
    if let Some((i, _)) = road_stop_tile_data(st, tile) {
        list.set(i, list.get(list.size() - 1));
        list.pop();
    }
}

/// `st->name`.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
fn name(st: *const BaseStation) -> VectorMember<u8> {
    // SAFETY: The module's contract: a live record; no reference is created.
    VectorMember(unsafe { &raw const (*st).members.name }.cast_mut())
}

/// `st->cached_name`.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
fn cached_name(st: *const BaseStation) -> VectorMember<u8> {
    // SAFETY: The module's contract: a live record; no reference is created.
    VectorMember(unsafe { &raw const (*st).members.cached_name }.cast_mut())
}

/// `st->name.empty()`.
pub(crate) fn is_name_empty(st: *const BaseStation) -> bool {
    name(st).is_empty()
}

/// `st->name`, until it is assigned or the station deleted.
#[expect(unsafe_code, reason = "views the live record's bytes")]
pub(crate) fn custom_name(st: *const BaseStation) -> ByteSpan {
    // SAFETY: The module's contract; the borrow ends with the view's construction.
    ByteSpan::of(unsafe { &*name(st).0 })
}

/// `!st->name.empty() && st->name == text`: the comparison of `IsUniqueStationName` and
/// `IsUniqueWaypointName`.
#[expect(
    unsafe_code,
    reason = "borrows the live record's and the caller's bytes"
)]
pub(crate) fn name_equals(st: *const BaseStation, text: ByteSpan) -> bool {
    // SAFETY: The module's contract, and the caller's live span; both borrows end here.
    !is_name_empty(st) && unsafe { &*name(st).0 }.as_slice() == unsafe { text.bytes() }
}

/// `st->name = text`.
#[expect(unsafe_code, reason = "copies the caller's bytes into the live record")]
pub(crate) fn set_name(st: *mut BaseStation, text: ByteSpan) {
    // SAFETY: The module's contract, and the caller's live span.
    unsafe { NativeVec::assign(name(st).0, text.data, text.size) };
}

/// `text = st->name`, into the save code's own string.
#[expect(unsafe_code, reason = "borrows the live record's bytes")]
pub(crate) fn copy_name(st: *const BaseStation, text: &mut Vec<u8>) {
    text.clear();
    // SAFETY: The module's contract; the borrow ends here.
    text.extend_from_slice(unsafe { &*name(st).0 }.as_slice());
}

/// `st->name.clear()`.
pub(crate) fn clear_name(st: *mut BaseStation) {
    name(st).clear();
}

/// `st->cached_name.clear()`.
pub(crate) fn clear_cached_name(st: *mut BaseStation) {
    cached_name(st).clear();
}

/// `BaseStation::GetCachedName`: the custom name, else the resolved one, which is cached while
/// the cache is empty. The view lasts until the name or its cache changes.
#[expect(unsafe_code, reason = "views the live record's bytes")]
pub(crate) fn get_cached_name(st: *mut BaseStation) -> ByteSpan {
    if !is_name_empty(st) {
        // SAFETY: The module's contract; the borrow ends with the view's construction.
        return ByteSpan::of(unsafe { &*name(st).0 });
    }
    if cached_name(st).is_empty() {
        fill_cached_name(st);
    }
    // SAFETY: As above.
    ByteSpan::of(unsafe { &*cached_name(st).0 })
}

/// `BaseStation::FillCachedName`. Formatting `STR_STATION_NAME` reads the cached name again
/// while it is still empty, which fills it first; this result replaces that one.
#[expect(unsafe_code, reason = "stores to the live record")]
fn fill_cached_name(st: *mut BaseStation) {
    let text = crate::strings_func::get_string(
        if Waypoint::is_expected(st) {
            crate::table::strings::STR_WAYPOINT_NAME
        } else {
            crate::table::strings::STR_STATION_NAME
        },
        [crate::strings_type::StringParameterData::Integer(
            u64::from(index(st).base()),
        )],
    );
    // SAFETY: The module's contract; no borrow of the record spans the formatting.
    unsafe { *cached_name(st).0 = NativeVec::from_vec(text) };
}

/// `ClearAllStationCachedNames`.
pub(crate) fn clear_all_station_cached_names() {
    for st in BaseStation::iterate() {
        clear_cached_name(st);
    }
}

/// `ClearAllStationCachedNames`, for C++.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_clear_cached_names() {
    clear_all_station_cached_names();
}

/// `BaseStation::IsInUse`: check whether the base station currently is in use;
/// in use means that it is not scheduled for deletion and that it still has
/// some facilities left.
pub(crate) fn is_in_use(st: *const BaseStation) -> bool {
    facilities(st).any(
        StationFacilities::from_element(StationFacility::Train)
            .with(StationFacilities::from_element(StationFacility::TruckStop))
            .with(StationFacilities::from_element(StationFacility::BusStop))
            .with(StationFacilities::from_element(StationFacility::Airport))
            .with(StationFacilities::from_element(StationFacility::Dock)),
    )
}

/// `st->rect.BeforeAddRect(tile, w, h, StationRect::ADD_TEST).Succeeded()`: whether adding `w` by
/// `h` tiles at `tile` stays within the station spread.
#[expect(unsafe_code, reason = "borrows the live station rectangle in place")]
pub(crate) fn before_add_rect_test(
    st: *mut BaseStation,
    world: &World<'_>,
    tile: TileIndex,
    w: i32,
    h: i32,
) -> bool {
    let c = crate::station::Ctx::from_world(world);
    // SAFETY: The live Rust-owned rectangle, tested in place as the original
    // does (`ADD_TEST` does not mutate it). Its callbacks (the spread setting,
    // map reads and the native assertion) never access a station rectangle.
    unsafe { &mut *rect(st) }.before_add_rect(tile, w, h, StationRectMode::ADD_TEST, &c)
}

/// `Station::~Station()`'s `if (CleaningPool())` hook, invoked by [`PoolCore::clean`] while
/// `item` is still live and bound, strictly before `BaseStation::drop` runs `GoodsEntry::clear_data`.
/// Dispatches on private construction kind `is_waypoint`, matching original C++ virtual dispatch.
#[expect(
    unsafe_code,
    reason = "empties each StationCargoList before BaseStation::drop clears goods data during CleanPool"
)]
unsafe fn on_clean_base_station(item: *mut BaseStation) {
    if is_waypoint(item) {
        return;
    }
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let list = GoodsEntry::cargo(goods(item, cargo));
        if !list.is_null() {
            // SAFETY: The goods entry's live list; no other reference covers it.
            unsafe { (*list).on_clean_pool() };
        }
    }
}

crate::pool::pool_record!(
    BaseStation,
    StationID(u16),
    "Station",
    32,
    index: members.index,
    on_clean: on_clean_base_station
);

/// `_station_pool`: the process-wide pool of stations and waypoints (`StationPool`, `Tcache = false`).
pub(crate) static STATION_POOL: RecordPool<BaseStation> = RecordPool::new();

/// The station pool's core, for C++'s read-only `RustPoolView` and `PoolBase::Clean`.
#[expect(unsafe_code, reason = "exports the pool core under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_pool() -> *mut PoolCore {
    STATION_POOL.core()
}

/// `new Station(tile)`: allocate a `Station` in [`STATION_POOL`].
pub(crate) fn new_station(tile: TileIndex) -> *mut BaseStation {
    STATION_POOL.allocate(|index| BaseStation::new_station(index, tile))
}

/// `new (index) Station(tile)`: indexed save/load allocation in [`STATION_POOL`].
pub(crate) fn new_station_at(
    index: StationID,
    tile: TileIndex,
) -> Result<*mut BaseStation, String> {
    STATION_POOL.allocate_at(index, |index| BaseStation::new_station(index, tile))
}

/// `new Waypoint(tile)`: allocate a `Waypoint` in [`STATION_POOL`].
pub(crate) fn new_waypoint(tile: TileIndex) -> *mut BaseStation {
    STATION_POOL.allocate(|index| BaseStation::new_waypoint(index, tile))
}

/// `new (index) Waypoint(tile)`: indexed save/load allocation in [`STATION_POOL`].
pub(crate) fn new_waypoint_at(
    index: StationID,
    tile: TileIndex,
) -> Result<*mut BaseStation, String> {
    STATION_POOL.allocate_at(index, |index| BaseStation::new_waypoint(index, tile))
}

/// The pool statics `BaseStation` inherits, over stations and waypoints alike.
impl BaseStation {
    /// `BaseStation::Get(index)`: the record at `index`, which the pool asserts is below its
    /// extent; null in a free slot.
    pub(crate) fn get(index: StationID) -> *mut Self {
        STATION_POOL.get(index)
    }

    /// `BaseStation::GetIfValid(index)`, null where there is none.
    pub(crate) fn get_if_valid(index: StationID) -> *mut Self {
        STATION_POOL
            .get_if_valid(index)
            .unwrap_or(std::ptr::null_mut())
    }

    /// `BaseStation::GetByTile(tile)`: get the base station belonging to a specific tile.
    pub(crate) fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut Self {
        Self::get(world.get_station_index(tile))
    }

    /// `BaseStation::GetNumItems()`.
    pub(crate) fn get_num_items() -> usize {
        STATION_POOL.num_items()
    }

    /// `BaseStation::CanAllocateItem(n)`: whether `n` more stations fit, recording the assertion
    /// credit in the descriptor as `Pool::CanAllocate` does.
    pub(crate) fn can_allocate_item(n: usize) -> bool {
        STATION_POOL.can_allocate(n)
    }

    /// `BaseStation::Iterate()`: each record in ascending ID order. Each step rereads the
    /// pool's extent and slots after the previous item's body returned, so the body may delete
    /// the item it visits.
    pub(crate) fn iterate() -> impl Iterator<Item = *mut Self> {
        STATION_POOL.iter()
    }
}

/// `SpecializedStation<T, Tis_waypoint>`: the statics of a class over the shared pool, so we
/// don't have to test base stations that often. No value exists: both classes' items are
/// [`BaseStation`] records.
#[derive(Clone, Copy, Debug)]
pub enum SpecializedStation<const IS_WAYPOINT: bool> {}
/// `Station`'s statics.
pub type Station = SpecializedStation<false>;
/// `Waypoint`'s statics.
pub(crate) type Waypoint = SpecializedStation<true>;

/// `Station::IsExpected(Station::Get(index))`: whether the base station of a window is a station,
/// and no waypoint.
#[must_use]
pub fn is_station(index: StationID) -> bool {
    Station::is_expected(Station::get(index))
}

impl<const IS_WAYPOINT: bool> SpecializedStation<IS_WAYPOINT> {
    /// `IsExpected`: whether the given station is of this type.
    pub(crate) fn is_expected(st: *const BaseStation) -> bool {
        facilities(st).test(StationFacility::Waypoint) == IS_WAYPOINT
    }

    /// `IsValidID(index)`: whether `index` is a valid index for a station of this type.
    pub(crate) fn is_valid_id(index: StationID) -> bool {
        !Self::get_if_valid(index).is_null()
    }

    /// `Get(index)`: the record at `index`. It asserts the pool's extent, not the type.
    pub(crate) fn get(index: StationID) -> *mut BaseStation {
        STATION_POOL.get(index)
    }

    /// `GetIfValid(index)`: the station if the index is a valid index for this type, else null.
    pub(crate) fn get_if_valid(index: StationID) -> *mut BaseStation {
        let st = BaseStation::get_if_valid(index);
        if st.is_null() || !Self::is_expected(st) {
            return std::ptr::null_mut();
        }
        st
    }

    /// `GetByTile(tile)`: the station of this type belonging to a specific tile, else null.
    #[must_use]
    pub fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut BaseStation {
        Self::get_if_valid(world.get_station_index(tile))
    }

    /// `From(st)`: assert that a base station is of this type.
    pub(crate) fn from(st: *mut BaseStation) -> *mut BaseStation {
        native_assert!(Self::is_expected(st));
        st
    }

    /// `Iterate()`: each valid station of this type, as [`BaseStation::iterate`]; the type is
    /// tested at the step that reaches the slot.
    pub(crate) fn iterate() -> impl Iterator<Item = *mut BaseStation> {
        BaseStation::iterate().filter(|&st| Self::is_expected(st))
    }

    /// The item of this type a save's reference number names: `Ok(null)` for zero, and the
    /// whole index, tested before it narrows, where it is not valid.
    #[expect(unsafe_code, reason = "reads the live pool descriptor slot")]
    pub(crate) fn resolve_saveload_ref(raw_ref: usize) -> Result<*mut BaseStation, usize> {
        // SAFETY: `STATION_POOL` is never freed, under the module's contract.
        let st = unsafe { STATION_POOL.view().resolve_saveload_record(raw_ref) }?;
        if !st.is_null() && !Self::is_expected(st) {
            return Err(raw_ref - 1);
        }
        Ok(st)
    }
}

/// Test fixture owning [`STATION_POOL`] for a test's lifetime.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{BaseStation, STATION_POOL, set_owner, set_xy};
    use crate::company_type::Owner;
    use crate::pool::{PoolCore, RecordPool};
    use crate::station_type::StationID;
    use crate::tile_type::TileIndex;

    /// RAII guard over [`STATION_POOL`]: asserts the pool starts empty and cleans it on drop.
    #[must_use]
    pub(crate) struct TestStations {
        pool: &'static RecordPool<BaseStation>,
        saved_assertions: Option<bool>,
    }

    impl TestStations {
        /// Require an empty [`STATION_POOL`] and return a guard that cleans it on drop.
        pub(crate) fn new() -> Self {
            assert_eq!(
                STATION_POOL.num_items(),
                0,
                "STATION_POOL must be empty before TestStations::new()"
            );
            Self {
                pool: &STATION_POOL,
                saved_assertions: None,
            }
        }

        /// Require an empty [`STATION_POOL`] and enable pool assertions for the guard's lifetime.
        #[expect(
            unsafe_code,
            reason = "toggles assertions on STATION_POOL descriptor for tests"
        )]
        pub(crate) fn with_assertions() -> Self {
            let mut guard = Self::new();
            // SAFETY: `STATION_POOL` is a process-wide static; the test runner isolates tests.
            let desc = unsafe { PoolCore::descriptor(guard.pool.core()) };
            // SAFETY: Single-threaded test access to the descriptor.
            let prev = unsafe { (*desc).assertions };
            // SAFETY: As above.
            unsafe {
                (*desc).assertions = true;
                (*desc).checked = 0;
            }
            guard.saved_assertions = Some(prev);
            guard
        }

        /// Allocate station `id` (`is_waypoint = false`), apply `edit` to its record, and return it.
        pub(crate) fn add(
            &mut self,
            id: StationID,
            edit: impl FnOnce(*mut BaseStation),
        ) -> *mut BaseStation {
            let record = self
                .pool
                .allocate_at(id, |index| {
                    BaseStation::new_station(index, TileIndex::INVALID_TILE)
                })
                .expect("valid free station slot");
            edit(record);
            record
        }

        /// Allocate waypoint `id` (`is_waypoint = true`, `StationFacility::Waypoint` set), apply
        /// `edit` to its record, and return it.
        pub(crate) fn add_waypoint(
            &mut self,
            id: StationID,
            edit: impl FnOnce(*mut BaseStation),
        ) -> *mut BaseStation {
            let record = self
                .pool
                .allocate_at(id, |index| {
                    BaseStation::new_waypoint(index, TileIndex::INVALID_TILE)
                })
                .expect("valid free waypoint slot");
            edit(record);
            record
        }

        /// Replace any existing record at `id` with a fresh default station modified by `edit`.
        #[expect(
            unsafe_code,
            reason = "deletes a replaced test station from STATION_POOL"
        )]
        pub(crate) fn set(
            &mut self,
            id: StationID,
            edit: impl FnOnce(*mut BaseStation),
        ) -> *mut BaseStation {
            if let Some(prev) = self.pool.get_if_valid(id) {
                // SAFETY: `prev` is a live item in `self.pool`, not read after deletion.
                unsafe { self.pool.delete(prev) };
            }
            self.add(id, edit)
        }

        /// Delete station `id` from [`STATION_POOL`] if live (raw pool deletion).
        #[expect(unsafe_code, reason = "deletes a live test station from STATION_POOL")]
        pub(crate) fn remove(&mut self, id: StationID) {
            if let Some(existing) = self.pool.get_if_valid(id) {
                // SAFETY: `existing` is a live item in `self.pool`, not read after deletion.
                unsafe { self.pool.delete(existing) };
            }
        }

        /// Clean [`STATION_POOL`] immediately.
        pub(crate) fn clear(&mut self) {
            self.pool.clean();
        }

        /// A fresh guard holding station `id` alone, modified by `edit`, and its record.
        pub(crate) fn one(
            id: StationID,
            edit: impl FnOnce(*mut BaseStation),
        ) -> (Self, *mut BaseStation) {
            let mut stations = Self::new();
            let record = stations.add(id, edit);
            (stations, record)
        }

        /// [`Self::one`] with a sign at `xy`, owned by `owner`, and a rating of 200 for cargo 0.
        pub(crate) fn rated(
            id: StationID,
            xy: TileIndex,
            owner: Owner,
        ) -> (Self, *mut BaseStation) {
            Self::one(id, |st| {
                set_xy(st, xy);
                set_owner(st, owner);
                crate::station_service::fixture::rate(st, 200);
            })
        }
    }

    impl Drop for TestStations {
        #[expect(
            unsafe_code,
            reason = "resets checked credit and restores assertions flag on STATION_POOL descriptor"
        )]
        fn drop(&mut self) {
            self.pool.clean();
            // SAFETY: `STATION_POOL` is never freed; clean up credit and assertions flag.
            let desc = unsafe { PoolCore::descriptor(self.pool.core()) };
            // SAFETY: Single-threaded test teardown of the descriptor.
            unsafe {
                (*desc).checked = 0;
                if let Some(prev) = self.saved_assertions {
                    (*desc).assertions = prev;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
