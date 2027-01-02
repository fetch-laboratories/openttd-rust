/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `industrytype.h`: the industry and industry-tile specifications, their canonical storage
//! and the spec methods. Native readers view the records in place through the generated
//! declarations. Every access holds the game-state mutex; no reference into the storage
//! survives a native callback.
#![allow(unsafe_code)]
use crate::cargo_type::CargoType;
use crate::game_state::GameState;
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryGfx, IndustryType,
};
use crate::newgrf::{CargoLabelChoice, GRFFile, GRFFileRef};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::IndustryCallbackMasks;
use crate::newgrf_commons::StandardProps;
use crate::raw_field::{read_field, record_accessors};
use crate::services_assert::{native_check, shared};
use crate::settings_type::settings_game;
use crate::strings_type::StringID;
use crate::table::build_industry::{
    ORIGIN_INDUSTRY_SPECS, ORIGIN_INDUSTRY_TILE_SPECS, OriginIndustrySpec, OriginIndustryTileSpec,
};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::NonNull;

/// `NUM_LANDSCAPE`.
pub const NUM_LANDSCAPE: usize = crate::landscape_type::NUM_LANDSCAPE as usize;

/// A Rust-owned vector that native readers view in place as `RustVector<T>`. Native
/// tables also build borrowed views with zero capacity, which Rust only clones.
#[repr(C)]
pub struct NativeVec<T> {
    items: *mut T,
    count: usize,
    capacity: usize,
}
impl<T> NativeVec<T> {
    /// An empty vector.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: NonNull::dangling().as_ptr(),
            count: 0,
            capacity: 0,
        }
    }
    /// The elements of a `Vec`.
    #[must_use]
    pub fn from_vec(vec: Vec<T>) -> Self {
        let mut vec = std::mem::ManuallyDrop::new(vec);
        Self {
            items: vec.as_mut_ptr(),
            count: vec.len(),
            capacity: vec.capacity(),
        }
    }
    pub(crate) const fn as_mut_ptr(&self) -> *mut T {
        self.items
    }
    /// `data()` and `size()` of the vector at `this`, read by two field-sized loads with no
    /// reference to it, for readers of a vector shared with C++.
    ///
    /// # Safety
    /// `this` is a live vector.
    pub(crate) const unsafe fn raw_parts(this: *const Self) -> (*const T, usize) {
        // SAFETY: The caller's contract.
        unsafe { ((*this).items.cast_const(), (*this).count) }
    }
    /// `std::string::assign(items, count)`: replace the elements in the storage there is when they
    /// fit it, else in new storage of at least twice the old capacity.
    ///
    /// # Safety
    /// `this` is a live vector with no borrow, and `items` is readable for `count` elements and
    /// null only when there are none; it may lie inside the vector.
    #[expect(
        unsafe_code,
        reason = "copies a raw span that may alias the vector's own storage"
    )]
    pub(crate) unsafe fn assign(this: *mut Self, items: *const T, count: usize)
    where
        T: Copy,
    {
        // SAFETY: The caller's contract. A nonzero capacity marks owned storage of that many
        // elements; the copy into it may overlap, and one into new storage ends before the old
        // storage is freed.
        unsafe {
            let capacity = (*this).capacity;
            if count > capacity {
                let mut vec = Vec::with_capacity(count.max(capacity.saturating_mul(2)));
                std::ptr::copy_nonoverlapping(items, vec.as_mut_ptr(), count);
                vec.set_len(count);
                *this = Self::from_vec(vec);
                return;
            }
            if count != 0 {
                std::ptr::copy(items, (*this).items, count);
            }
            (*this).count = count;
        }
    }
    /// Replace the vector at `this`, whose elements are plain data of `size` bytes aligned to
    /// `align`, the layout of the element type of the vector's real owner, with `count` elements
    /// copied from `items`, allocated as that owner's `from_vec` would, so that its drop frees
    /// them. `this` may be any `NativeVec` view of the vector, as every element type shares the
    /// header.
    ///
    /// # Safety
    /// `this` is a live vector of such elements, which have no destructor, and `items` is
    /// readable for `count` of them; it may alias the vector.
    #[cfg(feature = "native-test-support")]
    pub(crate) unsafe fn assign_bytes(
        this: *mut Self,
        items: *const u8,
        count: usize,
        size: usize,
        align: usize,
    ) {
        let layout = |capacity: usize| {
            std::alloc::Layout::from_size_align(size * capacity, align).expect("an element layout")
        };
        let bytes = if count == 0 || size == 0 {
            std::ptr::without_provenance_mut::<u8>(align)
        } else {
            // SAFETY: A nonzero layout; `items` is readable for the copy, which ends before the
            // old storage is freed.
            unsafe {
                let bytes = std::alloc::alloc(layout(count));
                if bytes.is_null() {
                    std::alloc::handle_alloc_error(layout(count));
                }
                std::ptr::copy_nonoverlapping(items, bytes, size * count);
                bytes
            }
        };
        // SAFETY: The caller's contract; a nonzero capacity marks an allocation of `capacity`
        // elements of this layout.
        unsafe {
            if (*this).capacity != 0 && size != 0 {
                std::alloc::dealloc((*this).items.cast(), layout((*this).capacity));
            }
            (*this).items = bytes.cast();
            (*this).count = count;
            (*this).capacity = if size == 0 { 0 } else { count };
        }
    }
    pub(crate) fn resize(&mut self, count: usize, value: T)
    where
        T: Clone,
    {
        self.edit(|vec| vec.resize(count, value));
    }
    /// The elements.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        if self.count == 0 {
            &[]
        } else {
            // SAFETY: owned storage or a process-lifetime native table of `count` elements.
            unsafe { std::slice::from_raw_parts(self.items, self.count) }
        }
    }
    /// The number of elements.
    #[must_use]
    pub fn len(&self) -> usize {
        self.count
    }
    /// Whether there are no elements.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub(crate) fn into_vec(mut self) -> Vec<T> {
        let vec = if self.capacity == 0 {
            Vec::new()
        } else {
            // SAFETY: nonzero capacity marks an allocation from `from_vec`.
            unsafe { Vec::from_raw_parts(self.items, self.count, self.capacity) }
        };
        self.capacity = 0;
        self.count = 0;
        vec
    }
    // The canonical owner is empty while editing; unwind drops the detached vector.
    // Callers finish edits before callbacks can observe native aliases.
    pub(crate) fn edit<R>(&mut self, edit: impl FnOnce(&mut Vec<T>) -> R) -> R {
        let mut vec = std::mem::take(self).into_vec();
        let result = edit(&mut vec);
        *self = Self::from_vec(vec);
        result
    }
    /// Remove and return the last element, or `None` if the vector is empty.
    pub fn pop(&mut self) -> Option<T> {
        self.edit(Vec::pop)
    }
    pub(crate) fn insert(&mut self, index: usize, value: T) {
        self.edit(|vec| vec.insert(index, value));
    }
    pub(crate) fn resize_with(&mut self, size: usize, make: impl FnMut() -> T) {
        self.edit(|vec| vec.resize_with(size, make));
    }
    /// Add an element at the end.
    pub fn push(&mut self, value: T) {
        self.edit(|vec| vec.push(value));
    }
    /// `std::vector::reserve(capacity)`: room for `capacity` elements in all.
    pub(crate) fn reserve(&mut self, capacity: usize) {
        self.edit(|vec| vec.reserve(capacity.saturating_sub(vec.len())));
    }
    /// `std::vector::clear()`, which keeps the storage.
    pub(crate) fn clear(&mut self) {
        self.edit(Vec::clear);
    }
    /// `std::vector::shrink_to_fit()`.
    pub(crate) fn shrink_to_fit(&mut self) {
        self.edit(Vec::shrink_to_fit);
    }
}
impl<T> std::ops::Deref for NativeVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}
impl<T> std::ops::DerefMut for NativeVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: mutable access is only used for Rust-owned vectors; one that C++ made empty has
        // a null pointer, which this takes.
        unsafe { crate::services::ffi_slice_mut(self.items, self.count) }
    }
}
impl<'a, T> IntoIterator for &'a NativeVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T> IntoIterator for &'a mut NativeVec<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl NativeVec<u32> {
    pub(crate) fn badge_view(&self) -> crate::newgrf_specs::BadgeSpan {
        crate::newgrf_specs::BadgeSpan {
            data: self.items,
            len: self.count,
        }
    }
}
impl NativeVec<crate::newgrf_badge_type::BadgeID> {
    pub(crate) fn badge_view(&self) -> crate::newgrf_specs::BadgeSpan {
        crate::newgrf_specs::BadgeSpan {
            data: self.items.cast(),
            len: self.count,
        }
    }
}
impl<T: std::fmt::Debug> std::fmt::Debug for NativeVec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.as_slice()).finish()
    }
}
impl<T: PartialEq> PartialEq for NativeVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl<T> Default for NativeVec<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T> Drop for NativeVec<T> {
    fn drop(&mut self) {
        if self.capacity != 0 {
            // SAFETY: nonzero capacity marks an allocation from `from_vec`.
            drop(unsafe { Vec::from_raw_parts(self.items, self.count, self.capacity) });
        }
    }
}
impl<T: Clone> Clone for NativeVec<T> {
    fn clone(&self) -> Self {
        Self::from_vec(self.as_slice().to_vec())
    }
    fn clone_from(&mut self, source: &Self) {
        self.edit(|vec| {
            vec.truncate(source.len());
            let existing = vec.len();
            vec.clone_from_slice(&source.as_slice()[..existing]);
            vec.extend_from_slice(&source.as_slice()[existing..]);
        });
    }
}

/// A `std::span<const T>` or `std::span<T>` viewed in place: its data pointer, then its length. A
/// span has no named members; an ABI probe (`tools/migration/windows-abi/sprite.inc`) checks this
/// word order on every target. Copying a span copies the view, never the elements.
#[repr(C)]
#[derive(Debug)]
pub struct NativeSpan<T> {
    /// `data()`.
    pub data: *const T,
    /// `size()`.
    pub len: usize,
}
impl<T> Clone for NativeSpan<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for NativeSpan<T> {}
impl<T> NativeSpan<T> {
    /// `std::span<const T>{}`: no elements.
    pub const EMPTY: Self = Self {
        data: std::ptr::null(),
        len: 0,
    };

    /// `std::span<const T>{items}` over a constant table.
    pub(crate) const fn of(items: &'static [T]) -> Self {
        Self {
            data: items.as_ptr(),
            len: items.len(),
        }
    }

    /// `std::span<T>{data, len}`, whose elements [`Self::as_mut_ptr`] writes.
    pub(crate) const fn of_mut(data: *mut T, len: usize) -> Self {
        Self { data, len }
    }

    /// `data()` of a span made by [`Self::of_mut`].
    pub(crate) const fn as_mut_ptr(&self) -> *mut T {
        self.data.cast_mut()
    }

    /// The elements the span views.
    ///
    /// # Safety
    /// The span views `len` live elements, such as a constant native table, for the borrow.
    #[expect(unsafe_code, reason = "views the native span's elements")]
    pub unsafe fn as_slice<'a>(&self) -> &'a [T] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: The caller's contract.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}

/// `IndustryTileLayoutTile`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LayoutTile {
    pub ti: crate::map_type::TileIndexDiffC,
    pub gfx: u16,
}
pub type Layout = NativeVec<LayoutTile>;

/// `SubstituteGRFFileProps`, viewed in place: its `StandardGRFFileProps` base, then the
/// substitute and override ids.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SubstituteProps {
    /// The `StandardGRFFileProps` base.
    pub props: StandardProps,
    pub subst_id: u16,
    pub override_id: u16,
}
impl SubstituteProps {
    /// `SubstituteGRFFileProps(subst_id)`.
    pub const fn new(subst_id: u16) -> Self {
        Self {
            props: StandardProps::DEFAULT,
            subst_id,
            override_id: subst_id,
        }
    }
}
impl std::ops::Deref for SubstituteProps {
    type Target = StandardProps;
    fn deref(&self) -> &StandardProps {
        &self.props
    }
}
impl std::ops::DerefMut for SubstituteProps {
    fn deref_mut(&mut self) -> &mut StandardProps {
        &mut self.props
    }
}
/// `AnimationInfo<IndustryAnimationTriggers>`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AnimationInfo {
    pub frames: u8,
    pub status: u8,
    pub speed: u8,
    pub triggers: u8,
}

crate::abi::shared_records! {
    fn abi_record;
    /// `IndustrySpec`; `layouts` indices are those saved in `Industry::selected_layout`.
    #[derive(Clone)]
    "IndustrySpec" ["industry_spec"] => pub struct IndustrySpec {
        /// List of possible tile layouts for the industry
        pub layouts: NativeVec<Layout> => "RustVector<RustVector<IndustryTileLayoutTile>>",
        /// Base construction cost multiplier.
        pub cost_multiplier: u8,
        /// Base removal cost multiplier.
        pub removal_cost_multiplier: u32,
        /// Chance prospecting succeeds
        pub prospecting_chance: u32,
        /// Industries this industry cannot be close to
        pub conflicting: [u8; 3] => "IndustryType[3]",
        /// Index to a procedure to check for conflicting circumstances
        pub check_proc: u8,
        pub produced_cargo: [u8; INDUSTRY_NUM_OUTPUTS] => "std::array<CargoType, INDUSTRY_NUM_OUTPUTS>",
        pub production_rate: [u8; INDUSTRY_NUM_OUTPUTS],
        /// minimum amount of cargo transported to the stations.
        /// If the waiting cargo is less than this number, no cargo is moved to it.
        pub minimal_cargo: u8,
        /// 16 accepted cargoes.
        pub accepts_cargo: [u8; INDUSTRY_NUM_INPUTS] => "std::array<CargoType, INDUSTRY_NUM_INPUTS>",
        /// Input cargo multipliers (multiply amount of incoming cargo for the produced cargoes)
        pub input_cargo_multiplier: [[u16; INDUSTRY_NUM_OUTPUTS]; INDUSTRY_NUM_INPUTS],
        /// This is also known as Industry production flag, in newgrf specs
        pub life_type: u8 => "IndustryLifeTypes",
        /// Bitmask, giving landscape enums as bit position
        pub climate_availability: u8 => "LandscapeTypes",
        /// How this industry will behave, and how others entities can use it
        pub behaviour: u32 => "IndustryBehaviours",
        /// colour used for the small map
        pub map_colour: u8 => "PixelColour",
        /// Displayed name of the industry
        pub name: u32 => "StringID",
        /// Message appearing when the industry is built
        pub new_industry_text: u32 => "StringID",
        /// Message appearing when the industry closes
        pub closure_text: u32 => "StringID",
        /// Message appearing when the industry's production is increasing
        pub production_up_text: u32 => "StringID",
        /// Message appearing when the industry's production is decreasing
        pub production_down_text: u32 => "StringID",
        /// Default name for nearby station
        pub station_name: u32 => "StringID",
        /// Probability of appearance in game
        pub appear_ingame: [u8; NUM_LANDSCAPE],
        /// Probability of appearance during map creation
        pub appear_creation: [u8; NUM_LANDSCAPE],
        /// Bitmask of industry callbacks that have to be called
        pub callback_mask: u16 => "IndustryCallbackMasks",
        /// entity still available (by default true).newgrf can disable it, though
        pub enabled: bool,
        /// properties related to the grf file
        pub grf_prop: SubstituteProps => "SubstituteGRFFileProps",
        /// Random sounds;
        pub random_sounds: NativeVec<u8> => "RustVector<uint8_t>",
        pub badges: NativeVec<u32> => "RustVector<BadgeID>",
        /// Cargo labels of produced cargo for default industries.
        pub produced_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_OUTPUTS] => "OpenTTDNewGRFCargoLabel[INDUSTRY_ORIGINAL_NUM_OUTPUTS]",
        /// Cargo labels of accepted cargo for default industries.
        pub accepts_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_INPUTS] => "OpenTTDNewGRFCargoLabel[INDUSTRY_ORIGINAL_NUM_INPUTS]",
    }
    /// `IndustryTileSpec`: defines the data structure of each individual tile of an industry.
    /// A tile can at most accept 3 types of cargo, even if an industry as a whole can accept
    /// more types.
    #[derive(Clone)]
    "IndustryTileSpec" ["industry_spec"] => pub struct IndustryTileSpec {
        /// Cargo accepted by this tile
        pub accepts_cargo: [u8; INDUSTRY_NUM_INPUTS] => "std::array<CargoType, INDUSTRY_NUM_INPUTS>",
        /// Level of acceptance per cargo type (signed, may be negative!)
        pub acceptance: [i8; INDUSTRY_NUM_INPUTS] => "std::array<int8_t, INDUSTRY_NUM_INPUTS>",
        /// slope pattern on which this tile cannot be built
        pub slopes_refused: u8 => "Slope",
        /// Animation frame to start when goods are produced
        pub anim_production: u8,
        /// Next frame in an animation
        pub anim_next: u8,
        /// When true, the tile has to be drawn using the animation
        /// state instead of the construction stage
        pub anim_state: bool,
        /// Bitmask of industry tile callbacks that have to be called
        pub callback_mask: u8 => "IndustryTileCallbackMasks",
        /// Information about the animation (is it looping, how many loops etc)
        pub animation: AnimationInfo => "AnimationInfo<IndustryAnimationTriggers>",
        /// Bitmask of extra flags used by the tile
        pub special_flags: u8 => "IndustryTileSpecialFlags",
        /// entity still available (by default true).newgrf can disable it, though
        pub enabled: bool,
        /// properties related to the grf file
        pub grf_prop: SubstituteProps => "SubstituteGRFFileProps",
        pub badges: NativeVec<u32> => "RustVector<BadgeID>",
        /// Cargo labels of accepted cargo for default industry tiles.
        pub accepts_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_INPUTS] => "OpenTTDNewGRFCargoLabel[INDUSTRY_ORIGINAL_NUM_INPUTS]",
    }
}

/// The default label of a value-initialized `std::variant<CargoLabel, MixedCargoType>`.
const NO_LABEL: CargoLabelChoice = CargoLabelChoice {
    value: 0,
    mixed: false,
};
/// `IndustrySpec{}`.
pub const EMPTY_INDUSTRY: IndustrySpec = IndustrySpec {
    layouts: NativeVec::new(),
    cost_multiplier: 0,
    removal_cost_multiplier: 0,
    prospecting_chance: 0,
    conflicting: [0; 3],
    check_proc: 0,
    produced_cargo: [0; INDUSTRY_NUM_OUTPUTS],
    production_rate: [0; INDUSTRY_NUM_OUTPUTS],
    minimal_cargo: 0,
    accepts_cargo: [0; INDUSTRY_NUM_INPUTS],
    input_cargo_multiplier: [[0; INDUSTRY_NUM_OUTPUTS]; INDUSTRY_NUM_INPUTS],
    life_type: 0,
    climate_availability: 0,
    behaviour: 0,
    map_colour: 0,
    name: 0,
    new_industry_text: 0,
    closure_text: 0,
    production_up_text: 0,
    production_down_text: 0,
    station_name: 0,
    appear_ingame: [0; NUM_LANDSCAPE],
    appear_creation: [0; NUM_LANDSCAPE],
    callback_mask: 0,
    enabled: false,
    grf_prop: SubstituteProps::new(0),
    random_sounds: NativeVec::new(),
    badges: NativeVec::new(),
    produced_cargo_label: [NO_LABEL; INDUSTRY_ORIGINAL_NUM_OUTPUTS],
    accepts_cargo_label: [NO_LABEL; INDUSTRY_ORIGINAL_NUM_INPUTS],
};
/// `IndustryTileSpec{}`; `AnimationInfo` defaults its speed to 2.
pub const EMPTY_TILE: IndustryTileSpec = IndustryTileSpec {
    accepts_cargo: [0; INDUSTRY_NUM_INPUTS],
    acceptance: [0; INDUSTRY_NUM_INPUTS],
    slopes_refused: 0,
    anim_production: 0,
    anim_next: 0,
    anim_state: false,
    callback_mask: 0,
    animation: AnimationInfo {
        frames: 0,
        status: AnimationStatus::NoAnimation.to_underlying(),
        speed: 2,
        triggers: 0,
    },
    special_flags: 0,
    enabled: false,
    grf_prop: SubstituteProps::new(0),
    badges: NativeVec::new(),
    accepts_cargo_label: [NO_LABEL; INDUSTRY_ORIGINAL_NUM_INPUTS],
};

/// `_industry_specs`.
static SPECS: GameState<[IndustrySpec; IndustryType::NUM_INDUSTRYTYPES.base() as usize]> =
    GameState::new([EMPTY_INDUSTRY; IndustryType::NUM_INDUSTRYTYPES.base() as usize]);
/// `_industry_tile_specs`.
static TILES: GameState<[IndustryTileSpec; IndustryGfx::NUM_INDUSTRYTILES.base() as usize]> =
    GameState::new([EMPTY_TILE; IndustryGfx::NUM_INDUSTRYTILES.base() as usize]);

/// `GRFFile::industryspec` and `GRFFile::indtspec`, keyed by file. Boxes keep the
/// string-mapping addresses stable until publication.
#[derive(Default)]
pub(crate) struct FileSpecs {
    pub(crate) industries: Vec<Option<Box<IndustrySpec>>>,
    pub(crate) tiles: Vec<Option<Box<IndustryTileSpec>>>,
}
static FILES: GameState<BTreeMap<usize, FileSpecs>> = GameState::new(BTreeMap::new());

fn spec_index<T>(base: *mut T, id: u16, count: u16) -> *mut T {
    native_check!(id < count);
    // With native assertions disabled, the original accessor adds no bounds rejection.
    base.wrapping_add(usize::from(id))
}
/// `GetIndustrySpec`: accessor for array `_industry_specs`, including its native assertion
/// policy.
pub(crate) fn get_industry_spec(thistype: IndustryType) -> *mut IndustrySpec {
    spec_index(
        SPECS.get().cast(),
        u16::from(thistype.base()),
        u16::from(IndustryType::NUM_INDUSTRYTYPES.base()),
    )
}

/// An `IndustrySpec *` of `GetIndustrySpec`, for the windows.
///
/// It is an element of the static array, which lives for the process. What a
/// member holds is read again at each call.
#[derive(Clone, Copy, Debug)]
pub struct IndustrySpecRef(*mut IndustrySpec);

impl IndustrySpecRef {
    record_accessors! {
        self => self.0;
        /// 16 accepted cargoes.
        @private get accepts_cargo: [u8; INDUSTRY_NUM_INPUTS];
        /// 16 produced cargoes.
        @private get produced_cargo: [u8; INDUSTRY_NUM_OUTPUTS];
        /// Base construction cost multiplier.
        @private get cost_multiplier: u8;
        /// Base removal cost multiplier.
        get removal_cost_multiplier: u32;
        /// How this industry will behave, and how others entities can use it
        @public get behaviour: IndustryBehaviours as base;
        /// Bitmask of industry callbacks that have to be called
        @public get callback_mask: IndustryCallbackMasks as base;
        /// entity still available (by default true).newgrf can disable it, though
        @public get enabled: bool;
        /// This is also known as Industry production flag, in newgrf specs
        get life_type: IndustryLifeTypes as base;
        /// colour used for the small map
        @public get map_colour: u8;
        /// Displayed name of the industry
        @public get name: StringID as base;
        /// Production rate of each cargo.
        @public get production_rate: [u8; INDUSTRY_NUM_OUTPUTS];
        /// Default station name for stations near this industry.
        get station_name: StringID as base;
    }

    /// `badges`.
    #[must_use]
    #[expect(unsafe_code, reason = "borrows a live spec's list for a view")]
    pub fn badges(self) -> crate::newgrf_specs::BadgeSpan {
        // SAFETY: A live spec, whose list only the loading of files changes.
        unsafe { &(*self.0).badges }.badge_view()
    }

    /// `layouts.size()`.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "a borrow of a live spec that ends with the call"
    )]
    pub fn layout_count(self) -> usize {
        // SAFETY: As `badges`; the borrow ends here.
        unsafe { (*self.0).layouts.len() }
    }

    /// `grf_prop.HasGrfFile()`.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "a borrow of a live spec that ends with the call"
    )]
    pub fn has_grf_file(self) -> bool {
        // SAFETY: As `badges`; the borrow ends here.
        unsafe { (*self.0).grf_prop.has_grf_file() }
    }

    /// `grf_prop.grfid`.
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    pub(crate) fn grfid(self) -> u32 {
        read_field!(self.0, grf_prop.props.grfid)
    }

    /// `*grf_prop.grffile`, for a spec with a callback, which only a file sets.
    #[expect(
        unsafe_code,
        reason = "a field-sized load of a live spec, and its live file"
    )]
    pub(crate) fn grffile(self) -> GRFFileRef<'static> {
        let grffile = read_field!(self.0, grf_prop.props.grffile);
        // SAFETY: A spec's file is live until the loader's next reset.
        unsafe { GRFFileRef::of(shared(), grffile.cast()) }
    }

    /// `GetIndustrySpec(thistype)`: accessor for array `_industry_specs`.
    #[must_use]
    pub fn get(thistype: IndustryType) -> Self {
        Self(get_industry_spec(thistype))
    }

    /// `accepts_cargo`, as cargo types.
    #[must_use]
    pub fn accepted_cargoes(self) -> [CargoType; INDUSTRY_NUM_INPUTS] {
        self.accepts_cargo().map(CargoType::from_base)
    }

    /// `produced_cargo`, as cargo types.
    #[must_use]
    pub fn produced_cargoes(self) -> [CargoType; INDUSTRY_NUM_OUTPUTS] {
        self.produced_cargo().map(CargoType::from_base)
    }

    /// `IsRawIndustry()`: is an industry with the spec a raw industry?
    #[must_use]
    pub fn is_raw_industry(self) -> bool {
        crate::industry::is_raw_industry(self.life_type())
    }

    /// `UsesOriginalEconomy()`: determines whether this industrytype uses standard/newgrf
    /// production changes.
    #[must_use]
    pub fn uses_original_economy(self) -> bool {
        let economy_type = settings_game().economy.r#type.get();
        crate::industry::uses_original_economy(self.callback_mask(), economy_type)
    }

    /// `GetConstructionCost()`: get the cost for constructing this industry.
    #[must_use]
    pub fn get_construction_cost(self) -> i64 {
        crate::industry::get_construction_cost(
            self.cost_multiplier(),
            self.life_type(),
            settings_game().construction.raw_industry_construction.get(),
        )
    }
}

/// `GetIndustryTileSpec`: accessor for array `_industry_tile_specs`, including its native
/// assertion policy.
pub(crate) fn get_industry_tile_spec(gfx: IndustryGfx) -> *mut IndustryTileSpec {
    spec_index(
        TILES.get().cast(),
        gfx.base(),
        IndustryGfx::NUM_INDUSTRYTILES.base(),
    )
}
/// `GetTranslatedIndustryTileID`: do industry gfx ID translation for `NewGRFs`. Returns the
/// tile's override gfx where it has one, otherwise the gfx itself.
#[expect(unsafe_code, reason = "one field-sized load of a spec")]
pub(crate) fn get_translated_industry_tile_id(gfx: IndustryGfx) -> IndustryGfx {
    /* the 0xFF should be GFX_WATERTILE_SPECIALCHECK but for reasons of include mess,
     * we'll simplify the writing.
     * Basically, the first test is required since the GFX_WATERTILE_SPECIALCHECK value
     * will never be assigned as a tile index and is only required in order to do some
     * tests while building the industry (as in WATER REQUIRED */
    if gfx == IndustryGfx::from_base(0xFF) {
        return gfx;
    }
    native_check!(gfx < IndustryGfx::NUM_INDUSTRYTILES);
    let it = get_industry_tile_spec(gfx);
    // SAFETY: `it` is a slot of the static array; one field-sized load.
    let override_id = IndustryGfx::from_base(unsafe { (*it).grf_prop.override_id });
    if override_id == IndustryGfx::INVALID_INDUSTRYTILE {
        gfx
    } else {
        override_id
    }
}
/// Give every tile spec `INVALID_INDUSTRYTILE` as its override, as `ResetIndustries` leaves
/// them, for a test that reads a tile's gfx: the test
/// process's specs start zeroed, and no test sets an override.
#[cfg(test)]
pub(crate) fn clear_test_overrides() {
    for gfx in 0..IndustryGfx::NUM_INDUSTRYTILES.base() {
        // SAFETY: Slots of the static array, which the process's one test reaches.
        unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .grf_prop
                .override_id = IndustryGfx::INVALID_INDUSTRYTILE.base();
        };
    }
}
/// `IndustrySpec::behaviour`, as its `IndustryBehaviours` wrapper.
pub(crate) fn behaviour(spec: *const IndustrySpec) -> IndustryBehaviours {
    // SAFETY: Callers pass a spec from `GetIndustrySpec`, live for the process.
    IndustryBehaviours(unsafe { (*spec).behaviour })
}
/// `IndustrySpec::callback_mask`, as its `IndustryCallbackMasks` wrapper.
pub(crate) fn callback_mask(
    spec: *const IndustrySpec,
) -> crate::newgrf_callbacks::IndustryCallbackMasks {
    // SAFETY: Callers pass a spec from `GetIndustrySpec`, live for the process.
    crate::newgrf_callbacks::IndustryCallbackMasks::from_base(unsafe { (*spec).callback_mask })
}
/// The per-file specs of `file`, created empty on first use.
///
/// # Safety
/// The returned borrow ends before any call that can reach this storage again.
pub(crate) unsafe fn file_specs<'a>(file: *const GRFFile) -> &'a mut FileSpecs {
    unsafe { (*FILES.get()).entry(file as usize).or_default() }
}
/// Drop the per-file specs of `file`, as clearing `industryspec` and `indtspec` does.
pub(crate) fn clear_file(file: *const GRFFile) {
    // SAFETY: serialized storage; no borrow is live.
    unsafe {
        (*FILES.get()).remove(&(file as usize));
    }
}

/// `ResetIndustries`: copy the original tables and clear the `NewGRF` slots. Every
/// `GRFFile` is destroyed with the same reset, so its specs go too.
pub(crate) fn reset(climate: crate::landscape_type::LandscapeType) {
    // SAFETY: Serialized storage; nothing below reaches it again before the borrow ends.
    let specs = unsafe { &mut *SPECS.get() };
    for (id, spec) in specs.iter_mut().enumerate() {
        *spec = ORIGIN_INDUSTRY_SPECS
            .get(id)
            .map_or(EMPTY_INDUSTRY, OriginIndustrySpec::spec);
    }
    // Enable only the current climate industries
    for spec in &mut specs[..usize::from(IndustryType::NEW_INDUSTRYOFFSET.base())] {
        spec.enabled = crate::landscape_type::LandscapeTypes::from_base(spec.climate_availability)
            .test(climate);
    }
    // SAFETY: As above.
    let tiles = unsafe { &mut *TILES.get() };
    for (gfx, spec) in tiles.iter_mut().enumerate() {
        *spec = ORIGIN_INDUSTRY_TILE_SPECS
            .get(gfx)
            .map_or(EMPTY_TILE, OriginIndustryTileSpec::spec);
    }
    // Every `GRFFile`, and with it its override managers' file specs, is reset here.
    // SAFETY: As above.
    unsafe { (*FILES.get()).clear() };
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_specs() -> *mut IndustrySpec {
    get_industry_spec(IndustryType::from_base(0))
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_tile_specs() -> *mut IndustryTileSpec {
    get_industry_tile_spec(IndustryGfx::from_base(0))
}
/// [`add_badge_to_specs`], for the industry definitions console, which reads whether a file
/// still stages specs (#635).
///
/// # Safety
/// Serialized by the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_file_badge_abi(
    file: *const c_void,
    tiles: bool,
    badge: u32,
) -> u8 {
    u8::from(unsafe { add_badge_to_specs(file.cast(), tiles, BadgeID::from_base(badge)) })
}
/// `AddBadgeToSpecs` over the file's industry or industry-tile specs; whether any exists.
///
/// # Safety
/// Serialized by the game-state mutex.
pub(crate) unsafe fn add_badge_to_specs(file: *const GRFFile, tiles: bool, badge: BadgeID) -> bool {
    let Some(specs) = (unsafe { (*FILES.get()).get_mut(&(file as usize)) }) else {
        return false;
    };
    let mut any = false;
    if tiles {
        for spec in specs.tiles.iter_mut().flatten() {
            spec.badges.push(badge.base());
            any = true;
        }
    } else {
        for spec in specs.industries.iter_mut().flatten() {
            spec.badges.push(badge.base());
            any = true;
        }
    }
    any
}

crate::abi::layouts! {
    fn abi_layout;
    "IndustryTileLayoutTile" ["industry_spec"] => LayoutTile { ti, gfx };
    "RustVector<uint8_t>" ["industry_spec"] => NativeVec<u8> { items, count, capacity };
    // The `StandardGRFFileProps` base starts at its first member; its own layout is pinned
    // under `StandardGRFFileProps`.
    "SubstituteGRFFileProps" ["industry_spec"] => SubstituteProps { props => local_id, subst_id, override_id };
    "AnimationInfo<IndustryAnimationTriggers>" ["industry_spec"] => AnimationInfo { frames, status, speed, triggers };
}

#[cfg(test)]
mod tests {
    #[test]
    fn spec_indices_follow_native_assertion_policy() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let mut values = [0_u8; 2];
        let base = values.as_mut_ptr();
        assert_eq!(super::spec_index(base, 1, 2), base.wrapping_add(1));
        assert_eq!(crate::services_assert::failure_count(), 0);
        // A returning native handler models WITH_ASSERT off; do not dereference the invalid pointer.
        assert_eq!(super::spec_index(base, 2, 2), base.wrapping_add(2));
        assert_eq!(crate::services_assert::failure_count(), 1);
        assert_eq!(
            super::spec_index(base, u16::MAX, 2),
            base.wrapping_add(usize::from(u16::MAX))
        );
    }
}

/// Native `industrytype.h::IndustryLifeType`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryLifeType(u8);

impl IndustryLifeType {
    /// Like mines
    pub const Extractive: Self = Self(0);
    /// Like forests
    pub const Organic: Self = Self(1);
    /// Like factories
    pub const Processing: Self = Self(2);
}

/// Native `IndustryLifeTypes`; elements are `IndustryLifeType` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryLifeTypes(u8);
crate::strong_typedef_type::impl_base!(IndustryLifeTypes, u8);
crate::base_bitset_type::impl_enum_bitset!(
    IndustryLifeTypes, IndustryLifeType, u8;
    EMPTY, from_element, test, any, with
);

/// Native `industrytype.h::CheckProc`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CheckProc(u8);
crate::enum_type::impl_underlying!(CheckProc, u8);
impl CheckProc {
    /// Always succeeds.
    pub const CHECK_NOTHING: Self = Self(0);
    /// %Industry should be build above snow-line in arctic climate.
    pub const CHECK_FOREST: Self = Self(1);
    /// %Industry should be positioned near edge of the map.
    pub const CHECK_REFINERY: Self = Self(2);
    /// %Industry should be below snow-line in arctic.
    pub const CHECK_FARM: Self = Self(3);
    /// %Industry should NOT be in the desert.
    pub const CHECK_PLANTATION: Self = Self(4);
    /// %Industry should be in the desert.
    pub const CHECK_WATER: Self = Self(5);
    /// %Industry should be in the rainforest.
    pub const CHECK_LUMBERMILL: Self = Self(6);
    /// %Industry should be in low land.
    pub const CHECK_BUBBLEGEN: Self = Self(7);
    /// Industries at sea should be positioned near edge of the map.
    pub const CHECK_OIL_RIG: Self = Self(8);
    /// End marker of the industry check procedures.
    pub const CHECK_END: Self = Self(9);
}

/// Native `industrytype.h::IndustryConstructionType`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryConstructionType(u8);
crate::enum_type::impl_underlying!(IndustryConstructionType, u8; to_underlying);
impl IndustryConstructionType {
    /// in previous game version or without newindustries activated
    pub const ICT_UNKNOWN: Self = Self(0);
    /// either by user or random creation process
    pub const ICT_NORMAL_GAMEPLAY: Self = Self(1);
    /// during random map creation
    pub const ICT_MAP_GENERATION: Self = Self(2);
    /// while editing a scenario
    pub const ICT_SCENARIO_EDITOR: Self = Self(3);
}

/// Native `industrytype.h::IndustryBehaviour`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryBehaviour(u8);

impl IndustryBehaviour {
    /// periodically plants fields around itself (temp and arctic farms)
    pub const PlantFields: Self = Self(0);
    /// cuts trees and produce first output cargo from them (lumber mill)
    pub const CutTrees: Self = Self(1);
    /// is built on water (oil rig)
    pub const BuiltOnWater: Self = Self(2);
    /// can only be built in towns larger than 1200 inhabitants (temperate bank)
    pub const Town1200More: Self = Self(3);
    /// can only be built in towns (arctic/tropic banks, water tower)
    pub const OnlyInTown: Self = Self(4);
    /// is always built near towns (toy shop)
    pub const OnlyNearTown: Self = Self(5);
    /// Fields are planted around when built (all farms)
    pub const PlantOnBuild: Self = Self(6);
    /// do not increase production (oil wells) in the temperate climate
    pub const DontIncrProd: Self = Self(7);
    /// can only be built before 1950 (oil wells)
    pub const Before1950: Self = Self(8);
    /// can only be built after 1960 (oil rigs)
    pub const After1960: Self = Self(9);
    /// ai will attempt to establish air/ship routes to this industry (oil rig)
    pub const AIAirShipRoutes: Self = Self(10);
    /// can be exploded by a military airplane (oil refinery)
    pub const AirplaneAttacks: Self = Self(11);
    /// can be exploded by a military helicopter (factory)
    pub const ChopperAttacks: Self = Self(12);
    /// can cause a subsidence (coal mine, shaft that collapses)
    pub const CanSubsidence: Self = Self(13);
    /// The following behaviours are only for newindustries, not normal TTD behaviour.
    /// Automatic production multiplier handling
    pub const ProdMultiHandling: Self = Self(14);
    /// Production callback needs random bits in var 10
    pub const ProdCallbackRandom: Self = Self(15);
    /// Do not force one instance of this type to appear on map generation
    pub const NoBuildMapCreation: Self = Self(16);
    /// Allow closing down the last instance of this type
    pub const CanCloseLastInstance: Self = Self(17);
    /// Allow produced/accepted cargoes callbacks to supply more than 2 and 3 types
    pub const CargoTypesUnlimited: Self = Self(18);
    /// Do not clamp production of passengers. (smooth economy only)
    pub const NoPaxProdClamp: Self = Self(19);
}

/// Native `IndustryBehaviours`; elements are `IndustryBehaviour` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryBehaviours(u32);
crate::strong_typedef_type::impl_base!(IndustryBehaviours, u32);
crate::base_bitset_type::impl_enum_bitset!(
    IndustryBehaviours, IndustryBehaviour, u32;
    EMPTY, from_element, test, any, with
);

/// Native `industrytype.h::IndustryTileSpecialFlag`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryTileSpecialFlag(u8);
crate::enum_type::impl_underlying!(IndustryTileSpecialFlag, u8; #[cfg(test)] to_underlying);

impl IndustryTileSpecialFlag {
    /// Callback 0x26 needs random bits
    pub const NextFrameRandomBits: Self = Self(0);
    /// Tile always accepts all cargoes the associated industry accepts
    pub const AcceptsAllCargo: Self = Self(1);
}

/// Native `IndustryTileSpecialFlags`; elements are `IndustryTileSpecialFlag` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryTileSpecialFlags(u8);
crate::strong_typedef_type::impl_base!(IndustryTileSpecialFlags, u8; from_base);
crate::base_bitset_type::impl_enum_bitset!(
    IndustryTileSpecialFlags, IndustryTileSpecialFlag, u8;
    EMPTY, test
);

/// Industries like power plants and banks.
pub const INDUSTRYLIFE_BLACK_HOLE: IndustryLifeTypes = IndustryLifeTypes::EMPTY;
