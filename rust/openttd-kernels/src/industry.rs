/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry cargo, history, production and builder control. The C++ shell owns one boxed
//! owner; construction, destruction, cargo distribution and `NewGRF` resolution may revisit
//! it, so no reference survives a world service. Slot growth invalidates views exactly as the
//! original vector does; history allocations stay stable until their slot is removed.
#![allow(unsafe_code)]
use crate::bitmath_func::{gb, has_bit, sb};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::company_type::{CompanyID, Owner};
use crate::economy_type::EconomyType;
use crate::history::{get_and_reset_accumulated_average, rotate_history, update_valid_history};
use crate::history_type::{HISTORY_YEAR, LAST_MONTH, THIS_MONTH};
use crate::industry_type::{
    IndustryAnimationTrigger, IndustryID, IndustryRandomTrigger, IndustryType,
};
use crate::industrytype::{
    INDUSTRYLIFE_BLACK_HOLE, IndustryBehaviour, IndustryBehaviours, IndustryLifeType,
    IndustryLifeTypes, IndustrySpec, get_industry_spec, spec_behaviour, spec_callback_mask,
};
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, IndustryCallbackMask, IndustryCallbackMasks,
};
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::newgrf_spritegroup::RegisterSpan;
use crate::news_func::{add_industry_news_item, add_tile_news_item};
use crate::news_type::NewsType;
use crate::random_func::chance16_i;
use crate::script_event_types::ScriptEvent;
use crate::sound_type::SoundFx;
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringParameterData::Integer;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_FORMAT_INDUSTRY_NAME, STR_LAST_STRINGID, STR_NEWGRF_BUGGY,
    STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
    STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH,
    STR_NULL, STR_TOWN_NAME,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::timer_game_tick::{DAY_TICKS, INDUSTRY_CUT_TREE_TICKS, INDUSTRY_PRODUCE_TICKS};
use crate::window_func::set_window_dirty;
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::ptr;
pub(crate) mod definitions;
pub mod resolver;
mod transaction;
pub use transaction::*;
mod commands;
pub use commands::*;
pub(crate) mod tile;
pub use tile::*;
mod construction;
pub use construction::*;
mod generation;
pub use generation::*;
pub(crate) mod policy;
pub use policy::*;
#[cfg(test)]
mod evidence_tests;
mod lifecycle;
pub use lifecycle::*;
const RECORDS: usize = crate::history_type::HISTORY_RECORDS;
const TYPES: usize = IndustryType::NUM_INDUSTRYTYPES.base() as usize;
/// `Industry::ProducedHistory` (`first` is `production`, `second` is `transported`) and
/// `Industry::AcceptedHistory` (`first` is `accepted`, `second` is the average `waiting`).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Pair {
    pub first: u16,
    pub second: u16,
}
/// `Industry::ProducedCargo`.
#[repr(C)]
#[derive(Clone)]
pub struct Produced {
    /// Cargo type
    pub cargo: u8,
    /// Amount of cargo produced
    pub waiting: u16,
    /// Production rate
    pub rate: u8,
    /// History of cargo produced and transported for this month and 24 previous months
    pub history: [Pair; RECORDS],
}
impl Default for Produced {
    fn default() -> Self {
        Self {
            cargo: 0,
            waiting: 0,
            rate: 0,
            history: [Pair::default(); RECORDS],
        }
    }
}
/// `Industry::AcceptedCargo`.
#[repr(C)]
#[allow(
    clippy::struct_field_names,
    reason = "Industry::AcceptedCargo keeps the original's field names"
)]
pub struct Accepted {
    /// Cargo type
    pub cargo: u8,
    /// Amount of cargo waiting to processed
    pub waiting: u16,
    /// Accumulated waiting total over the last month, used to calculate average.
    pub accumulated_waiting: u32,
    /// Last day cargo was accepted by this industry
    pub last_accepted: i32,
    /// History of accepted and waiting cargo, created on first use.
    pub history: *mut [Pair; RECORDS],
}
impl Default for Accepted {
    fn default() -> Self {
        Self {
            cargo: 0,
            waiting: 0,
            accumulated_waiting: 0,
            last_accepted: 0,
            history: ptr::null_mut(),
        }
    }
}
impl Drop for Accepted {
    fn drop(&mut self) {
        if !self.history.is_null() {
            unsafe {
                drop(Box::from_raw(self.history));
            }
        }
    }
}
/// The production and statistics scalars of `Industry`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Fields {
    /// Mask of valid history records.
    pub valid_history: u64,
    /// last economy year of production
    pub last_prod_year: i32,
    /// used for animation and/or production (if available cargo)
    pub counter: u16,
    /// general production level
    pub prod_level: u8,
    /// flag that indicate this has been the closest industry chosen for cargo delivery by a
    /// station. see `DeliverGoodsToIndustry`
    pub was_cargo_delivered: u8,
    /// flags overriding standard behaviours
    pub ctlflags: u8,
}
/// The identity, location and construction scalars of `Industry`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Metadata {
    /// `location.tile`: location of the industry
    pub tile: u32,
    /// `location.w`
    pub width: u16,
    /// `location.h`
    pub height: u16,
    /// Date of the construction of the industry
    pub construction_date: i32,
    /// Random value used for randomisation of all kinds of things
    pub random: u16,
    /// type of industry.
    pub kind: u8,
    /// owner of the industry.  Which SHOULD always be (imho) `OWNER_NONE`
    pub owner: u8,
    /// randomized colour of the industry, for display purpose
    pub random_colour: u8,
    /// Founder of the industry
    pub founder: u8,
    /// Way the industry was constructed (@see `IndustryConstructionType`)
    pub construction_type: u8,
    /// Which tile layout was used when creating the industry
    pub selected_layout: u8,
    /// Which company has exclusive rights to deliver cargo (`INVALID_OWNER` = anyone)
    pub exclusive_supplier: u8,
    /// Which company has exclusive rights to take cargo (`INVALID_OWNER` = anyone)
    pub exclusive_consumer: u8,
}
impl Default for Metadata {
    fn default() -> Self {
        Self {
            tile: TileIndex::INVALID.base(),
            width: 0,
            height: 0,
            construction_date: 0,
            random: 0,
            kind: 0,
            owner: Owner::INVALID.base(),
            random_colour: crate::gfx_type::Colours::COLOUR_BEGIN.to_underlying(),
            founder: CompanyID::INVALID.base(),
            construction_type: 0,
            selected_layout: 0,
            exclusive_supplier: CompanyID::INVALID.base(),
            exclusive_consumer: CompanyID::INVALID.base(),
        }
    }
}
#[derive(Default)]
pub struct Industry {
    fields: Fields,
    metadata: Metadata,
    text: Vec<u8>,
    produced: Vec<Produced>,
    accepted: Vec<Accepted>,
    stations_near: crate::station::StationList,
}
/// The industry's nearby station set, for immediate borrows only.
pub(crate) fn stations_near(owner: *mut Industry) -> *mut crate::station::StationList {
    // SAFETY: Live owner supplied by the caller's resolved shell.
    unsafe { &raw mut (*owner).stations_near }
}
/// Native `Industry::stations_near` facade storage.
/// # Safety
/// `owner` is live; the alias ends with the owner.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_stations_near(
    owner: *mut Industry,
) -> *mut crate::station::StationList {
    stations_near(owner)
}
/// `Industry::location`, from the canonical metadata.
pub(crate) fn location(owner: *mut Industry) -> TileArea {
    // SAFETY: Live owner supplied by the caller's resolved shell.
    unsafe { lifecycle::location(owner) }
}
/// `Industry::TileBelongsToIndustry`: check if a given tile belongs to the industry with
/// this index; the index is read only from an industry tile.
pub(crate) fn tile_belongs_to_industry(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    index: IndustryID,
) -> bool {
    world.is_tile_type(tile, TileType::MP_INDUSTRY)
        && world.asserted(|m| crate::industry_map::get_industry_index(m, tile)) == index
}
/// `Industry::IsCargoAccepted()`: any slot holds a valid cargo.
pub(crate) fn is_cargo_accepted(owner: *mut Industry) -> bool {
    (0..accepted_count(owner)).any(|slot| {
        is_valid_cargo_type(CargoType::from_base(unsafe {
            (*accepted(owner, slot)).cargo
        }))
    })
}
/// `for (const auto &p : i->produced)`: visit each produced slot's cargo in slot order.
pub(crate) fn for_each_cargo_produced(owner: *mut Industry, mut visit: impl FnMut(CargoType)) {
    for slot in 0..produced_count(owner) {
        // SAFETY: Live owner; immediate copy before the visit.
        visit(CargoType::from_base(unsafe {
            (*produced(owner, slot)).cargo
        }));
    }
}
/// `IndustryTypeBuildData`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct BuildFields {
    /// Relative probability of building this industry.
    pub probability: u32,
    /// Smallest number of industries that should exist (either 0 or 1).
    pub min_number: u8,
    /// Desired number of industries of this type.
    pub target_count: u16,
    /// Starting number of turns to wait (copied to `wait_count`).
    pub max_wait: u16,
    /// Number of turns to wait before trying to build again.
    pub wait_count: u16,
}
/// `IndustryBuildData` (data for managing the number and type of industries in the game),
/// with the industry fields of `_economy` and the lumber mill sound state.
#[repr(C)]
pub struct BuilderFields {
    /// Industry build data for every industry type.
    pub builddata: [BuildFields; TYPES],
    /// Number of wanted industries (bits 31-16), and a fraction (bits 15-0).
    pub wanted_inds: u32,
    /// `_economy.industry_daily_change_counter`: bits 31-16 are number of industry to be
    /// performed, 15-0 are fractional collected daily
    pub daily_counter: u32,
    /// `_economy.industry_daily_increment`: the value which will increment
    /// `industry_daily_change_counter`. Computed value. NOSAVE
    pub daily_increment: u32,
    /// `_industry_sound_tile`
    pub sound_tile: u32,
    /// `_industry_sound_ctr`
    pub sound_ctr: u8,
}
pub struct Builder {
    fields: BuilderFields,
    /// `Industry::industries`: the industry IDs of each type, in ascending order.
    registry: [Vec<IndustryID>; TYPES],
}
#[repr(C)]
pub struct Slots {
    pub data: *mut c_void,
    pub size: usize,
}
/// Allocate a canonical owner. Allocation failure aborts.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_new() -> *mut Industry {
    Box::into_raw(Box::default())
}
/// # Safety
/// Handle is live and uniquely owned; all C++ slot/history/scalar views have ended.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_destroy(owner: *mut Industry) {
    unsafe {
        drop(Box::from_raw(owner));
    }
}
/// # Safety
/// Live shell handle. Returned fields are nonowning; no concurrent accesses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_fields(owner: *mut Industry) -> *mut Fields {
    unsafe { ptr::addr_of_mut!((*owner).fields) }
}
fn view<T>(v: &mut Vec<T>) -> Slots {
    Slots {
        data: v.as_mut_ptr().cast(),
        size: v.len(),
    }
}
/// `std::vector::reserve`: grow capacity to at least `count`; never shrinks.
fn reserve<T>(v: &mut Vec<T>, count: usize) {
    if count > v.len() {
        v.reserve(count - v.len());
    }
}
fn emplace_back<T: Default>(v: &mut Vec<T>) -> Slots {
    v.push(T::default());
    view(v)
}
// One typed entry per vector operation. Each borrows only the addressed vector
// for its own duration; no callback runs. Mutations invalidate outstanding views.
/// # Safety
/// Live handle; the returned view is valid until the next mutation of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_produced_view(owner: *mut Industry) -> Slots {
    unsafe { view(&mut (*owner).produced) }
}
/// # Safety
/// Live handle; the returned view is valid until the next mutation of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_accepted_view(owner: *mut Industry) -> Slots {
    unsafe { view(&mut (*owner).accepted) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_produced_reserve(
    owner: *mut Industry,
    count: usize,
) {
    unsafe { reserve(&mut (*owner).produced, count) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_accepted_reserve(
    owner: *mut Industry,
    count: usize,
) {
    unsafe { reserve(&mut (*owner).accepted, count) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_produced_resize(owner: *mut Industry, count: usize) {
    unsafe { (*owner).produced.resize_with(count, Produced::default) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector; removed slots free history.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_accepted_resize(owner: *mut Industry, count: usize) {
    unsafe { (*owner).accepted.resize_with(count, Accepted::default) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector. Returns the new view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_produced_emplace_back(
    owner: *mut Industry,
) -> Slots {
    unsafe { emplace_back(&mut (*owner).produced) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector. Returns the new view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_accepted_emplace_back(
    owner: *mut Industry,
) -> Slots {
    unsafe { emplace_back(&mut (*owner).accepted) }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_produced_shrink_to_fit(owner: *mut Industry) {
    unsafe { (*owner).produced.shrink_to_fit() }
}
/// # Safety
/// Live handle with no outstanding C++ view of this vector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_accepted_shrink_to_fit(owner: *mut Industry) {
    unsafe { (*owner).accepted.shrink_to_fit() }
}
/// `AcceptedCargo::GetOrCreateHistory`: get history data, creating it if necessary.
///
/// SAFETY: Live accepted slot with canonical layout. Existing history remains stable.
unsafe fn get_or_create_history(accepted: *mut Accepted) -> *mut [Pair; RECORDS] {
    unsafe {
        if (*accepted).history.is_null() {
            (*accepted).history = Box::into_raw(Box::new([Pair::default(); RECORDS]));
        }
        (*accepted).history
    }
}
/// # Safety
/// Live accepted slot with canonical layout. Existing history remains stable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_history(accepted: *mut Accepted) -> *mut c_void {
    unsafe { get_or_create_history(accepted).cast() }
}
/// Allocate the single builder owner for its C++ shell.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_builder_new() -> *mut Builder {
    Box::into_raw(Box::new(Builder {
        registry: std::array::from_fn(|_| Vec::new()),
        fields: BuilderFields {
            builddata: [BuildFields::default(); TYPES],
            wanted_inds: 0,
            daily_counter: 0,
            daily_increment: 0,
            sound_tile: 0,
            sound_ctr: 0,
        },
    }))
}
/// # Safety
/// Unique live builder handle; all nonowning views have ended.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_builder_destroy(owner: *mut Builder) {
    unsafe {
        drop(Box::from_raw(owner));
    }
}
/// # Safety
/// Live builder shell, serial access only. No allocation or callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_builder_fields(
    owner: *mut Builder,
) -> *mut BuilderFields {
    unsafe { ptr::addr_of_mut!((*owner).fields) }
}

/// Spec facts of one industry's type, read together as the original did.
#[derive(Clone, Copy)]
pub struct Observation {
    pub owner: *mut Industry,
    pub behaviour: IndustryBehaviours,
    pub callbacks: IndustryCallbackMasks,
    pub life: IndustryLifeTypes,
    pub kind: IndustryType,
    pub up_text: StringID,
    pub down_text: StringID,
    pub closure_text: StringID,
}
/// Map facts constant for one entry.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Map {
    pub size_x: u32,
    pub size_y: u32,
    pub landscape: u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Entry {
    pub industry: *mut c_void,
    pub owner: *mut Industry,
    pub id: u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FarmTile {
    pub kind: u8,
    pub snow: u8,
    pub ground: u8,
    pub grown: u8,
}
/// Typed `noexcept` C++ services in `industry_ffi.h` order. Each is a world leaf;
/// construction and commands return values at the original call site.
#[repr(C)]
pub struct Services {
    pub shared: *const crate::services::Services,
    pub next_tick: unsafe extern "C" fn(u32) -> Entry,
    pub tick_trigger: unsafe extern "C" fn(*mut c_void),
    pub scale_cargo: unsafe extern "C" fn(u32) -> u32,
    pub environment: *const crate::services::EnvironmentServices,
    pub farm_tile: unsafe extern "C" fn(u32) -> FarmTile,
    pub make_field: unsafe extern "C" fn(u32, u8, u8, u16),
    pub fence_wanted: unsafe extern "C" fn(u32, u8) -> bool,
    pub tile_completed: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    pub harvest: unsafe extern "C" fn(u32),
    /// Shared text owner services for `MapGRFStringID`.
    pub text: *const crate::newgrf_text::Services,
    pub set_dirty: unsafe extern "C" fn(*mut c_void),
    pub destroy: unsafe extern "C" fn(*mut c_void),
    pub create: unsafe extern "C" fn(u8, u8) -> *mut c_void,
    pub num_items: unsafe extern "C" fn() -> u32,
    pub get: unsafe extern "C" fn(u16) -> *mut c_void,
    pub resolver: *const resolver::ResolverServices,
    /// The transaction table, whose `industry` the disasters read.
    pub transaction: *const TransactionServices,
    pub company_none: unsafe extern "C" fn() -> u8,
    pub restore_company: unsafe extern "C" fn(u8),
    pub directory_dirty: unsafe extern "C" fn(u8),
}
impl Services {
    /// The immutable shared table outlives every synchronous industry entry.
    fn shared(&self) -> &crate::services::Services {
        unsafe { &*self.shared }
    }
    /// The industry resolver table.
    pub(crate) fn resolver(&self) -> &resolver::ResolverServices {
        // SAFETY: The resolver table lives for the process.
        unsafe { &*self.resolver }
    }
    /// `assert(condition)`: evaluates the condition only where the native build asserts.
    pub(crate) fn assert_with(&self, condition: impl FnOnce() -> bool) {
        crate::map_func::World::new(self.shared()).assert_with(condition);
    }
    /// Reads one catalog setting with a field-sized load at the observation point.
    fn setting<T: Copy>(
        &self,
        field: impl FnOnce(&crate::settings_type::SettingAddresses) -> *const T,
    ) -> T {
        // SAFETY: The catalog addresses process-wide settings; one field-sized load.
        unsafe { field(self.shared().settings()).read() }
    }
    /// `_settings_game.economy.type`.
    pub(crate) fn economy_type(&self) -> EconomyType {
        EconomyType::from_underlying(self.setting(|s| s.economy_type))
    }
    /// `_settings_game.difficulty.industry_density`.
    pub(crate) fn industry_density(&self) -> crate::settings_type::IndustryDensity {
        crate::settings_type::IndustryDensity::from_underlying(self.setting(|s| s.industry_density))
    }
    /// `_settings_game.game_creation.custom_industry_number`.
    pub(crate) fn custom_industry_number(&self) -> u16 {
        self.setting(|s| s.custom_industry_number)
    }
    /// `_settings_game.construction.raw_industry_construction`.
    pub(crate) fn raw_industry_construction(&self) -> u8 {
        self.setting(|s| s.raw_industry_construction)
    }
    /// `_settings_game.economy.multiple_industry_per_town`.
    pub(crate) fn multiple_industry_per_town(&self) -> bool {
        self.setting(|s| s.multiple_industry_per_town)
    }
    /// `_settings_game.game_creation.oil_refinery_limit`.
    pub(crate) fn oil_refinery_limit(&self) -> u8 {
        self.setting(|s| s.oil_refinery_limit)
    }
    /// `_settings_game.game_creation.land_generator == LG_TERRAGENESIS`.
    pub(crate) fn terragenesis(&self) -> bool {
        self.shared().settings().land_generator()
            == crate::genworld::LandscapeGenerator::LG_TERRAGENESIS
    }
    /// `_settings_game.construction.industry_platform`.
    pub(crate) fn industry_platform(&self) -> u8 {
        self.setting(|s| s.industry_platform)
    }
    /// `ScaleByMapSize`: `Map::ScaleBySize(n)`.
    pub(crate) fn scale_by_map_size(&self, n: u32) -> u32 {
        let world = crate::map_func::World::new(self.shared());
        world.dimensions.scale_by_size(world.size_y(), n)
    }
}
impl Map {
    fn coordinates(self) -> crate::map_func::Map {
        crate::map_func::Map::from_log_x(self.size_x.trailing_zeros())
    }
}
use crate::clear_map::ClearGround;
use crate::direction_func::{diag_dir_to_axis, other_axis};
use crate::direction_type::DiagDirection;
use crate::landscape_type::LandscapeType;
use crate::tree_map::TreeGround;
/// `Industry::type`.
pub(crate) fn industry_type(owner: *const Industry) -> IndustryType {
    IndustryType::from_base(unsafe { (*owner).metadata.kind })
}
/// `GetIndustrySpec(i->type)` through the owner's type.
pub(crate) fn spec_of(owner: *mut Industry) -> *const IndustrySpec {
    get_industry_spec(industry_type(owner))
}
/// `Industry::ctlflags`.
fn ctlflags(f: *const Fields) -> IndustryControlFlags {
    IndustryControlFlags(unsafe { (*f).ctlflags })
}
fn observe(owner: *mut Industry) -> Observation {
    let spec = spec_of(owner);
    unsafe {
        Observation {
            owner,
            behaviour: IndustryBehaviours::from_base((*spec).behaviour),
            callbacks: IndustryCallbackMasks::from_base((*spec).callback_mask),
            life: IndustryLifeTypes::from_base((*spec).life_type),
            kind: industry_type(owner),
            up_text: StringID::from_base((*spec).production_up_text),
            down_text: StringID::from_base((*spec).production_down_text),
            closure_text: StringID::from_base((*spec).closure_text),
        }
    }
}
/// `Random()`.
fn random(s: &Services) -> u32 {
    s.shared().random()
}
/// `RandomRange(limit)`.
fn random_range(s: &Services, limit: u32) -> u32 {
    s.shared().random_range(limit)
}
fn fields(owner: *mut Industry) -> *mut Fields {
    unsafe { ptr::addr_of_mut!((*owner).fields) }
}
/// `i->last_prod_year = year` of the live industry `owner`.
pub(crate) fn set_last_prod_year(
    owner: *mut Industry,
    year: crate::timer_game_economy::EconomyYear,
) {
    // SAFETY: The caller's live industry; one field-sized store.
    unsafe { (*fields(owner)).last_prod_year = year.base() };
}
fn produced(owner: *mut Industry, slot: usize) -> *mut Produced {
    unsafe { (*owner).produced.as_mut_ptr().add(slot) }
}
fn accepted(owner: *mut Industry, slot: usize) -> *mut Accepted {
    unsafe { (*owner).accepted.as_mut_ptr().add(slot) }
}
fn produced_count(owner: *mut Industry) -> usize {
    unsafe { (*owner).produced.len() }
}
fn accepted_count(owner: *mut Industry) -> usize {
    unsafe { (*owner).accepted.len() }
}
/// `Industry::GetProduced`, including its invalid-cargo empty slot.
unsafe fn get_produced(owner: *const Industry, slot: usize) -> *const Produced {
    static EMPTY: Produced = Produced {
        cargo: crate::cargo_type::CargoType::INVALID_CARGO.base(),
        waiting: 0,
        rate: 0,
        history: [Pair {
            first: 0,
            second: 0,
        }; RECORDS],
    };
    let produced = unsafe { &(*owner).produced };
    produced.get(slot).map_or(&raw const EMPTY, ptr::from_ref)
}
/// `Industry::GetAccepted`. The shared empty slot is immutable, as in the header.
unsafe fn get_accepted(owner: *const Industry, slot: usize) -> *const Accepted {
    struct Empty(Accepted);
    // SAFETY: immutable static, null history pointer; no mutation is exposed.
    unsafe impl Sync for Empty {}
    static EMPTY: Empty = Empty(Accepted {
        cargo: crate::cargo_type::CargoType::INVALID_CARGO.base(),
        waiting: 0,
        accumulated_waiting: 0,
        last_accepted: 0,
        history: ptr::null_mut(),
    });
    let accepted = unsafe { &(*owner).accepted };
    accepted.get(slot).map_or(&raw const EMPTY.0, ptr::from_ref)
}

/// `Industry::GetCargoProduced`: invalid cargo never matches, then first slot wins.
unsafe fn get_cargo_produced(owner: *const Industry, cargo: CargoType) -> Option<usize> {
    if !is_valid_cargo_type(cargo) {
        return None;
    }
    unsafe { &(*owner).produced }
        .iter()
        .position(|p| p.cargo == cargo.base())
}
/// `Industry::GetCargoAccepted`, with the same validity and ordering contract.
pub(crate) unsafe fn get_cargo_accepted(owner: *const Industry, cargo: CargoType) -> Option<usize> {
    if !is_valid_cargo_type(cargo) {
        return None;
    }
    unsafe { &(*owner).accepted }
        .iter()
        .position(|a| a.cargo == cargo.base())
}
/// `Industry::exclusive_supplier`.
///
/// SAFETY: Live serialized industry owner; observe after the refusal callback.
pub(crate) unsafe fn exclusive_supplier(owner: *const Industry) -> Owner {
    unsafe { CompanyID::from_base((*owner).metadata.exclusive_supplier) }
}
/// The accepted-cargo bookkeeping of `DeliverGoodsToIndustry`: add up to the room left in
/// the slot, count it as accepted this month, and record the delivery date.
///
/// SAFETY: Live accepted slot selected by `GetCargoAccepted`; the date leaf cannot resize slots.
#[allow(
    clippy::cast_possible_truncation,
    reason = "DeliverGoodsToIndustry keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn accept_delivery(
    owner: *mut Industry,
    slot: usize,
    pieces: u32,
    date: impl FnOnce() -> crate::timer_game_economy::EconomyDate,
) -> u32 {
    let a = accepted(owner, slot);
    let amount = pieces.min(u32::from(u16::MAX - unsafe { (*a).waiting }));
    unsafe {
        (*a).waiting = (*a).waiting.wrapping_add(amount as u16);
        let history = get_or_create_history(a);
        let count = &mut (*history)[usize::from(THIS_MONTH)].first;
        *count = count.wrapping_add(amount as u16);
    }
    let now = date();
    unsafe { (*a).last_accepted = now.base() };
    amount
}
impl Pair {
    /// `Industry::ProducedHistory::PctTransported`: percentage of cargo transported, as a
    /// fraction of 255.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Industry::ProducedHistory::PctTransported keeps the original's implicit C++ integer conversions"
    )]
    fn pct_transported(self) -> u8 {
        let p = self;
        if p.first == 0 {
            0
        } else {
            (u32::from(p.second) * 256 / u32::from(p.first)).min(u32::from(u8::MAX)) as u8
        }
    }
}
/// Helper for `ProduceIndustryGoods` that scales and produces cargos.
/// `scale` tells whether to scale production of this cargo directly.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ProduceIndustryGoodsHelper keeps the original's implicit C++ integer conversions"
)]
fn produce_industry_goods_helper(owner: *mut Industry, s: &Services, scale: bool) {
    for n in 0..produced_count(owner) {
        let p = produced(owner, n);
        unsafe {
            if !is_valid_cargo_type(CargoType::from_base((*p).cargo)) {
                continue;
            }
        }
        let mut amount = unsafe { u16::from((*p).rate) };
        if scale {
            amount = unsafe { (s.scale_cargo)(u32::from(amount)) } as u16;
        }
        unsafe {
            (*p).waiting =
                (u32::from((*p).waiting) + u32::from(amount)).min(u32::from(u16::MAX)) as u16;
        }
    }
}
/// `ProduceIndustryGoods`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ProduceIndustryGoods keeps the original's implicit C++ integer conversions"
)]
fn produce_industry_goods(entry: Entry, svc: &Services, builder: *mut Builder) {
    let (i, owner) = (entry.industry, entry.owner);
    let state = fields(owner);
    let indsp = spec_of(owner);
    // play a sound?
    if gb(u32::from(unsafe { (*state).counter }), 0, 6) == 0 {
        let r = random(svc);
        if chance16_i(1, 14, r) {
            let sounds = unsafe { (*indsp).random_sounds.len() } as u16;
            if sounds != 0
                && svc.shared().settings().ambient()
                && (0..produced_count(owner)).any(|slot| unsafe {
                    (*produced(owner, slot)).history[usize::from(LAST_MONTH)].first > 0
                })
            {
                // Play sound since last month had production
                let index = (((r >> 16) * u32::from(sounds)) >> 16) as usize;
                let sound = SoundFx::from_underlying(unsafe { (&(*indsp).random_sounds)[index] });
                (svc.shared().play_sound)(
                    unsafe { (*owner).metadata.tile },
                    u16::from(sound.to_underlying()),
                );
            }
        }
    }
    unsafe {
        (*state).counter = (*state).counter.wrapping_sub(1);
    }
    let callbacks = spec_callback_mask(indsp);
    let callback = callbacks.test(IndustryCallbackMask::Production256Ticks);
    // If using an industry callback, scale the callback interval by cargo scale percentage.
    if callback
        && unsafe {
            u32::from((*state).counter)
                % crate::economy_func::scale_by_inverse_cargo_scale(
                    svc.shared().settings(),
                    INDUSTRY_PRODUCE_TICKS.cast_unsigned(),
                    false,
                )
                == 0
        }
    {
        industry_production_callback(i, owner, 1, svc);
        produce_industry_goods_helper(owner, svc, false);
    }
    // All other production and special effects happen every 256 ticks, and cargo
    // production is just scaled by the cargo scale percentage. This keeps a slow trickle of
    // production to avoid confusion at low scale factors when the industry seems to be
    // doing nothing for a long period of time.
    if unsafe { i32::from((*state).counter) % INDUSTRY_PRODUCE_TICKS != 0 } {
        return;
    }
    // Handle non-callback cargo production.
    if !callback {
        produce_industry_goods_helper(owner, svc, true);
    }
    let indbehav = spec_behaviour(spec_of(owner));
    // The two special effects share one shape: CBID_INDUSTRY_SPECIAL_EFFECT with parameter
    // 0 for planting fields and 1 for cutting trees.
    for (flag, parameter) in [
        (IndustryBehaviour::PlantFields, 0),
        (IndustryBehaviour::CutTrees, 1),
    ] {
        if !indbehav.test(flag) {
            continue;
        }
        let cb_res = if callbacks.test(IndustryCallbackMask::SpecialEffect) {
            let random = random(svc);
            resolver::get_industry_callback(
                svc.resolver(),
                &resolver::IndustriesResolverArgs {
                    callback: CallbackID::CBID_INDUSTRY_SPECIAL_EFFECT,
                    callback_param1: random,
                    callback_param2: parameter,
                    ..resolver::IndustriesResolverArgs::new(
                        unsafe { location_tile(owner) },
                        i.cast(),
                        industry_type(owner),
                    )
                },
                RegisterSpan::EMPTY,
            )
        } else {
            CALLBACK_FAILED
        };
        let act = if cb_res != CALLBACK_FAILED {
            (svc.shared().grf_boolean_callback)(
                unsafe { (*spec_of(owner)).grf_prop.grffile },
                CallbackID::CBID_INDUSTRY_SPECIAL_EFFECT.to_underlying(),
                cb_res,
            )
        } else if parameter == 0 {
            crate::random_func::chance16(svc.shared(), 1, 8)
        } else {
            unsafe { i32::from((*state).counter) % INDUSTRY_CUT_TREE_TICKS == 0 }
        };
        if act {
            if parameter == 0 {
                plant_random_farm_field_with_settings(
                    owner,
                    IndustryID::from_base(entry.id),
                    tick_map(svc),
                    svc,
                );
            } else {
                chop_lumber_mill_trees(i, owner, tick_map(svc), svc, builder);
            }
        }
    }
    // TriggerIndustryRandomisation and TriggerIndustryAnimation for IndustryTick.
    unsafe { (svc.tick_trigger)(i) };
}
/// `OnTick_Industry`.
///
/// # Safety
/// Live builder and synchronous services; C++ supplies serial world
/// access and terminating noexcept environmental failures. No borrowed owner
/// reference survives a service, including recursive production on construction.
pub(crate) unsafe fn on_tick_industry(builder: *mut Builder, services: *const Services) {
    let s = unsafe { &*services };
    let b = build_fields(builder);
    unsafe {
        if (*b).sound_ctr != 0 {
            (*b).sound_ctr = (*b).sound_ctr.wrapping_add(1);
            if (*b).sound_ctr == 75 {
                if s.shared().settings().ambient() {
                    (s.shared().play_sound)(
                        (*b).sound_tile,
                        u16::from(SoundFx::SND_37_LUMBER_MILL_2.to_underlying()),
                    );
                }
            } else if (*b).sound_ctr == 160 {
                (*b).sound_ctr = 0;
                if s.shared().settings().ambient() {
                    (s.shared().play_sound)(
                        (*b).sound_tile,
                        u16::from(SoundFx::SND_36_LUMBER_MILL_3.to_underlying()),
                    );
                }
            }
        }
    }
    if crate::session::game_mode() == crate::openttd::GameMode::GM_EDITOR {
        return;
    }
    let mut from = u32::from(IndustryID::BEGIN.base());
    loop {
        let e = unsafe { (s.next_tick)(from) };
        if e.industry.is_null() {
            break;
        }
        from = u32::from(e.id) + 1;
        produce_industry_goods(e, s, builder);
        if (s.shared().tick_counter)().wrapping_add(u64::from(e.id)) % DAY_TICKS as u64 == 0 {
            for n in 0..accepted_count(e.owner) {
                let a = accepted(e.owner, n);
                unsafe {
                    (*a).accumulated_waiting = (*a)
                        .accumulated_waiting
                        .wrapping_add(u32::from((*a).waiting));
                }
            }
        }
    }
}
/// # Safety
/// As `transport_industry_goods`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_transport_abi(
    i: *mut c_void,
    owner: *mut Industry,
    minimal_cargo: u8,
    recession: bool,
    services: *const Services,
) -> u8 {
    u8::from(unsafe { transport_industry_goods(i, owner, minimal_cargo, recession, &*services) })
}
/// `TransportIndustryGoods`: move the waiting produced cargo of an industry to its
/// stations; whether any cargo moved.
/// # Safety
/// Industry, owner and services follow the tick contract; distribution can reenter
/// industry access, so history/waiting writes occur before/after with raw fields.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TransportIndustryGoods keeps the original's implicit C++ integer conversions"
)]
unsafe fn transport_industry_goods(
    i: *mut c_void,
    owner: *mut Industry,
    minimal_cargo: u8,
    recession: bool,
    s: &Services,
) -> bool {
    let mut moved_cargo = false;
    let mut catchment = None;
    for n in 0..produced_count(owner) {
        let p = produced(owner, n);
        let mut cw = unsafe { u32::from((*p).waiting).min(u32::from(u8::MAX)) };
        if cw <= u32::from(minimal_cargo)
            || unsafe { !is_valid_cargo_type(CargoType::from_base((*p).cargo)) }
        {
            continue;
        }
        unsafe {
            (*p).waiting = (*p).waiting.wrapping_sub(cw as u16);
        }
        // fluctuating economy?
        if recession {
            cw = cw.div_ceil(2);
        }
        unsafe {
            (*p).history[usize::from(THIS_MONTH)].first = (*p).history[usize::from(THIS_MONTH)]
                .first
                .wrapping_add(cw as u16);
        }
        let c = catchment.get_or_insert_with(|| crate::station::Ctx::from_shared(s.shared()));
        let source = crate::source_type::Source::industry((c.c.industry_id)(i.cast()));
        // SAFETY: Live owner; the station set is re-read between observations.
        let am = unsafe {
            crate::station::move_goods_to_station(
                crate::cargo_type::CargoType::from_base((*p).cargo),
                cw,
                source,
                stations_near(owner),
                crate::company_type::CompanyID::from_base((*owner).metadata.exclusive_consumer),
                c,
            )
        };
        unsafe {
            (*p).history[usize::from(THIS_MONTH)].second = (*p).history[usize::from(THIS_MONTH)]
                .second
                .wrapping_add(am as u16);
        }
        moved_cargo |= am != 0;
    }
    moved_cargo
}
/// `Industry::RecomputeProductionMultipliers`: recompute `production_rate` for the current
/// `prod_level`. This function is only valid when not using smooth economy.
fn recompute_production_multipliers(owner: *mut Industry, svc: &Services) {
    let indspec = spec_of(owner);
    svc.assert_with(|| {
        uses_original_economy(
            crate::newgrf_callbacks::IndustryCallbackMasks::from_base(unsafe {
                (*indspec).callback_mask
            }),
            svc.economy_type(),
        )
    });
    recompute_production_rates(owner);
}
/// The body of `Industry::RecomputeProductionMultipliers` after its assertion, which
/// the native method evaluates before calling the export below.
#[allow(
    clippy::cast_possible_truncation,
    reason = "Industry::RecomputeProductionMultipliers keeps the original's implicit C++ integer conversions"
)]
fn recompute_production_rates(owner: *mut Industry) {
    let f = fields(owner);
    // Rates are rounded up, so e.g. oilrig always produces some passengers
    for n in 0..produced_count(owner) {
        let indspec = spec_of(owner);
        let rate = u32::from(unsafe { (*indspec).production_rate[n] });
        let value = rate * unsafe { u32::from((*f).prod_level) };
        unsafe {
            (*produced(owner, n)).rate = value
                .div_ceil(u32::from(PRODLEVEL_DEFAULT))
                .min(u32::from(u8::MAX)) as u8;
        }
    }
}
/// # Safety
/// Live industry and its owner; the original `UsesOriginalEconomy` precondition applies.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_recompute(owner: *mut Industry) {
    recompute_production_rates(owner);
}
/// `UpdateIndustryStatistics`.
fn update_industry_statistics(owner: *mut Industry) {
    let f = fields(owner);
    let month = u32::from(crate::timer_game_common::economy_month());
    unsafe {
        (*f).valid_history = update_valid_history((*f).valid_history, &HISTORY_YEAR, month);
    }
    for n in 0..produced_count(owner) {
        let p = produced(owner, n);
        unsafe {
            if !is_valid_cargo_type(CargoType::from_base((*p).cargo)) {
                continue;
            }
            if (*p).history[usize::from(THIS_MONTH)].first != 0 {
                set_last_prod_year(owner, crate::timer_game_common::economy_year());
            }
            rotate_history(&mut (*p).history, (*f).valid_history, &HISTORY_YEAR, month);
        }
    }
    for n in 0..accepted_count(owner) {
        let a = accepted(owner, n);
        unsafe {
            if !is_valid_cargo_type(CargoType::from_base((*a).cargo)) || (*a).history.is_null() {
                continue;
            }
            let history = (*a).history;
            (*history)[usize::from(THIS_MONTH)].second =
                get_and_reset_accumulated_average(&mut (*a).accumulated_waiting);
            rotate_history(&mut *history, (*f).valid_history, &HISTORY_YEAR, month);
        }
    }
}
/// Protects an industry from closure if the appropriate flags and conditions are met.
/// `CanCloseLastInstance` must be set (which, by default, it is not) and the count of
/// industries of this type must one (or lower) in order to be protected against closure.
/// Returns true if protection is on, false otherwise (except for oil wells).
fn check_industry_close_down_protection(
    o: Observation,
    builder: *const Builder,
    s: &Services,
) -> bool {
    // oil wells (or the industries with that flag set) are always allowed to closedown
    if o.behaviour.test(IndustryBehaviour::DontIncrProd)
        && s.shared().settings().landscape() == LandscapeType::Temperate
    {
        return false;
    }
    !o.behaviour.test(IndustryBehaviour::CanCloseLastInstance)
        && get_industry_type_count(builder, o.kind, s) <= 1
}
const PERCENT_TRANSPORTED_60: u32 = 153;
const PERCENT_TRANSPORTED_80: u32 = 204;

/// Change industry production or do closure. `monthly` is true for the monthly call and
/// false for the random call.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "ChangeIndustryProduction keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "ChangeIndustryProduction is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
fn change_industry_production(
    i: *mut c_void,
    owner: *mut Industry,
    builder: *const Builder,
    svc: &Services,
    monthly: bool,
) {
    let obs = observe(owner);
    let state = fields(obs.owner);
    let mut str = STR_NULL;
    let mut closeit = false;
    let mut standard = false;
    let mut suppress_message = false;
    // reinitialize production_rate to match prod_level
    let mut recalculate_multipliers = false;
    // use original economy for industries using production related callbacks
    let original_economy = uses_original_economy(obs.callbacks, svc.economy_type());
    let mut div = 0u8;
    let mut mul = 0u8;
    let mut increment = 0i8;
    let callback_enabled = obs.callbacks.test(if monthly {
        IndustryCallbackMask::MonthlyProdChange
    } else {
        IndustryCallbackMask::ProductionChange
    });
    if callback_enabled {
        let random = random(svc);
        let mut reg = [0i32; 1];
        let result = resolver::get_industry_callback(
            svc.resolver(),
            &resolver::IndustriesResolverArgs {
                callback: if monthly {
                    CallbackID::CBID_INDUSTRY_MONTHLYPROD_CHANGE
                } else {
                    CallbackID::CBID_INDUSTRY_PRODUCTION_CHANGE
                },
                callback_param2: random,
                ..resolver::IndustriesResolverArgs::new(
                    unsafe { location_tile(owner) },
                    i.cast(),
                    industry_type(owner),
                )
            },
            RegisterSpan::from(&mut reg[..]),
        );
        let mut res = u32::from(result);
        // failed callback means "do nothing"
        if res != u32::from(CALLBACK_FAILED) {
            suppress_message = has_bit(res, 7);
            // Get the custom message if any
            if has_bit(res, 8) {
                let grfid = unsafe { (*spec_of(owner)).grf_prop.grfid };
                str = crate::newgrf_stringmapping::map_grf_string_id(
                    unsafe { &*svc.text },
                    grfid,
                    crate::newgrf_text_type::GRFStringID::from_base(gb(reg[0] as u32, 0, 16)),
                );
            }
            res = gb(res, 0, 4);
            match res {
                // Do nothing, but show the custom message if any
                0x0 => {}
                // Halve industry production. If production reaches the quarter of the
                // default, the industry is closed instead.
                0x1 => div = 1,
                // Double industry production if it hasn't reached eight times of the
                // original yet.
                0x2 => mul = 1,
                // The industry announces imminent closure, and is physically removed from
                // the map next month.
                0x3 => closeit = true,
                // Do the standard random production change as if this industry was a
                // primary one.
                0x4 => standard = true,
                // Divide production by 4, 8, 16, or 32 for 0x8
                0x5..=0x8 => div = (res - 0x3) as u8,
                // Multiply production by 4, 8, 16, or 32 for 0xC
                0x9..=0xC => mul = (res - 0x7) as u8,
                // decrement production; increment production
                0xD | 0xE => increment = if res == 0x0D { -1 } else { 1 },
                // Set production to third byte of register 0x100
                0xF => {
                    unsafe {
                        (*state).prod_level = crate::math::clamp(
                            gb(reg[0] as u32, 16, 8) as i32,
                            i32::from(PRODLEVEL_MINIMUM),
                            i32::from(PRODLEVEL_MAXIMUM),
                            crate::services_assert::native_check,
                        ) as u8;
                    }
                    recalculate_multipliers = true;
                }
                _ => crate::services_assert::not_reached(),
            }
        }
    } else if monthly == original_economy
        || (!original_economy && svc.economy_type() == EconomyType::ET_FROZEN)
        || obs.life == INDUSTRYLIFE_BLACK_HOLE
    {
        return;
    }
    if standard
        || (!callback_enabled
            && obs.life.any(
                IndustryLifeTypes::from_element(IndustryLifeType::Organic).with(
                    IndustryLifeTypes::from_element(IndustryLifeType::Extractive),
                ),
            ))
    {
        // decrease or increase
        let only_decrease = obs.behaviour.test(IndustryBehaviour::DontIncrProd)
            && svc.shared().settings().landscape() == LandscapeType::Temperate;
        if original_economy {
            if only_decrease || crate::random_func::chance16(svc.shared(), 1, 3) {
                let pct = u32::from(unsafe {
                    (*get_produced(obs.owner, 0)).history[usize::from(LAST_MONTH)].pct_transported()
                });
                // If more than 60% transported, 66% chance of increase, else 33% chance of
                // increase
                if !only_decrease
                    && (pct > PERCENT_TRANSPORTED_60)
                        != crate::random_func::chance16(svc.shared(), 1, 3)
                {
                    // Increase production
                    mul = 1;
                } else {
                    // Decrease production
                    div = 1;
                }
            }
        } else if svc.economy_type() == EconomyType::ET_SMOOTH {
            closeit = !ctlflags(state).any(
                IndustryControlFlags::from_element(IndustryControlFlag::NoClosure).with(
                    IndustryControlFlags::from_element(IndustryControlFlag::NoProductionDecrease),
                ),
            );
            for slot in 0..produced_count(obs.owner) {
                let p = produced(obs.owner, slot);
                if unsafe { !is_valid_cargo_type(CargoType::from_base((*p).cargo)) } {
                    continue;
                }
                let r = random(svc);
                let pct =
                    u32::from(unsafe { (*p).history[usize::from(LAST_MONTH)] }.pct_transported());
                // If over 60% is transported, mult is 1, else mult is -1.
                let mut mult = if pct > PERCENT_TRANSPORTED_60 { 1 } else { -1 };
                let old_prod = unsafe { i32::from((*p).rate) };
                let mut new_prod = old_prod;
                // For industries with only_decrease flags (temperate terrain Oil Wells),
                // the multiplier will always be -1 so they will only decrease.
                if only_decrease {
                    mult = -1;
                // For normal industries, if over 60% is transported, 33% chance for decrease.
                // Bonus for very high station ratings (over 80%): 16% chance for decrease.
                } else if chance16_i(1, if pct > PERCENT_TRANSPORTED_80 { 6 } else { 3 }, r) {
                    mult *= -1;
                }
                // 4.5% chance for 3-23% (or 1 unit for very low productions) production
                // change, determined by mult value. If mult = 1 prod. increases, else (-1) it
                // decreases.
                if chance16_i(1, 22, r >> 16) {
                    new_prod = new_prod.wrapping_add(
                        mult * (((random_range(svc, 50) + 10) * old_prod as u32) >> 8).max(1)
                            as i32,
                    );
                }
                // Prevent production to overflow or Oil Rig passengers to be over-"produced"
                new_prod =
                    crate::math::clamp(new_prod, 1, 255, crate::services_assert::native_check);
                if crate::cargo_type::CargoType::from_base(unsafe { (*p).cargo })
                    == crate::cargo_registry::get_cargo_type_by_label(
                        crate::cargo_type::CargoLabel::CT_PASSENGERS,
                    )
                    && !obs.behaviour.test(IndustryBehaviour::NoPaxProdClamp)
                {
                    new_prod =
                        crate::math::clamp(new_prod, 0, 16, crate::services_assert::native_check);
                }
                // If override flags are set, prevent actually changing production if any was
                // decided on
                if (ctlflags(state).test(IndustryControlFlag::NoProductionDecrease)
                    && new_prod < old_prod)
                    || (ctlflags(state).test(IndustryControlFlag::NoProductionIncrease)
                        && new_prod > old_prod)
                {
                    continue;
                }
                // Do not stop closing the industry when it has the lowest possible production
                // rate
                if new_prod == old_prod && old_prod > 1 {
                    closeit = false;
                    continue;
                }
                let percent = if old_prod == 0 {
                    100
                } else {
                    new_prod * 100 / old_prod - 100
                };
                unsafe {
                    (*p).rate = new_prod as u8;
                }
                // Close the industry when it has the lowest possible production rate
                if new_prod > 1 {
                    closeit = false;
                }
                if percent.abs() >= 10 {
                    report_news_production_change_industry(
                        i,
                        obs.owner,
                        CargoType::from_base(unsafe { (*p).cargo }),
                        percent,
                        svc,
                    );
                }
            }
        }
    }
    // If override flags are set, prevent actually changing production if any was decided on
    if (ctlflags(state).test(IndustryControlFlag::NoProductionDecrease)
        && (div > 0 || increment < 0))
        || (ctlflags(state).test(IndustryControlFlag::NoProductionIncrease)
            && (mul > 0 || increment > 0))
    {
        return;
    }
    if ctlflags(state).test(IndustryControlFlag::ExternalProdLevel) {
        div = 0;
        mul = 0;
        increment = 0;
    }
    if !callback_enabled
        && obs.life.test(IndustryLifeType::Processing)
        && unsafe {
            crate::timer_game_common::economy_year()
                .base()
                .wrapping_sub((*state).last_prod_year)
                >= PROCESSING_INDUSTRY_ABANDONMENT_YEARS.base()
        }
        && crate::random_func::chance16(svc.shared(), 1, if original_economy { 2 } else { 180 })
    {
        closeit = true;
    }
    // Increase if needed
    while mul != 0 && unsafe { (*state).prod_level < PRODLEVEL_MAXIMUM } {
        mul = mul.wrapping_sub(1);
        unsafe {
            (*state).prod_level =
                (u16::from((*state).prod_level) * 2).min(u16::from(PRODLEVEL_MAXIMUM)) as u8;
        }
        recalculate_multipliers = true;
        if str == STR_NULL {
            str = obs.up_text;
        }
    }
    // Decrease if needed
    while div != 0 && !closeit {
        div = div.wrapping_sub(1);
        if unsafe { (*state).prod_level == PRODLEVEL_MINIMUM } {
            closeit = true;
            break;
        }
        unsafe {
            (*state).prod_level = ((*state).prod_level / 2).max(PRODLEVEL_MINIMUM);
        }
        recalculate_multipliers = true;
        if str == STR_NULL {
            str = obs.down_text;
        }
    }
    // Increase or Decreasing the production level if needed
    if increment != 0 {
        if increment < 0 && unsafe { (*state).prod_level == PRODLEVEL_MINIMUM } {
            closeit = true;
        } else {
            unsafe {
                (*state).prod_level = crate::math::clamp_u(
                    (i32::from((*state).prod_level) + i32::from(increment)) as u32,
                    u32::from(PRODLEVEL_MINIMUM),
                    u32::from(PRODLEVEL_MAXIMUM),
                    crate::services_assert::native_check,
                ) as u8;
            }
            recalculate_multipliers = true;
        }
    }
    // Recalculate production_rate
    // For non-smooth economy these should always be synchronized with prod_level
    if recalculate_multipliers {
        recompute_production_multipliers(obs.owner, svc);
    }
    // Close if needed and allowed
    if closeit
        && !check_industry_close_down_protection(obs, builder, svc)
        && !ctlflags(state).test(IndustryControlFlag::NoClosure)
    {
        unsafe {
            (*state).prod_level = PRODLEVEL_CLOSURE;
            (svc.set_dirty)(i);
        }
        str = obs.closure_text;
    }
    if !suppress_message && str != STR_NULL {
        change_industry_production_news(i, obs.owner, str, closeit, svc);
    }
}
/// The tail of `ChangeIndustryProduction`: compute the news category, set the parameters of
/// the news string `str` and report the news to the user.
fn change_industry_production_news(
    i: *mut c_void,
    owner: *mut Industry,
    str: StringID,
    closeit: bool,
    svc: &Services,
) {
    let index = industry_index(i, svc);
    /* Compute news category */
    let nt = if closeit {
        crate::ai::broadcast_new_event(&ScriptEvent::industry_close(index), CompanyID::INVALID);
        crate::game::new_event(&ScriptEvent::industry_close(index));
        NewsType::IndustryClose
    } else {
        servicing_news_type(servicing(i, owner, svc))
    };
    /* Set parameters of news string */
    let name = || Integer(u64::from(unsafe { (*spec_of(owner)).name }));
    let town = || Integer(u64::from(town_index(i, svc).base()));
    let headline = if str > STR_LAST_STRINGID {
        get_encoded_string(
            str,
            &[Integer(u64::from(STR_TOWN_NAME.base())), town(), name()],
        )
    } else if closeit {
        get_encoded_string(
            str,
            &[
                Integer(u64::from(STR_FORMAT_INDUSTRY_NAME.base())),
                town(),
                name(),
            ],
        )
    } else {
        get_encoded_string(str, &[Integer(u64::from(index.base()))])
    };
    /* and report the news to the user */
    if closeit {
        let tile = location(owner).tile;
        let diff = svc.shared().map().diff(1, 1);
        add_tile_news_item(
            &headline,
            nt,
            TileIndex::from_base(tile.base().wrapping_add_signed(diff)),
            crate::station_type::StationID::INVALID,
        );
    } else {
        add_industry_news_item(&headline, nt, index);
    }
}
/// The news category of `WhoCanServiceIndustry`'s result.
pub(super) fn servicing_news_type(servicing: Servicing) -> NewsType {
    match servicing {
        Servicing::Nobody => NewsType::IndustryNobody,
        Servicing::Other => NewsType::IndustryOther,
        Servicing::Company => NewsType::IndustryCompany,
    }
}
/// `i->index` of a live industry.
pub(crate) fn industry_index(shell: *mut c_void, svc: &Services) -> IndustryID {
    (crate::station::Ctx::from_shared(svc.shared()).c.industry_id)(shell.cast())
}
/// `i->town->index` of a live industry.
pub(crate) fn town_index(shell: *mut c_void, svc: &Services) -> crate::town_type::TownID {
    let resolver = svc.resolver();
    resolver::town_index(resolver.town(shell.cast()), resolver)
}
/// Original `ReportNewsProductionChangeIndustry`: report news that industry production has
/// changed significantly. `percent` is the percentage of change (>0 means increase, <0 means
/// decrease).
fn report_news_production_change_industry(
    ind: *mut c_void,
    owner: *mut Industry,
    cargo: CargoType,
    percent: i32,
    svc: &Services,
) {
    let nt = servicing_news_type(servicing(ind, owner, svc));
    let index = industry_index(ind, svc);
    add_industry_news_item(
        &get_encoded_string(
            if percent >= 0 {
                STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH
            } else {
                STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH
            },
            &[
                Integer(u64::from((svc.shared().cargo_name)(cargo.base()))),
                Integer(u64::from(index.base())),
                Integer(u64::from(percent.unsigned_abs())),
            ],
        ),
        nt,
        index,
    );
}
/// `IndustryTypeBuildData::GetIndustryTypeData`: set the `probability` and `min_number`
/// fields for the industry type `it` for a running game. Returns whether at least one of
/// the fields has changed value.
fn get_industry_type_data(f: *mut BuildFields, it: IndustryType, s: &Services) -> bool {
    let (probability, min_number) = get_industry_game_play_probability(it, s);
    let probability = u32::from(probability);
    unsafe {
        let changed = min_number != (*f).min_number || probability != (*f).probability;
        (*f).min_number = min_number;
        (*f).probability = probability;
        changed
    }
}
/// `GetIndustryGamePlayProbability`: the probability of `it` during gameplay, with its
/// `min_number`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetIndustryGamePlayProbability keeps the original's implicit C++ integer conversions"
)]
fn get_industry_game_play_probability(it: IndustryType, s: &Services) -> (u16, u8) {
    if s.industry_density() == crate::settings_type::IndustryDensity::ID_FUND_ONLY {
        return (0, 0);
    }
    let ind_spc = get_industry_spec(it);
    let climate = s.shared().settings().landscape().to_underlying();
    let (behaviour, enabled, layouts, chance) = unsafe {
        (
            IndustryBehaviours::from_base((*ind_spc).behaviour),
            (*ind_spc).enabled,
            !(*ind_spc).layouts.is_empty(),
            (*ind_spc).appear_ingame[usize::from(climate)],
        )
    };
    let year = crate::timer_game_common::calendar_year().base();
    if !enabled
        || !layouts
        || (behaviour.test(IndustryBehaviour::Before1950) && year > 1950)
        || (behaviour.test(IndustryBehaviour::After1960) && year < 1960)
    {
        return (0, 0);
    }
    let chance = resolver::get_industry_probability_callback(
        it,
        IndustryAvailabilityCallType::IACT_RANDOMCREATION,
        u32::from(chance),
        unsafe { &*s.resolver },
    ) as u8;
    if chance == 0 {
        return (0, 0);
    }
    (
        u16::from(chance),
        u8::from(behaviour.test(IndustryBehaviour::CanCloseLastInstance)),
    )
}
fn build_fields(builder: *mut Builder) -> *mut BuilderFields {
    unsafe { ptr::addr_of_mut!((*builder).fields) }
}
/// `IndustryBuildData::builddata[it]`.
fn builddata(b: *mut BuilderFields, it: IndustryType) -> *mut BuildFields {
    unsafe { ptr::addr_of_mut!((*b).builddata[usize::from(it.base())]) }
}
/// Every industry type, `0..NUM_INDUSTRYTYPES`.
fn industry_types() -> impl Iterator<Item = IndustryType> {
    (0..IndustryType::NUM_INDUSTRYTYPES.base()).map(IndustryType::from_base)
}
impl BuildFields {
    /// `IndustryTypeBuildData::Reset`: reset the entry.
    fn reset(&mut self) {
        self.probability = 0;
        self.min_number = 0;
        self.target_count = 0;
        self.max_wait = 1;
        self.wait_count = 0;
    }
}
/// `IndustryBuildData::Reset`: completely reset the industry build data.
fn industry_build_data_reset(builder: *mut Builder) {
    let b = build_fields(builder);
    unsafe {
        (*b).wanted_inds = total(builder).wrapping_shl(16);
        for it in industry_types() {
            (*builddata(b, it)).reset();
        }
    }
}
/// # Safety
/// Live exclusive builder operation, with source total-count service.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_build_reset(b: *mut Builder, _s: *const Services) {
    industry_build_data_reset(b);
}
/// lower 16 bits is a float fraction, 3.5 industries per decade, divided by 10 * 12 months.
const NEWINDS_PER_MONTH: u32 = 0x38000 / (10 * 12);
/// `IndustryBuildData::EconomyMonthlyLoop`: monthly update of industry build data.
fn industry_build_data_economy_monthly_loop(builder: *mut Builder, s: &Services) {
    // 'no industries' setting.
    if s.industry_density() == crate::settings_type::IndustryDensity::ID_FUND_ONLY {
        return;
    }
    let b = build_fields(builder);
    // To prevent running out of unused industries for the player to connect,
    // add a fraction of new industries each month, but only if the manager can keep up.
    // At most 2 industries for small maps, and 100 at the biggest map (about 6 months
    // industry build attempts).
    let max_behind = 1 + s.scale_by_map_size(3).min(99);
    if total(builder).wrapping_add(max_behind) >= unsafe { (*b).wanted_inds >> 16 } {
        let increment = s.scale_by_map_size(NEWINDS_PER_MONTH);
        unsafe {
            (*b).wanted_inds = (*b).wanted_inds.wrapping_add(increment);
        }
    }
}
/// `IndustryBuildData::SetupTargetCount`: decide how many industries of each type are needed.
fn setup_target_count(builder: *mut Builder, s: &Services) {
    let b = build_fields(builder);
    let mut changed = false;
    // Number of industries planned in the industry build data.
    let mut num_planned = 0u32;
    for it in industry_types() {
        let f = builddata(b, it);
        changed |= get_industry_type_data(f, it, s);
        num_planned += unsafe { u32::from((*f).target_count) };
    }
    // Desired total number of industries.
    let mut total_amount = unsafe { (*b).wanted_inds >> 16 };
    changed |= num_planned != total_amount;
    // All industries are still the same, no need to re-randomize.
    if !changed {
        return;
    }
    // Initialize the target counts.
    // Number of industries that should always be available.
    let mut force_build = 0;
    // Sum of probabilities.
    let mut total_prob = 0u32;
    for it in industry_types() {
        let ibd = builddata(b, it);
        unsafe {
            force_build += u32::from((*ibd).min_number);
            (*ibd).target_count = u16::from((*ibd).min_number);
            total_prob = total_prob.wrapping_add((*ibd).probability);
        }
    }
    // No buildable industries.
    if total_prob == 0 {
        return;
    }
    // Subtract forced industries from the number of industries available for construction.
    total_amount = total_amount.saturating_sub(force_build);
    // Assign number of industries that should be aimed for, by using the probability as a
    // weight.
    while total_amount > 0 {
        let mut r = random_range(s, total_prob);
        let mut it = IndustryType::from_base(0);
        while r >= unsafe { (*builddata(b, it)).probability } {
            r -= unsafe { (*builddata(b, it)).probability };
            it = IndustryType::from_base(it.base() + 1);
            s.assert_with(|| it.base() < IndustryType::NUM_INDUSTRYTYPES.base());
        }
        s.assert_with(|| unsafe { (*builddata(b, it)).probability } > 0);
        unsafe {
            (*builddata(b, it)).target_count = (*builddata(b, it)).target_count.wrapping_add(1);
        }
        total_amount -= 1;
    }
}
/// `Industry::GetIndustryTypeCount`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetIndustryTypeCount's static_cast<uint16_t> of the registry size"
)]
pub(crate) fn get_industry_type_count(
    builder: *const Builder,
    it: IndustryType,
    s: &Services,
) -> u16 {
    s.assert_with(|| it.base() < IndustryType::NUM_INDUSTRYTYPES.base());
    // SAFETY: The live builder owns the per-type registry; immediate length read.
    unsafe { (&(*builder).registry)[usize::from(it.base())].len() as u16 }
}
/// Try to place the industry in the game. Since there is no feedback why placement fails,
/// there is no other option than to try a few times before concluding it does not work.
/// `try_hard` tries very hard to find a place (used to place at least one industry per
/// type). Returns the created industry, or null if creation failed.
fn place_industry(
    kind: IndustryType,
    creation_type: IndustryAvailabilityCallType,
    try_hard: bool,
    s: &Services,
) -> *mut c_void {
    for _ in 0..if try_hard { 10000 } else { 2000 } {
        // CreateNewIndustry(RandomTile(), type, creation_type)
        let ind = unsafe { (s.create)(kind.base(), creation_type.to_underlying()) };
        if !ind.is_null() {
            return ind;
        }
    }
    ptr::null_mut()
}
/// `IndustryBuildData::TryBuildNewIndustry`: try to create a random industry, during
/// gameplay.
#[allow(
    clippy::cast_sign_loss,
    reason = "IndustryBuildData::TryBuildNewIndustry keeps the original's implicit C++ integer conversions"
)]
fn try_build_new_industry(builder: *mut Builder, s: &Services) {
    setup_target_count(builder, s);
    let b = build_fields(builder);
    // Number of industries that need to be build.
    let mut missing = 0i32;
    // Number of industry types eligible for build.
    let mut count = 0;
    // Sum of probabilities.
    let mut total_prob = 0u32;
    // Industry type that should be forcibly build.
    let mut forced_build = IndustryType::NUM_INDUSTRYTYPES;
    for it in industry_types() {
        let f = builddata(b, it);
        let difference = unsafe { i32::from((*f).target_count) }
            - i32::from(get_industry_type_count(builder, it, s));
        missing = missing.wrapping_add(difference);
        // This type may not be built now.
        if unsafe { (*f).wait_count > 0 } {
            continue;
        }
        if difference > 0 {
            if i32::from(get_industry_type_count(builder, it, s)) == 0
                && unsafe { (*f).min_number > 0 }
                // An industry that should exist at least once, is not available. Force it,
                // trying the most needed one first.
                && (forced_build == IndustryType::NUM_INDUSTRYTYPES
                    || difference
                        > unsafe { i32::from((*builddata(b, forced_build)).target_count) }
                            - i32::from(get_industry_type_count(builder, forced_build, s)))
            {
                forced_build = it;
            }
            total_prob = total_prob.wrapping_add(difference as u32);
            count += 1;
        }
    }
    // Skip creation of an industry.
    if (s.shared().recession)()
        || (forced_build == IndustryType::NUM_INDUSTRYTYPES && (missing <= 0 || total_prob == 0))
    {
        count = 0;
    }
    if count >= 1 {
        // If not forced, pick a weighted random industry to build.
        // For the case that count == 1, there is no need to draw a random number.
        let it = if forced_build == IndustryType::NUM_INDUSTRYTYPES {
            // Non-forced, select an industry type to build (weighted random).
            let mut r = if count > 1 {
                random_range(s, total_prob)
            } else {
                0
            };
            let mut it = IndustryType::from_base(0);
            while it.base() < IndustryType::NUM_INDUSTRYTYPES.base() {
                let f = builddata(b, it);
                // Type may not be built now.
                if unsafe { (*f).wait_count == 0 } {
                    let difference = unsafe { i32::from((*f).target_count) }
                        - i32::from(get_industry_type_count(builder, it, s));
                    // Too many of this kind.
                    if difference > 0 {
                        if count == 1 || r < difference as u32 {
                            break;
                        }
                        r -= difference as u32;
                    }
                }
                it = IndustryType::from_base(it.base() + 1);
            }
            s.assert_with(|| {
                it.base() < IndustryType::NUM_INDUSTRYTYPES.base()
                    && unsafe { (*builddata(b, it)).target_count }
                        > get_industry_type_count(builder, it, s)
            });
            it
        } else {
            forced_build
        };
        // Try to create the industry.
        let ind = place_industry(
            it,
            IndustryAvailabilityCallType::IACT_RANDOMCREATION,
            false,
            s,
        );
        let f = builddata(b, it);
        if ind.is_null() {
            unsafe {
                // Compensate for decrementing below.
                (*f).wait_count = (*f).max_wait.wrapping_add(1);
                (*f).max_wait = (u32::from((*f).max_wait) + 2).min(1000) as u16;
            }
        } else {
            advertise(ind, s);
            unsafe {
                // Reduce waiting time of the industry type.
                (*f).max_wait = ((*f).max_wait / 2).max(1);
            }
        }
    }
    // Decrement wait counters.
    for it in industry_types() {
        let f = builddata(b, it);
        unsafe {
            if (*f).wait_count > 0 {
                (*f).wait_count -= 1;
            }
        }
    }
}
/// Every economy day handler for the industry changes (`_economy_industries_daily`).
/// Taking the original map size of 256*256, the number of random changes was always of just
/// one unit. But it cannot be the same on smaller or bigger maps. That number has to be
/// scaled up or down. For small maps, it implies that less than one change per month is
/// required, while on bigger maps, it would be way more. The daily loop handles those
/// changes.
///
/// # Safety
/// Live builder and original ordered daily timer invocation. The company services
/// temporarily change and restore the original current company.
pub(crate) unsafe fn economy_industries_daily(builder: *mut Builder, services: *const Services) {
    let s = unsafe { &*services };
    let b = build_fields(builder);
    unsafe {
        (*b).daily_counter = (*b).daily_counter.wrapping_add((*b).daily_increment);
    }
    // Bits 16-31 of industry_construction_counter contain the number of industries to
    // change/create today, the lower 16 bit are a fractional part that might accumulate
    // over several days until it is sufficient for an industry.
    let change_loop = unsafe { ((*b).daily_counter >> 16) as u16 };
    // Reset the active part of the counter, just keeping the "fractional part"
    unsafe {
        (*b).daily_counter &= 0xFFFF;
    }
    // Nothing to do? get out
    if change_loop == 0 {
        return;
    }
    let cur_company = unsafe { (s.company_none)() };
    // perform the required industry changes for the day
    // Between 3% and 9% chance of creating a new industry.
    let mut perc = 3;
    let wanted = unsafe { (*b).wanted_inds >> 16 };
    if wanted > total(builder) {
        perc = (perc + wanted - total(builder)).min(9);
    }
    for _ in 0..change_loop {
        if crate::random_func::chance16(s.shared(), perc, 100) {
            try_build_new_industry(builder, s);
        } else {
            let e = random_entry(s);
            if !e.industry.is_null() {
                change_industry_production(e.industry, e.owner, builder, s, false);
                unsafe { (s.set_dirty)(e.industry) };
            }
        }
    }
    unsafe {
        (s.restore_company)(cur_company);
        // production-change
        (s.directory_dirty)(IndustryDirectoryInvalidateWindowData::IDIWD_PRODUCTION_CHANGE.0);
    }
}
/// Every economy month handler for the industries (`_economy_industries_monthly`).
///
/// # Safety
/// Live builder and original ordered monthly invocation. Destruction happens only
/// after statistics and with all Rust owner borrows ended; next ID matches pool order.
pub(crate) unsafe fn economy_industries_monthly(builder: *mut Builder, services: *const Services) {
    let s = unsafe { &*services };
    let cur_company = unsafe { (s.company_none)() };
    industry_build_data_economy_monthly_loop(builder, s);
    let mut from = u32::from(IndustryID::BEGIN.base());
    loop {
        let e = unsafe { (s.next_tick)(from) };
        if e.industry.is_null() {
            break;
        }
        from = u32::from(e.id) + 1;
        update_industry_statistics(e.owner);
        if unsafe { (*fields(e.owner)).prod_level == PRODLEVEL_CLOSURE } {
            unsafe { (s.destroy)(e.industry) };
        } else {
            change_industry_production(e.industry, e.owner, builder, s, true);
            unsafe { (s.set_dirty)(e.industry) };
        }
    }
    unsafe {
        (s.restore_company)(cur_company);
        // production-change
        (s.directory_dirty)(IndustryDirectoryInvalidateWindowData::IDIWD_PRODUCTION_CHANGE.0);
    }
}
/// # Safety
/// As `trim_industry_accepted_produced`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_trim(i: *mut Industry) {
    unsafe { trim_industry_accepted_produced(i) };
}
/// `TrimIndustryAcceptedProduced`.
///
/// # Safety
/// Live industry with no outstanding iterators. Rust owns removal/history freeing.
unsafe fn trim_industry_accepted_produced(i: *mut Industry) {
    unsafe {
        let a = &mut (*i).accepted;
        let n = a
            .iter()
            .rposition(|a| is_valid_cargo_type(CargoType::from_base(a.cargo)))
            .map_or(0, |n| n + 1);
        a.truncate(n);
        a.shrink_to_fit();
        let p = &mut (*i).produced;
        let n = p
            .iter()
            .rposition(|p| is_valid_cargo_type(CargoType::from_base(p.cargo)))
            .map_or(0, |n| n + 1);
        p.truncate(n);
        p.shrink_to_fit();
    }
}

/// `IsSuitableForFarmField`.
fn is_suitable_for_farm_field(
    tile: TileIndex,
    allow_fields: bool,
    allow_rough: bool,
    s: &Services,
) -> bool {
    let info = unsafe { (s.farm_tile)(tile.base()) };
    match TileType::from_underlying(info.kind) {
        TileType::MP_CLEAR => {
            if info.snow != 0 {
                return false;
            }
            match ClearGround::from_underlying(info.ground) {
                ClearGround::CLEAR_DESERT => false,
                ClearGround::CLEAR_ROUGH => allow_rough,
                ClearGround::CLEAR_FIELDS => allow_fields,
                _ => true,
            }
        }
        TileType::MP_TREES => {
            TreeGround::from_underlying(info.ground) != TreeGround::TREE_GROUND_SHORE
                && (allow_rough
                    || TreeGround::from_underlying(info.ground) != TreeGround::TREE_GROUND_ROUGH)
        }
        _ => false,
    }
}
/// Build farm field fence. `tile` is the tile to position the fence on, `size` the size of
/// the field being planted in tiles, `kind` the type of fence to set and `side` the side of
/// the tile to attempt placement.
#[allow(
    clippy::similar_names,
    reason = "SetupFarmFieldFence keeps the original's local variable names"
)]
fn setup_farm_field_fence(
    mut tile: TileIndex,
    mut size: u32,
    kind: u8,
    side: DiagDirection,
    map: Map,
    s: &Services,
) {
    let world = crate::map_func::World::new(s.shared());
    let check = |ok| world.check(ok);
    let diff = map
        .coordinates()
        .offs_by_axis(other_axis(diag_dir_to_axis(side, check), check), |ok| {
            crate::services_assert::check(ok);
        })
        .cast_unsigned();
    loop {
        tile = map.coordinates().wrap_to_map(tile, map.size_y);
        // The tile is a field whose neighbour in `side` is not a field with a fence in the
        // same position.
        if unsafe { (s.fence_wanted)(tile.base(), side.to_underlying()) } {
            // Add fence as long as neighbouring tile does not already have a fence in the
            // same position.
            let mut or = kind;
            if or == 1 && crate::random_func::chance16(s.shared(), 1, 7) {
                or = 2;
            }
            (s.shared().set_fence)(tile.base(), side, u32::from(or));
        }
        tile = TileIndex::from_base(tile.base().wrapping_add(diff));
        size -= 1;
        if size == 0 {
            break;
        }
    }
}
/// `_plantfarmfield_type`.
const PLANTFARMFIELD_TYPE: [u8; 16] = [1, 1, 1, 1, 1, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6];
/// `PlantFarmField`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "PlantFarmField keeps the original's implicit C++ integer conversions"
)]
fn plant_farm_field(
    tile: TileIndex,
    industry: IndustryID,
    map: Map,
    svc: &Services,
    landscape: &impl Fn() -> LandscapeType,
) {
    if landscape() == LandscapeType::Arctic
        && crate::map_func::World::new(svc.shared()).tile_z(tile) + 2
            >= i32::from(crate::snow_line::get_snow_line(svc.shared()))
    {
        return;
    }
    // determine field size
    let mut r = (random(svc) & 0x303) + 0x404;
    if landscape() == LandscapeType::Arctic {
        r += 0x404;
    }
    let size_x = gb(r, 0, 8);
    let size_y = gb(r, 8, 8);
    let tiles = map.coordinates();
    let (tile_x, tile_y) = (tiles.tile_x(tile), tiles.tile_y(tile));
    let mut ta = TileArea::new(
        tiles.tile_xy(
            tile_x - tile_x.min(size_x / 2),
            tile_y - tile_y.min(size_y / 2),
        ),
        size_x as u16,
        size_y as u16,
    );
    let world = crate::map_func::World::new(svc.shared());
    ta.clamp_to_map(tiles, map.size_x.wrapping_mul(map.size_y), |ok| {
        world.check(ok);
    });
    if ta.w == 0 || ta.h == 0 {
        return;
    }
    // check the amount of bad tiles
    let mut count = 0;
    for cur_tile in ta.tiles(tiles) {
        count += u32::from(is_suitable_for_farm_field(cur_tile, false, false, svc));
    }
    if count * 2 < u32::from(ta.w) * u32::from(ta.h) {
        return;
    }
    // determine type of field
    r = random(svc);
    let counter = gb(r, 5, 3) as u8;
    let field_type = ((gb(r, 8, 8) * 9) >> 8) as u8;
    // make field
    for cur_tile in ta.tiles(tiles) {
        if is_suitable_for_farm_field(cur_tile, true, true, svc) {
            unsafe { (svc.make_field)(cur_tile.base(), field_type, counter, industry.base()) };
        }
    }
    let mut kind = 3;
    if landscape() != LandscapeType::Arctic && landscape() != LandscapeType::Tropic {
        kind = PLANTFARMFIELD_TYPE[(random(svc) & 0xF) as usize];
    }
    let (width, height) = (u32::from(ta.w), u32::from(ta.h));
    setup_farm_field_fence(ta.tile, height, kind, DiagDirection::DIAGDIR_NE, map, svc);
    setup_farm_field_fence(ta.tile, width, kind, DiagDirection::DIAGDIR_NW, map, svc);
    setup_farm_field_fence(
        ta.tile + tiles.diff(i32::from(ta.w) - 1, 0),
        height,
        kind,
        DiagDirection::DIAGDIR_SW,
        map,
        svc,
    );
    setup_farm_field_fence(
        ta.tile + tiles.diff(0, i32::from(ta.h) - 1),
        width,
        kind,
        DiagDirection::DIAGDIR_SE,
        map,
        svc,
    );
}
/// `PlantRandomFarmField`, with the landscape read at each original observation.
#[allow(
    clippy::cast_possible_wrap,
    reason = "PlantRandomFarmField keeps the original's implicit C++ integer conversions"
)]
fn plant_random_farm_field(
    owner: *mut Industry,
    id: IndustryID,
    map: Map,
    s: &Services,
    landscape: &impl Fn() -> LandscapeType,
) {
    let location = location(owner);
    let x = (u32::from(location.w) / 2)
        .wrapping_add(random(s) % 31)
        .wrapping_sub(16) as i32;
    let y = (u32::from(location.h) / 2)
        .wrapping_add(random(s) % 31)
        .wrapping_sub(16) as i32;
    let tile = map.coordinates().tile_add_wrap(
        location.tile,
        x,
        y,
        map.size_y,
        (unsafe { &*s.environment }.freeform_edges)(),
    );
    if tile != TileIndex::INVALID {
        plant_farm_field(tile, id, map, s, landscape);
    }
}
fn tick_map(s: &Services) -> Map {
    let world = crate::map_func::World::new(s.shared());
    Map {
        size_x: world.dimensions.size_x(),
        size_y: world.size_y(),
        landscape: s.shared().settings().landscape().to_underlying(),
    }
}
/// `PlantRandomFarmField`, reading the landscape from the game settings.
fn plant_random_farm_field_with_settings(
    owner: *mut Industry,
    id: IndustryID,
    map: Map,
    s: &Services,
) {
    plant_random_farm_field(owner, id, map, s, &|| s.shared().settings().landscape());
}
/// # Safety
/// Live industry, synchronous map/RNG services. No owner references cross calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_farm(
    owner: *mut Industry,
    id: u16,
    s: *const Services,
) {
    let s = unsafe { &*s };
    plant_random_farm_field_with_settings(owner, IndustryID::from_base(id), tick_map(s), s);
}
/// Perform a circular search around the Lumber Mill in order to find trees to cut.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ChopLumberMillTrees keeps the original's implicit C++ integer conversions"
)]
fn chop_lumber_mill_trees(
    i: *mut c_void,
    owner: *mut Industry,
    map: Map,
    s: &Services,
    builder: *mut Builder,
) {
    // Don't process lumber mill if cargo is not set up correctly.
    if produced_count(owner) == 0
        || unsafe { !is_valid_cargo_type(CargoType::from_base((*produced(owner, 0)).cargo)) }
    {
        return;
    }
    let location = location(owner);
    let tiles = map.coordinates();
    // We only want to cut trees if all tiles are completed.
    for tile_cur in location.tiles(tiles) {
        // TileBelongsToIndustry(tile_cur) && !IsIndustryCompleted(tile_cur)
        if unsafe { !(s.tile_completed)(i, tile_cur.base()) } {
            return;
        }
    }
    let width = map.size_x;
    // 40x40 tiles to search.
    let mut spiral = crate::spiral::square(
        tiles.tile_x(location.tile),
        tiles.tile_y(location.tile),
        40,
        width,
        map.size_y,
    );
    while !spiral.is_end() {
        let tile = tiles.tile_xy(spiral.x, spiral.y).base();
        let info = unsafe { (s.farm_tile)(tile) };
        if TileType::from_underlying(info.kind) == TileType::MP_TREES && info.grown != 0 {
            // found a tree
            let b = build_fields(builder);
            unsafe {
                (*b).sound_ctr = 1;
                (*b).sound_tile = tile;
                // SND_38_LUMBER_MILL_1 and the CMD_LANDSCAPE_CLEAR as OWNER_NONE.
                (s.harvest)(tile);
            }
            // Add according value to waiting cargo.
            let amount = unsafe { (s.scale_cargo)(45) };
            unsafe {
                let p = produced(owner, 0);
                (*p).waiting = (u32::from((*p).waiting) + amount).min(u32::from(u16::MAX)) as u16;
            }
            break;
        }
        spiral = spiral.advance(width, map.size_y);
    }
}
/// `TriggerIndustryProduction`.
///
/// SAFETY: Live serialized industry, immutable services and spec; callbacks retain no owner borrows.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TriggerIndustryProduction keeps the original's implicit C++ integer conversions"
)]
pub(crate) unsafe fn trigger_industry_production(
    shell: *mut ShellHandle,
    owner: *mut Industry,
    id: IndustryID,
    resolver: &resolver::ResolverServices,
    services: &Services,
) {
    let indspec = spec_of(owner);
    let cbm = spec_callback_mask(indspec);
    unsafe { (*owner).fields.was_cargo_delivered = 1 };
    if cbm.test(IndustryCallbackMask::ProductionCargoArrival)
        || cbm.test(IndustryCallbackMask::Production256Ticks)
    {
        if cbm.test(IndustryCallbackMask::ProductionCargoArrival) {
            industry_production_callback(shell.cast(), owner, 0, services);
        } else {
            unsafe { (services.set_dirty)(shell.cast()) };
        }
    } else {
        for ita in 0..accepted_count(owner) {
            let a = accepted(owner, ita);
            let waiting = unsafe { (*a).waiting };
            if waiting == 0 || !is_valid_cargo_type(CargoType::from_base(unsafe { (*a).cargo })) {
                continue;
            }
            for itp in 0..produced_count(owner) {
                let p = produced(owner, itp);
                if !is_valid_cargo_type(CargoType::from_base(unsafe { (*p).cargo })) {
                    continue;
                }
                let old = unsafe { (*p).waiting };
                let multiplier = unsafe { (*indspec).input_cargo_multiplier[ita][itp] };
                let product = i32::from(waiting).wrapping_mul(i32::from(multiplier));
                unsafe {
                    (*p).waiting = crate::math::clamp_to_u16(i64::from(
                        i32::from(old).wrapping_add(product / 256),
                    ));
                };
            }
            unsafe { (*a).waiting = 0 };
        }
    }
    unsafe {
        trigger_industry_randomisation(
            shell.cast(),
            owner,
            id,
            IndustryRandomTrigger::CargoReceived,
            services.shared().map().size_x(),
            services,
            resolver.lifecycle(),
        );
        trigger_industry_animation(
            owner,
            id,
            IndustryAnimationTrigger::CargoReceived,
            services.shared().map().size_x(),
            services,
        );
    }
}
/// `IndustryProductionCallback`'s `deref_ind_prod`: the register `field` names where the
/// group's values are indirect, else `field` itself.
#[allow(
    clippy::cast_sign_loss,
    reason = "deref_ind_prod passes its int field to GetRegister's uint as the original's implicit C++ integer conversion"
)]
fn deref_ind_prod(field: i32, use_register: bool) -> i32 {
    if use_register {
        crate::newgrf_spritegroup::get_register(field as u32)
    } else {
        field
    }
}
/// `it->waiting = ClampTo<uint16_t>(it->waiting - amount * multiplier)`, of
/// `IndustryProductionCallback`.
fn take_cargo(a: *mut Accepted, amount: i32, multiplier: i32) {
    // SAFETY: A live slot of the industry being produced for.
    unsafe {
        (*a).waiting = crate::math::clamp_to_u16(i64::from(
            i32::from((*a).waiting).wrapping_sub(amount.wrapping_mul(multiplier)),
        ));
    }
}
/// `it->waiting = ClampTo<uint16_t>(it->waiting + std::max(amount, 0) * multiplier)`, of
/// `IndustryProductionCallback`.
fn give_cargo(p: *mut Produced, amount: i32, multiplier: i32) {
    // SAFETY: A live slot of the industry being produced for.
    unsafe {
        (*p).waiting = crate::math::clamp_to_u16(i64::from(
            i32::from((*p).waiting).wrapping_add(amount.max(0).wrapping_mul(multiplier)),
        ));
    }
}
/// The `ShowErrorMessage` of `IndustryProductionCallback`'s two aborts: `STR_NEWGRF_BUGGY` with
/// the spec's file name, and `detail`.
fn show_production_callback_error(spec: *const IndustrySpec, detail: &EncodedString, s: &Services) {
    // SAFETY: A live spec, whose file the original dereferences.
    let grffile =
        unsafe { crate::newgrf::GRFFileRef::of(s.shared(), (*spec).grf_prop.grffile.cast()) };
    crate::error::show_error_message(
        &get_encoded_string(
            STR_NEWGRF_BUGGY,
            &[StringParameterData::String(grffile.filename())],
        ),
        detail,
        crate::error::WarningLevel::WL_WARNING,
        0,
        0,
        &EncodedString::default(),
        CompanyID::INVALID,
    );
}
/// `IndustryProductionCallback`'s error for a callback that repeats endlessly.
fn endless_production_callback_error(spec: *const IndustrySpec, s: &Services) {
    // SAFETY: A live spec.
    let name = u64::from(unsafe { (*spec).name });
    show_production_callback_error(
        spec,
        &get_encoded_string(
            STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
            &[StringParameterData::Empty, Integer(name)],
        ),
        s,
    );
}
/// `IndustryProductionCallback`'s error for a result marked invalid on load.
fn invalid_cargo_production_callback_error(
    spec: *const IndustrySpec,
    owner: *mut Industry,
    s: &Services,
) {
    // SAFETY: A live spec and owner.
    let (name, tile) = unsafe {
        (
            u64::from((*spec).name),
            u64::from(location_tile(owner).base()),
        )
    };
    show_production_callback_error(
        spec,
        &get_encoded_string(
            STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
            &[StringParameterData::Empty, Integer(name), Integer(tile)],
        ),
        s,
    );
}
/// `IndustryProductionCallback`, for the C++ facade.
///
/// # Safety
/// `i` is a live industry whose canonical owner is `owner`, and `services` the industry table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_production_callback(
    i: *mut c_void,
    owner: *mut Industry,
    reason: i32,
    services: *const Services,
) {
    industry_production_callback(i, owner, reason, unsafe { &*services });
}
/// `IndustryProductionCallback`: get the industry production callback and apply it to the
/// industry `i`. `reason` is the reason it is called (0 = incoming cargo, 1 = periodic tick
/// callback).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IndustryProductionCallback keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn industry_production_callback(
    i: *mut c_void,
    owner: *mut Industry,
    reason: i32,
    s: &Services,
) {
    let spec = spec_of(owner);
    let behaviour = spec_behaviour(spec);
    let mut object = resolver::IndustriesResolverObject::new(
        s.resolver(),
        &resolver::IndustriesResolverArgs::new(
            unsafe { location_tile(owner) },
            i.cast(),
            industry_type(owner),
        ),
    );
    if behaviour.test(IndustryBehaviour::ProdCallbackRandom) {
        object.base.callback_param1 = random(s);
    }
    let mut multiplier = 1;
    if behaviour.test(IndustryBehaviour::ProdMultiHandling) {
        multiplier = unsafe { i32::from((*fields(owner)).prod_level) };
    }
    object.base.callback_param2 = reason as u32;

    let common = s.shared().sprite_groups();
    for loop_ in 0u32.. {
        // limit the number of calls to break infinite loops.
        // 'loop' is provided as 16 bits to the newgrf, so abort when those are exceeded.
        if loop_ >= 0x10000 {
            // display error message; abort the function early, this error isn't critical and
            // will allow the game to continue to run
            endless_production_callback_error(spec, s);
            break;
        }

        sb(&mut object.base.callback_param2, 8, 16, loop_);
        let group = object.resolve_industry_production_sprite_group();
        if group.is_null() {
            break;
        }
        // SAFETY: The group the resolution returned, which lives until the loader's next reset.
        let group = unsafe { crate::newgrf_spritegroup::ProductionGroup::new(common, group) };

        if group.version() == 0xFF {
            // Result was marked invalid on load, display error message; abort the function
            // early, this error isn't critical and will allow the game to continue to run
            invalid_cargo_production_callback_error(spec, owner, s);
            break;
        }

        let deref = group.version() >= 1;

        if group.version() < 2 {
            // Callback parameters map directly to industry cargo slot indices
            for n in 0.. {
                if n >= group.num_input() || n >= accepted_count(owner) {
                    break;
                }
                let a = accepted(owner, n);
                if !is_valid_cargo_type(CargoType::from_base(unsafe { (*a).cargo })) {
                    continue;
                }
                take_cargo(
                    a,
                    deref_ind_prod(i32::from(group.subtract_input(n)), deref),
                    multiplier,
                );
            }
            for n in 0.. {
                if n >= group.num_output() || n >= produced_count(owner) {
                    break;
                }
                let p = produced(owner, n);
                if !is_valid_cargo_type(CargoType::from_base(unsafe { (*p).cargo })) {
                    continue;
                }
                give_cargo(
                    p,
                    deref_ind_prod(i32::from(group.add_output(n)), deref),
                    multiplier,
                );
            }
        } else {
            // Callback receives list of cargos to apply for, which need to have their cargo
            // slots in industry looked up
            for n in 0..group.num_input() {
                let Some(slot) = (unsafe { get_cargo_accepted(owner, group.cargo_input(n)) })
                else {
                    continue;
                };
                take_cargo(
                    accepted(owner, slot),
                    deref_ind_prod(i32::from(group.subtract_input(n)), deref),
                    multiplier,
                );
            }
            for n in 0..group.num_output() {
                let Some(slot) = (unsafe { get_cargo_produced(owner, group.cargo_output(n)) })
                else {
                    continue;
                };
                give_cargo(
                    produced(owner, slot),
                    deref_ind_prod(i32::from(group.add_output(n)), deref),
                    multiplier,
                );
            }
        }

        let again = deref_ind_prod(i32::from(group.again()), deref);
        if again == 0 {
            break;
        }

        sb(&mut object.base.callback_param2, 24, 8, again as u32);
    }

    set_window_dirty(
        WindowClass::WC_INDUSTRY_VIEW,
        WindowNumber::from(industry_index(i, s)),
    );
}

/// # Safety
/// Live builder record; resetting has no callback or allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_build_type_reset(fields: *mut BuildFields) {
    unsafe { (*fields).reset() };
}
/// # Safety
/// As `startup_industry_daily_changes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_daily_start(
    builder: *mut Builder,
    map_bits: u32,
    init_counter: u8,
) {
    unsafe { startup_industry_daily_changes(builder, map_bits, init_counter != 0) };
}
/// `StartupIndustryDailyChanges`: initialize the variables that will maintain the daily
/// industry change system. `init_counter` specifies if the counter is required to be
/// initialized.
///
/// # Safety
/// Live builder; native map-size preconditions constrain the original shift.
pub(crate) unsafe fn startup_industry_daily_changes(
    builder: *mut Builder,
    map_bits: u32,
    init_counter: bool,
) {
    let fields = build_fields(builder);
    unsafe {
        // After getting map size, it needs to be scaled appropriately and divided by 31,
        // which stands for the days in a month.
        // Using just 31 will make it so that a monthly reset (based on the real number of
        // days of that month) would not be needed.
        // Since it is based on "fractional parts", the leftover days will not make much of
        // a difference on the overall total number of changes performed
        (*fields).daily_increment = (1u32 << map_bits) / 31;
        // A new game or a savegame from an older version will require the counter to be
        // initialized
        if init_counter {
            (*fields).daily_counter = 0;
        }
    }
}

/// # Safety
/// Live owner with serial field-sized accesses. The facade placement-constructs
/// its native `TileArea` prefix once with pinned scalar layout; no reference spans a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_metadata(owner: *mut Industry) -> *mut Metadata {
    unsafe { ptr::addr_of_mut!((*owner).metadata) }
}
/// # Safety
/// Live owner. The returned full byte span stays valid until text mutation or
/// owner destruction. Copy or inspect it before any callback that can mutate it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_text(
    owner: *const Industry,
) -> crate::services::ByteSpan {
    let text = unsafe { &(*owner).text };
    crate::services::ByteSpan {
        data: text.as_ptr(),
        size: text.len(),
    }
}
/// # Safety
/// Live owner; text points to length initialized bytes, disjoint from this owner.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_text(
    owner: *mut Industry,
    text: *const u8,
    length: usize,
) {
    unsafe {
        set_text(
            owner,
            crate::services::ByteSpan {
                data: text,
                size: length,
            },
        );
    }
}
/// `ind->text.clear(); if (!text.empty()) ind->text = text;`.
/// # Safety
/// Live owner with no other borrow of its text; `text` is a live byte span.
pub(crate) unsafe fn set_text(owner: *mut Industry, text: crate::services::ByteSpan) {
    let target = unsafe { &mut (*owner).text };
    target.clear();
    if text.size != 0 {
        target.extend_from_slice(unsafe { std::slice::from_raw_parts(text.data, text.size) });
    }
}
/// # Safety
/// Live builder and valid original type. View ends before registry mutation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_registry_view(
    owner: *mut Builder,
    kind: u8,
) -> Slots {
    unsafe { view(&mut (*owner).registry[usize::from(kind)]) }
}
/// # Safety
/// Live builder and valid original type. No registry view survives this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_registry_insert(
    owner: *mut Builder,
    kind: u8,
    id: u16,
) {
    unsafe {
        industry_registry_insert(
            owner,
            IndustryType::from_base(kind),
            IndustryID::from_base(id),
        )
    };
}
/// `Industry::industries[type].insert(index)`: add the industry to its type's sorted
/// registry.
/// # Safety
/// Live builder and valid original type. No registry view survives this call.
pub(crate) unsafe fn industry_registry_insert(
    owner: *mut Builder,
    kind: IndustryType,
    id: IndustryID,
) {
    let registry = unsafe { &mut (*owner).registry[usize::from(kind.base())] };
    if let Err(index) = registry.binary_search(&id) {
        registry.insert(index, id);
    }
}
/// # Safety
/// Live builder and valid original type. No registry view survives this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_registry_erase(
    owner: *mut Builder,
    kind: u8,
    id: u16,
) {
    unsafe {
        industry_registry_erase(
            owner,
            IndustryType::from_base(kind),
            IndustryID::from_base(id),
        )
    };
}
/// `Industry::industries[type].erase(index)`: remove the industry from its type's
/// registry.
/// # Safety
/// Live builder and valid original type. No registry view survives this call.
pub(crate) unsafe fn industry_registry_erase(
    owner: *mut Builder,
    kind: IndustryType,
    id: IndustryID,
) {
    let registry = unsafe { &mut (*owner).registry[usize::from(kind.base())] };
    if let Ok(index) = registry.binary_search(&id) {
        registry.remove(index);
    }
}
/// # Safety
/// Live builder and valid original type. No registry view survives this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_registry_clear(owner: *mut Builder, kind: u8) {
    unsafe { (*owner).registry[usize::from(kind)].clear() };
}

/// `Industry::location.tile`, the one field of the location a caller reads.
///
/// # Safety
/// `owner` is a live industry's Rust owner, with no callback running during the read.
pub(crate) unsafe fn location_tile(owner: *const Industry) -> TileIndex {
    // SAFETY: As this function's contract; an immediate field read.
    TileIndex::from_base(unsafe { (*owner).metadata.tile })
}
/// SAFETY: Live serialized owner; no callback occurs while reading its cargoes.
#[allow(
    clippy::cast_possible_truncation,
    reason = "FindSubsidyIndustryCargoRoute counts the valid produced cargoes as uint"
)]
pub(crate) unsafe fn subsidy_produced_count(owner: *const Industry) -> u32 {
    unsafe { &(*owner).produced }
        .iter()
        .filter(|p| is_valid_cargo_type(CargoType::from_base(p.cargo)))
        .count() as u32
}
/// SAFETY: Original random cargo ordinal is less than the valid cargo count.
/// The slot of the valid produced cargo with ordinal `number`, or `None` when `number`
/// is not below the valid cargo count, where the original's loop ends without a match.
///
/// SAFETY: Live serialized owner.
pub(crate) unsafe fn subsidy_produced_slot(owner: *const Industry, number: u32) -> Option<usize> {
    unsafe { &(*owner).produced }
        .iter()
        .enumerate()
        .filter(|(_, p)| is_valid_cargo_type(CargoType::from_base(p.cargo)))
        .nth(number as usize)
        .map(|(slot, _)| slot)
}
/// The cargo, transported fraction and production of produced slot `slot` in last month,
/// read in that order.
///
/// SAFETY: Live serialized owner; `slot` is one of its produced slots.
pub(crate) unsafe fn subsidy_produced(owner: *const Industry, slot: usize) -> (CargoType, u8, u16) {
    let p = unsafe { &(&(*owner).produced)[slot] };
    let cargo_type = CargoType::from_base(p.cargo);
    let history = p.history[usize::from(LAST_MONTH)];
    let trans = history.pct_transported();
    let total = history.first;
    (cargo_type, trans, total)
}
/// `Industry::IsCargoAccepted(cargo)`.
///
/// SAFETY: Live serialized owner; same accepted-slot predicate as `IsCargoAccepted`.
pub(crate) unsafe fn subsidy_accepts(owner: *const Industry, cargo: CargoType) -> bool {
    unsafe { &(*owner).accepted }
        .iter()
        .any(|a| a.cargo == cargo.base())
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDIndustryAllocation" ["industry"] => crate::industry::Allocation {
        shell,
        owner,
        id,
    };
    "OpenTTDIndustryConflictKinds" ["industry"] => crate::industry::ConflictKinds {
        kinds,
    };
    "OpenTTDIndustryTransactionServices" ["industry"] => crate::industry::TransactionServices {
        population,
        town_position,
        industry,

        edge_distance,
        tile_height,
        set_company,
        temporary_shell,
        ignore_restrictions,
        can_allocate,
        allocate,
        local_company,
    };
    "OpenTTDIndustryTransactionContext" ["industry"] => crate::industry::TransactionContext {
        map,
        builder,
        production,
        generation,
        construction,
        tiles,
        commands,
        command_checks,
        costs,
        transaction,
    };
    "OpenTTDIndustryTilePolicyServices" ["industry"] => crate::industry::TilePolicyServices {
        object_in_way,
        destroy,
        command_checks,
    };
    "OpenTTDIndustryCostServices" ["industry"] => crate::industry::IndustryCostServices {
        zero,
        error,
        expense_money,
        success,
    };
    "OpenTTDIndustryCommandServices" ["industry"] => crate::industry::IndustryCommandServices {
        shared,
        get,
        owner,
        valid_company,
    };
    "OpenTTDIndustryTileAcceptance" ["industry"] => crate::industry::TileAcceptance {
        cargo,
        amount,
        accepts_all,
        accepts_callback,
        amount_callback,
    };
    "OpenTTDIndustryTileOwner" ["industry"] => crate::industry::TileIndustry {
        shell,
        owner,
    };
    "OpenTTDIndustryTileServices" ["industry"] => crate::industry::TileServices {
        shared,
        set_gfx,
        animation_loop,
        set_animation_loop,
        construction_counter,
        construction_stage,
        completed,
        set_completed,
        reset_construction,
        industry,
        industry_index,
        toffee_offset,
        transport,
        build_oilrig,
        pixel_max_z,
        resolver,
    };
    "OpenTTDIndustryPair" ["industry"] => Pair { first, second, };
    "Industry::ProducedHistory" ["industry"] => Pair { first => production, second => transported, };
    "Industry::AcceptedHistory" ["industry"] => Pair { first => accepted, second => waiting, };
    "OpenTTDIndustryCargoLists" ["industry"] => crate::industry::CargoLists {
        produced,
        accepted,
    };
    "OpenTTDIndustryLayoutTile" ["industry"] => crate::industry::LayoutTile {
        x,
        y,
        gfx,
    };
    "OpenTTDIndustryConstructionRequest" ["industry"] => crate::industry::ConstructionRequest {
        layout,
        town,
        layout_index,
        tile,
        size_x,
        size_y,
        id,
        random_bits,
        kind => type,
        founder,
    };
    "OpenTTDIndustryConstructionServices" ["industry"] => crate::industry::ConstructionServices {
        set_town,
        clear_tile,
        make_industry,
        set_construction_counter,
        set_construction_stage,
        translated_gfx,
    };
    "OpenTTDIndustryGenerationServices" ["industry"] => crate::industry::GenerationServices {
        environment,
        scale_by_land_proportion,
        set_progress,
        increase_progress,
    };
    "OpenTTDIndustryMetadata" ["industry"] => Metadata {
        tile,
        width,
        height,
        construction_date,
        random,
        kind => type,
        owner,
        random_colour,
        founder,
        construction_type,
        selected_layout,
        exclusive_supplier,
        exclusive_consumer,
    };
    "OpenTTDIndustryCleanupTile" ["industry"] => crate::industry::CleanupTile {
        industry,
        kind => type,
        oilrig,
    };
    "OpenTTDIndustryRandomisationSpec" ["industry"] => crate::industry::RandomisationSpec {
        gfx,
        enabled,
    };
    "OpenTTDIndustryLifecycleServices" ["industry"] => crate::industry::LifecycleServices {
        neutral_station,
        cleanup_tile,
        restoration,
        delete_oilrig,
        clear_docking,
        industry_field,
        disassociate_field,
        delete_storage,
        subsidies,
        cargo,
        randomisation_spec,
        random_triggers,
        set_random_triggers,
        random_bits,
        set_random_bits,

    };
    "OpenTTDIndustryFields" ["industry"] => Fields {
        valid_history,
        last_prod_year,
        counter,
        prod_level,
        was_cargo_delivered,
        ctlflags,
    };
    "OpenTTDIndustryBuildFields" ["industry"] => BuildFields {
        probability,
        min_number,
        target_count,
        max_wait,
        wait_count,
    };
    "OpenTTDIndustryBuilderFields" ["industry"] => BuilderFields {
        builddata,
        wanted_inds,
        daily_counter,
        daily_increment,
        sound_tile,
        sound_ctr,
    };
    "OpenTTDIndustrySlots" ["industry"] => Slots {
        data,
        size,
    };
    "Industry::ProducedCargo" ["industry"] => Produced {
        cargo,
        waiting,
        rate,
        history,
    };
    "Industry::AcceptedCargo" ["industry"] => Accepted {
        cargo,
        waiting,
        accumulated_waiting,
        last_accepted,
        history,
    };
    "OpenTTDIndustryServices" ["industry"] => Services {
        shared,
        next_tick,
        tick_trigger,
        scale_cargo,
        environment,
        farm_tile,

        make_field,
        fence_wanted,
        tile_completed,
        harvest,
        text,
        set_dirty,
        destroy,
        create,
        num_items,
        get,
        resolver,
        transaction,
        company_none,
        restore_company,
        directory_dirty,
    };
    "OpenTTDIndustryMap" ["industry"] => Map {
        size_x,
        size_y,
        landscape,
    };
    "OpenTTDIndustryEntry" ["industry"] => Entry {
        industry,
        owner,
        id,
    };
    "OpenTTDIndustryLocation" ["industry"] => TileArea {
        tile,
        w => width,
        h => height,
    };
    "OpenTTDIndustryFarmTile" ["industry"] => FarmTile {
        kind => type,
        snow,
        ground,
        grown,
    };
}

#[cfg(test)]
mod delivery_tests {
    use super::*;

    #[test]
    fn delivery_uses_first_valid_slot_and_preserves_history() {
        let mut industry = Industry {
            accepted: vec![
                Accepted {
                    cargo: 7,
                    waiting: 65530,
                    ..Accepted::default()
                },
                Accepted {
                    cargo: 7,
                    waiting: 42,
                    ..Accepted::default()
                },
                Accepted {
                    cargo: 255,
                    ..Accepted::default()
                },
            ],
            ..Industry::default()
        };
        let owner = &raw mut industry;
        unsafe {
            assert_eq!(get_cargo_accepted(owner, CargoType::from_base(7)), Some(0));
            assert_eq!(get_cargo_accepted(owner, CargoType::INVALID_CARGO), None);
            assert_eq!(get_cargo_accepted(owner, CargoType::from_base(8)), None);
            // Saturated stockpiles still create history and update last_accepted.
            for (pieces, amount, waiting, date) in [(20, 5, 65535, -12), (20, 0, 65535, 73)] {
                assert_eq!(
                    accept_delivery(owner, 0, pieces, || {
                        crate::timer_game_economy::EconomyDate::from_base(date)
                    }),
                    amount
                );
                assert_eq!(industry.accepted[0].waiting, waiting);
                assert_eq!(industry.accepted[0].last_accepted, date);
                assert_eq!(
                    (*industry.accepted[0].history)[usize::from(THIS_MONTH)].first,
                    5
                );
                assert_eq!(industry.accepted[1].waiting, 42);
                assert!(industry.accepted[1].history.is_null());
            }
            industry.accepted[0].waiting = 0;
            (*industry.accepted[0].history)[usize::from(THIS_MONTH)].first = 65530;
            let history = industry.accepted[0].history;
            assert_eq!(
                accept_delivery(owner, 0, 10, || {
                    crate::timer_game_economy::EconomyDate::from_base(99)
                }),
                10
            );
            assert_eq!(industry.accepted[0].history, history);
            assert_eq!((*history)[usize::from(THIS_MONTH)].first, 4);
            assert_eq!((*history)[usize::from(LAST_MONTH)].first, 0);
        }
    }
}

/// Native `industry.h::IndustryControlFlag`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryControlFlag(pub u8);
crate::enum_type::impl_underlying!(IndustryControlFlag, u8);

#[allow(non_upper_case_globals)]
impl IndustryControlFlag {
    /// Ignore rolls to decrease when evaluating industry production changes.
    pub const NoProductionDecrease: Self = Self(0);
    /// Ignore rolls to increase when evaluating industry production changes.
    pub const NoProductionIncrease: Self = Self(1);
    /// Prevent closure for production level or time since delivery, except an
    /// already announced closure.
    pub const NoClosure: Self = Self(2);
    /// Production level is externally controlled.
    pub const ExternalProdLevel: Self = Self(3);
    /// Native `IndustryControlFlag::End`.
    pub const End: Self = Self(4);
}

/// Native `IndustryControlFlags`; elements are `IndustryControlFlag` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryControlFlags(pub u8);
crate::strong_typedef_type::impl_base!(IndustryControlFlags, u8);
impl IndustryControlFlags {
    /// Native valid control bits.
    pub const MASK: u8 = (1 << IndustryControlFlag::End.0) - 1;
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Native bit set containing one element.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "EnumBitSet<IndustryControlFlag, uint8_t> stores the element bit in uint8_t"
    )]
    pub const fn from_element(element: IndustryControlFlag) -> Self {
        Self((1_u64 << element.0) as u8)
    }
    /// Native `BaseBitSet::Test`.
    #[must_use]
    pub const fn test(self, element: IndustryControlFlag) -> bool {
        (self.0 as u64) & (1_u64 << element.0) != 0
    }
    /// Native `BaseBitSet::IsValid`: no bit outside the defined flags is set.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 & !Self::MASK == 0
    }
    /// Native `BaseBitSet::Any`: whether any of the given values are set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Consecutive economy years without production before a processing industry may close.
pub const PROCESSING_INDUSTRY_ABANDONMENT_YEARS: crate::timer_game_economy::EconomyYear =
    crate::timer_game_economy::EconomyYear::from_base(5);
/// Production level indicating that the industry will actually close.
pub const PRODLEVEL_CLOSURE: u8 = 0;
/// Below this production level, the industry is set to be closing.
pub const PRODLEVEL_MINIMUM: u8 = 4;
/// Default level of a newly created industry.
pub const PRODLEVEL_DEFAULT: u8 = 16;
/// Industry running at full speed.
pub const PRODLEVEL_MAXIMUM: u8 = 128;

/// Native industry-directory invalidation reasons from `industry.h`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryDirectoryInvalidateWindowData(pub u8);
crate::enum_type::impl_underlying!(IndustryDirectoryInvalidateWindowData, u8);
impl IndustryDirectoryInvalidateWindowData {
    /// Rebuild the directory.
    pub const IDIWD_FORCE_REBUILD: Self = Self(0);
    /// Update for a production change.
    pub const IDIWD_PRODUCTION_CHANGE: Self = Self(1);
    /// Resort the directory.
    pub const IDIWD_FORCE_RESORT: Self = Self(2);
}

#[cfg(test)]
mod production_policy_tests {
    use super::*;
    use crate::industry_type::{INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS};
    use crate::newgrf_spritegroup;
    use std::cell::Cell;

    thread_local! {
        static RNG: Cell<u32> = const { Cell::new(0) };
        static DIRTY: Cell<u32> = const { Cell::new(0) };
        /// The station catchment table this thread's test stored: its shared table names
        /// this thread's map statics, so another test thread must not read it.
        static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
            const { Cell::new(ptr::null()) };
    }
    /// `Services::station_catchment`: the calling thread's `CATCHMENT`.
    extern "C" fn catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT.get()
    }
    extern "C" fn random(_: *mut c_void) -> u32 {
        let value = RNG.get();
        RNG.set(value + 1);
        value
    }
    extern "C" fn dirty(_: *mut c_void) {
        DIRTY.set(DIRTY.get() + 1);
    }
    extern "C" fn unexpected_next_tick(_: u32) -> Entry {
        unreachable!("unexpected Services::next_tick")
    }
    extern "C" fn unexpected_tick_trigger(_: *mut c_void) {
        unreachable!("unexpected Services::tick_trigger")
    }
    extern "C" fn unexpected_scale_cargo(_: u32) -> u32 {
        unreachable!("unexpected Services::scale_cargo")
    }
    extern "C" fn unexpected_farm_tile(_: u32) -> FarmTile {
        unreachable!("unexpected Services::farm_tile")
    }
    extern "C" fn unexpected_make_field(_: u32, _: u8, _: u8, _: u16) {
        unreachable!("unexpected Services::make_field")
    }
    extern "C" fn unexpected_fence_wanted(_: u32, _: u8) -> bool {
        unreachable!("unexpected Services::fence_wanted")
    }
    extern "C" fn unexpected_tile_completed(_: *mut c_void, _: u32) -> bool {
        unreachable!("unexpected Services::tile_completed")
    }
    extern "C" fn unexpected_harvest(_: u32) {
        unreachable!("unexpected Services::harvest")
    }
    extern "C" fn unexpected_destroy(_: *mut c_void) {
        unreachable!("unexpected Services::destroy")
    }
    extern "C" fn unexpected_create(_: u8, _: u8) -> *mut c_void {
        unreachable!("unexpected Services::create")
    }
    extern "C" fn unexpected_num_items() -> u32 {
        unreachable!("unexpected Services::num_items")
    }
    extern "C" fn unexpected_get(_: u16) -> *mut c_void {
        unreachable!("unexpected Services::get")
    }
    extern "C" fn unexpected_company_none() -> u8 {
        unreachable!("unexpected Services::company_none")
    }
    extern "C" fn unexpected_restore_company(_: u8) {
        unreachable!("unexpected Services::restore_company")
    }
    extern "C" fn unexpected_directory_dirty(_: u8) {
        unreachable!("unexpected Services::directory_dirty")
    }
    fn services(shared: &crate::services::Services) -> Services {
        Services {
            shared,
            next_tick: unexpected_next_tick,
            tick_trigger: unexpected_tick_trigger,
            scale_cargo: unexpected_scale_cargo,
            environment: ptr::null(),
            farm_tile: unexpected_farm_tile,
            make_field: unexpected_make_field,
            fence_wanted: unexpected_fence_wanted,
            tile_completed: unexpected_tile_completed,
            harvest: unexpected_harvest,
            text: ptr::null(),
            set_dirty: dirty,
            destroy: unexpected_destroy,
            create: unexpected_create,
            num_items: unexpected_num_items,
            get: unexpected_get,
            resolver: ptr::null(),
            transaction: ptr::null(),
            company_none: unexpected_company_none,
            restore_company: unexpected_restore_company,
            directory_dirty: unexpected_directory_dirty,
        }
    }

    // A run stores count, first pair, and per-pair uint32 deltas. Every pair is
    // expanded and checked; this is lossless compression, not a digest/sample.
    fn parameters(tokens: &[&str]) -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        for token in tokens {
            let fields: Vec<u32> = token.split(':').map(|v| v.parse().unwrap()).collect();
            assert_eq!(fields.len(), 5);
            assert!(fields[0] != 0);
            for n in 0..fields[0] {
                pairs.push((
                    fields[1].wrapping_add(n.wrapping_mul(fields[3])),
                    fields[2].wrapping_add(n.wrapping_mul(fields[4])),
                ));
            }
        }
        pairs
    }
    /// `ReportNewsProductionChangeIndustry`: the smooth increase or decrease headline with
    /// the cargo name, the industry and `abs(percent)`, as an industry news item whose type
    /// follows `WhoCanServiceIndustry` (nobody, for an industry with no station nearby).
    #[test]
    fn report_news_production_change_industry_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        extern "C" fn cargo_name(cargo: u8) -> u32 {
            0x900 + u32::from(cargo)
        }
        extern "C" fn industry_id(_: *mut tile::ShellHandle) -> IndustryID {
            IndustryID::from_base(12)
        }
        let shared = Box::leak(Box::new(crate::services::Services {
            cargo_name,
            station_catchment: catchment,
            ..crate::services::fixture(ptr::null_mut(), random)
        }));
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            industry_id,
            ..crate::test_tables::CATCHMENT
        })));
        let services = services(shared);
        let owner = Box::into_raw(Box::default());
        take();
        report_news_production_change_industry(
            ptr::null_mut(),
            owner,
            CargoType::from_base(3),
            25,
            &services,
        );
        report_news_production_change_industry(
            ptr::null_mut(),
            owner,
            CargoType::from_base(4),
            -40,
            &services,
        );
        let news = |id, cargo, percent| Effect::News {
            headline: encoded(id, &[Param::N(cargo), Param::N(12), Param::N(percent)]),
            r#type: NewsType::IndustryNobody,
            style: NewsStyle::Thin,
            flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
            ref1: NewsReference::Industry(IndustryID::from_base(12)),
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::Invalid,
        };
        assert_eq!(
            take(),
            [
                news(
                    STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_SMOOTH.base(),
                    0x903,
                    25
                ),
                news(
                    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_SMOOTH.base(),
                    0x904,
                    40
                ),
            ]
        );
        drop(unsafe { Box::from_raw(owner) });
    }

    /// The tables the news of an industry reach: its index (12) and owner through the
    /// station catchment, its town (5) through the transaction and resolver accessors.
    fn news_services(owner: *mut Industry) -> Services {
        use crate::test_tables::{unreachable1, unreachable2, unreachable3, unreachable4};
        thread_local! {
            static OWNER: std::cell::Cell<*mut Industry> = const { std::cell::Cell::new(ptr::null_mut()) };
        }
        extern "C" fn industry_id(_: *mut tile::ShellHandle) -> IndustryID {
            IndustryID::from_base(12)
        }
        extern "C" fn industry_owner(_: *mut tile::ShellHandle) -> *mut Industry {
            OWNER.get()
        }
        extern "C" fn town(_: *mut tile::ShellHandle) -> *const crate::town_type::TownHandle {
            ptr::dangling()
        }
        extern "C" fn town_id(_: *const crate::town_type::TownHandle) -> u16 {
            5
        }
        OWNER.set(owner);
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: ptr::null(),
                extended: ptr::null(),
                count: 0,
                assertions: true,
            },
            6,
        );
        let shared = Box::leak(Box::new(crate::services::Services {
            station_catchment: catchment,
            map: crate::map_func::fixture::statics(),
            ..crate::services::fixture(ptr::null_mut(), random)
        }));
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            industry_id,
            industry_owner,
            ..crate::test_tables::CATCHMENT
        })));
        let mut s = services(shared);
        s.resolver = Box::leak(Box::new(resolver::ResolverServices {
            shared,
            lifecycle: ptr::null(),
            tile: ptr::null(),
            get: unreachable1,
            clean_gfx: unreachable1,
            water_distance: unreachable2,
            town_tile: unreachable1,
            town_id,
            founder_info: unreachable1,
            psa: unreachable1,
            set_psa: unreachable2,
            unhandled: unreachable4,
            existing_town: unreachable1,
            make_town: unreachable3,
            town,
        }));
        s.transaction = Box::leak(Box::new(TransactionServices {
            population: unreachable1,
            town_position: unreachable1,
            industry: unreachable1,
            edge_distance: unreachable2,
            tile_height: unreachable1,
            set_company: unreachable1,
            temporary_shell: unreachable3,
            ignore_restrictions: crate::test_tables::unreachable0,
            can_allocate: crate::test_tables::unreachable0,
            allocate: unreachable1,
            local_company: crate::test_tables::unreachable0,
        }));
        s
    }
    /// The station catchment table `services`' shared table returns to this thread.
    fn stored_catchment(services: &Services) -> *const crate::station::CatchmentServices {
        (services.shared().station_catchment)()
    }
    /// Each thread's news tables return the catchment table that thread stored, whose map
    /// statics are its own: another test thread's `news_services` neither replaces it nor
    /// hands this thread its map statics.
    #[test]
    fn news_catchment_is_the_calling_threads_own() {
        let owner = Box::into_raw(Box::default());
        let services = news_services(owner);
        let saved = stored_catchment(&services);
        let other = std::thread::spawn(|| {
            let owner = Box::into_raw(Box::default());
            let services = news_services(owner);
            let table = stored_catchment(&services);
            assert_eq!(
                unsafe { (*(*table).shared).map },
                crate::map_func::fixture::statics()
            );
            drop(unsafe { Box::from_raw(owner) });
            table as usize
        })
        .join()
        .unwrap();
        assert_eq!(stored_catchment(&services), saved);
        assert_ne!(saved as usize, other);
        assert_eq!(
            unsafe { (*(*saved).shared).map },
            crate::map_func::fixture::statics()
        );
        drop(unsafe { Box::from_raw(owner) });
    }
    /// A `NewGRF` text as `MapGRFStringID` maps it (`MakeStringID(TEXT_TAB_NEWGRF_START, 1)`),
    /// above `STR_LAST_STRINGID`: a custom news text.
    fn custom_text() -> u32 {
        crate::strings_func::make_string_id(
            crate::strings_type::StringTab::TEXT_TAB_NEWGRF_START,
            crate::strings_type::StringIndexInTab::from_base(1),
        )
        .base()
    }
    /// An industry of type `kind`, which no other test uses, at tile 0x500 whose spec has
    /// `name` 0x77 and the given `new_industry_text`; the caller restores the spec.
    fn news_industry(kind: IndustryType, new_industry_text: u32) -> (*mut Industry, (u32, u32)) {
        let spec = crate::industrytype::get_industry_spec(kind);
        let saved = unsafe { ((*spec).name, (*spec).new_industry_text) };
        unsafe {
            (*spec).name = 0x77;
            (*spec).new_industry_text = new_industry_text;
        }
        let mut industry = Industry::default();
        industry.metadata.kind = kind.base();
        industry.metadata.tile = 0x500;
        (Box::into_raw(Box::new(industry)), saved)
    }
    fn restore_spec(kind: IndustryType, saved: (u32, u32)) {
        let spec = crate::industrytype::get_industry_spec(kind);
        unsafe {
            (*spec).name = saved.0;
            (*spec).new_industry_text = saved.1;
        }
    }

    /// `AdvertiseIndustryOpening`: a custom (`> STR_LAST_STRINGID`) text takes the spec name,
    /// `STR_TOWN_NAME` and the town; a built-in text the spec name and the town. Then the
    /// industry-open news item and the AI and game events.
    #[test]
    fn advertise_industry_opening_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        use crate::script_event_types::ScriptEvent;
        for (text, params) in [
            (
                custom_text(),
                vec![
                    Param::N(0x77),
                    Param::N(STR_TOWN_NAME.base().into()),
                    Param::N(5),
                ],
            ),
            (0x0800, vec![Param::N(0x77), Param::N(5)]),
        ] {
            let (owner, saved) = news_industry(IndustryType::from_base(201), text);
            let s = news_services(owner);
            take();
            policy::advertise(ptr::null_mut(), &s);
            let event = ScriptEvent::industry_open(IndustryID::from_base(12));
            assert_eq!(
                take(),
                [
                    Effect::News {
                        headline: encoded(text, &params),
                        r#type: NewsType::IndustryOpen,
                        style: NewsStyle::Thin,
                        flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
                        ref1: NewsReference::Industry(IndustryID::from_base(12)),
                        ref2: NewsReference::None,
                        data: None,
                        advice_type: AdviceType::Invalid,
                    },
                    Effect::AiBroadcastNewEvent(event, CompanyID::INVALID.base()),
                    Effect::GameNewEvent(event),
                ]
            );
            restore_spec(IndustryType::from_base(201), saved);
            drop(unsafe { Box::from_raw(owner) });
        }
    }

    /// The news of `ChangeIndustryProduction`. Closing raises the close events first, then a
    /// tile news item at `location.tile + TileDiffXY(1, 1)` whose headline takes
    /// `STR_FORMAT_INDUSTRY_NAME` (or `STR_TOWN_NAME` for a custom text), the town and the
    /// spec name. Otherwise a built-in text takes the industry and a custom one the town
    /// name, town and spec name, as an industry news item of the servicing category.
    #[test]
    fn change_industry_production_news_follows_the_original() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
        use crate::script_event_types::ScriptEvent;
        let flags = NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]);
        let item = |headline, r#type, ref1| Effect::News {
            headline,
            r#type,
            style: NewsStyle::Thin,
            flags,
            ref1,
            ref2: NewsReference::None,
            data: None,
            advice_type: AdviceType::Invalid,
        };
        let (owner, saved) = news_industry(IndustryType::from_base(200), 0x0800);
        let s = news_services(owner);
        let close = ScriptEvent::industry_close(IndustryID::from_base(12));
        let tile = NewsReference::Tile(TileIndex::from_base(0x500 + s.shared().map().size_x() + 1));
        let industry = NewsReference::Industry(IndustryID::from_base(12));
        take();
        change_industry_production_news(
            ptr::null_mut(),
            owner,
            StringID::from_base(0x0900),
            true,
            &s,
        );
        assert_eq!(
            take(),
            [
                Effect::AiBroadcastNewEvent(close, CompanyID::INVALID.base()),
                Effect::GameNewEvent(close),
                item(
                    encoded(
                        0x0900,
                        &[
                            Param::N(STR_FORMAT_INDUSTRY_NAME.base().into()),
                            Param::N(5),
                            Param::N(0x77)
                        ]
                    ),
                    NewsType::IndustryClose,
                    tile
                ),
            ]
        );
        change_industry_production_news(
            ptr::null_mut(),
            owner,
            StringID::from_base(custom_text()),
            true,
            &s,
        );
        assert_eq!(
            take(),
            [
                Effect::AiBroadcastNewEvent(close, CompanyID::INVALID.base()),
                Effect::GameNewEvent(close),
                item(
                    encoded(
                        custom_text(),
                        &[
                            Param::N(STR_TOWN_NAME.base().into()),
                            Param::N(5),
                            Param::N(0x77)
                        ]
                    ),
                    NewsType::IndustryClose,
                    tile
                ),
            ]
        );
        change_industry_production_news(
            ptr::null_mut(),
            owner,
            StringID::from_base(0x0900),
            false,
            &s,
        );
        assert_eq!(
            take(),
            [item(
                encoded(0x0900, &[Param::N(12)]),
                NewsType::IndustryNobody,
                industry
            )]
        );
        change_industry_production_news(
            ptr::null_mut(),
            owner,
            StringID::from_base(custom_text()),
            false,
            &s,
        );
        assert_eq!(
            take(),
            [item(
                encoded(
                    custom_text(),
                    &[
                        Param::N(STR_TOWN_NAME.base().into()),
                        Param::N(5),
                        Param::N(0x77)
                    ]
                ),
                NewsType::IndustryNobody,
                industry
            )]
        );
        restore_spec(IndustryType::from_base(200), saved);
        drop(unsafe { Box::from_raw(owner) });
    }

    /// `ClearTile_Industry` executed in the editor: the AI close event, then the game close
    /// event, then the industry's destruction, as the original's order.
    #[test]
    fn clear_tile_industry_closes_before_destroying() {
        use crate::news_func::testing::{Effect, take};
        use crate::script_event_types::ScriptEvent;
        use crate::test_tables::{unreachable0, unreachable1, unreachable2};
        use std::cell::RefCell;
        thread_local! {
            static OWNER: std::cell::Cell<*mut Industry> = const { std::cell::Cell::new(ptr::null_mut()) };
            static BEFORE_DESTROY: RefCell<Option<Vec<Effect>>> = const { RefCell::new(None) };
        }
        extern "C" fn tile_industry(_: u32) -> tile::TileIndustry {
            tile::TileIndustry {
                shell: ptr::null_mut(),
                owner: OWNER.get(),
            }
        }
        extern "C" fn destroy(_: *mut tile::ShellHandle) {
            BEFORE_DESTROY.with(|b| *b.borrow_mut() = Some(take()));
        }
        extern "C" fn expense(_: *mut IndustryCost, _: u8, _: i64) {}
        extern "C" fn yes() -> bool {
            true
        }
        let (owner, saved) = news_industry(IndustryType::from_base(202), 0x0800);
        OWNER.set(owner);
        let s = news_services(owner);
        let tiles = tile::TileServices {
            industry: tile_industry,
            shared: s.shared,
            ..crate::test_tables::INDUSTRY_TILES
        };
        let policy = tile::TilePolicyServices {
            object_in_way: unreachable2,
            destroy,
            command_checks: ptr::null(),
        };
        let costs = IndustryCostServices {
            zero: unreachable1,
            error: unreachable2,
            expense_money: expense,
            success: unreachable1,
        };
        let generation = GenerationServices {
            environment: crate::services::EnvironmentServices {
                editor: yes,
                freeform_edges: unreachable0,
            },
            scale_by_land_proportion: unreachable1,
            set_progress: crate::test_tables::unreachable3,
            increase_progress: unreachable2,
        };
        take();
        unsafe {
            tile::clear_tile_industry(
                ptr::null_mut(),
                TileIndex::from_base(0x500),
                crate::command_type::DoCommandFlags::from_element(
                    crate::command_type::DoCommandFlag::Execute,
                ),
                &raw const tiles,
                &raw const policy,
                &raw const costs,
                &raw const generation,
            );
        }
        let close = ScriptEvent::industry_close(IndustryID::from_base(12));
        assert_eq!(
            BEFORE_DESTROY.with(|b| b.borrow_mut().take()),
            Some(vec![
                Effect::AiBroadcastNewEvent(close, CompanyID::INVALID.base()),
                Effect::GameNewEvent(close),
            ])
        );
        assert_eq!(take(), []);
        restore_spec(IndustryType::from_base(202), saved);
        drop(unsafe { Box::from_raw(owner) });
    }

    /// `WhoCanServiceIndustry`'s 0, 1 and 2 select `IndustryNobody`, `IndustryOther` and
    /// `IndustryCompany`, as both original switches do.
    #[test]
    fn servicing_selects_the_original_news_types() {
        assert_eq!(
            servicing_news_type(Servicing::Nobody),
            NewsType::IndustryNobody
        );
        assert_eq!(
            servicing_news_type(Servicing::Other),
            NewsType::IndustryOther
        );
        assert_eq!(
            servicing_news_type(Servicing::Company),
            NewsType::IndustryCompany
        );
    }

    /// One corpus case's expected callback parameters, the calls made so far, the
    /// case's limit and amount, and the group the slot returns.
    struct Case {
        pairs: Vec<(u32, u32)>,
        calls: usize,
        limit: usize,
        amount: i32,
        again: i32,
        group: Box<newgrf_spritegroup::TestProductionGroup>,
    }
    thread_local! {
        static CASE: std::cell::RefCell<Option<Case>> = const { std::cell::RefCell::new(None) };
    }
    /// The industry type whose spec the corpus test borrows.
    const CORPUS_TYPE: IndustryType = IndustryType::from_base(203);
    /// The default group of the borrowed spec: any non-null address, since every group of the
    /// test's table is a native one answered by `production_group`, which checks that a live
    /// industry resolves this one and not `PURCHASE`.
    static ROOT: u8 = 0;
    static PURCHASE: u8 = 0;
    /// The live stand-in shell, its file and the industry it stands for.
    static SHELL: u8 = 0;
    static FILE: u8 = 0;
    const CORPUS_ID: IndustryID = IndustryID::from_base(9);
    thread_local! {
        static CORPUS_OWNER: Cell<*mut Industry> = const { Cell::new(ptr::null_mut()) };
    }
    extern "C" fn corpus_industry_id(shell: *mut tile::ShellHandle) -> IndustryID {
        assert_eq!(shell, (&raw const SHELL).cast_mut().cast());
        CORPUS_ID
    }
    extern "C" fn corpus_owner(shell: *mut tile::ShellHandle) -> *mut Industry {
        assert_eq!(shell, (&raw const SHELL).cast_mut().cast());
        CORPUS_OWNER.get()
    }
    extern "C" fn corpus_town(_: *mut tile::ShellHandle) -> *const crate::town_type::TownHandle {
        ptr::null()
    }
    extern "C" fn corpus_file_name(file: *const c_void) -> crate::services::ByteSpan {
        assert_eq!(file, (&raw const FILE).cast());
        crate::services::ByteSpan {
            data: b"corpus.grf".as_ptr(),
            size: 10,
        }
    }
    /// The case's errors and industry-window repaints since the last call; each error is
    /// checked against `expected`, the warning of the case's abort.
    fn corpus_effects(expected: Option<&crate::news_func::testing::Effect>) -> (u32, u32) {
        let errors = crate::news_func::testing::take();
        for error in &errors {
            assert_eq!(Some(error), expected, "the production callback's warning");
        }
        let windows = crate::window_func::testing::take();
        let dirty = crate::window_func::testing::Effect::SetWindowDirty(
            WindowClass::WC_INDUSTRY_VIEW,
            WindowNumber::from(CORPUS_ID),
        );
        assert!(windows.iter().all(|e| *e == dirty), "{windows:?}");
        (
            u32::try_from(errors.len()).unwrap(),
            u32::try_from(windows.len()).unwrap(),
        )
    }
    /// The resolution of the root group: the case's next callback parameters are checked
    /// and counted; past the case's limit it resolves to nothing, else to the case's
    /// production group, whose indirect amounts it writes to the temporary registers the
    /// group's members name.
    unsafe extern "C" fn production_group(
        root: *const newgrf_spritegroup::SpriteGroup,
        ro: *mut newgrf_spritegroup::ResolverObject,
    ) -> newgrf_spritegroup::ResultValue {
        assert_eq!(root, (&raw const ROOT).cast());
        // SAFETY: The record being resolved.
        let parameters = unsafe { ((*ro).callback_param1, (*ro).callback_param2) };
        CASE.with_borrow_mut(|case| {
            let case = case.as_mut().expect("a corpus case");
            assert_eq!(
                case.pairs.get(case.calls),
                Some(&parameters),
                "callback {}",
                case.calls
            );
            case.calls += 1;
            if case.calls > case.limit {
                return newgrf_spritegroup::ResolverResult::Monostate.into();
            }
            if case.group.version >= 1 && case.group.version != 0xFF {
                // `DoResolve` cleared the temporary registers before this resolution.
                for n in 0..3 {
                    newgrf_spritegroup::set_register(n, case.amount);
                    newgrf_spritegroup::set_register(n + 3, case.amount);
                }
                newgrf_spritegroup::set_register(6, case.again);
            }
            let group = ptr::from_ref(&*case.group).cast();
            newgrf_spritegroup::ResolverResult::IndustryProductionSpriteGroup(group).into()
        })
    }
    const PRODUCTION_TABLE: newgrf_spritegroup::Services =
        newgrf_spritegroup::production_table(production_group);
    extern "C" fn production_table() -> *const newgrf_spritegroup::Services {
        &PRODUCTION_TABLE
    }

    /// A corpus case's industry of the borrowed type: production level `level`, and three
    /// accepted and three produced slots, the first of each of cargo `cargo`.
    fn corpus_industry(cargo: u8, level: u8) -> Industry {
        let mut industry = Industry::default();
        industry.metadata.kind = CORPUS_TYPE.base();
        industry.fields.prod_level = level;
        for (cargo, waiting) in [(cargo, 65535), (255, 15), (3, 1)] {
            industry.accepted.push(Accepted {
                cargo,
                waiting,
                ..Accepted::default()
            });
        }
        for (cargo, waiting) in [(cargo, 65535), (255, 15), (8, 1)] {
            industry.produced.push(Produced {
                cargo,
                waiting,
                ..Produced::default()
            });
        }
        industry
    }
    /// Make this thread's station-catchment table read the corpus's stand-in shell.
    fn install_corpus_catchment(shared: &crate::services::Services) {
        CATCHMENT.set(Box::leak(Box::new(crate::station::CatchmentServices {
            shared,
            industry_id: corpus_industry_id,
            industry_owner: corpus_owner,
            ..crate::test_tables::CATCHMENT
        })));
    }
    /// The fields of the borrowed spec the corpus sets: its behaviour, file and default and
    /// purchase groups.
    type CorpusSpec = (u32, *const c_void, *const c_void, *const c_void);
    /// Replace the borrowed spec's corpus fields in place; return the previous ones and the
    /// spec's name.
    #[allow(
        unsafe_code,
        reason = "field-sized accesses to the borrowed spec of the process-wide table"
    )]
    fn swap_corpus_spec(fields: CorpusSpec) -> (CorpusSpec, u32) {
        use crate::newgrf_commons::StandardSpriteGroup;
        let group = |group: StandardSpriteGroup| usize::try_from(group.to_underlying()).unwrap();
        let (default, purchase) = (
            group(StandardSpriteGroup::Default),
            group(StandardSpriteGroup::Purchase),
        );
        let spec = crate::industrytype::get_industry_spec(CORPUS_TYPE);
        // SAFETY: The spec table lives for the process; only this test uses this type, and
        // each access is one field.
        unsafe {
            let props = &raw mut (*spec).grf_prop;
            let previous = (
                std::mem::replace(&mut (*spec).behaviour, fields.0),
                std::mem::replace(&mut (*props).grffile, fields.1),
                std::mem::replace(&mut (*props).spritegroups[default], fields.2),
                std::mem::replace(&mut (*props).spritegroups[purchase], fields.3),
            );
            (previous, (*spec).name)
        }
    }
    /// The warning `IndustryProductionCallback` shows for a version-0xFF group, or for an
    /// endless repeat otherwise: `STR_NEWGRF_BUGGY` with the file name, and the detail with an
    /// empty first parameter, the spec's name and, for the invalid cargo, the tile.
    fn corpus_warning(version: u8, name: u32, tile: u32) -> crate::news_func::testing::Effect {
        use crate::news_func::testing::{Param, encoded};
        let (detail, numbers) = if version == 0xFF {
            (
                STR_NEWGRF_BUGGY_INVALID_CARGO_PRODUCTION_CALLBACK,
                vec![Param::N(u64::from(name)), Param::N(u64::from(tile))],
            )
        } else {
            (
                STR_NEWGRF_BUGGY_ENDLESS_PRODUCTION_CALLBACK,
                vec![Param::N(u64::from(name))],
            )
        };
        let mut detailed_msg = encoded(detail.base(), &numbers);
        // The empty first parameter: its separator alone, after the ID.
        detailed_msg.insert(
            "\u{E001}".len() + format!("{:x}", detail.base()).len(),
            0x1E,
        );
        crate::news_func::testing::Effect::ShowErrorMessage {
            summary_msg: encoded(STR_NEWGRF_BUGGY.base(), &[Param::S(b"corpus.grf")]),
            detailed_msg,
            wl: crate::error::WarningLevel::WL_WARNING.to_underlying(),
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: CompanyID::INVALID.base(),
        }
    }
    /// One corpus case: the expected callback parameters `pairs`, the case's limit and amount,
    /// and its production group of `version`, whose first slots are of cargo `cargo`.
    fn corpus_case(
        pairs: Vec<(u32, u32)>,
        version: u8,
        limit: usize,
        amount: i32,
        cargo: u8,
    ) -> Case {
        // For version 0 the members are the amounts themselves; for versions 1 and 2 they
        // name the registers `production_group` writes.
        let mut subtract_input = [0; INDUSTRY_NUM_INPUTS];
        subtract_input[..3].copy_from_slice(&[0, 1, 2]);
        let mut add_output = [0; INDUSTRY_NUM_OUTPUTS];
        add_output[..3].copy_from_slice(&[3, 4, 5]);
        let mut cargo_input = [CargoType::from_base(0); INDUSTRY_NUM_INPUTS];
        cargo_input[..3].copy_from_slice(&[
            CargoType::from_base(cargo),
            CargoType::from_base(255),
            CargoType::from_base(7),
        ]);
        let mut cargo_output = [CargoType::from_base(0); INDUSTRY_NUM_OUTPUTS];
        cargo_output[..3].copy_from_slice(&[
            CargoType::from_base(cargo),
            CargoType::from_base(255),
            CargoType::from_base(9),
        ]);
        Case {
            pairs,
            calls: 0,
            limit,
            amount,
            again: if limit == 1 { 0 } else { 0x123 },
            group: Box::new(newgrf_spritegroup::TestProductionGroup {
                version,
                num_input: 3,
                subtract_input,
                cargo_input,
                num_output: 3,
                add_output,
                cargo_output,
                again: 6,
            }),
        }
    }
    /// `IndustryProductionCallback` over the original's complete corpus: each case's group
    /// resolves through the production path, a Rust-built `IndustriesResolverObject` over a
    /// spec whose behaviour and root group the case sets.
    #[test]
    fn production_callback_matches_complete_original_corpus() {
        let _temp_store = newgrf_spritegroup::temp_store_lock();
        let shared = crate::services::Services {
            station_catchment: catchment,
            grf_file_name: corpus_file_name,
            sprite_groups: production_table,
            ..crate::services::fixture(ptr::null_mut(), random)
        };
        install_corpus_catchment(&shared);
        let mut services = services(&shared);
        let resolver = resolver::ResolverServices {
            shared: &raw const shared,
            town: corpus_town,
            ..crate::test_tables::INDUSTRY_RESOLVER
        };
        services.resolver = &raw const resolver;
        let (saved, name) = swap_corpus_spec((
            0,
            (&raw const FILE).cast(),
            (&raw const ROOT).cast(),
            (&raw const PURCHASE).cast(),
        ));
        corpus_effects(None);
        let oracle = crate::oracle::parse(include_str!("industry/production-oracle.txt"));
        let section = &oracle["I"];
        assert_eq!(section.len(), 4480, "Industry policy case count");
        // Mixed-radix enumeration preserves the complete 4 x 5 x 4 x 4 x 2 x 7
        // input nest, including its exact original order.
        for checked in 0..4480 {
            let version = [0, 1, 2, 255][checked / 1120];
            let level = [0, 4, 16, 128, 255][(checked / 224) % 5];
            let behaviour = [0, 1 << 14, 1 << 15, 3 << 14][(checked / 56) % 4];
            let limit = [0, 1, 3, 65536][(checked / 14) % 4];
            let reason = [0, 1][(checked / 7) % 2];
            let amount = [i32::MIN, -65536, -1, 0, 1, 65536, i32::MAX][checked % 7];
            let line = section.case(checked).expect("missing Industry policy case");
            let tokens: Vec<_> = line.split_whitespace().collect();
            let expected: Vec<u32> = tokens[..10].iter().map(|v| v.parse().unwrap()).collect();
            let pairs = parameters(&tokens[10..]);
            assert_eq!(pairs.len(), expected[9] as usize);
            let cargo = if amount == i32::MAX {
                254
            } else if amount == i32::MIN {
                64
            } else {
                2
            };
            swap_corpus_spec((
                behaviour,
                (&raw const FILE).cast(),
                (&raw const ROOT).cast(),
                (&raw const PURCHASE).cast(),
            ));
            CASE.set(Some(corpus_case(pairs, version, limit, amount, cargo)));
            let mut industry = corpus_industry(cargo, level);
            RNG.set(0x1234_5678);
            CORPUS_OWNER.set(&raw mut industry);
            let shell = (&raw const SHELL).cast_mut().cast();
            industry_production_callback(shell, &raw mut industry, reason, &services);
            let warning = corpus_warning(version, name, industry.metadata.tile);
            let (errors, dirty) = corpus_effects(Some(&warning));
            let case = CASE.take().expect("a corpus case");
            assert_eq!(
                case.calls,
                case.pairs.len(),
                "case {checked}: truncated callbacks"
            );
            let actual = [
                RNG.get(),
                errors,
                dirty,
                u32::from(industry.accepted[0].waiting),
                u32::from(industry.accepted[1].waiting),
                u32::from(industry.accepted[2].waiting),
                u32::from(industry.produced[0].waiting),
                u32::from(industry.produced[1].waiting),
                u32::from(industry.produced[2].waiting),
            ];
            assert_eq!(
                actual,
                expected[..9],
                "case {checked} (version {version} level {level} behaviour {behaviour} limit {limit} reason {reason} amount {amount}): state/effects"
            );
        }
        swap_corpus_spec(saved);
    }
}
