/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The rail and road type registry.
//!
//! Holds the globals and bodies over `_railtypes` and `_roadtypes` of `rail_cmd.cpp` and
//! `road_cmd.cpp`, the lookups by label of `rail.cpp` and `road.cpp`, the translations and saved
//! label lists of `newgrf_railtype.cpp` and `newgrf_roadtype.cpp`, and the list growth of the
//! `RAIL` and `ROTT` chunks' `Load` (`saveload/labelmaps_sl.cpp`).
//!
//! The types, the sorted lists and the four masks are process-wide statics; C++ reads the type
//! arrays and the road/tram masks in place through references bound at startup. A body resolves an element once with [`railtypes`]
//! or [`roadtypes`] and reaches its members through [`RailTypeInfoRef`] or [`RoadTypeInfoRef`].
//! An element never moves, so that a pointer into one stays valid; a reset assigns over it. The
//! files stay in C++'s `_grf_files` and are read through [`GRFFileRef`].
//!
//! The types are reset and rebuilt only by `NewGRF` loading, and the label lists written only by
//! world generation, saving and loading, all of which run outside the game loop and command
//! execution. No borrow of the state lasts across a sprite resolution.
use crate::container_func::find_index;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::map_func::{Map, World};
use crate::newgrf::GRFFileRef;
use crate::newgrf_commons::LabelObject;
use crate::rail::{
    RailTypeFlag, RailTypeInfo, RailTypeInfoRef, get_rail_type_info, resolve_rail_type_gui_sprites,
};
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::road::{
    RoadTypeFlag, RoadTypeFlags, RoadTypeInfo, RoadTypeInfoRef, get_road_tram_type,
    get_road_type_info, resolve_road_type_gui_sprites, road_type_is_road, road_type_is_tram,
};
use crate::road_type::{RoadTramType, RoadType, RoadTypeLabel, RoadTypes};
use crate::services::Services as Shared;
use crate::std_sort;
use crate::table::railtypes::ORIGINAL_RAILTYPES;
use crate::table::roadtypes::ORIGINAL_ROADTYPES;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::CalendarTime;
use crate::transport_type::TransportType;

/// `std::span<const RailTypeLabel>`: a `GRFFile::railtype_list`, live until its owner changes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RailTypeLabels {
    pub(crate) data: *const RailTypeLabel,
    pub(crate) size: usize,
}

impl RailTypeLabels {
    /// `size()`.
    pub(crate) const fn len(self) -> usize {
        self.size
    }

    /// `empty()`.
    pub(crate) const fn is_empty(self) -> bool {
        self.size == 0
    }

    /// `list[index]`.
    ///
    /// # Safety
    /// `index` is below [`Self::len`], and no call that can change the list has run since the
    /// span was read.
    #[allow(unsafe_code, reason = "an element load of the live list")]
    pub(crate) unsafe fn at(self, index: usize) -> RailTypeLabel {
        // SAFETY: The span holds `size` live labels until its owner changes, and the caller
        // keeps `index` in bounds.
        unsafe { self.data.add(index).read() }
    }

    /// `find_index(list, label)`: the index of the first `label`, or -1. The search makes no
    /// call, so the list is unchanged while it is borrowed.
    #[allow(
        unsafe_code,
        reason = "the span's live labels, borrowed for a search that makes no call; an empty span may carry a null pointer"
    )]
    pub(crate) fn find_index(self, label: RailTypeLabel) -> i32 {
        let list: &[RailTypeLabel] = if self.size == 0 {
            &[]
        } else {
            // SAFETY: The span holds `size` live labels until its owner changes, and the slice
            // ends with this search, which makes no call.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        };
        find_index(list, &label)
    }
}

/// `std::span<const RoadTypeLabel>`: a `GRFFile::roadtype_list` or `tramtype_list`, live until
/// its owner changes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RoadTypeLabels {
    pub(crate) data: *const RoadTypeLabel,
    pub(crate) size: usize,
}

impl RoadTypeLabels {
    /// `size()`.
    pub(crate) const fn len(self) -> usize {
        self.size
    }

    /// `list[index]`.
    ///
    /// # Safety
    /// `index` is below [`Self::len`], and no call that can change the list has run since the
    /// span was read.
    #[allow(unsafe_code, reason = "an element load of the live list")]
    pub(crate) unsafe fn at(self, index: usize) -> RoadTypeLabel {
        // SAFETY: The span holds `size` live labels until its owner changes, and the caller
        // keeps `index` in bounds.
        unsafe { self.data.add(index).read() }
    }

    /// `find_index(list, label)`: the index of the first `label`, or -1. The search makes no
    /// call, so the list is unchanged while it is borrowed.
    #[allow(
        unsafe_code,
        reason = "the span's live labels, borrowed for a search that makes no call; an empty span may carry a null pointer"
    )]
    pub(crate) fn find_index(self, label: RoadTypeLabel) -> i32 {
        let list: &[RoadTypeLabel] = if self.size == 0 {
            &[]
        } else {
            // SAFETY: The span holds `size` live labels until its owner changes, and the slice
            // ends with this search, which makes no call.
            unsafe { std::slice::from_raw_parts(self.data, self.size) }
        };
        find_index(list, &label)
    }
}

/// A `GRFFile::railtype_map` (`std::array<RailType, RAILTYPE_END>`): its elements, read and
/// written in place at the original's point, and its fixed size.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RailTypeMap {
    pub(crate) data: *mut RailType,
    pub(crate) size: usize,
}

impl RailTypeMap {
    /// `std::size(type_map)`.
    pub(crate) const fn size(self) -> usize {
        self.size
    }

    /// `type_map[id]`.
    ///
    /// # Safety
    /// `id` is below [`Self::size`], as the original's bound on `last` makes it.
    #[allow(unsafe_code, reason = "an element load of the file's live array")]
    pub(crate) unsafe fn at(self, id: usize) -> RailType {
        // SAFETY: The array is live while its file is (`GRFFileRef`'s contract), and the
        // caller keeps `id` in bounds.
        unsafe { self.data.add(id).read() }
    }

    /// `type_map[id] = rt`.
    ///
    /// # Safety
    /// As for [`Self::at`].
    #[allow(unsafe_code, reason = "an element store to the file's live array")]
    pub(crate) unsafe fn set(self, id: usize, rt: RailType) {
        // SAFETY: As for `at`.
        unsafe { self.data.add(id).write(rt) }
    }
}

/// A `GRFFile::roadtype_map` or `tramtype_map` (`std::array<RoadType, ROADTYPE_END>`): its
/// elements, read and written in place at the original's point, and its fixed size.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RoadTypeMap {
    pub(crate) data: *mut RoadType,
    pub(crate) size: usize,
}

impl RoadTypeMap {
    /// `std::size(type_map)`.
    pub(crate) const fn size(self) -> usize {
        self.size
    }

    /// `type_map[id]`.
    ///
    /// # Safety
    /// `id` is below [`Self::size`], as the original's bound on `last` makes it.
    #[allow(unsafe_code, reason = "an element load of the file's live array")]
    pub(crate) unsafe fn at(self, id: usize) -> RoadType {
        // SAFETY: As for `RailTypeMap::at`.
        unsafe { self.data.add(id).read() }
    }

    /// `type_map[id] = rt`.
    ///
    /// # Safety
    /// As for [`Self::at`].
    #[allow(unsafe_code, reason = "an element store to the file's live array")]
    pub(crate) unsafe fn set(self, id: usize, rt: RoadType) {
        // SAFETY: As for `RailTypeMap::at`.
        unsafe { self.data.add(id).write(rt) }
    }
}

/// `_railtypes`: the rail types, each `RailTypeInfo{}` until the first reset.
static RAILTYPES: GameState<[RailTypeInfo; RailType::RAILTYPE_END.to_underlying() as usize]> =
    GameState::new(
        [const { RailTypeInfo::DEFAULT }; RailType::RAILTYPE_END.to_underlying() as usize],
    );
/// `_roadtypes`: the road types, each `RoadTypeInfo{}` until the first reset.
static ROADTYPES: GameState<[RoadTypeInfo; RoadType::ROADTYPE_END.to_underlying() as usize]> =
    GameState::new(
        [const { RoadTypeInfo::DEFAULT }; RoadType::ROADTYPE_END.to_underlying() as usize],
    );
/// `_sorted_railtypes`: sorted list of rail types.
static SORTED_RAILTYPES: GameState<NativeVec<RailType>> = GameState::new(NativeVec::new());
/// `_sorted_roadtypes`: sorted list of road types.
static SORTED_ROADTYPES: GameState<NativeVec<RoadType>> = GameState::new(NativeVec::new());

/// `&_railtypes[rt]`, which the original takes without a check.
#[inline]
pub(crate) fn railtypes(rt: RailType) -> RailTypeInfoRef {
    let first = RAILTYPES.get().cast::<RailTypeInfo>();
    RailTypeInfoRef(first.wrapping_add(usize::from(rt.to_underlying())))
}

/// `&_roadtypes[rt]`, which the original takes without a check.
#[inline]
pub(crate) fn roadtypes(rt: RoadType) -> RoadTypeInfoRef {
    let first = ROADTYPES.get().cast::<RoadTypeInfo>();
    RoadTypeInfoRef(first.wrapping_add(usize::from(rt.to_underlying())))
}

/// `_railtypes`, to which C++ binds a reference; stable for the process.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_railtypes() -> *mut RailTypeInfo {
    RAILTYPES.get().cast()
}

/// `_roadtypes`, to which C++ binds a reference; stable for the process.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadtypes() -> *mut RoadTypeInfo {
    ROADTYPES.get().cast()
}

/// `_sorted_railtypes`, in order. Each step reads the list again.
pub fn iterate_sorted_railtypes() -> impl Iterator<Item = RailType> {
    let element = |index| with_sorted(&SORTED_RAILTYPES, |list| list.get(index).copied());
    (0..).map_while(element)
}

/// `_sorted_roadtypes`, in order. Each step reads the list again.
pub fn iterate_sorted_roadtypes() -> impl Iterator<Item = RoadType> {
    let element = |index| with_sorted(&SORTED_ROADTYPES, |list| list.get(index).copied());
    (0..).map_while(element)
}

/// Run `f` on one of the two sorted lists. `f` makes no service call, so nothing else reaches the
/// list while it is borrowed.
#[expect(
    unsafe_code,
    reason = "a process-wide list, borrowed for one closure that makes no call"
)]
fn with_sorted<T, R>(list: &GameState<NativeVec<T>>, f: impl FnOnce(&mut NativeVec<T>) -> R) -> R {
    // SAFETY: The module contract: the one reference to the list, which ends with `f`.
    f(unsafe { &mut *list.get() })
}

/// Bitset of hidden railtypes (`_railtypes_hidden_mask`).
static RAILTYPES_HIDDEN_MASK: GameState<RailTypes> = GameState::new(RailTypes::EMPTY);
/// Bitset of hidden roadtypes (`_roadtypes_hidden_mask`).
static ROADTYPES_HIDDEN_MASK: GameState<RoadTypes> = GameState::new(RoadTypes::EMPTY);
/// Bitset of road roadtypes (`_roadtypes_road`).
static ROADTYPES_ROAD: GameState<RoadTypes> = GameState::new(RoadTypes::EMPTY);
/// Bitset of tram roadtypes (`_roadtypes_tram`).
static ROADTYPES_TRAM: GameState<RoadTypes> = GameState::new(RoadTypes::EMPTY);

/// A field-sized load of one of the four masks, each its own static that C++ binds a
/// reference to and no borrow covers.
#[allow(unsafe_code, reason = "a field-sized load of a published global")]
fn load<T: Copy>(global: &GameState<T>) -> T {
    // SAFETY: The static is the whole place, no borrow covers it, and the game state is
    // serialized.
    unsafe { global.get().read() }
}

/// A field-sized store to one of the four masks.
#[allow(unsafe_code, reason = "a field-sized store to a published global")]
fn store<T>(global: &GameState<T>, value: T) {
    // SAFETY: As for `load`.
    unsafe { global.get().write(value) }
}

/// `_railtypes_hidden_mask`.
#[must_use]
pub fn railtypes_hidden_mask() -> RailTypes {
    load(&RAILTYPES_HIDDEN_MASK)
}

/// `_roadtypes_hidden_mask`.
#[must_use]
pub fn roadtypes_hidden_mask() -> RoadTypes {
    load(&ROADTYPES_HIDDEN_MASK)
}

/// `_roadtypes_road`.
pub(crate) fn roadtypes_road() -> RoadTypes {
    load(&ROADTYPES_ROAD)
}

/// `_roadtypes_tram`.
pub(crate) fn roadtypes_tram() -> RoadTypes {
    load(&ROADTYPES_TRAM)
}

/// `ResetRailTypes` and `ResetRoadTypes`: the default types and masks, in
/// place of the zeroed types a test starts with. A test then stores members through the accessors.
#[cfg(test)]
pub(crate) fn reset_types() {
    reset_rail_types();
    reset_road_types();
}

/// Store `mask` to `_roadtypes_road` for a test's fixture, returning the previous mask.
#[cfg(test)]
pub(crate) fn exchange_roadtypes_road(mask: RoadTypes) -> RoadTypes {
    let previous = load(&ROADTYPES_ROAD);
    store(&ROADTYPES_ROAD, mask);
    previous
}

/// Store `mask` to `_roadtypes_tram` for a test's fixture, returning the previous mask.
#[cfg(test)]
pub(crate) fn exchange_roadtypes_tram(mask: RoadTypes) -> RoadTypes {
    let previous = load(&ROADTYPES_TRAM);
    store(&ROADTYPES_TRAM, mask);
    previous
}

/// Store `mask` to `_railtypes_hidden_mask` for a test's fixture, returning the previous mask.
#[cfg(test)]
pub(crate) fn exchange_railtypes_hidden_mask(mask: RailTypes) -> RailTypes {
    let previous = load(&RAILTYPES_HIDDEN_MASK);
    store(&RAILTYPES_HIDDEN_MASK, mask);
    previous
}

/// Store `mask` to `_roadtypes_hidden_mask` for a test's fixture, returning the previous mask.
#[cfg(test)]
pub(crate) fn exchange_roadtypes_hidden_mask(mask: RoadTypes) -> RoadTypes {
    let previous = load(&ROADTYPES_HIDDEN_MASK);
    store(&ROADTYPES_HIDDEN_MASK, mask);
    previous
}

/// The registry state C++ does not read.
struct Registry {
    /// `_railtype_list`: the rail type labels of a saved game, in its order.
    railtype_list: Vec<LabelObject<RailTypeLabel>>,
    /// `_roadtype_list`: the road type labels of a saved game, in its order.
    roadtype_list: Vec<LabelObject<RoadTypeLabel>>,
}

static REGISTRY: GameState<Registry> = GameState::new(Registry {
    railtype_list: Vec::new(),
    roadtype_list: Vec::new(),
});

/// Run `f` on the registry state. `f` makes no service call, so no other borrow of the state
/// can begin while it runs.
#[allow(
    unsafe_code,
    reason = "the process-wide registry, borrowed for one closure that makes no call"
)]
fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    // SAFETY: No pointer into the state is published, and the borrow ends before any service
    // call.
    f(unsafe { &mut *REGISTRY.get() })
}

/// `&_roadtypes_road`, which C++ binds its reference to.
#[allow(unsafe_code, reason = "export; C++ binds a reference to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_mask() -> *mut u64 {
    ROADTYPES_ROAD.get().cast()
}

/// `&_roadtypes_tram`, which C++ binds its reference to.
#[allow(unsafe_code, reason = "export; C++ binds a reference to the global")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_tram_mask() -> *mut u64 {
    ROADTYPES_TRAM.get().cast()
}

/// `ResetRailTypes`: reset all rail type information to its default values.
pub(crate) fn reset_rail_types() {
    // `std::copy` of `_original_railtypes` to the front of `_railtypes`, then `std::fill` of
    // the rest with `RailTypeInfo{}`.
    let types = ORIGINAL_RAILTYPES
        .into_iter()
        .chain(std::iter::repeat(RailTypeInfo::DEFAULT));
    for (rt, rti) in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END).zip(types) {
        railtypes(rt).assign(rti);
    }

    store(&RAILTYPES_HIDDEN_MASK, RailTypes::EMPTY);
}

/// `CompareRailTypes`: compare railtypes based on their sorting order. True iff the first should
/// be sorted before the second.
fn compare_rail_types(first: RailType, second: RailType) -> bool {
    get_rail_type_info(first).sorting_order() < get_rail_type_info(second).sorting_order()
}

/// `InitRailTypes`: resolve sprites of custom rail types.
pub(crate) fn init_rail_types() {
    with_sorted(&SORTED_RAILTYPES, NativeVec::clear);
    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        let rti = railtypes(rt);

        resolve_rail_type_gui_sprites(rti);
        let hidden = rti.flags().test(RailTypeFlag::Hidden);
        store(
            &RAILTYPES_HIDDEN_MASK,
            railtypes_hidden_mask().set(rt, hidden),
        );

        if rti.label().base() == 0 {
            continue;
        }
        with_sorted(&SORTED_RAILTYPES, |list| list.push(rt));
    }
    with_sorted(&SORTED_RAILTYPES, |list| {
        std_sort::sort(list, |&first, &second| compare_rail_types(first, second));
    });
}

/// `AllocateRailType`: allocate a new rail type label.
pub(crate) fn allocate_rail_type(label: RailTypeLabel) -> RailType {
    // `std::ranges::find(_railtypes, 0, &RailTypeInfo::label)`.
    let mut it = RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END);
    let Some(rt) = it.find(|&rt| railtypes(rt).label().base() == 0) else {
        return RailType::INVALID_RAILTYPE;
    };
    let rti = railtypes(rt);

    /* Set up new rail type based on default rail. */
    let [rail, ..] = ORIGINAL_RAILTYPES;
    rti.assign(rail);
    rti.set_label(label);
    rti.alternate_labels_clear();

    /* Make us compatible with ourself. */
    rti.set_powered_railtypes(RailTypes::from_element(rt));
    rti.set_compatible_railtypes(RailTypes::from_element(rt));

    /* We also introduce ourself. */
    rti.set_introduces_railtypes(RailTypes::from_element(rt));

    /* Default sort order; order of allocation, but with some
     * offsets so it's easier for NewGRF to pick a spot without
     * changing the order of other (original) rail types.
     * The << is so you can place other railtypes in between the
     * other railtypes, the 7 is to be able to place something
     * before the first (default) rail type. */
    // The original computes `rt << 4 | 7` in `int` and stores it to a `uint8_t`; the
    // wrapping shift keeps the same low byte.
    rti.set_sorting_order(rt.to_underlying().wrapping_shl(4) | 7);

    rt
}

/// `GetRailTypeByLabel`: get the rail type for a given label.
pub(crate) fn get_rail_type_by_label(
    label: RailTypeLabel,
    allow_alternate_labels: bool,
) -> RailType {
    if label.base() == 0 {
        return RailType::INVALID_RAILTYPE;
    }
    let types = || RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END);
    let mut it = types().find(|&rt| railtypes(rt).label() == label);
    if it.is_none() && allow_alternate_labels {
        /* Test if any rail type defines the label as an alternate. */
        it = types().find(|&rt| railtypes(rt).alternate_labels_contains(label));
    }

    if let Some(rt) = it {
        return rt;
    }

    /* No matching label was found, so it is invalid */
    RailType::INVALID_RAILTYPE
}

/// `GetRailTypeTranslation`: translate a railtype from GRF-local to OpenTTD-global.
#[allow(
    unsafe_code,
    reason = "an element load of the file's live rail type list"
)]
pub(crate) fn get_rail_type_translation(railtype: u8, grffile: Option<GRFFileRef<'_>>) -> RailType {
    match grffile.map(GRFFileRef::railtype_list) {
        Some(list) if !list.is_empty() => {
            /* Railtype table present, but invalid index, return invalid type. */
            if usize::from(railtype) >= list.len() {
                return RailType::INVALID_RAILTYPE;
            }

            /* Look up railtype including alternate labels. */
            // SAFETY: `railtype` is below the list's size, and no call has run since it was read.
            let label = unsafe { list.at(usize::from(railtype)) };
            get_rail_type_by_label(label, true)
        }
        _ => {
            /* No railtype table present. Return railtype as-is (if valid), so it works for original railtypes. */
            if railtype >= RailType::RAILTYPE_END.to_underlying()
                || get_rail_type_info(RailType::from_underlying(railtype))
                    .label()
                    .base()
                    == 0
            {
                return RailType::INVALID_RAILTYPE;
            }

            RailType::from_underlying(railtype)
        }
    }
}

/// `GetReverseRailTypeTranslation`: perform a reverse railtype lookup to get the GRF internal
/// ID.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's `return idx` narrows the `int` to `uint8_t`"
)]
pub(crate) fn get_reverse_rail_type_translation(
    railtype: RailType,
    grffile: Option<GRFFileRef<'_>>,
) -> u8 {
    /* No rail type table present, return rail type as-is */
    let Some(list) = grffile.map(GRFFileRef::railtype_list) else {
        return railtype.to_underlying();
    };
    if list.is_empty() {
        return railtype.to_underlying();
    }

    /* Look for a matching rail type label in the table */
    let label = get_rail_type_info(railtype).label();

    let idx = list.find_index(label);
    if idx >= 0 {
        return idx as u8;
    }

    /* If not found, return as invalid */
    0xFF
}

/// `ConvertRailTypes`: test if any saved rail type labels are different to the currently
/// loaded rail types. Rail types stored in the map will be converted if necessary.
pub(crate) fn convert_rail_types(shared: &Shared, count: u32) {
    let mut railtype_conversion_map = Vec::new();
    let mut needs_conversion = false;

    let len = with_registry(|r| r.railtype_list.len());
    for index in 0..len {
        let it = with_registry(|r| r.railtype_list[index]);
        let mut rt = get_rail_type_by_label(it.label, true);
        if rt == RailType::INVALID_RAILTYPE {
            rt = RailType::RAILTYPE_RAIL;
        }

        railtype_conversion_map.push(rt);

        /* Conversion is needed if the rail type is in a different position than the list. */
        if it.label.base() != 0 && usize::from(rt.to_underlying()) != index {
            needs_conversion = true;
        }
    }

    if !needs_conversion {
        return;
    }

    // `railtype_conversion_map[...]` indexes a `std::vector` unchecked in the original; here a
    // tile type past the end of a short saved list ends the game instead.
    let w = World::new(shared);
    let convert = |t: TileIndex, rt: RailType| {
        w.set_rail_type(t, railtype_conversion_map[usize::from(rt.to_underlying())]);
    };
    for t in Map::iterate(count) {
        match w.kind(t) {
            TileType::MP_RAILWAY => convert(t, w.get_rail_type(t)),

            // Each guard's tile type has no other arm, so a failed guard reaches `_`, as the
            // original's `break` does.
            TileType::MP_ROAD if w.is_level_crossing(t) => convert(t, w.get_rail_type(t)),

            TileType::MP_STATION if w.has_station_rail(t) => convert(t, w.get_rail_type(t)),

            TileType::MP_TUNNELBRIDGE
                if w.asserted(move |m| {
                    crate::tunnelbridge_map::get_tunnel_bridge_transport_type(m, t)
                }) == TransportType::TRANSPORT_RAIL =>
            {
                convert(t, w.get_rail_type(t));
            }

            _ => {}
        }
    }
}

/// `SetCurrentRailTypeLabelList`: populate railtype label list with current values.
pub(crate) fn set_current_rail_type_label_list() {
    with_registry(|r| r.railtype_list.clear());

    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        let label = get_rail_type_info(rt).label();
        with_registry(|r| r.railtype_list.push(LabelObject { label, subtype: 0 }));
    }
}

/// `ClearRailTypeLabelList`.
pub(crate) fn clear_rail_type_label_list() {
    with_registry(|r| r.railtype_list.clear());
}

/// `ResetRoadTypes`: reset all road type information to its default values.
pub(crate) fn reset_road_types() {
    // `std::copy` of `_original_roadtypes` to the front of `_roadtypes`, then `std::fill` of
    // the rest with `RoadTypeInfo{}`.
    let types = ORIGINAL_ROADTYPES
        .into_iter()
        .chain(std::iter::repeat(RoadTypeInfo::DEFAULT));
    for (rt, rti) in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END).zip(types) {
        roadtypes(rt).assign(rti);
    }

    store(&ROADTYPES_HIDDEN_MASK, RoadTypes::EMPTY);
    store(
        &ROADTYPES_ROAD,
        RoadTypes::from_element(RoadType::ROADTYPE_ROAD),
    );
    store(
        &ROADTYPES_TRAM,
        RoadTypes::from_element(RoadType::ROADTYPE_TRAM),
    );
}

/// `CompareRoadTypes`: compare roadtypes based on their sorting order. True iff the first should
/// be sorted before the second.
fn compare_road_types(first: RoadType, second: RoadType) -> bool {
    if road_type_is_road(first) == road_type_is_road(second) {
        return get_road_type_info(first).sorting_order()
            < get_road_type_info(second).sorting_order();
    }
    !road_type_is_tram(first) && road_type_is_tram(second)
}

/// `InitRoadTypes`: resolve sprites of custom road types.
pub(crate) fn init_road_types() {
    with_sorted(&SORTED_ROADTYPES, NativeVec::clear);
    for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
        let rti = roadtypes(rt);

        resolve_road_type_gui_sprites(rti);
        let hidden = rti.flags().test(RoadTypeFlag::Hidden);
        store(
            &ROADTYPES_HIDDEN_MASK,
            roadtypes_hidden_mask().set(rt, hidden),
        );

        if rti.label().base() == 0 {
            continue;
        }
        with_sorted(&SORTED_ROADTYPES, |list| list.push(rt));
    }
    with_sorted(&SORTED_ROADTYPES, |list| {
        std_sort::sort(list, |&first, &second| compare_road_types(first, second));
    });
}

/// `AllocateRoadType`: allocate a new road type label.
pub(crate) fn allocate_road_type(label: RoadTypeLabel, rtt: RoadTramType) -> RoadType {
    // `std::ranges::find(_roadtypes, 0, &RoadTypeInfo::label)`.
    let mut it = RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END);
    let Some(rt) = it.find(|&rt| roadtypes(rt).label().base() == 0) else {
        return RoadType::INVALID_ROADTYPE;
    };
    let rti = roadtypes(rt);

    /* Set up new road type based on default tram or road. */
    let [road, tram] = ORIGINAL_ROADTYPES;
    rti.assign(if rtt == RoadTramType::RTT_TRAM {
        tram
    } else {
        road
    });
    rti.set_label(label);
    rti.alternate_labels_clear();
    rti.set_flags(RoadTypeFlags::EMPTY);
    rti.set_introduction_date(CalendarTime::INVALID_DATE);

    /* Make us compatible with ourself. */
    rti.set_powered_roadtypes(RoadTypes::from_element(rt));

    /* We also introduce ourself. */
    rti.set_introduces_roadtypes(RoadTypes::from_element(rt));

    /* Default sort order; order of allocation, but with some
     * offsets so it's easier for NewGRF to pick a spot without
     * changing the order of other (original) road types.
     * The << is so you can place other roadtypes in between the
     * other roadtypes, the 7 is to be able to place something
     * before the first (default) road type. */
    // `rt << 2 | 7` narrows to the `uint8_t` as `AllocateRailType`'s does.
    rti.set_sorting_order(rt.to_underlying().wrapping_shl(2) | 7);

    /* Set bitmap of road/tram types */
    store(
        &ROADTYPES_ROAD,
        roadtypes_road().set(rt, rtt == RoadTramType::RTT_ROAD),
    );
    store(
        &ROADTYPES_TRAM,
        roadtypes_tram().set(rt, rtt == RoadTramType::RTT_TRAM),
    );

    rt
}

/// `GetRoadTypeByLabel`: get the road type for a given label.
pub(crate) fn get_road_type_by_label(
    label: RoadTypeLabel,
    allow_alternate_labels: bool,
) -> RoadType {
    if label.base() == 0 {
        return RoadType::INVALID_ROADTYPE;
    }
    let types = || RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END);
    let mut it = types().find(|&rt| roadtypes(rt).label() == label);
    if it.is_none() && allow_alternate_labels {
        /* Test if any road type defines the label as an alternate. */
        it = types().find(|&rt| roadtypes(rt).alternate_labels_contains(label));
    }

    if let Some(rt) = it {
        return rt;
    }

    /* No matching label was found, so it is invalid */
    RoadType::INVALID_ROADTYPE
}

/// `GetRoadTypeTranslation`: translate a roadtype from GRF-local to OpenTTD-global.
#[allow(
    unsafe_code,
    reason = "an element load of the file's live road type list"
)]
pub(crate) fn get_road_type_translation(
    rtt: RoadTramType,
    tracktype: u8,
    grffile: Option<GRFFileRef<'_>>,
) -> RoadType {
    /* Because OpenTTD mixes RoadTypes and TramTypes into the same type,
     * the mapping of the original road- and tramtypes does not match the default GRF-local mapping.
     * So, this function cannot provide any similar behavior to GetCargoTranslation() and GetRailTypeTranslation()
     * when the GRF defines no translation table.
     * But since there is only one default road/tram-type, this makes little sense anyway.
     * So for GRF without translation table, we always return INVALID_ROADTYPE.
     */

    let Some(grffile) = grffile else {
        return RoadType::INVALID_ROADTYPE;
    };

    let list = if rtt == RoadTramType::RTT_TRAM {
        grffile.tramtype_list()
    } else {
        grffile.roadtype_list()
    };
    if usize::from(tracktype) >= list.len() {
        return RoadType::INVALID_ROADTYPE;
    }

    /* Look up roadtype including alternate labels. */
    // SAFETY: `tracktype` is below the list's size, and no call has run since it was read.
    let result = get_road_type_by_label(unsafe { list.at(usize::from(tracktype)) }, true);

    /* Check whether the result is actually the wanted road/tram-type */
    if result != RoadType::INVALID_ROADTYPE && get_road_tram_type(result) != rtt {
        return RoadType::INVALID_ROADTYPE;
    }

    result
}

/// `GetReverseRoadTypeTranslation`: perform a reverse roadtype lookup to get the GRF internal
/// ID.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's `return index` narrows the `int` to `uint8_t`"
)]
pub(crate) fn get_reverse_road_type_translation(
    roadtype: RoadType,
    grffile: Option<GRFFileRef<'_>>,
) -> u8 {
    /* No road type table present, return road type as-is */
    let Some(grffile) = grffile else {
        return roadtype.to_underlying();
    };

    let list = if road_type_is_road(roadtype) {
        grffile.roadtype_list()
    } else {
        grffile.tramtype_list()
    };
    if list.len() == 0 {
        return roadtype.to_underlying();
    }

    /* Look for a matching road type label in the table */
    let label = get_road_type_info(roadtype).label();

    let index = list.find_index(label);
    if index >= 0 {
        return index as u8;
    }

    /* If not found, return as invalid */
    0xFF
}

/// `ConvertRoadTypes`: test if any saved road type labels are different to the currently
/// loaded road types. Road types stored in the map will be converted if necessary.
pub(crate) fn convert_road_types(shared: &Shared, count: u32) {
    let mut roadtype_conversion_map = Vec::new();
    let mut needs_conversion = false;
    let len = with_registry(|r| r.roadtype_list.len());
    for index in 0..len {
        let it = with_registry(|r| r.roadtype_list[index]);
        let mut rt = get_road_type_by_label(it.label, true);
        if rt == RoadType::INVALID_ROADTYPE
            || u8::from(get_road_tram_type(rt).to_underlying()) != it.subtype
        {
            rt = if it.subtype != 0 {
                RoadType::ROADTYPE_TRAM
            } else {
                RoadType::ROADTYPE_ROAD
            };
        }

        roadtype_conversion_map.push(rt);

        /* Conversion is needed if the road type is in a different position than the list. */
        if it.label.base() != 0 && usize::from(rt.to_underlying()) != index {
            needs_conversion = true;
        }
    }
    if !needs_conversion {
        return;
    }

    // `roadtype_conversion_map[rt]` indexes a `std::vector` unchecked in the original; here a
    // tile type past the end of a short saved list ends the game instead.
    let w = World::new(shared);
    let convert = |t: TileIndex| {
        let rt = w.get_road_type_road(t);
        if rt != RoadType::INVALID_ROADTYPE {
            w.set_road_type_road(t, roadtype_conversion_map[usize::from(rt.to_underlying())]);
        }
        let rt = w.get_road_type_tram(t);
        if rt != RoadType::INVALID_ROADTYPE {
            w.set_road_type_tram(t, roadtype_conversion_map[usize::from(rt.to_underlying())]);
        }
    };
    for t in Map::iterate(count) {
        match w.kind(t) {
            TileType::MP_ROAD => convert(t),

            // Each guard's tile type has no other arm, so a failed guard reaches `_`, as the
            // original's `break` does.
            TileType::MP_STATION
                if w.asserted(move |m| crate::station_map::is_any_road_stop(m, t)) =>
            {
                convert(t);
            }

            TileType::MP_TUNNELBRIDGE
                if w.asserted(move |m| {
                    crate::tunnelbridge_map::get_tunnel_bridge_transport_type(m, t)
                }) == TransportType::TRANSPORT_ROAD =>
            {
                convert(t);
            }

            _ => {}
        }
    }
}

/// `SetCurrentRoadTypeLabelList`: populate road type label list with current values.
pub(crate) fn set_current_road_type_label_list() {
    with_registry(|r| r.roadtype_list.clear());
    for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
        let label = get_road_type_info(rt).label();
        let subtype = u8::from(get_road_tram_type(rt).to_underlying());
        with_registry(|r| r.roadtype_list.push(LabelObject { label, subtype }));
    }
}

/// `ClearRoadTypeLabelList`.
pub(crate) fn clear_road_type_label_list() {
    with_registry(|r| r.roadtype_list.clear());
}

/// `AfterLoadLabelMaps` (`labelmaps_sl.cpp`): perform rail type and road type conversion if
/// necessary.
pub(crate) fn after_load_label_maps(shared: &Shared, count: u32) {
    convert_rail_types(shared, count);
    convert_road_types(shared, count);

    set_current_rail_type_label_list();
    set_current_road_type_label_list();
}

/// `_railtype_list.reserve(RAILTYPE_END)`, of the `RAIL` chunk's `Load`.
pub(crate) fn reserve_rail_type_label_list() {
    with_registry(|r| {
        r.railtype_list
            .reserve(usize::from(RailType::RAILTYPE_END.to_underlying()));
    });
}

/// `_railtype_list.push_back(lo)`, of the `RAIL` chunk's `Load`.
pub(crate) fn push_rail_type_label(lo: LabelObject<RailTypeLabel>) {
    with_registry(|r| r.railtype_list.push(lo));
}

/// `_roadtype_list.reserve(ROADTYPE_END)`, of the `ROTT` chunk's `Load`.
pub(crate) fn reserve_road_type_label_list() {
    with_registry(|r| {
        r.roadtype_list
            .reserve(usize::from(RoadType::ROADTYPE_END.to_underlying()));
    });
}

/// `_roadtype_list.push_back(lo)`, of the `ROTT` chunk's `Load`.
pub(crate) fn push_road_type_label(lo: LabelObject<RoadTypeLabel>) {
    with_registry(|r| r.roadtype_list.push(lo));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newgrf_badge_type::BadgeID;

    const FIRST: u32 = 0x5150_0001;
    const LAST: u32 = 0x5150_0002;
    const MISSING: u32 = 0x5150_0003;
    /// The last type of each kind.
    const LAST_RAIL: RailType = RailType::from_underlying(63);
    const LAST_ROAD: RoadType = RoadType::from_underlying(62);

    /// Label every type but the last, and give the last an alternate label and a badge.
    fn label_all_but_the_last() {
        for rt in RailType::range(RailType::RAILTYPE_BEGIN, LAST_RAIL) {
            railtypes(rt).set_label(RailTypeLabel::from_base(1));
        }
        for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, LAST_ROAD) {
            roadtypes(rt).set_label(RoadTypeLabel::from_base(1));
        }
        railtypes(LAST_RAIL).alternate_labels_insert(RailTypeLabel::from_base(LAST));
        railtypes(LAST_RAIL).set_badges(vec![BadgeID::from_base(7)]);
        roadtypes(LAST_ROAD).alternate_labels_insert(RoadTypeLabel::from_base(LAST));
        roadtypes(LAST_ROAD).set_badges(vec![BadgeID::from_base(7)]);
    }

    /// `AllocateRailType` takes the first type with no label and makes it the default rail type
    /// with its own label, without the alternates and badges it held, powered on, compatible
    /// with and introducing itself alone, and gives it `rt << 4 | 7` narrowed to a byte; with
    /// every type labelled it allocates none.
    #[test]
    fn allocate_rail_type_replaces_the_first_unlabelled_type() {
        label_all_but_the_last();
        let label = RailTypeLabel::from_base(u32::from_be_bytes(*b"NEW1"));
        assert_eq!(allocate_rail_type(label), LAST_RAIL);
        let itself = RailTypes::from_base(1 << 63);
        let [rail, ..] = ORIGINAL_RAILTYPES;
        let expected = RailTypeInfo {
            label,
            powered_railtypes: itself,
            compatible_railtypes: itself,
            introduces_railtypes: itself,
            sorting_order: 0xF7,
            ..rail
        };
        assert_eq!(railtypes(LAST_RAIL).load(), expected);
        assert_eq!(allocate_rail_type(label), RailType::INVALID_RAILTYPE);
        assert_eq!(railtypes(LAST_RAIL).load(), expected);
    }

    /// `AllocateRoadType` makes the type the default tram type for a tram, with its own label,
    /// no alternates, badges, flags or introduction date, powered on and introducing itself
    /// alone, gives it `rt << 2 | 7` narrowed to a byte, and moves it from the road mask to the
    /// tram mask; with every type labelled it allocates none.
    #[test]
    fn allocate_road_type_replaces_the_first_unlabelled_type() {
        label_all_but_the_last();
        let label = RoadTypeLabel::from_base(u32::from_be_bytes(*b"NEW2"));
        let itself = RoadTypes::from_base(1 << 62);
        exchange_roadtypes_road(itself);
        assert_eq!(allocate_road_type(label, RoadTramType::RTT_TRAM), LAST_ROAD);
        assert_eq!(
            (roadtypes_road(), roadtypes_tram()),
            (RoadTypes::EMPTY, itself)
        );
        let [_, tram] = ORIGINAL_ROADTYPES;
        let expected = RoadTypeInfo {
            label,
            flags: RoadTypeFlags::EMPTY,
            introduction_date: CalendarTime::INVALID_DATE,
            powered_roadtypes: itself,
            introduces_roadtypes: itself,
            sorting_order: 0xFF,
            ..tram
        };
        assert_eq!(roadtypes(LAST_ROAD).load(), expected);
        let full = allocate_road_type(label, RoadTramType::RTT_ROAD);
        assert_eq!(full, RoadType::INVALID_ROADTYPE);
        assert_eq!(roadtypes(LAST_ROAD).load(), expected);
    }

    /// `GetRailTypeByLabel` and `GetRoadTypeByLabel` read each type's label in place,
    /// at every lookup: a label written between lookups is seen at the first and last type,
    /// an exact label wins over another type's alternate, an alternate is found only when
    /// allowed, and a missing label or label 0 is invalid. These are the observations of the
    /// retired native case `Engine type label services expose live canonical scalars`.
    #[test]
    fn get_type_by_label_reads_each_label_in_place_and_prefers_an_exact_label() {
        let rail = |label, alternate| {
            get_rail_type_by_label(RailTypeLabel::from_base(label), alternate).to_underlying()
        };
        let road = |label, alternate| {
            get_road_type_by_label(RoadTypeLabel::from_base(label), alternate).to_underlying()
        };
        let label_rail = |rt, label| railtypes(rt).set_label(RailTypeLabel::from_base(label));
        let label_road = |rt, label| roadtypes(rt).set_label(RoadTypeLabel::from_base(label));
        let (first_rail, first_road) = (RailType::RAILTYPE_RAIL, RoadType::ROADTYPE_ROAD);

        label_rail(first_rail, FIRST);
        label_rail(LAST_RAIL, LAST);
        label_road(first_road, FIRST);
        label_road(LAST_ROAD, LAST);
        let found = |get: &dyn Fn(u32, bool) -> u8| {
            [(FIRST, false), (LAST, false), (MISSING, true), (0, true)].map(|(l, a)| get(l, a))
        };
        assert_eq!(found(&rail), [0, 63, 255, 255]);
        assert_eq!(found(&road), [0, 62, 63, 63]);

        label_rail(first_rail, MISSING);
        label_road(first_road, MISSING);
        assert_eq!([rail(FIRST, false), rail(MISSING, false)], [255, 0]);
        assert_eq!([road(FIRST, false), road(MISSING, false)], [63, 0]);

        // The first type has the last one's label as an alternate, and others around it.
        for label in [LAST + 5, LAST, LAST - 5] {
            railtypes(first_rail).alternate_labels_insert(RailTypeLabel::from_base(label));
            roadtypes(first_road).alternate_labels_insert(RoadTypeLabel::from_base(label));
        }
        assert_eq!([rail(LAST, true), rail(FIRST, true)], [63, 255]);
        assert_eq!([road(LAST, true), road(FIRST, true)], [62, 63]);
        label_rail(LAST_RAIL, 0);
        label_road(LAST_ROAD, 0);
        assert_eq!([rail(LAST, false), rail(LAST, true)], [255, 0]);
        assert_eq!([road(LAST, false), road(LAST, true)], [63, 0]);
    }

    /// `GetReverseRailTypeTranslation` and `GetReverseRoadTypeTranslation` return the first
    /// index of the type's label cut to eight bits, so entry 256 answers 0, and 255 where the
    /// label is missing. Without a file or with an empty table they return the type, as
    /// `GetRailTypeTranslation` does; `GetRoadTypeTranslation` then has no type.
    #[test]
    fn a_reverse_translation_keeps_the_low_byte_of_its_index() {
        #[expect(unsafe_code, reason = "a handle over the test's own file")]
        fn file(len: usize, last: u32) -> GRFFileRef<'static> {
            let mut file = crate::newgrf::GRFFile::new();
            for index in 0..len {
                let label = if index + 1 == len { last } else { 0x4D49_5353 };
                file.railtype_list.push(RailTypeLabel::from_base(label));
                file.roadtype_list.push(RoadTypeLabel::from_base(label));
            }
            // SAFETY: The file is leaked.
            unsafe { GRFFileRef::of(&crate::test_tables::SHARED, crate::test_kit::leak(file)) }
        }
        let (rail, road) = (RailType::RAILTYPE_RAIL, RoadType::ROADTYPE_ROAD);
        railtypes(rail).set_label(RailTypeLabel::from_base(FIRST));
        roadtypes(road).set_label(RoadTypeLabel::from_base(FIRST));
        exchange_roadtypes_road(RoadTypes::from_element(road));
        let found = [
            None,
            Some(file(0, 0)),
            Some(file(257, FIRST)),
            Some(file(3, FIRST)),
            Some(file(3, LAST)),
        ]
        .map(|file| {
            (
                get_reverse_rail_type_translation(rail, file),
                get_reverse_road_type_translation(road, file),
                get_rail_type_translation(0, file).to_underlying(),
                get_road_type_translation(RoadTramType::RTT_ROAD, 0, file).to_underlying(),
            )
        });
        assert_eq!(
            found,
            [
                (0, 0, 0, 63),
                (0, 0, 0, 63),
                (0, 0, 255, 63),
                (2, 2, 255, 63),
                (255, 255, 255, 63)
            ]
        );
    }

    /// `InitRailTypes` and `InitRoadTypes` populate `_railtypes_hidden_mask`,
    /// `_roadtypes_hidden_mask`, and `_sorted_{rail,road}types` ordered by `sorting_order` (with
    /// all road types sorted ahead of all tram types).
    #[test]
    fn init_types_populates_hidden_masks_and_sorted_order() {
        reset_types();
        let r_low = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4LO")));
        let r_hidden = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4HI")));
        railtypes(r_low).set_sorting_order(1);
        railtypes(r_hidden).set_sorting_order(250);
        railtypes(r_hidden).set_flags(crate::rail::RailTypeFlags::from_element(
            RailTypeFlag::Hidden,
        ));
        init_rail_types();
        assert!(railtypes_hidden_mask().test(r_hidden));
        assert!(!railtypes_hidden_mask().test(r_low));
        let sorted_rails: Vec<RailType> = iterate_sorted_railtypes().collect();
        assert_eq!(sorted_rails.first(), Some(&r_low));
        assert_eq!(sorted_rails.last(), Some(&r_hidden));

        let d_late = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"D4LA")),
            RoadTramType::RTT_ROAD,
        );
        let d_hidden = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"D4HI")),
            RoadTramType::RTT_ROAD,
        );
        let t_early = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"T4EA")),
            RoadTramType::RTT_TRAM,
        );
        roadtypes(d_late).set_sorting_order(240);
        roadtypes(d_hidden).set_sorting_order(1);
        roadtypes(d_hidden).set_flags(RoadTypeFlags::from_element(RoadTypeFlag::Hidden));
        roadtypes(t_early).set_sorting_order(0);
        init_road_types();
        assert!(roadtypes_hidden_mask().test(d_hidden));
        assert!(!roadtypes_hidden_mask().test(d_late));
        assert!(!roadtypes_hidden_mask().test(t_early));
        let sorted_roads: Vec<RoadType> = iterate_sorted_roadtypes().collect();
        let pos = |rt| sorted_roads.iter().position(|&item| item == rt);
        // Roads sort by `sorting_order`, and every road precedes every tram regardless of order.
        let [Some(hi), Some(la), Some(ea), Some(tr)] = [
            pos(d_hidden),
            pos(d_late),
            pos(t_early),
            pos(RoadType::ROADTYPE_TRAM),
        ] else {
            panic!("expected all road/tram types in sorted order");
        };
        assert!(hi < la && la < ea && ea < tr);
    }

    /// Exhausting all 64 railtypes and 63 roadtypes saturates allocation cleanly, and
    /// `ResetRailTypes` / `ResetRoadTypes` clear all exhausted custom types (`X000`/`Y000`).
    #[test]
    fn reset_types_clears_exhausted_custom_types() {
        reset_types();
        let numbered_label = |prefix: u8, i: u8| {
            u32::from_be_bytes([prefix, b'0' + i / 100, b'0' + (i / 10) % 10, b'0' + i % 10])
        };
        let mut x000 = RailTypeLabel::from_base(0);
        for i in 0..64_u8 {
            let label = RailTypeLabel::from_base(numbered_label(b'X', i));
            if i == 0 {
                x000 = label;
            }
            let _ = allocate_rail_type(label);
        }
        assert_eq!(
            allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"FULL"))),
            RailType::INVALID_RAILTYPE
        );
        assert_ne!(
            get_rail_type_by_label(x000, false),
            RailType::INVALID_RAILTYPE
        );

        let mut y000 = RoadTypeLabel::from_base(0);
        for i in 0..63_u8 {
            let label = RoadTypeLabel::from_base(numbered_label(b'Y', i));
            if i == 0 {
                y000 = label;
            }
            let _ = allocate_road_type(label, RoadTramType::RTT_ROAD);
        }
        assert_eq!(
            allocate_road_type(
                RoadTypeLabel::from_base(u32::from_be_bytes(*b"FULL")),
                RoadTramType::RTT_ROAD,
            ),
            RoadType::INVALID_ROADTYPE
        );
        assert_ne!(
            get_road_type_by_label(y000, false),
            RoadType::INVALID_ROADTYPE
        );

        reset_rail_types();
        reset_road_types();
        assert_eq!(
            get_rail_type_by_label(x000, false),
            RailType::INVALID_RAILTYPE
        );
        assert_eq!(
            get_road_type_by_label(y000, false),
            RoadType::INVALID_ROADTYPE
        );
        assert_eq!(
            get_rail_type_by_label(RailTypeLabel::RAILTYPE_LABEL_RAIL, false),
            RailType::RAILTYPE_RAIL
        );
        assert_eq!(
            get_road_type_by_label(RoadTypeLabel::ROADTYPE_LABEL_ROAD, false),
            RoadType::ROADTYPE_ROAD
        );
    }

    /// `GetRailTypeTranslation`, `GetRoadTypeTranslation`, and reverse lookups return the first
    /// matching index on duplicate entries and reject road/tram subtype mismatches.
    #[test]
    #[expect(unsafe_code, reason = "a handle over the test's own stack GRFFile")]
    fn translations_prefer_first_match_and_enforce_road_tram_subtype() {
        reset_types();
        let r_a = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4AA")));
        let r_alt = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"A4AA")));
        let d_a = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"D4AA")),
            RoadTramType::RTT_ROAD,
        );
        let t_a = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"T4AA")),
            RoadTramType::RTT_TRAM,
        );

        let mut file = crate::newgrf::GRFFile::new();
        for label in [b"R4AA", b"R4AA", b"A4AA"] {
            file.railtype_list
                .push(RailTypeLabel::from_base(u32::from_be_bytes(*label)));
        }
        for label in [b"D4AA", b"D4AA", b"T4AA"] {
            file.roadtype_list
                .push(RoadTypeLabel::from_base(u32::from_be_bytes(*label)));
        }
        for label in [b"T4AA", b"D4AA"] {
            file.tramtype_list
                .push(RoadTypeLabel::from_base(u32::from_be_bytes(*label)));
        }
        // SAFETY: `file` is live for the test; `&test_tables::SHARED` is inert.
        let handle = Some(unsafe { GRFFileRef::of(&crate::test_tables::SHARED, &raw const file) });

        assert_eq!(get_reverse_rail_type_translation(r_a, handle), 0);
        assert_eq!(get_reverse_road_type_translation(d_a, handle), 0);
        assert_eq!(get_rail_type_translation(2, handle), r_alt);
        assert_eq!(
            get_road_type_translation(RoadTramType::RTT_ROAD, 2, handle),
            RoadType::INVALID_ROADTYPE
        );
        assert_eq!(
            get_road_type_translation(RoadTramType::RTT_TRAM, 1, handle),
            RoadType::INVALID_ROADTYPE
        );
        assert_eq!(
            get_road_type_translation(RoadTramType::RTT_TRAM, 0, handle),
            t_a
        );
    }
}
