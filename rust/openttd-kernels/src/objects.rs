/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The bodies of `object_cmd.cpp` other than the drawing, `GetTileDesc_Object` and
//! `ClickTile_Object`; the non-drawing bodies of `newgrf_object.cpp` (the availability tests,
//! `ObjectScopeResolver`, `ObjectResolverObject`, `GetObjectCallback` and the animation
//! triggers); `Object`'s type counts of `object_base.h`; and `_cleared_object_areas` with
//! `FindClearedObject`.
//!
//! `Object` stays in its native pool; `ObjectSpec` is Rust's (`newgrf_object.rs`), read in
//! place. [`ObjectServices`] reaches each `Object` member a body reads or writes through a leaf
//! that returns the member's address, and each native lookup or operation through a leaf of
//! its own. Contract: every entry runs with the game-state mutex held and the tables
//! installed; an `Object` address is live from the lookup or allocation that returns it until
//! `delete_object`, and an `ObjectSpec` address for as long as the specs are neither reset nor
//! grown, which no entry does, and nothing writes a spec while an entry reads it. Rust loads
//! and stores through an address at the original's point and holds no reference across a
//! call, and no address is used after the deletion of its object.
use crate::cargo_type::{CargoArray, CargoLabel, CargoType, CargoTypes};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, MAX_COMPANIES, Owner};
use crate::debug::debug;
use crate::economy_type::Price;
use crate::game_state::GameState;
use crate::genworld::GenWorldProgress;
use crate::map_func::Map;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_base::AnimationBase;
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, ObjectCallbackMask, ObjectCallbackMasks,
};
use crate::newgrf_object::{ObjectFlag, ObjectFlags, ObjectSpec};
use crate::newgrf_spritegroup::{
    NativeResolverObject, NativeScopeResolver, RegisterSpan, ResolverClass, ResolverObject,
    ResolverObjectMethods, ResolverScopes, ScopeClass, ScopeData, ScopeResolver,
    VarSpriteGroupScope,
};
use crate::object_type::{ObjectAnimationTrigger, ObjectID, ObjectType};
use crate::openttd::GameMode;
use crate::raw_field::read_field;
use crate::services::{CommandCost, CommandCostServices, CommandServices, Cost, Services};
use crate::services_assert::{native_assert, native_check};
use crate::slope_type::{Foundation, Slope};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_ALREADY_BUILT, STR_ERROR_BUILD_OBJECT_LIMIT_REACHED, STR_ERROR_CAN_T_BUILD_ON_WATER,
    STR_ERROR_COMPANY_HEADQUARTERS_IN, STR_ERROR_FLAT_LAND_REQUIRED,
    STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION, STR_ERROR_MUST_BE_BUILT_ON_WATER,
    STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST, STR_ERROR_MUST_FOUND_TOWN_FIRST,
    STR_ERROR_OBJECT_IN_THE_WAY, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB, STR_ERROR_TOO_MANY_OBJECTS,
    STR_ERROR_YOU_ALREADY_OWN_IT,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::{TileArea, TileIterator};
use crate::timer_game_calendar::CalendarDate;
use crate::town::resolver::{RustTownHolder, TownHolder};
use crate::town_type::TownHandle;
use crate::water_map::WaterClass;
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::ptr;

/// `Object`: an object, such as transmitter, on the map. Native.
#[repr(C)]
pub struct Object {
    _private: [u8; 0],
}

/// The value at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized load of a live native member")]
fn load<T: Copy>(member: *const T) -> T {
    // SAFETY: The module contract: the leaf returned the address of a live record's member.
    unsafe { member.read() }
}

/// `spec->badges`, borrowed for one synchronous read.
#[expect(unsafe_code, reason = "a borrow of a live spec's badge vector alone")]
fn object_spec_badges(spec: *const ObjectSpec) -> crate::newgrf_specs::BadgeSpan {
    // SAFETY: The module contract: a spec address is live until the next reset or growth of
    // the specs, which no object body makes, and nothing writes a spec while one reads it;
    // the borrow covers the vector field alone and ends with the view's construction.
    unsafe { (*spec).badges.badge_view() }
}

/// `spec->grf_prop.GetSpriteGroup(entity_exists)`.
#[expect(unsafe_code, reason = "a borrow of a live spec's GRF properties alone")]
fn object_spec_sprite_group(
    spec: *const ObjectSpec,
    entity_exists: bool,
) -> *const crate::newgrf_spritegroup::SpriteGroup {
    // SAFETY: As for `object_spec_badges`; the borrow covers the properties alone.
    unsafe { (*spec).grf_prop.sprite_group(entity_exists) }
}

/// `ObjectSpec::GetByTile`: get the specification associated with a tile.
fn spec_get_by_tile(s: &ObjectServices, tile: TileIndex) -> *const ObjectSpec {
    ObjectSpec::get((s.get_object_type)(tile))
}

/// Store `value` at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized store to a live native member")]
fn store<T>(member: *mut T, value: T) {
    // SAFETY: The module contract: the leaf returned the address of a live record's member.
    unsafe { member.write(value) }
}

/// A table the object table links to.
#[allow(unsafe_code, reason = "an immutable process-lifetime native table")]
fn table<'a, T>(link: *const T) -> &'a T {
    // SAFETY: The module contract: every link of the installed tables is a live table.
    unsafe { &*link }
}

/// `Object::counts` and `_cleared_object_areas`, the two globals of `object_cmd.cpp`.
struct State {
    /// `Object::counts`: number of objects per type ingame.
    counts: [u16; ObjectType::NUM_OBJECTS.base() as usize],
    /// `_cleared_object_areas`: removed objects during the execution or test runs of the
    /// current command.
    cleared_object_areas: Vec<ClearedObjectArea>,
}

static STATE: GameState<State> = GameState::new(State {
    counts: [0; ObjectType::NUM_OBJECTS.base() as usize],
    cleared_object_areas: Vec::new(),
});

/// The globals, for one statement that calls nothing.
#[allow(
    unsafe_code,
    reason = "the process-wide globals under the game-state mutex"
)]
fn with_state<T>(body: impl FnOnce(&mut State) -> T) -> T {
    // SAFETY: The module contract: the game-state mutex is held and `body` calls nothing that
    // reenters this module, so the borrow is the only one.
    body(unsafe { &mut *STATE.get() })
}

/// `Object::IncTypeCount`: increment the count of objects for this type. `type` is below
/// `NUM_OBJECTS`.
pub(crate) fn inc_type_count(r#type: ObjectType) {
    native_check!(r#type < ObjectType::NUM_OBJECTS);
    with_state(|s| {
        let count = &mut s.counts[usize::from(r#type.base())];
        *count = count.wrapping_add(1);
    });
}

/// `Object::DecTypeCount`: decrement the count of objects for this type. `type` is below
/// `NUM_OBJECTS`.
pub(crate) fn dec_type_count(r#type: ObjectType) {
    native_check!(r#type < ObjectType::NUM_OBJECTS);
    with_state(|s| {
        let count = &mut s.counts[usize::from(r#type.base())];
        *count = count.wrapping_sub(1);
    });
}

/// `Object::GetTypeCount`: get the count of objects for this type. `type` is below
/// `NUM_OBJECTS`.
pub(crate) fn get_type_count(r#type: ObjectType) -> u16 {
    native_check!(r#type < ObjectType::NUM_OBJECTS);
    with_state(|s| s.counts[usize::from(r#type.base())])
}

/// `Object::ResetTypeCounts`: resets object counts.
pub(crate) fn reset_type_counts() {
    with_state(|s| s.counts.fill(0));
}

/// `Object::ResetTypeCounts`, for the native facade.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_counts_reset() {
    reset_type_counts();
}

/// `Object::IncTypeCount`, for the native facade.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_count_increment(r#type: u16) {
    inc_type_count(ObjectType::from_base(r#type));
}

/// `Object::DecTypeCount`, for the native facade.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_count_decrement(r#type: u16) {
    dec_type_count(ObjectType::from_base(r#type));
}

/// `Object::GetTypeCount`, for the native facade.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_count(r#type: u16) -> u16 {
    get_type_count(ObjectType::from_base(r#type))
}

/// `ClearedObjectArea`: keeps track of removed objects during execution/testruns of commands.
#[derive(Clone, Copy)]
pub(crate) struct ClearedObjectArea {
    /// The first tile being cleared, which then causes the whole object to be cleared.
    first_tile: TileIndex,
    /// The area of the object.
    area: TileArea,
}

/// `_cleared_object_areas.clear()`, at the top-level command's start.
pub(crate) fn clear_areas() {
    with_state(|s| s.cleared_object_areas.clear());
}

/// The copy of `_cleared_object_areas` the industry transaction takes.
pub(crate) fn snapshot_areas() -> Vec<ClearedObjectArea> {
    with_state(|s| s.cleared_object_areas.clone())
}

/// `_cleared_object_areas = std::move(object_areas)`, the industry transaction's restore.
pub(crate) fn restore_areas(areas: Vec<ClearedObjectArea>) {
    with_state(|s| s.cleared_object_areas = areas);
}

/// `FindClearedObject`: find the entry in `_cleared_object_areas` which occupies a certain
/// tile. Returns the occupying entry's index, the stable form of the original's pointer, or
/// `None`. `map` is the map's dimensions.
pub(crate) fn find_cleared_object(map: Map, tile: TileIndex) -> Option<usize> {
    let ta = TileArea::new(tile, 1, 1);
    with_state(|s| {
        s.cleared_object_areas
            .iter()
            .position(|coa| coa.area.intersects(ta, map))
    })
}

/// `coa->first_tile` of the entry at `index`, which `find_cleared_object` or
/// `emplace_cleared_object` returned.
pub(crate) fn first_tile(index: usize) -> TileIndex {
    with_state(|s| s.cleared_object_areas[index].first_tile)
}

/// `_cleared_object_areas.size()`.
pub(crate) fn cleared_object_areas_len() -> usize {
    with_state(|s| s.cleared_object_areas.len())
}

/// `coa->first_tile = first_tile` of the entry at `index`, which `find_cleared_object` or
/// `emplace_cleared_object` returned.
pub(crate) fn set_first_tile(index: usize, first_tile: TileIndex) {
    with_state(|s| s.cleared_object_areas[index].first_tile = first_tile);
}

/// `_cleared_object_areas.emplace_back(first_tile, area)`; returns the new entry's index.
pub(crate) fn emplace_cleared_object(first_tile: TileIndex, area: TileArea) -> usize {
    with_state(|s| {
        s.cleared_object_areas
            .push(ClearedObjectArea { first_tile, area });
        s.cleared_object_areas.len() - 1
    })
}

/// The hidden entry of `CmdBuildTunnel`, for the kept objects fixture.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HiddenArea {
    /// The entry's index.
    pub index: usize,
    /// The entry's `first_tile` before it was hidden.
    pub first_tile: TileIndex,
}

/// `coa != nullptr && coa->first_tile != tile` of `FindClearedObject(tile)`, for the kept
/// objects fixture.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_indirectly_cleared_abi(tile: TileIndex, log_x: u32) -> u8 {
    let coa = find_cleared_object(Map::from_log_x(log_x), tile);
    u8::from(coa.is_some_and(|coa| first_tile(coa) != tile))
}

/// `CmdBuildTunnel`'s hiding of its end tile, for the kept objects fixture.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_tunnel_hide(tile: TileIndex, log_x: u32) -> HiddenArea {
    hide_for_tunnel(Map::from_log_x(log_x), tile)
}

/// `CmdBuildTunnel`'s hiding of `end_tile` from the terraforming command: mark the tile as
/// already cleared, for all tiles (like trees), not only objects. Returns the entry's index,
/// which stays valid while the terraforming command appends further items, with its old
/// `first_tile`.
pub(crate) fn hide_for_tunnel(map: Map, end_tile: TileIndex) -> HiddenArea {
    let tile = end_tile;
    let index = find_cleared_object(map, tile)
        .unwrap_or_else(|| emplace_cleared_object(tile, TileArea::new(tile, 1, 1)));
    let first_tile = first_tile(index);
    set_first_tile(index, TileIndex::INVALID_TILE);
    HiddenArea { index, first_tile }
}

/// `CmdBuildTunnel`'s restoring of its end tile, for the kept objects fixture.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_object_restore_first(hidden: HiddenArea) {
    restore_after_tunnel(hidden);
}

/// `_cleared_object_areas[(uint)coa_index].first_tile = old_first_tile` of `CmdBuildTunnel`.
pub(crate) fn restore_after_tunnel(hidden: HiddenArea) {
    set_first_tile(hidden.index & u32::MAX as usize, hidden.first_tile);
}

/// The native leaves of the object bodies. Each member leaf returns the member's address.
#[repr(C)]
pub struct ObjectServices {
    /// The town authority table, for `_cheats.magic_bulldozer.value` and `Town::index`.
    pub authority: *const crate::town::AuthorityServices,
    /// `&o->build_date`.
    pub build_date: extern "C" fn(*mut Object) -> *mut CalendarDate,
    /// `Object::CanAllocateItem()`.
    pub can_allocate_item: extern "C" fn() -> bool,
    /// The cargo packet table.
    pub cargo: *const crate::cargo_storage::Services,
    /// `&o->colour`.
    pub colour: extern "C" fn(*mut Object) -> *mut u8,
    /// The command table.
    pub command: *const CommandServices,
    /// The company table.
    pub company: *const crate::company::Services,
    /// The command result table.
    pub cost: *const CommandCostServices,
    /// `delete o`.
    pub delete_object: extern "C" fn(*mut Object),
    /// `Object::GetByTile(tile)`.
    pub get_by_tile: extern "C" fn(TileIndex) -> *mut Object,
    /// `c->GetCompanyRecolourOffset(LS_DEFAULT, use_secondary)`.
    pub get_company_recolour_offset:
        extern "C" fn(*const crate::company_type::OpenTTDCompany, bool) -> u8,
    /// `GetObjectIndex(tile)`.
    pub get_object_index: extern "C" fn(TileIndex) -> ObjectID,
    /// `GetObjectRandomBits(tile)`.
    pub get_object_random_bits: extern "C" fn(TileIndex) -> u8,
    /// `GetObjectType(tile)`, with its assertion that the tile is an object tile.
    pub get_object_type: extern "C" fn(TileIndex) -> ObjectType,
    /// `&o->index`.
    pub index: extern "C" fn(*mut Object) -> *const ObjectID,
    /// `&o->location`.
    pub location: extern "C" fn(*mut Object) -> *mut TileArea,
    /// `MakeObject(tile, owner, index, wc, random)`.
    pub make_object: extern "C" fn(TileIndex, Owner, ObjectID, WaterClass, u8),
    /// `new Object(type, town, location, build_date, view)`.
    pub new_object: extern "C" fn(
        ObjectType,
        *mut TownHandle,
        *const TileArea,
        CalendarDate,
        u8,
    ) -> *mut Object,
    /// `Object::Iterate(from)`'s next object.
    pub next: extern "C" fn(u32) -> crate::company::PoolCursor,
    /// The resolver table.
    pub resolver: *const ResolverServices,
    /// The water restoration table.
    pub restoration: *const crate::water::RestorationServices,
    /// The shared table.
    pub shared: *const Services,
    /// `&o->town`.
    pub town: extern "C" fn(*mut Object) -> *mut *mut TownHandle,
    /// The town table, for `SetWindowDirty(WC_TOWN_AUTHORITY, ...)`.
    pub towns: *const crate::town::Leaves,
    /// `&o->type`.
    pub r#type: extern "C" fn(*mut Object) -> *mut ObjectType,
    /// `&o->view`.
    pub view: extern "C" fn(*mut Object) -> *mut u8,
}

/// The native leaves of the C++-built `ObjectResolverObject`.
#[repr(C)]
pub struct ResolverServices {
    /// `town_scope.has_value()` of a C++-built `ObjectResolverObject`: the scope, or null.
    pub existing_town: extern "C" fn(*mut NativeResolverObject) -> *mut NativeScopeResolver,
    /// `town_scope.emplace(*this, t, readonly)` of a C++-built `ObjectResolverObject`.
    pub make_town:
        extern "C" fn(*mut NativeResolverObject, *mut TownHandle, bool) -> *mut NativeScopeResolver,
}

/// The tables the object bodies share.
#[derive(Clone, Copy)]
struct Ctx<'a> {
    /// The object table.
    s: &'a ObjectServices,
    /// The shared table.
    shared: &'a Services,
}

impl<'a> Ctx<'a> {
    /// The context of the object table `s`.
    fn new(s: &'a ObjectServices) -> Self {
        Self {
            s,
            shared: table(s.shared),
        }
    }
    /// The map, as the bodies read it in place.
    fn map(self) -> crate::map_func::World<'a> {
        crate::map_func::World::new(self.shared)
    }
    /// The command table.
    fn commands(self) -> &'a CommandServices {
        table(self.s.command)
    }
    /// The company table.
    fn company(self) -> &'a crate::company::Services {
        table(self.s.company)
    }
    /// The town authority table.
    fn authority(self) -> &'a crate::town::AuthorityServices {
        table(self.s.authority)
    }
    /// A native command result.
    fn cost(self, slot: *mut CommandCost) -> Cost<'a> {
        Cost(slot, table(self.s.cost))
    }
    /// `_current_company`.
    fn current_company(self) -> CompanyID {
        CompanyID::from_base((self.shared.current_company)())
    }
    /// `Company::Get(index)`.
    fn company_get(self, index: CompanyID) -> crate::company::CompanyRef {
        crate::company::CompanyRef::get(self.company().identity, index)
    }
    /// `SetWindowDirty(WC_TOWN_AUTHORITY, t->index)`.
    fn dirty_town_authority(self, t: *mut TownHandle) {
        let index = self.authority().index(t);
        (table(self.s.towns).dirty_authority)(u32::from(index.base()));
    }
    /// `&t->statues` of the town `t`.
    #[allow(unsafe_code, reason = "the address of a live town owner's field")]
    fn statues(self, t: *mut TownHandle) -> *mut crate::company_type::CompanyMask {
        let fields = crate::town::simulation((self.shared.town_owner)(t));
        // SAFETY: `fields` addresses the live town owner's simulation fields; `CompanyMask` is
        // its transparent `uint16_t`.
        unsafe { ptr::addr_of_mut!((*fields).statues).cast() }
    }
}

/// `&c->build_object_limit` of a live company.
#[allow(unsafe_code, reason = "the address of a live company's finance member")]
fn build_object_limit(company: crate::company::CompanyRef) -> *mut u32 {
    // SAFETY: The company's finance record is live.
    unsafe { ptr::addr_of_mut!((*company.finances).build_object_limit) }
}

/// `_object_mngr.GetID(grf_local_id, grfid)`.
#[allow(unsafe_code, reason = "the native manager's live owner")]
fn object_mngr_get_id(grf_local_id: u16, grfid: u32) -> u16 {
    // SAFETY: The manager's owner lives for the process.
    unsafe { (*crate::override_manager::object_mngr()).get_id(grf_local_id, grfid) }
}

/// `o->location.tile`: one field-sized load from the object's location member.
#[allow(unsafe_code, reason = "the address of a live object's member field")]
pub(crate) fn location_tile(s: &ObjectServices, o: *mut Object) -> TileIndex {
    // SAFETY: The module contract: the leaf returns the address of a live object's member.
    load(unsafe { ptr::addr_of!((*(s.location)(o)).tile) })
}

/// `IsObjectType` (`object_map.h`): check whether the object on a tile is of a specific type.
/// `t` is an object tile.
fn is_object_type(c: Ctx<'_>, t: TileIndex, r#type: ObjectType) -> bool {
    (c.s.get_object_type)(t) == r#type
}

/// `IsObjectTypeTile` (`object_map.h`): check whether a tile is an object tile of a specific
/// type.
fn is_object_type_tile(c: Ctx<'_>, t: TileIndex, r#type: ObjectType) -> bool {
    c.map().is_tile_type(t, TileType::MP_OBJECT) && is_object_type(c, t, r#type)
}

/// `TileArea(tile, GB(spec->size, HasBit(view, 0) ? 4 : 0, 4), GB(spec->size, HasBit(view, 0)
/// ? 0 : 4, 4))`: the area an object of `size` takes at `tile` in `view`.
fn object_area(tile: TileIndex, size: u8, view: u8) -> TileArea {
    let rotated = crate::bitmath_func::has_bit(view, 0);
    TileArea::new(
        tile,
        u16::from(crate::bitmath_func::gb_u8(
            size,
            if rotated { 4 } else { 0 },
            4,
        )),
        u16::from(crate::bitmath_func::gb_u8(
            size,
            if rotated { 0 } else { 4 },
            4,
        )),
    )
}

/// `ObjectSpec::GetBuildCost`: get the cost for building a structure of this type.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn get_build_cost(c: Ctx<'_>, spec: *const ObjectSpec) -> i64 {
    get_spec_price(
        c,
        spec,
        Price::PR_BUILD_OBJECT,
        read_field!(spec, build_cost_multiplier),
    )
}

/// `ObjectSpec::GetClearCost`: get the cost for clearing a structure of this type.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn get_clear_cost(c: Ctx<'_>, spec: *const ObjectSpec) -> i64 {
    get_spec_price(
        c,
        spec,
        Price::PR_CLEAR_OBJECT,
        read_field!(spec, clear_cost_multiplier),
    )
}

/// `GetPrice(price, multiplier, spec->grf_prop.grffile, 0)`.
#[expect(unsafe_code, reason = "a spec's file, which is live or null")]
fn get_spec_price(c: Ctx<'_>, spec: *const ObjectSpec, price: Price, multiplier: u8) -> i64 {
    let cost_factor = u32::from(multiplier);
    let grffile = read_field!(spec, grf_prop.grffile).cast();
    // SAFETY: A spec's file is a live record or null.
    let grffile = unsafe { GRFFileRef::new(c.shared, grffile) };
    crate::economy_func::get_price(c.shared, price, cost_factor, grffile, 0)
}

/// `ObjectSpec::IsEverAvailable`: check whether the object might be available at some point
/// in this game with the current game mode.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn is_ever_available(s: &ObjectServices, spec: *const ObjectSpec) -> bool {
    let shared = table(s.shared);
    crate::newgrf_object::is_enabled(spec)
        && read_field!(spec, climate).test(shared.settings().landscape())
        && !read_field!(spec, flags).test(
            if crate::session::game_mode() != GameMode::GM_EDITOR && !crate::genworld::generating()
            {
                ObjectFlag::OnlyInScenedit
            } else {
                ObjectFlag::OnlyInGame
            },
        )
}

/// `ObjectSpec::WasEverAvailable`: check whether the object was available at some point in
/// the past or present in this game with the current game mode.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn was_ever_available(s: &ObjectServices, spec: *const ObjectSpec) -> bool {
    is_ever_available(s, spec)
        && crate::timer_game_common::calendar_date() > read_field!(spec, introduction_date)
}

/// `ObjectSpec::IsAvailable`: check whether the object is available at this time.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn is_available(s: &ObjectServices, spec: *const ObjectSpec) -> bool {
    was_ever_available(s, spec)
        && (crate::timer_game_common::calendar_date() < read_field!(spec, end_of_life_date)
            || read_field!(spec, end_of_life_date) < read_field!(spec, introduction_date) + 365)
}

/// `ObjectSpec::IsEverAvailable`, for the native member.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_ever_available_abi(
    s: *const ObjectServices,
    spec: *const ObjectSpec,
) -> u8 {
    // SAFETY: The caller passes the installed table.
    u8::from(is_ever_available(unsafe { &*s }, spec))
}

/// `ObjectSpec::WasEverAvailable`, for the native member.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_was_available_abi(
    s: *const ObjectServices,
    spec: *const ObjectSpec,
) -> u8 {
    // SAFETY: The caller passes the installed table.
    u8::from(was_ever_available(unsafe { &*s }, spec))
}

/// `ObjectSpec::IsAvailable`, for the native member.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_available_abi(
    s: *const ObjectServices,
    spec: *const ObjectSpec,
) -> u8 {
    // SAFETY: The caller passes the installed table.
    u8::from(is_available(unsafe { &*s }, spec))
}

/// `BuildObject`: actually build the object. `type` is the type of object to build, `tile`
/// the tile to build the northern tile of the object on, `owner` the owner of the object,
/// `town` the town the tile is related with (null for the closest) and `view` the view for
/// the object. All preconditions for building the object at that location are met, e.g.
/// slope and clearness of tiles are checked.
#[allow(
    unsafe_code,
    reason = "the water table and the station callees, with the module's live tables"
)]
pub(crate) fn build_object(
    s: &ObjectServices,
    r#type: ObjectType,
    tile: TileIndex,
    owner: Owner,
    town: *mut TownHandle,
    view: u8,
) {
    let c = Ctx::new(s);
    let spec = ObjectSpec::get(r#type);

    let ta = object_area(tile, read_field!(spec, size), view);
    let town = if town.is_null() {
        crate::town::spatial::calc_closest_town_from_tile(c.shared, tile, u32::MAX).cast_mut()
    } else {
        town
    };
    let o = (s.new_object)(
        r#type,
        town,
        &raw const ta,
        crate::timer_game_common::calendar_date(),
        view,
    );

    // If nothing owns the object, the colour will be random. Otherwise
    // get the colour from the company's livery settings.
    if owner == Owner::OWNER_NONE {
        store((s.colour)(o), c.shared.random().to_le_bytes()[0]);
    } else {
        let company = c.company_get(owner).company;
        store(
            (s.colour)(o),
            (s.get_company_recolour_offset)(company, true),
        );
    }

    // If the object wants only one colour, then give it that colour.
    if !read_field!(spec, flags).test(ObjectFlag::Uses2CC) {
        store((s.colour)(o), load((s.colour)(o)) & 0xF);
    }

    if read_field!(spec, callback_mask).test(ObjectCallbackMask::Colour) {
        let res = get_object_callback(
            &ObjectResolverArgs {
                callback: CallbackID::CBID_OBJECT_COLOUR,
                param1: u32::from(load((s.colour)(o))),
                ..ObjectResolverArgs::new(spec, o, tile)
            },
            RegisterSpan::EMPTY,
        );
        if res != CALLBACK_FAILED {
            if res >= 0x100 {
                crate::newgrf_commons::error_unknown_callback_result(
                    read_field!(spec, grf_prop.grfid),
                    CallbackID::CBID_OBJECT_COLOUR,
                    res,
                );
            }
            store(
                (s.colour)(o),
                crate::bitmath_func::gb_u16(res, 0, 8).to_le_bytes()[0],
            );
        }
    }

    native_assert!(!load((s.town)(o)).is_null());

    let map = c.map();
    for t in ta.tiles(map.dimensions) {
        // SAFETY: the getter lends the process-lifetime water table.
        let water = unsafe { &*(c.shared.water_services)() };
        if map.is_water_tile(t) {
            crate::water::Flood::new(&map, water).clear_neighbour_non_flooding_states(t);
        }
        if map.has_tile_water_ground(t) {
            water.invalidate_water_region(c.shared, t);
        }
        let wc = if map.is_water_tile(t) {
            map.get_water_class(t)
        } else {
            WaterClass::Invalid
        };
        // Update company infrastructure counts for objects build on canals owned by nobody.
        if wc == WaterClass::Canal
            && owner != Owner::OWNER_NONE
            && (map.is_tile_owner(t, Owner::OWNER_NONE) || map.is_tile_owner(t, Owner::OWNER_WATER))
        {
            // SAFETY: `Company::Get(owner)->infrastructure` of a live company.
            unsafe {
                CompanyInfrastructure::add_water(CompanyInfrastructure::get(c.shared, owner), 1);
            }
            (c.commands().infrastructure_dirty)(owner.base());
        }
        let remove = map.is_docking_tile(t);
        let index = load((s.index)(o));
        (s.make_object)(t, owner, index, wc, c.shared.random().to_le_bytes()[0]);
        if remove {
            // SAFETY: The station table is live.
            unsafe { crate::station_cmd::remove_docking_tile((c.shared.station_commands)(), t) };
        }
        (c.shared.mark_dirty)(t.base());
    }

    inc_type_count(r#type);
    if read_field!(spec, flags).test(ObjectFlag::Animation) {
        trigger_object_animation(c, o, ObjectAnimationTrigger::Built, spec);
    }
    crate::witness::hit(crate::witness::OBJECT_BUILD);
}

/// `BuildObject`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_build(
    s: *const ObjectServices,
    r#type: ObjectType,
    tile: TileIndex,
    owner: Owner,
    town: *mut TownHandle,
    view: u8,
) {
    // SAFETY: The caller passes the installed table.
    build_object(unsafe { &*s }, r#type, tile, owner, town, view);
}

/// `IncreaseCompanyHQSize`: increase the HQ size. `tile` is the (northern) tile of the
/// company HQ.
fn increase_company_hq_size(c: Ctx<'_>, tile: TileIndex) {
    let ta = load((c.s.location)((c.s.get_by_tile)(tile)));
    for t in ta.tiles(c.map().dimensions) {
        // We encode the company HQ size in the animation state.
        let map = c.map();
        map.set_animation_frame(t, map.get_animation_frame(t).wrapping_add(1));
        (c.shared.mark_dirty)(t.base());
    }
    crate::witness::hit(crate::witness::OBJECT_HQ_GROW);
}

/// `GetCompanyHQSize`: get the size of the HQ. `tile` is the (northern) tile of the company
/// HQ.
fn get_company_hq_size(c: Ctx<'_>, tile: TileIndex) -> u8 {
    // We encode the company HQ size in the animation state.
    c.map().get_animation_frame(tile)
}

/// `UpdateCompanyHQ`: update the `CompanyHQ` to the state associated with the given score.
/// `tile` is the (northern) tile of the company HQ, or `INVALID_TILE`, and `score` the
/// current (performance) score of the company.
pub(crate) fn update_company_hq(s: &ObjectServices, tile: TileIndex, score: u32) {
    if tile == TileIndex::INVALID_TILE {
        return;
    }

    let mut val = 0_u8;
    if score >= 170 {
        val += 1;
    }
    if score >= 350 {
        val += 1;
    }
    if score >= 520 {
        val += 1;
    }
    if score >= 720 {
        val += 1;
    }

    while get_company_hq_size(Ctx::new(s), tile) < val {
        increase_company_hq_size(Ctx::new(s), tile);
    }
}

/// `UpdateCompanyHQ`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_update_hq(
    s: *const ObjectServices,
    tile: TileIndex,
    score: u32,
) {
    // SAFETY: The caller passes the installed table.
    update_company_hq(unsafe { &*s }, tile, score);
}

/// `UpdateObjectColours`: updates the colour of the object whenever a company changes. `c` is
/// the company the company colour changed of, and `index` its `c->index`.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn update_object_colours(
    s: &ObjectServices,
    c: *const crate::company_type::OpenTTDCompany,
    index: CompanyID,
) {
    let ctx = Ctx::new(s);
    crate::company::pool_items(s.next, |cursor| {
        let obj = cursor.item.cast::<Object>();
        let location = location_tile(s, obj);
        let owner = ctx.map().owner(location);
        // Not the current owner, so colour doesn't change.
        if owner != index {
            return;
        }

        let spec = spec_get_by_tile(s, location);
        // Using the object colour callback, so not using company colour.
        if read_field!(spec, callback_mask).test(ObjectCallbackMask::Colour) {
            return;
        }

        let use_secondary = read_field!(spec, flags).test(ObjectFlag::Uses2CC);
        store(
            (s.colour)(obj),
            (s.get_company_recolour_offset)(c, use_secondary),
        );
    });
    crate::witness::hit(crate::witness::OBJECT_COLOURS);
}

/// `UpdateObjectColours`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_colours(
    s: *const ObjectServices,
    c: *const crate::company_type::OpenTTDCompany,
    index: u8,
) {
    // SAFETY: The caller passes the installed table.
    update_object_colours(unsafe { &*s }, c, CompanyID::from_base(index));
}

crate::abi::shared_records! {
    fn abi_record;
    /// Arguments of `CmdBuildObject`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdBuildObject" ["object"] => pub struct CmdBuildObject {
        /// tile where the object will be located
        pub tile: TileIndex,
        /// the object type to build
        pub r#type: ObjectType,
        /// the view for the object
        pub view: u8,
    }
    /// Arguments of `CmdBuildObjectArea`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdBuildObjectArea" ["object"] => pub struct CmdBuildObjectArea {
        /// end tile of area dragging
        pub tile: TileIndex,
        /// start tile of area dragging
        pub start_tile: TileIndex,
        /// the object type to build
        pub r#type: ObjectType,
        /// the view for the object
        pub view: u8,
        /// Whether to use the Orthogonal (0) or Diagonal (1) iterator.
        pub diagonal: bool,
    }
    /// The command results `CmdBuildObject` fills: its own and those of the commands it
    /// calls.
    #[derive(Clone, Copy)]
    "OpenTTDBuildObjectCosts" ["object"] => pub struct BuildObjectCosts {
        /// The command's result.
        pub out: *mut CommandCost => "OpenTTDCommandCost *",
        /// The result of a called command or check.
        pub tmp: *mut CommandCost => "OpenTTDCommandCost *",
        /// The result of a check inside a called body.
        pub aux: *mut CommandCost => "OpenTTDCommandCost *",
    }
    /// The command results `CmdBuildObjectArea` fills.
    #[derive(Clone, Copy)]
    "OpenTTDBuildObjectAreaCosts" ["object"] => pub struct BuildObjectAreaCosts {
        /// The command's result.
        pub out: *mut CommandCost => "OpenTTDCommandCost *",
        /// `ret`, the result of each `CMD_BUILD_OBJECT`.
        pub ret: *mut CommandCost => "OpenTTDCommandCost *",
        /// The result of a command or check inside `CmdBuildObject`.
        pub tmp: *mut CommandCost => "OpenTTDCommandCost *",
        /// The result of a check inside a body `CmdBuildObject` calls.
        pub aux: *mut CommandCost => "OpenTTDCommandCost *",
        /// `last_error`.
        pub last: *mut CommandCost => "OpenTTDCommandCost *",
    }
    /// `ObjectScopeResolver`'s members: the object scope of an `ObjectResolverObject`.
    #[derive(Clone, Copy)]
    "OpenTTDObjectScope" ["object_scope"] => pub struct ObjectScope {
        /// The object the callback is ran for.
        pub obj: *mut Object => "Object *",
        /// Specification of the object type.
        pub spec: *const ObjectSpec => "const ObjectSpec *",
        /// The tile related to the object.
        pub tile: TileIndex,
        /// The view of the object.
        pub view: u8,
    }
    /// The arguments of `ObjectResolverObject`'s constructor, under its parameter names.
    #[derive(Clone, Copy)]
    "OpenTTDObjectResolverArgs" ["object"] => pub struct ObjectResolverArgs {
        /// Specification of the object type.
        pub spec: *const ObjectSpec => "const ObjectSpec *",
        /// Object being resolved.
        pub obj: *mut Object => "Object *",
        /// %Tile of the object.
        pub tile: TileIndex,
        /// View of the object.
        pub view: u8,
        /// Callback ID.
        pub callback: CallbackID => "CallbackID",
        /// First parameter (var 10) of the callback.
        pub param1: u32,
        /// Second parameter (var 18) of the callback.
        pub param2: u32,
    }
}

/// The command results of a body: its own, and the slots of the bodies it calls.
#[derive(Clone, Copy)]
struct Costs<'a> {
    /// The body's result.
    out: Cost<'a>,
    /// The result of a called command or check.
    tmp: Cost<'a>,
    /// The result of a check inside a called body.
    aux: Cost<'a>,
}

impl<'a> Costs<'a> {
    /// The results of the record `costs`.
    fn of(c: Ctx<'a>, costs: &BuildObjectCosts) -> Self {
        Self {
            out: c.cost(costs.out),
            tmp: c.cost(costs.tmp),
            aux: c.cost(costs.aux),
        }
    }
}

/// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)`, into `out`.
fn landscape_clear(c: Ctx<'_>, out: Cost<'_>, flags: DoCommandFlags, tile: TileIndex) {
    crate::landscape_cmd::clear_command(c.commands(), out.0, tile, flags);
}

/// `CmdBuildObject`: build an object object. `flags` is the type of operation; the result is
/// the cost of this operation or an error.
#[allow(
    clippy::too_many_lines,
    reason = "one original command body, kept whole in its order"
)]
#[allow(
    unsafe_code,
    reason = "the unfinished station check and the company's live finance record"
)]
fn cmd_build_object(c: Ctx<'_>, costs: Costs<'_>, flags: DoCommandFlags, args: &CmdBuildObject) {
    let CmdBuildObject { tile, r#type, view } = *args;
    let Costs {
        out: cost,
        tmp,
        aux,
    } = costs;
    let s = c.s;
    let map = c.map();
    cost.set(0);

    if usize::from(r#type.base()) >= ObjectSpec::count() {
        return cost.error(StringID::INVALID_STRING_ID);
    }
    let spec = ObjectSpec::get(r#type);
    if crate::session::game_mode() == GameMode::GM_NORMAL
        && !is_available(s, spec)
        && !crate::genworld::generating()
    {
        return cost.error(StringID::INVALID_STRING_ID);
    }
    if (crate::session::game_mode() == GameMode::GM_EDITOR || crate::genworld::generating())
        && !was_ever_available(s, spec)
    {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    if read_field!(spec, flags).test(ObjectFlag::OnlyInScenedit)
        && ((!crate::genworld::generating() && crate::session::game_mode() != GameMode::GM_EDITOR)
            || c.current_company() != Owner::OWNER_NONE)
    {
        return cost.error(StringID::INVALID_STRING_ID);
    }
    if read_field!(spec, flags).test(ObjectFlag::OnlyInGame)
        && (crate::genworld::generating()
            || crate::session::game_mode() != GameMode::GM_NORMAL
            || c.current_company() > MAX_COMPANIES)
    {
        return cost.error(StringID::INVALID_STRING_ID);
    }
    if view >= read_field!(spec, views) {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    if !(s.can_allocate_item)() {
        return cost.error(STR_ERROR_TOO_MANY_OBJECTS);
    }
    if (c.shared.town_count)() == 0 {
        return cost.error(STR_ERROR_MUST_FOUND_TOWN_FIRST);
    }

    let ta = object_area(tile, read_field!(spec, size), view);
    for t in ta.tiles(map.dimensions) {
        if !map.is_valid_tile(t) {
            // Might be off the map
            return cost.error(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB);
        }
    }

    if r#type == ObjectType::OBJECT_OWNED_LAND {
        // Owned land is special as it can be placed on any slope.
        landscape_clear(c, tmp, flags, tile);
        cost.add_cost_from(tmp);
    } else {
        // Check the surface to build on. At this time we can't actually execute the
        // the CLEAR_TILE commands since the newgrf callback later on can check
        // some information about the tiles.
        let allow_water = read_field!(spec, flags)
            .any(ObjectFlags::from_element(ObjectFlag::BuiltOnWater).set(ObjectFlag::NotOnLand));
        let allow_ground = !read_field!(spec, flags).test(ObjectFlag::NotOnLand);
        for t in ta.tiles(map.dimensions) {
            if map.has_tile_water_ground(t) {
                if !allow_water {
                    return cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
                }
                if map.is_water_tile(t) {
                    // Can't build on water owned by another company.
                    let o = map.owner(t);
                    if o != Owner::OWNER_NONE && o != Owner::OWNER_WATER {
                        tmp.ownership(c.commands(), o, t);
                        cost.add_cost_from(tmp);
                    }

                    // If freeform edges are disabled, don't allow building on edge tiles.
                    if !c.shared.settings().freeform_edges()
                        && (!crate::math::is_inside_mm(
                            map.dimensions.tile_x(t) as usize,
                            1,
                            (map.dimensions.max_x() - 1) as usize,
                        ) || !crate::math::is_inside_mm(
                            map.dimensions.tile_y(t) as usize,
                            1,
                            (Map::max_y(map.size_y()) - 1) as usize,
                        ))
                    {
                        return cost.error(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP);
                    }

                    // However, the tile has to be clear of vehicles.
                    tmp.no_vehicle(c.commands(), t);
                    cost.add_cost_from(tmp);
                } else {
                    // Normal water tiles don't have to be cleared. For all other tile types clear
                    // the tile but leave the water.
                    let reset = flags
                        .reset(DoCommandFlag::NoWater)
                        .reset(DoCommandFlag::Execute);
                    landscape_clear(c, tmp, reset, t);
                    cost.add_cost_from(tmp);
                }
            } else {
                if !allow_ground {
                    return cost.error(STR_ERROR_MUST_BE_BUILT_ON_WATER);
                }
                // For non-water tiles, we'll have to clear it before building.

                // When relocating HQ, allow it to be relocated (partial) on itself.
                if !(r#type == ObjectType::OBJECT_HQ
                    && map.is_tile_type(t, TileType::MP_OBJECT)
                    && map.is_tile_owner(t, c.current_company())
                    && is_object_type(c, t, ObjectType::OBJECT_HQ))
                {
                    landscape_clear(c, tmp, flags.reset(DoCommandFlag::Execute), t);
                    cost.add_cost_from(tmp);
                }
            }
        }

        // So, now the surface is checked... check the slope of said surface.
        let (slope, mut allowed_z) = map.tile_slope_z(tile);
        if slope != Slope::SLOPE_FLAT {
            allowed_z += 1;
        }

        for t in ta.tiles(map.dimensions) {
            let mut callback = CALLBACK_FAILED;
            let mut regs100 = [0_i32; 16];
            if read_field!(spec, callback_mask).test(ObjectCallbackMask::SlopeCheck) {
                let diff = t - tile;
                callback = get_object_callback(
                    &ObjectResolverArgs {
                        callback: CallbackID::CBID_OBJECT_LAND_SLOPE_CHECK,
                        param1: u32::from(map.tile_slope(t).to_underlying()),
                        param2: map.dimensions.tile_y(diff) << 4 | map.dimensions.tile_x(diff),
                        view,
                        ..ObjectResolverArgs::new(spec, ptr::null_mut(), t)
                    },
                    RegisterSpan::from(&mut regs100[..]),
                );
                crate::witness::hit(crate::witness::OBJECT_SLOPE_CALLBACK);
            }

            if callback == CALLBACK_FAILED {
                // SAFETY: The station table is live and `tmp` is this call's result.
                unsafe {
                    crate::station_cmd::check_buildable_tile(
                        (c.shared.station_commands)(),
                        tmp.0,
                        t,
                        crate::direction_type::DiagDirections::EMPTY,
                        &mut allowed_z,
                        false,
                        false,
                    );
                }
                cost.add_cost_from(tmp);
            } else {
                // The meaning of bit 10 is inverted for a grf version < 8.
                let grffile = read_field!(spec, grf_prop.grffile).cast();
                // SAFETY: The callback resolved, so the spec has its live file.
                let file = unsafe { GRFFileRef::of(c.shared, grffile) };
                if file.grf_version() < 8 {
                    crate::bitmath_func::toggle_bit16(&mut callback, 10);
                }
                (c.shared.get_error_message_from_location_callback_result)(
                    tmp.0,
                    callback,
                    regs100.as_ptr(),
                    regs100.len(),
                    grffile,
                    STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION,
                );
                if tmp.failed() {
                    return cost.take(tmp);
                }
            }
        }

        if flags.test(DoCommandFlag::Execute) {
            // This is basically a copy of the loop above with the exception that we now
            // execute the commands and don't check for errors, since that's already done.
            for t in ta.tiles(map.dimensions) {
                if map.has_tile_water_ground(t) {
                    if !map.is_water_tile(t) {
                        landscape_clear(c, tmp, flags.reset(DoCommandFlag::NoWater), t);
                    }
                } else {
                    landscape_clear(c, tmp, flags, t);
                }
            }
        }
    }
    if cost.failed() {
        return;
    }

    // Finally do a check for bridges.
    for t in ta.tiles(map.dimensions) {
        if map.is_bridge_above(t)
            && (!read_field!(spec, flags).test(ObjectFlag::AllowUnderBridge)
                || map.tile_max_z(t) + i32::from(read_field!(spec, height))
                    >= map.get_bridge_height(map.get_southern_bridge_end(t)))
        {
            return cost.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
        }
    }

    let mut hq_score = 0;
    let mut build_object_size = 1_u32;
    match r#type {
        ObjectType::OBJECT_TRANSMITTER | ObjectType::OBJECT_LIGHTHOUSE => {
            if !map.tile_flat(tile) {
                return cost.error(STR_ERROR_FLAT_LAND_REQUIRED);
            }
        }

        ObjectType::OBJECT_OWNED_LAND => {
            if map.is_tile_type(tile, TileType::MP_OBJECT)
                && map.is_tile_owner(tile, c.current_company())
                && is_object_type(c, tile, ObjectType::OBJECT_OWNED_LAND)
            {
                return cost.error(STR_ERROR_YOU_ALREADY_OWN_IT);
            }
        }

        ObjectType::OBJECT_HQ => {
            let company = c.company_get(c.current_company());
            let location_of_hq = (c.company().location_of_hq)(company.company);
            if load(location_of_hq) != TileIndex::INVALID_TILE {
                // Don't relocate HQ on the same location.
                if load(location_of_hq) == tile {
                    return cost.error(STR_ERROR_ALREADY_BUILT);
                }
                // We need to persuade a bit harder to remove the old HQ.
                (c.company().finance.set_current_company)(Owner::OWNER_WATER.base());
                clear_tile_object(c, tmp, aux, load(location_of_hq), flags);
                (c.company().finance.set_current_company)(company.index.base());
                cost.add_cost_from(tmp);
                crate::witness::hit(crate::witness::OBJECT_HQ_RELOCATE);
            }

            if flags.test(DoCommandFlag::Execute) {
                hq_score =
                    crate::company::update_company_rating_and_value(c.company(), company, false)
                        .cast_unsigned();
                store(location_of_hq, tile);
                crate::window_func::set_window_dirty(
                    WindowClass::WC_COMPANY,
                    WindowNumber::from(company.index),
                );
            }
        }

        ObjectType::OBJECT_STATUE => {
            // This may never be constructed using this method.
            return cost.error(StringID::INVALID_STRING_ID);
        }

        _ => {
            // i.e. NewGRF provided.
            build_object_size = u32::from(ta.w) * u32::from(ta.h);
        }
    }

    // Don't allow building more objects if the company has reached its limit.
    let company =
        crate::company::CompanyRef::get_if_valid(c.company().identity, c.current_company());
    let build_object_limit = company.map(build_object_limit);
    if let Some(limit) = build_object_limit
        && crate::bitmath_func::gb(load(limit), 16, 16) < build_object_size
    {
        return cost.error(STR_ERROR_BUILD_OBJECT_LIMIT_REACHED);
    }

    if flags.test(DoCommandFlag::Execute) {
        let owner = if c.current_company() == Owner::OWNER_DEITY {
            Owner::OWNER_NONE
        } else {
            c.current_company()
        };
        build_object(s, r#type, tile, owner, ptr::null_mut(), view);

        // Make sure the HQ starts at the right size.
        if r#type == ObjectType::OBJECT_HQ {
            update_company_hq(s, tile, hq_score);
        }

        // Subtract the tile from the build limit.
        if let Some(limit) = build_object_limit {
            store(limit, load(limit).wrapping_sub(build_object_size << 16));
        }
    }

    cost.add_cost(get_build_cost(c, spec).saturating_mul(i64::from(build_object_size)));
    crate::witness::hit(crate::witness::OBJECT_BUILD_COMMAND);
}

/// `CmdBuildObject`, for the native command facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live records"
)]
pub unsafe extern "C" fn openttd_rust_object_build_command(
    s: *const ObjectServices,
    costs: *const BuildObjectCosts,
    flags: u16,
    args: *const CmdBuildObject,
) {
    // SAFETY: The caller passes the installed table, its live results and its arguments.
    let (s, costs, args) = unsafe { (&*s, &*costs, &*args) };
    let c = Ctx::new(s);
    cmd_build_object(
        c,
        Costs::of(c, costs),
        DoCommandFlags::from_base(flags),
        args,
    );
}

/// `Command<CMD_BUILD_OBJECT>::Do(flags, tile, type, view)`, into `costs.out`.
fn build_object_do(
    c: Ctx<'_>,
    costs: Costs<'_>,
    flags: DoCommandFlags,
    tile: TileIndex,
    r#type: ObjectType,
    view: u8,
) {
    crate::command::command_do(c.commands(), costs.out, tile, flags, |flags| {
        cmd_build_object(c, costs, flags, &CmdBuildObject { tile, r#type, view });
    });
}

/// `CmdBuildObjectArea`: construct multiple objects in an area. `flags` is the operation to
/// conduct; the result is the cost of this operation or an error.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn cmd_build_object_area(
    c: Ctx<'_>,
    costs: &BuildObjectAreaCosts,
    flags: DoCommandFlags,
    args: &CmdBuildObjectArea,
) {
    let CmdBuildObjectArea {
        tile,
        start_tile,
        r#type,
        view,
        diagonal,
    } = *args;
    let map = c.map();
    let cost = c.cost(costs.out);
    let ret = c.cost(costs.ret);
    let last_error = c.cost(costs.last);
    let called = Costs {
        out: ret,
        tmp: c.cost(costs.tmp),
        aux: c.cost(costs.aux),
    };
    if start_tile >= map.types.count() {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    if usize::from(r#type.base()) >= ObjectSpec::count() {
        return cost.error(StringID::INVALID_STRING_ID);
    }
    let spec = ObjectSpec::get(r#type);
    if view >= read_field!(spec, views) {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    if read_field!(spec, size) != crate::newgrf_object::OBJECT_SIZE_1X1 {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    let mut money = {
        let commands = c.commands();
        crate::company::get_available_money_for_command(commands.shared, commands.finance)
    };
    cost.set(0);
    last_error.error(StringID::INVALID_STRING_ID);
    let mut had_success = false;

    let company =
        crate::company::CompanyRef::get_if_valid(c.company().identity, c.current_company());
    let mut limit = company.map_or(i32::MAX, |company| {
        crate::bitmath_func::gb(load(build_object_limit(company)), 16, 16).cast_signed()
    });

    let size = map.types.count();
    let mut iter = TileIterator::create(map.dimensions, size, tile, start_tile, diagonal);
    while iter.tile() != TileIndex::INVALID_TILE {
        let t = iter.tile();
        build_object_do(
            c,
            called,
            flags.reset(DoCommandFlag::Execute),
            t,
            r#type,
            view,
        );

        // If we've reached the limit, stop building (or testing).
        if company.is_some() {
            let prior = limit;
            limit -= 1;
            if prior <= 0 {
                break;
            }
        }

        if ret.failed() {
            last_error.take(ret);
            iter.advance(map.dimensions, size);
            continue;
        }

        had_success = true;
        // `ret.GetCost()` of the test run: the execution below writes its own result into the
        // same slot, which the original discards.
        let ret_cost = ret.get_cost();
        if flags.test(DoCommandFlag::Execute) {
            money = money.saturating_sub(ret_cost);

            // If we run out of money, stop building.
            if ret_cost > 0 && money < 0 {
                break;
            }
            build_object_do(c, called, flags, t, r#type, view);
        }
        cost.add_cost(ret_cost);
        iter.advance(map.dimensions, size);
    }

    if !had_success {
        cost.take(last_error);
    }
    crate::witness::hit(crate::witness::OBJECT_AREA);
}

/// `CmdBuildObjectArea`, for the native command facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live records"
)]
pub unsafe extern "C" fn openttd_rust_object_build_area(
    s: *const ObjectServices,
    costs: *const BuildObjectAreaCosts,
    flags: u16,
    args: *const CmdBuildObjectArea,
) {
    // SAFETY: The caller passes the installed table, its live results and its arguments.
    let (s, costs, args) = unsafe { (&*s, &*costs, &*args) };
    cmd_build_object_area(Ctx::new(s), costs, DoCommandFlags::from_base(flags), args);
}

/// `GetFoundation_Object`.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn get_foundation_object(
    s: &ObjectServices,
    tile: TileIndex,
    tileh: Slope,
) -> Foundation {
    let spec = ObjectSpec::get((s.get_object_type)(tile));
    if crate::newgrf_object::is_enabled(spec)
        && read_field!(spec, flags).test(ObjectFlag::HasNoFoundation)
    {
        Foundation::FOUNDATION_NONE
    } else {
        crate::slope_func::flattening_foundation(tileh)
    }
}

/// `ReallyClearObjectTile`: perform the actual removal of the object from the map.
#[allow(unsafe_code, reason = "the water table, with the module's live tables")]
fn really_clear_object_tile(c: Ctx<'_>, o: *mut Object) {
    dec_type_count(load((c.s.r#type)(o)));
    let map = c.map();
    for tile_cur in load((c.s.location)(o)).tiles(map.dimensions) {
        crate::newgrf_debug::delete_newgrf_inspect_window(
            crate::newgrf::GrfSpecFeature::GSF_OBJECTS,
            tile_cur.base(),
        );

        // SAFETY: the getter lends the process-lifetime water table.
        let water = unsafe { &*(c.shared.water_services)() };
        crate::water::make_water_keeping_class(
            c.shared,
            water,
            table(c.s.restoration),
            tile_cur,
            map.owner(tile_cur),
        );
    }
    (c.s.delete_object)(o);
    crate::witness::hit(crate::witness::OBJECT_REMOVE);
}

/// `ClearTile_Object`, into `cost`; `ret` is the result of `CheckTileOwnership`.
#[allow(
    unsafe_code,
    reason = "the unfinished cargo packet callee, with the module's live tables"
)]
fn clear_tile_object(
    c: Ctx<'_>,
    cost: Cost<'_>,
    ret: Cost<'_>,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let s = c.s;
    let map = c.map();
    // Get to the northern most tile.
    let o = (s.get_by_tile)(tile);
    let ta = load((s.location)(o));

    let r#type = load((s.r#type)(o));
    let spec = ObjectSpec::get(r#type);

    cost.set(
        get_clear_cost(c, spec)
            .saturating_mul(i64::from(ta.w))
            .saturating_mul(i64::from(ta.h))
            / 5,
    );
    if read_field!(spec, flags).test(ObjectFlag::ClearIncome) {
        // They get an income!
        cost.set(crate::company::neg(cost.get_cost()));
    }

    // Towns can't remove any objects.
    if c.current_company() == Owner::OWNER_TOWN {
        return cost.error(StringID::INVALID_STRING_ID);
    }

    // Water can remove everything!
    if c.current_company() != Owner::OWNER_WATER {
        if flags.test(DoCommandFlag::NoWater) && map.is_tile_on_water(tile) {
            // There is water under the object, treat it as water tile.
            return cost.error(STR_ERROR_CAN_T_BUILD_ON_WATER);
        } else if !read_field!(spec, flags).test(ObjectFlag::Autoremove)
            && flags.test(DoCommandFlag::Auto)
        {
            // No automatic removal by overbuilding stuff.
            return cost.error(if r#type == ObjectType::OBJECT_HQ {
                STR_ERROR_COMPANY_HEADQUARTERS_IN
            } else {
                STR_ERROR_OBJECT_IN_THE_WAY
            });
        } else if crate::session::game_mode() == GameMode::GM_EDITOR {
            // No further limitations for the editor.
        } else if map.owner(tile) == Owner::OWNER_NONE {
            // Owned by nobody and unremovable, so we can only remove it with brute force!
            if !crate::cheat::magic_bulldozer()
                && read_field!(spec, flags).test(ObjectFlag::CannotRemove)
            {
                return cost.error(StringID::INVALID_STRING_ID);
            }
        } else {
            ret.tile_ownership(c.commands(), tile);
            if ret.failed() {
                // We don't own it!.
                return cost.take(ret);
            } else if read_field!(spec, flags).test(ObjectFlag::CannotRemove)
                && !read_field!(spec, flags).test(ObjectFlag::Autoremove)
            {
                // In the game editor or with cheats we can remove, otherwise we can't.
                if !crate::cheat::magic_bulldozer() {
                    if r#type == ObjectType::OBJECT_HQ {
                        return cost.error(STR_ERROR_COMPANY_HEADQUARTERS_IN);
                    }
                    return cost.error(StringID::INVALID_STRING_ID);
                }

                // Removing with the cheat costs more in TTDPatch / the specs.
                cost.set(cost.get_cost().saturating_mul(25));
            }
        }
    } else if read_field!(spec, flags)
        .any(ObjectFlags::from_element(ObjectFlag::BuiltOnWater).set(ObjectFlag::NotOnLand))
    {
        // Water can't remove objects that are buildable on water.
        return cost.error(StringID::INVALID_STRING_ID);
    }

    match r#type {
        ObjectType::OBJECT_HQ => {
            let company = c.company_get(map.owner(tile));
            if flags.test(DoCommandFlag::Execute) {
                // reset HQ position
                store(
                    (c.company().location_of_hq)(company.company),
                    TileIndex::INVALID_TILE,
                );
                crate::window_func::set_window_dirty(
                    WindowClass::WC_COMPANY,
                    WindowNumber::from(company.index),
                );
                // SAFETY: The cargo packet table is live.
                unsafe {
                    crate::cargo_storage::CargoPacket::invalidate_all_from_source(
                        table(s.cargo),
                        crate::source_type::Source {
                            id: crate::source_type::SourceID::from_base(u16::from(
                                company.index.base(),
                            )),
                            r#type: crate::source_type::SourceType::Headquarters,
                        },
                    );
                }
            }

            // cost of relocating company is 1% of company value
            cost.set(crate::company::calculate_company_value(c.company(), company, true) / 100);
        }

        ObjectType::OBJECT_STATUE if flags.test(DoCommandFlag::Execute) => {
            let town = load((s.town)(o));
            let statues = c.statues(town);
            store(statues, *load(statues).reset(map.owner(tile)));
            c.dirty_town_authority(town);
        }

        _ => {}
    }

    emplace_cleared_object(tile, ta);

    if flags.test(DoCommandFlag::Execute) {
        really_clear_object_tile(c, o);
    }
    crate::witness::hit(crate::witness::OBJECT_CLEAR);
}

/// `ClearTile_Object`, for the landscape clear command, into its live results `out` and
/// `tmp`.
pub(crate) fn clear_tile_object_entry(
    s: &ObjectServices,
    out: *mut CommandCost,
    tmp: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    let c = Ctx::new(s);
    clear_tile_object(c, c.cost(out), c.cost(tmp), tile, flags);
}

/// `AddAcceptedCargo_Object`.
pub(crate) fn add_accepted_cargo_object(
    s: &ObjectServices,
    tile: TileIndex,
    acceptance: &mut CargoArray,
    always_accepted: &mut CargoTypes,
) {
    if !is_object_type(Ctx::new(s), tile, ObjectType::OBJECT_HQ) {
        return;
    }

    // HQ accepts passenger and mail; but we have to divide the values
    // between 4 tiles it occupies!

    // HQ level (depends on company performance) in the range 1..5.
    let level = u32::from(get_company_hq_size(Ctx::new(s), tile)) + 1;

    // Top town building generates 10, so to make HQ interesting, the top
    // type makes 20.
    let pass = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_PASSENGERS);
    if crate::cargo_type::is_valid_cargo_type(pass) {
        let entry = &mut acceptance[usize::from(pass.base())];
        *entry = entry.wrapping_add(level.max(1));
        always_accepted.set_bit(pass);
    }

    // Top town building generates 4, HQ can make up to 8. The
    // proportion passengers:mail is different because such a huge
    // commercial building generates unusually high amount of mail
    // correspondence per physical visitor.
    let mail = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_MAIL);
    if crate::cargo_type::is_valid_cargo_type(mail) {
        let entry = &mut acceptance[usize::from(mail.base())];
        *entry = entry.wrapping_add((level / 2).max(1));
        always_accepted.set_bit(mail);
    }
    crate::witness::hit(crate::witness::OBJECT_CARGO);
}

/// `AddProducedCargo_Object`.
pub(crate) fn add_produced_cargo_object(
    s: &ObjectServices,
    tile: TileIndex,
    produced: &mut CargoArray,
) {
    if !is_object_type(Ctx::new(s), tile, ObjectType::OBJECT_HQ) {
        return;
    }

    let pass = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_PASSENGERS);
    if crate::cargo_type::is_valid_cargo_type(pass) {
        let entry = &mut produced[usize::from(pass.base())];
        *entry = entry.wrapping_add(1);
    }
    let mail = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_MAIL);
    if crate::cargo_type::is_valid_cargo_type(mail) {
        let entry = &mut produced[usize::from(mail.base())];
        *entry = entry.wrapping_add(1);
    }
    crate::witness::hit(crate::witness::OBJECT_CARGO);
}

/// `AddAcceptedCargo_Object`, for the native procedure.
///
/// # Safety
/// `acceptance` is the caller's live `CargoArray` and `always_accepted` its live mask.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live arrays"
)]
pub unsafe extern "C" fn openttd_rust_object_accepted_cargo(
    s: *const ObjectServices,
    tile: TileIndex,
    acceptance: *mut u32,
    always_accepted: *mut u64,
) {
    // SAFETY: The caller passes the installed table and its live outputs.
    unsafe {
        add_accepted_cargo_object(
            &*s,
            tile,
            &mut *acceptance.cast::<CargoArray>(),
            &mut *always_accepted.cast::<CargoTypes>(),
        );
    }
}

/// `AddProducedCargo_Object`, for the native procedure.
///
/// # Safety
/// `produced` is the caller's live `CargoArray`.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live array"
)]
pub unsafe extern "C" fn openttd_rust_object_produced_cargo(
    s: *const ObjectServices,
    tile: TileIndex,
    produced: *mut u32,
) {
    // SAFETY: The caller passes the installed table and its live output.
    unsafe { add_produced_cargo_object(&*s, tile, &mut *produced.cast::<CargoArray>()) };
}

/// `TileLoop_Object`.
#[allow(
    unsafe_code,
    reason = "the water table and the station callees, with the module's live tables"
)]
pub(crate) fn tile_loop_object(s: &ObjectServices, tile: TileIndex) {
    let c = Ctx::new(s);
    let spec = spec_get_by_tile(s, tile);
    if read_field!(spec, flags).test(ObjectFlag::Animation) {
        let o = (s.get_by_tile)(tile);
        trigger_object_tile_animation(c, o, tile, ObjectAnimationTrigger::TileLoop, spec);
        if location_tile(s, o) == tile {
            trigger_object_animation(c, o, ObjectAnimationTrigger::TileLoopNorth, spec);
        }
    }

    let map = c.map();
    if map.is_tile_on_water(tile) {
        // SAFETY: the getter lends the process-lifetime water table.
        let water = unsafe { &*(c.shared.water_services)() };
        crate::water::tile_loop_water_at(&crate::water::Flood::new(&map, water), tile);
    }

    if !is_object_type(c, tile, ObjectType::OBJECT_HQ) {
        crate::witness::hit(crate::witness::OBJECT_LOOP);
        return;
    }

    // HQ accepts passenger and mail; but we have to divide the values
    // between 4 tiles it occupies!

    // HQ level (depends on company performance) in the range 1..5.
    let level = u32::from(get_company_hq_size(c, tile)) + 1;
    native_check!(level < 6);

    let mut stations = crate::station::StationFinder::new(TileArea::new(tile, 2, 2));
    let catchment = std::cell::OnceCell::new();
    let mut move_goods_to_station = |cargo: CargoType, amt: u32| {
        let ctx = catchment.get_or_init(|| crate::station::Ctx::from_shared(c.shared));
        let all_stations = ptr::from_ref(stations.get_stations(ctx));
        let source = crate::source_type::Source {
            id: crate::source_type::SourceID::from_base(u16::from(c.map().owner(tile).base())),
            r#type: crate::source_type::SourceType::Headquarters,
        };
        // SAFETY: The call-local finder's set outlives the delivery, and no service reaches it.
        unsafe {
            crate::station::move_goods_to_station(
                cargo,
                amt,
                source,
                all_stations,
                Owner::INVALID_OWNER,
                ctx,
            );
        }
    };

    let r = c.shared.random();
    // Top town buildings generate 250, so the top HQ type makes 256.
    let pass = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_PASSENGERS);
    if crate::cargo_type::is_valid_cargo_type(pass)
        && crate::bitmath_func::gb(r, 0, 8) < 256 / 4 / 6_u32.wrapping_sub(level)
    {
        let mut amt = crate::bitmath_func::gb(r, 0, 8) / 8 / 4 + 1;

        // Production is halved during recessions.
        if crate::economy_func::economy_is_in_recession() {
            amt = (amt + 1) >> 1;
        }

        // Scale by cargo scale setting.
        amt = (table(table(s.towns).houses).scale_cargo)(amt);

        move_goods_to_station(pass, amt);
        crate::witness::hit(crate::witness::OBJECT_HQ_PASS);
    }

    // Top town building generates 90, HQ can make up to 196. The
    // proportion passengers:mail is about the same as in the acceptance
    // equations.
    let mail = crate::cargo_registry::get_cargo_type_by_label(CargoLabel::CT_MAIL);
    if crate::cargo_type::is_valid_cargo_type(mail)
        && crate::bitmath_func::gb(r, 8, 8) < 196 / 4 / 6_u32.wrapping_sub(level)
    {
        let mut amt = crate::bitmath_func::gb(r, 8, 8) / 8 / 4 + 1;

        // Production is halved during recessions.
        if crate::economy_func::economy_is_in_recession() {
            amt = (amt + 1) >> 1;
        }

        // Scale by cargo scale setting.
        amt = (table(table(s.towns).houses).scale_cargo)(amt);

        move_goods_to_station(mail, amt);
        crate::witness::hit(crate::witness::OBJECT_HQ_MAIL);
    }
    crate::witness::hit(crate::witness::OBJECT_LOOP);
}

/// `TileLoop_Object`, for the native tile-loop facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_tile_loop(s: *const ObjectServices, tile: TileIndex) {
    // SAFETY: The caller passes the installed table.
    tile_loop_object(unsafe { &*s }, tile);
}

/// Whether an object of `type` stands within the 9x9 spiral around `tile`:
/// `for (auto t : SpiralTileSequence(tile, 9)) if (IsObjectTypeTile(t, type)) ...`.
fn object_type_in_spiral(c: Ctx<'_>, tile: TileIndex, r#type: ObjectType) -> bool {
    let map = c.map();
    let (size_x, size_y) = map.size();
    let mut it = crate::spiral::square(
        map.dimensions.tile_x(tile),
        map.dimensions.tile_y(tile),
        9,
        size_x,
        size_y,
    );
    while !it.is_end() {
        if is_object_type_tile(c, map.dimensions.tile_xy(it.x, it.y), r#type) {
            return true;
        }
        it = it.advance(size_x, size_y);
    }
    false
}

/// `TryBuildLightHouse`: try to build a lighthouse. Returns true iff building a lighthouse
/// succeeded.
#[allow(
    clippy::cast_possible_wrap,
    reason = "the original's unsigned perimeter difference converted to int"
)]
fn try_build_light_house(c: Ctx<'_>) -> bool {
    let map = c.map();
    let max_x = map.dimensions.max_x();
    let max_y = Map::max_y(map.size_y());
    let r = c.shared.random();

    // Scatter the lighthouses more evenly around the perimeter
    let mut perimeter =
        (crate::bitmath_func::gb(r, 16, 16) % (2 * (max_x + max_y))).wrapping_sub(max_y) as i32;
    let mut dir = crate::direction_type::DiagDirection::DIAGDIR_NE;
    while perimeter > 0 {
        perimeter -= if crate::direction_func::diag_dir_to_axis(dir)
            == crate::direction_type::Axis::AXIS_X
        {
            max_x
        } else {
            max_y
        } as i32;
        dir.increment();
    }

    let mut tile = match dir {
        crate::direction_type::DiagDirection::DIAGDIR_SE => map.dimensions.tile_xy(r % max_x, 1),
        crate::direction_type::DiagDirection::DIAGDIR_SW => map.dimensions.tile_xy(1, r % max_y),
        crate::direction_type::DiagDirection::DIAGDIR_NW => {
            map.dimensions.tile_xy(r % max_x, max_y - 1)
        }
        _ => map.dimensions.tile_xy(max_x - 1, r % max_y),
    };

    // Only build lighthouses at tiles where the border is sea.
    if !map.is_tile_type(tile, TileType::MP_WATER) || map.get_water_class(tile) != WaterClass::Sea {
        return false;
    }

    for _ in 0..19 {
        if map.is_tile_type(tile, TileType::MP_CLEAR)
            && map.tile_flat_height(tile).is_some_and(|h| h <= 2)
            && !map.is_bridge_above(tile)
        {
            if object_type_in_spiral(c, tile, ObjectType::OBJECT_LIGHTHOUSE) {
                return false;
            }
            build_object(
                c.s,
                ObjectType::OBJECT_LIGHTHOUSE,
                tile,
                Owner::OWNER_NONE,
                ptr::null_mut(),
                0,
            );
            native_assert!(tile < map.types.count());
            crate::witness::hit(crate::witness::OBJECT_LIGHTHOUSE);
            return true;
        }
        tile += map.dimensions.tile_offs_by_diag_dir(dir);
        if !map.is_valid_tile(tile) {
            return false;
        }
    }
    false
}

/// `TryBuildTransmitter`: try to build a transmitter. Returns true iff a transmitter was
/// built.
fn try_build_transmitter(c: Ctx<'_>) -> bool {
    let map = c.map();
    let tile = map
        .dimensions
        .random_tile_seed(map.size_y(), c.shared.random());
    if map.is_tile_type(tile, TileType::MP_CLEAR)
        && map.tile_flat_height(tile).is_some_and(|h| h >= 4)
        && !map.is_bridge_above(tile)
    {
        if object_type_in_spiral(c, tile, ObjectType::OBJECT_TRANSMITTER) {
            return false;
        }
        build_object(
            c.s,
            ObjectType::OBJECT_TRANSMITTER,
            tile,
            Owner::OWNER_NONE,
            ptr::null_mut(),
            0,
        );
        crate::witness::hit(crate::witness::OBJECT_TRANSMITTER);
        return true;
    }
    false
}

/// `GenerateObjects`' count of the water tiles at the map border, which `freeform_edges`
/// needs.
fn border_water_tiles(c: Ctx<'_>) -> u32 {
    let map = c.map();
    let max_x = map.dimensions.max_x();
    let max_y = Map::max_y(map.size_y());

    // Determine number of water tiles at map border needed for freeform_edges
    let mut num_water_tiles = 0_u32;
    if c.shared.settings().freeform_edges() {
        for x in 0..max_x {
            if map.is_tile_type(map.dimensions.tile_xy(x, 1), TileType::MP_WATER) {
                num_water_tiles += 1;
            }
            if map.is_tile_type(map.dimensions.tile_xy(x, max_y - 1), TileType::MP_WATER) {
                num_water_tiles += 1;
            }
        }
        for y in 1..max_y - 1 {
            if map.is_tile_type(map.dimensions.tile_xy(1, y), TileType::MP_WATER) {
                num_water_tiles += 1;
            }
            if map.is_tile_type(map.dimensions.tile_xy(max_x - 1, y), TileType::MP_WATER) {
                num_water_tiles += 1;
            }
        }
    }
    num_water_tiles
}

/// `GenerateObjects`, for the world generation `world` and the kept objects fixture: `out`,
/// `tmp` and `aux` are the native results of its `CmdBuildObject` calls. Returns false when a
/// progress call threw into the generation's frame.
///
/// # Safety
/// `s` is the installed table, and the results and the frame are the caller's live records.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ObjectSpec::Count() as uint, the spec's index as ObjectType and uint16_t amount, as the original"
)]
#[allow(unsafe_code, reason = "the caller's live table")]
pub(crate) unsafe fn generate_objects(
    s: *const ObjectServices,
    world: &crate::genworld::GenWorld<'_>,
    out: *mut CommandCost,
    tmp: *mut CommandCost,
    aux: *mut CommandCost,
) -> bool {
    // SAFETY: The caller's contract.
    let c = Ctx::new(unsafe { &*s });
    let costs = Costs {
        out: c.cost(out),
        tmp: c.cost(tmp),
        aux: c.cost(aux),
    };
    let s = c.s;
    // Set a guestimate on how much we progress
    if world
        .set_generating_world_progress(GenWorldProgress::GWP_OBJECT, ObjectSpec::count() as u32)
        .is_err()
    {
        return false;
    }

    // Each map view lives between two progress calls, which can yield the game-state mutex.
    let num_water_tiles = border_water_tiles(c);

    // Iterate over all possible object types
    for index in 0..ObjectSpec::count() {
        let index = ObjectType::from_base(index as u16);
        let map = c.map();
        let max_x = map.dimensions.max_x();
        let max_y = Map::max_y(map.size_y());
        let spec = ObjectSpec::get(index);

        // Continue, if the object was never available till now or shall not be placed
        if !was_ever_available(s, spec) || read_field!(spec, generate_amount) == 0 {
            continue;
        }

        let mut amount = u16::from(read_field!(spec, generate_amount));

        // Scale by map size
        let flags = read_field!(spec, flags);
        if flags.test(ObjectFlag::ScaleByWater) && c.shared.settings().freeform_edges() {
            // Scale the amount of lighthouses with the amount of land at the borders.
            // The -6 is because the top borders are MP_VOID (-2) and all corners
            // are counted twice (-4).
            amount = (map.dimensions.scale_by_size_1d(
                map.size_y(),
                u32::from(amount).wrapping_mul(num_water_tiles),
            ) / (2 * max_y + 2 * max_x - 6)) as u16;
        } else if flags.test(ObjectFlag::ScaleByWater) {
            amount = map
                .dimensions
                .scale_by_size_1d(map.size_y(), u32::from(amount)) as u16;
        } else {
            amount = map
                .dimensions
                .scale_by_size(map.size_y(), u32::from(amount)) as u16;
        }

        // Now try to place the requested amount of this object
        let mut j = map.dimensions.scale_by_size(map.size_y(), 1000);
        while j != 0 && amount != 0 && (s.can_allocate_item)() {
            match index {
                ObjectType::OBJECT_TRANSMITTER => {
                    if try_build_transmitter(c) {
                        amount -= 1;
                    }
                }

                ObjectType::OBJECT_LIGHTHOUSE => {
                    if try_build_light_house(c) {
                        amount -= 1;
                    }
                }

                _ => {
                    let view = c.shared.random_range(u32::from(read_field!(spec, views))) as u8;
                    let tile = map
                        .dimensions
                        .random_tile_seed(map.size_y(), c.shared.random());
                    cmd_build_object(
                        c,
                        costs,
                        DoCommandFlags::from_element(DoCommandFlag::Execute)
                            .set(DoCommandFlag::Auto)
                            .set(DoCommandFlag::NoTestTownRating)
                            .set(DoCommandFlag::NoModifyTownRating),
                        &CmdBuildObject {
                            tile,
                            r#type: index,
                            view,
                        },
                    );
                    if costs.out.succeeded() {
                        amount -= 1;
                    }
                }
            }
            j -= 1;
        }
        if world
            .increase_generating_world_progress(GenWorldProgress::GWP_OBJECT)
            .is_err()
        {
            return false;
        }
    }
    crate::witness::hit(crate::witness::OBJECT_GENERATE);
    true
}

/// `ChangeTileOwner_Object`, entered from the shared ownership dispatcher.
#[allow(
    unsafe_code,
    reason = "the dispatcher's callee and the company's live infrastructure"
)]
pub(crate) fn change_tile_owner_object(
    s: &ObjectServices,
    ownership: &crate::tile_owner::Context,
    tile: TileIndex,
    old_owner: Owner,
    new_owner: Owner,
) {
    let c = Ctx::new(s);
    let map = c.map();
    if !map.is_tile_owner(tile, old_owner) {
        return;
    }

    let mut do_clear = false;

    let r#type = (s.get_object_type)(tile);
    if (r#type == ObjectType::OBJECT_OWNED_LAND || r#type >= ObjectType::NEW_OBJECT_OFFSET)
        && new_owner != Owner::INVALID_OWNER
    {
        map.set_tile_owner(tile, new_owner);
        if map.get_water_class(tile) == WaterClass::Canal {
            // SAFETY: `Company::Get(owner)->infrastructure` of live companies.
            unsafe {
                CompanyInfrastructure::add_water(
                    CompanyInfrastructure::get(c.shared, old_owner),
                    u32::MAX,
                );
                CompanyInfrastructure::add_water(
                    CompanyInfrastructure::get(c.shared, new_owner),
                    1,
                );
            }
        }
    } else if r#type == ObjectType::OBJECT_STATUE {
        let t = load((s.town)((s.get_by_tile)(tile)));
        let statues = c.statues(t);
        store(statues, *load(statues).reset(old_owner));
        if new_owner != Owner::INVALID_OWNER && !load(statues).test(new_owner) {
            // Transfer ownership to the new company
            store(statues, *load(statues).set(new_owner));
            map.set_tile_owner(tile, new_owner);
        } else {
            do_clear = true;
        }

        c.dirty_town_authority(t);
    } else {
        do_clear = true;
    }

    if do_clear {
        really_clear_object_tile(c, (s.get_by_tile)(tile));
        // When clearing objects, they may turn into canal, which may require transferring ownership.
        // SAFETY: The dispatcher's live context.
        unsafe { crate::tile_owner::change_tile_owner(ownership, tile, old_owner, new_owner) };
    }
    crate::witness::hit(crate::witness::OBJECT_OWNER);
}

/// `TerraformTile_Object`, into `out`.
#[expect(
    unsafe_code,
    reason = "the spec's live file, which ConvertBooleanCallback dereferences"
)]
fn terraform_tile_object(
    c: Ctx<'_>,
    out: Cost<'_>,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    let s = c.s;
    let map = c.map();
    let r#type = (s.get_object_type)(tile);

    if r#type == ObjectType::OBJECT_OWNED_LAND {
        // Owned land remains unsold
        out.tile_ownership(c.commands(), tile);
        if out.succeeded() {
            return out.zero();
        }
    } else if crate::autoslope::autoslope_enabled(c.shared)
        && r#type != ObjectType::OBJECT_TRANSMITTER
        && r#type != ObjectType::OBJECT_LIGHTHOUSE
    {
        // Behaviour:
        //  - Both new and old slope must not be steep.
        //  - TileMaxZ must not be changed.
        //  - Allow autoslope by default.
        //  - Disallow autoslope if callback succeeds and returns non-zero.
        let tileh_old = map.tile_slope(tile);
        // TileMaxZ must not be changed. Slopes must not be steep.
        if !crate::slope_func::is_steep_slope(tileh_old)
            && !crate::slope_func::is_steep_slope(tileh_new)
            && map.tile_max_z(tile) == z_new + crate::slope_func::get_slope_max_z(tileh_new)
        {
            let spec = ObjectSpec::get(r#type);

            // Call callback 'disable autosloping for objects'.
            if read_field!(spec, callback_mask).test(ObjectCallbackMask::Autoslope) {
                // If the callback fails, allow autoslope.
                let res = get_object_callback(
                    &ObjectResolverArgs {
                        callback: CallbackID::CBID_OBJECT_AUTOSLOPE,
                        ..ObjectResolverArgs::new(spec, (s.get_by_tile)(tile), tile)
                    },
                    RegisterSpan::EMPTY,
                );
                let grffile = read_field!(spec, grf_prop.grffile).cast();
                if res == CALLBACK_FAILED
                    || !crate::newgrf_commons::convert_boolean_callback(
                        // SAFETY: The spec's file is live, and the original dereferences it
                        // untested.
                        unsafe { crate::newgrf::GRFFileRef::of(c.shared, grffile) },
                        CallbackID::CBID_OBJECT_AUTOSLOPE,
                        res,
                    )
                {
                    out.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                    crate::witness::hit(crate::witness::OBJECT_AUTOSLOPE);
                    return;
                }
            } else if crate::newgrf_object::is_enabled(spec) {
                // allow autoslope
                out.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
                crate::witness::hit(crate::witness::OBJECT_AUTOSLOPE);
                return;
            }
        }
    }

    landscape_clear(c, out, flags, tile);
}

/// `TerraformTile_Object`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live records"
)]
pub unsafe extern "C" fn openttd_rust_object_terraform(
    s: *const ObjectServices,
    out: *mut CommandCost,
    tile: TileIndex,
    flags: u16,
    z_new: i32,
    tileh_new: u8,
) {
    // SAFETY: The caller passes the installed table and its live result.
    let c = Ctx::new(unsafe { &*s });
    terraform_tile_object(
        c,
        c.cost(out),
        tile,
        DoCommandFlags::from_base(flags),
        z_new,
        Slope::from_underlying(tileh_new),
    );
}

/// `TerraformTile_Object`, for the landscape terraform command.
pub(crate) fn terraform_tile_object_entry(
    s: &ObjectServices,
    out: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    let c = Ctx::new(s);
    terraform_tile_object(c, c.cost(out), tile, flags, z_new, tileh_new);
}

/// `CheckBuildAbove_Object`, into `out`.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn check_build_above_object(
    s: &ObjectServices,
    out: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    height: i32,
) {
    crate::witness::hit(crate::witness::OBJECT_BUILD_ABOVE);
    let c = Ctx::new(s);
    let out = c.cost(out);
    let spec = spec_get_by_tile(s, tile);
    if read_field!(spec, flags).test(ObjectFlag::AllowUnderBridge)
        && c.map().tile_max_z(tile) + i32::from(read_field!(spec, height)) <= height
    {
        return out.zero();
    }

    landscape_clear(c, out, flags, tile);
}

/// `CheckBuildAbove_Object`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live records"
)]
pub unsafe extern "C" fn openttd_rust_object_build_above(
    s: *const ObjectServices,
    out: *mut CommandCost,
    tile: TileIndex,
    flags: u16,
    height: i32,
) {
    // SAFETY: The caller passes the installed table and its live result.
    check_build_above_object(
        unsafe { &*s },
        out,
        tile,
        DoCommandFlags::from_base(flags),
        height,
    );
}

/// `DoTriggerObjectTileAnimation`, with no extra `var18` bits.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn do_trigger_object_tile_animation(
    o: *mut Object,
    tile: TileIndex,
    trigger: ObjectAnimationTrigger,
    spec: *const ObjectSpec,
    random: u32,
) -> bool {
    if !read_field!(spec, animation.triggers).test(trigger) {
        return false;
    }

    ObjectAnimationBase::change_animation_frame(
        CallbackID::CBID_OBJECT_ANIMATION_TRIGGER,
        spec,
        o,
        tile,
        random,
        u32::from(trigger.to_underlying()),
        0,
    );
    true
}

/// `TriggerObjectTileAnimation`: trigger the update of animation on a single tile. `o` is the
/// object that got triggered, `tile` the location of the triggered tile, `trigger` the trigger
/// that is triggered and `spec` the spec associated with the object.
fn trigger_object_tile_animation(
    c: Ctx<'_>,
    o: *mut Object,
    tile: TileIndex,
    trigger: ObjectAnimationTrigger,
    spec: *const ObjectSpec,
) -> bool {
    do_trigger_object_tile_animation(o, tile, trigger, spec, c.shared.random())
}

/// `TriggerObjectAnimation`: trigger the update of animation on a whole object. `o` is the
/// object that got triggered, `trigger` the trigger that is triggered and `spec` the spec
/// associated with the object.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn trigger_object_animation(
    c: Ctx<'_>,
    o: *mut Object,
    trigger: ObjectAnimationTrigger,
    spec: *const ObjectSpec,
) -> bool {
    if !read_field!(spec, animation.triggers).test(trigger) {
        return false;
    }

    let mut ret = true;
    let mut random = c.shared.random();
    for tile in load((c.s.location)(o)).tiles(c.map().dimensions) {
        if do_trigger_object_tile_animation(o, tile, trigger, spec, random) {
            crate::bitmath_func::sb(&mut random, 0, 16, c.shared.random());
        } else {
            ret = false;
        }
    }

    ret
}

/// `TriggerObjectTileAnimation`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_trigger_tile_abi(
    s: *const ObjectServices,
    o: *mut Object,
    tile: TileIndex,
    trigger: ObjectAnimationTrigger,
    spec: *const ObjectSpec,
) -> u8 {
    // SAFETY: The caller passes the installed table.
    let c = Ctx::new(unsafe { &*s });
    u8::from(trigger_object_tile_animation(c, o, tile, trigger, spec))
}

/// `TriggerObjectAnimation`, for the native facade.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol and the caller's live table"
)]
pub unsafe extern "C" fn openttd_rust_object_trigger_abi(
    s: *const ObjectServices,
    o: *mut Object,
    trigger: ObjectAnimationTrigger,
    spec: *const ObjectSpec,
) -> u8 {
    // SAFETY: The caller passes the installed table.
    let c = Ctx::new(unsafe { &*s });
    u8::from(trigger_object_animation(c, o, trigger, spec))
}

/// The installed object table, which `ResetNewGRFData` installs before it resets the objects,
/// and so before any object entry.
static INSTALLED: GameState<*const ObjectServices> = GameState::new(ptr::null());

/// Install the object table, returning the one it replaces.
pub(crate) fn install(s: *const ObjectServices) -> *const ObjectServices {
    INSTALLED.exchange(s)
}

/// `AnimateNewObjectTile`: handle the animation of the object tile `tile`.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn animate_new_object_tile(s: &ObjectServices, tile: TileIndex) {
    let spec = spec_get_by_tile(s, tile);
    if spec.is_null() || !read_field!(spec, flags).test(ObjectFlag::Animation) {
        return;
    }

    ObjectAnimationBase::animate_tile(
        spec,
        (s.get_by_tile)(tile),
        tile,
        read_field!(spec, flags).test(ObjectFlag::AnimRandomBits),
        0,
    );
}

/// [`animate_new_object_tile`], for the C++ facade.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_animate_object(tile: u32) {
    animate_new_object_tile(services(), TileIndex::from_base(tile));
}

/// `AnimateTile_Object`.
pub(crate) fn animate_tile_object(tile: TileIndex) {
    animate_new_object_tile(services(), tile);
}

/// The installed object table.
#[allow(unsafe_code, reason = "the installed process-lifetime table")]
pub(crate) fn services<'a>() -> &'a ObjectServices {
    // SAFETY: `ResetNewGRFData` installs the immutable process-lifetime table before use.
    unsafe { INSTALLED.table() }
}

impl ObjectScope {
    /// `ObjectScopeResolver::ObjectScopeResolver`: constructor of an object scope resolver.
    /// `obj` is the object being resolved, `tile` the tile of the object and `view` the view
    /// of the object.
    const fn new(obj: *mut Object, spec: *const ObjectSpec, tile: TileIndex, view: u8) -> Self {
        Self {
            obj,
            spec,
            tile,
            view,
        }
    }
}

/// `ObjectScopeResolver::ObjectScopeResolver`, writing the C++ scope's member.
///
/// # Safety
/// `scope` is the C++ scope's writable member.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's member")]
pub unsafe extern "C" fn openttd_rust_object_scope_init(
    scope: *mut ObjectScope,
    obj: *mut Object,
    spec: *const ObjectSpec,
    tile: TileIndex,
    view: u8,
) {
    // SAFETY: The caller's contract.
    unsafe { scope.write(ObjectScope::new(obj, spec, tile, view)) };
}

impl ObjectResolverArgs {
    /// The constructor's arguments with its defaults: view 0, no callback and no parameters.
    pub(crate) const fn new(spec: *const ObjectSpec, obj: *mut Object, tile: TileIndex) -> Self {
        Self {
            spec,
            obj,
            tile,
            view: 0,
            callback: CallbackID::CBID_NO_CALLBACK,
            param1: 0,
            param2: 0,
        }
    }
}

/// `ObjectScopeResolver::GetRandomBits`.
pub(crate) fn get_random_bits(s: &ObjectServices, scope: &ObjectScope) -> u32 {
    let map = Ctx::new(s).map();
    if map.is_valid_tile(scope.tile) && map.is_tile_type(scope.tile, TileType::MP_OBJECT) {
        u32::from((s.get_object_random_bits)(scope.tile))
    } else {
        0
    }
}

/// `ObjectScopeResolver::GetRandomBits`, for the C++ scope's override.
///
/// # Safety
/// `scope` is the C++ scope's live member.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's member")]
pub unsafe extern "C" fn openttd_rust_object_random_bits(scope: *const ObjectScope) -> u32 {
    // SAFETY: The caller's contract.
    get_random_bits(services(), unsafe { &*scope })
}

/// `GetObjectIDAtOffset`: make an analysis of a tile and get the object type. `tile` is the
/// tile to query and `cur_grfid` the GRFID of the current callback chain. Returns the value
/// encoded as per NFO specs.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
fn get_object_id_at_offset(c: Ctx<'_>, tile: TileIndex, cur_grfid: u32) -> u32 {
    if !c.map().is_tile_type(tile, TileType::MP_OBJECT) {
        return 0xFFFF;
    }

    let o = (c.s.get_by_tile)(tile);
    let spec = ObjectSpec::get(load((c.s.r#type)(o)));

    // Default objects have no associated NewGRF file
    if read_field!(spec, grf_prop.grffile).is_null() {
        return 0xFFFE; // Defined in another grf file
    }

    if read_field!(spec, grf_prop.grfid) == cur_grfid {
        // same object, same grf ?
        return u32::from(read_field!(spec, grf_prop.local_id))
            | u32::from(load((c.s.view)(o))) << 16;
    }

    0xFFFE // Defined in another grf file
}

/// `GetNearbyObjectTileInformation`: based on newhouses equivalent, but adapted for
/// newobjects. `parameter` is from the callback (a pair of coordinates), `tile` the tile from
/// which the callback was initiated, `index` the object been queried for and `grf_version8`
/// whether the `NewGRF` uses GRF version >= 8. Returns a construction of bits obeying the
/// newgrf format.
fn get_nearby_object_tile_information(
    c: Ctx<'_>,
    map: &crate::map_func::World<'_>,
    parameter: u8,
    mut tile: TileIndex,
    index: ObjectID,
    grf_version8: bool,
) -> u32 {
    if parameter != 0 {
        // only perform if it is required
        tile = crate::newgrf_commons::get_nearby_tile(
            map,
            parameter,
            tile,
            true,
            crate::direction_type::Axis::INVALID_AXIS,
        );
    }
    let is_same_object =
        map.is_tile_type(tile, TileType::MP_OBJECT) && (c.s.get_object_index)(tile) == index;

    crate::newgrf_commons::get_nearby_tile_information(map, tile, grf_version8)
        | u32::from(is_same_object) << 8
}

/// `GetClosestObject`: get the closest object of a given type. `tile` is the tile to start
/// searching from, `type` the type of the object to search for and `current` the current
/// object (to ignore). Returns the distance to the closest object.
fn get_closest_object(
    c: Ctx<'_>,
    tile: TileIndex,
    r#type: ObjectType,
    current: *const Object,
) -> u32 {
    let mut best_dist = u32::MAX;
    let map = c.map().dimensions;
    crate::company::pool_items(c.s.next, |cursor| {
        let o = cursor.item.cast::<Object>();
        if load((c.s.r#type)(o)) != r#type || o.cast_const() == current {
            return;
        }

        best_dist = best_dist.min(map.distance_manhattan(tile, location_tile(c.s, o)));
    });

    best_dist
}

/// `GetCountAndDistanceOfClosestInstance`: implementation of var 65. `local_id` is the
/// parameter given to the callback, which is the set id, or the local id, in our
/// terminology; `grfid` the object's GRFID, `tile` the tile to look from and `current` the
/// object for which the inquiry is made. Returns the formatted answer to the callback:
/// rr(reserved) cc(count) dddd(manhattan distance of closest sister).
fn get_count_and_distance_of_closest_instance(
    c: Ctx<'_>,
    local_id: u8,
    grfid: u32,
    tile: TileIndex,
    current: *const Object,
) -> u32 {
    // Get the GRFID of the definition to look for in register 100h
    let mut register_grfid = crate::newgrf_spritegroup::get_register(0x100).cast_unsigned();

    // Determine what will be the object type to look for
    let idx = if register_grfid == 0 {
        // this is a default object type
        u16::from(local_id)
    } else {
        if register_grfid == u32::MAX {
            // current grf
            register_grfid = grfid;
        }
        // use the grfid specified in register 100h
        object_mngr_get_id(u16::from(local_id), register_grfid)
    };

    // If the object type is invalid, there is none and the closest is far away.
    if idx >= ObjectType::NUM_OBJECTS.base() {
        return 0xFFFF;
    }

    u32::from(get_type_count(ObjectType::from_base(idx))) << 16
        | u32::from(crate::math::clamp_to_u16(i64::from(get_closest_object(
            c,
            tile,
            ObjectType::from_base(idx),
            current,
        ))))
}

/// `ObjectScopeResolver::GetVariable`: used by the resolver to get values for feature 0F
/// deterministic spritegroups. `ro` is the evaluating record, whose file is the scope's
/// `ro.grffile`.
///
/// # Safety
/// `ro` is the evaluating object's live record and `available` its writable flag.
#[allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "the evaluating record and its file; the original passes the parameter as uint8_t"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original variable switch, kept whole in its order"
)]
pub(crate) unsafe fn get_variable(
    s: &ObjectServices,
    ro: *const ResolverObject,
    scope: &ObjectScope,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    let c = Ctx::new(s);
    let map = c.map();
    // SAFETY: The caller's contract: a resolving object's file is live.
    let grffile = || unsafe { GRFFileRef::of(c.shared, (*ro).grffile) };
    let badges = || object_spec_badges(scope.spec);

    // We get the town from the object, or we calculate the closest
    // town if we need to when there's no object.
    let mut t: *const TownHandle = ptr::null();

    let unhandled = || {
        debug!(grf, 1, "Unhandled object variable 0x{:X}", variable);

        // SAFETY: The caller's contract.
        unsafe { available.write(false) };
        u32::MAX
    };

    if scope.obj.is_null() {
        match variable {
            // Allow these when there's no object.
            0x41 | 0x60 | 0x61 | 0x62 | 0x64 => {}

            // Allow these, but find the closest town.
            0x45 | 0x46 => {
                if !map.is_valid_tile(scope.tile) {
                    return unhandled();
                }
                t = crate::town::spatial::closest_town_from_tile(c.shared, scope.tile, u32::MAX);
            }

            // Construction date
            0x42 => {
                return crate::timer_game_common::calendar_date()
                    .base()
                    .cast_unsigned();
            }

            // Object founder information
            0x44 => return u32::from(c.current_company().base()),

            // Object view
            0x48 => return u32::from(scope.view),

            0x7A => {
                return badges().get_badge_variable_result(grffile(), parameter);
            }

            // Disallow the rest:
            // 0x40: Relative position is passed as parameter during construction.
            // 0x43: Animation counter is only for actual tiles.
            // 0x47: Object colour is only valid when its built.
            // 0x63: Animation counter of nearby tile, see above.
            _ => return unhandled(),
        }

        // If there's an invalid tile, then we don't have enough information at all.
        if !map.is_valid_tile(scope.tile) {
            return unhandled();
        }
    } else {
        t = load((s.town)(scope.obj)).cast_const();
    }

    match variable {
        // Relative position.
        0x40 => {
            let offset = scope.tile - location_tile(s, scope.obj);
            let offset_x = map.dimensions.tile_x(offset);
            let offset_y = map.dimensions.tile_y(offset);
            offset_y << 20 | offset_x << 16 | offset_y << 8 | offset_x
        }

        // Tile information.
        0x41 => {
            u32::from(map.tile_slope(scope.tile).to_underlying()) << 8
                | crate::newgrf_commons::get_terrain_type(
                    &map,
                    scope.tile,
                    crate::newgrf_commons::TileContext::TCX_NORMAL,
                )
        }

        // Construction date
        0x42 => load((s.build_date)(scope.obj)).base().cast_unsigned(),

        // Animation counter
        0x43 => u32::from(map.get_animation_frame(scope.tile)),

        // Object founder information
        0x44 => u32::from(map.owner(scope.tile).base()),

        // Get town zone and Manhattan distance of closest town
        0x45 => {
            let town = (c.shared.town_owner)(t);
            // SAFETY: A live town, which the object or the closest-town search gives.
            let (zone, xy) = unsafe {
                (
                    crate::town::get_town_radius_group(town, scope.tile, map.dimensions),
                    crate::town::position(town),
                )
            };
            u32::from(zone.to_underlying()) << 16
                | u32::from(crate::math::clamp_to_u16(i64::from(
                    map.dimensions.distance_manhattan(scope.tile, xy),
                )))
        }

        // Get square of Euclidean distance of closest town
        0x46 => {
            // SAFETY: As above.
            let xy = unsafe { crate::town::position((c.shared.town_owner)(t)) };
            map.dimensions.distance_square(scope.tile, xy)
        }

        // Object colour
        0x47 => u32::from(load((s.colour)(scope.obj))),

        // Object view
        0x48 => u32::from(load((s.view)(scope.obj))),

        // Get object ID at offset param
        0x60 => get_object_id_at_offset(
            c,
            crate::newgrf_commons::get_nearby_tile(
                &map,
                parameter as u8,
                scope.tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            ),
            grffile().grfid(),
        ),

        // Get random tile bits at offset param
        0x61 => {
            let tile = crate::newgrf_commons::get_nearby_tile(
                &map,
                parameter as u8,
                scope.tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            );
            if map.is_tile_type(tile, TileType::MP_OBJECT) && (s.get_by_tile)(tile) == scope.obj {
                u32::from((s.get_object_random_bits)(tile))
            } else {
                0
            }
        }

        // Land info of nearby tiles
        0x62 => get_nearby_object_tile_information(
            c,
            &map,
            parameter as u8,
            scope.tile,
            if scope.obj.is_null() {
                ObjectID::Invalid
            } else {
                load((s.index)(scope.obj))
            },
            grffile().grf_version() >= 8,
        ),

        // Animation counter of nearby tile
        0x63 => {
            let tile = crate::newgrf_commons::get_nearby_tile(
                &map,
                parameter as u8,
                scope.tile,
                true,
                crate::direction_type::Axis::INVALID_AXIS,
            );
            if map.is_tile_type(tile, TileType::MP_OBJECT) && (s.get_by_tile)(tile) == scope.obj {
                u32::from(map.get_animation_frame(tile))
            } else {
                0
            }
        }

        // Count of object, distance of closest instance
        0x64 => get_count_and_distance_of_closest_instance(
            c,
            parameter as u8,
            grffile().grfid(),
            scope.tile,
            scope.obj,
        ),

        0x7A => badges().get_badge_variable_result(grffile(), parameter),

        _ => unhandled(),
    }
}

/// `ObjectScopeResolver::GetVariable`, for the C++ scope's override.
///
/// # Safety
/// `ro` is the scope's evaluating record, `scope` the C++ scope's live member and `available`
/// its writable flag.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's records")]
pub unsafe extern "C" fn openttd_rust_object_variable(
    ro: *const ResolverObject,
    scope: *const ObjectScope,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { get_variable(services(), ro, &*scope, variable, parameter, available) }
}

/// `ObjectResolverObject::GetTown`: get the town resolver scope that belongs to this object
/// resolver. On the first call, the town scope is created (if possible), in `holder`, the
/// `town_scope` of a Rust-built or a C++-built object. Returns the town scope, if available.
pub(crate) fn get_town<H: TownHolder>(
    s: &ObjectServices,
    object_scope: &ObjectScope,
    mut holder: H,
) -> Option<H::Scope> {
    if let Some(town) = holder.existing() {
        return Some(town);
    }
    let t = if object_scope.obj.is_null() {
        crate::town::spatial::closest_town_from_tile(table(s.shared), object_scope.tile, u32::MAX)
            .cast_mut()
    } else {
        load((s.town)(object_scope.obj))
    };
    if t.is_null() {
        return None;
    }
    Some(holder.emplace(t, object_scope.obj.is_null()))
}

/// `ObjectResolverObject::GetScope`'s choice: `object_scope` for `VSG_SCOPE_SELF`, `GetTown`'s
/// scope for `VSG_SCOPE_PARENT` where there is a town, else `ResolverObject::GetScope`'s
/// `default_scope`.
pub(crate) fn object_get_scope<T>(
    scope: VarSpriteGroupScope,
    object_scope: T,
    get_town: impl FnOnce() -> Option<T>,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => object_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => get_town().unwrap_or(default_scope),
        _ => default_scope,
    }
}

/// The `town_scope` of the C++-built `ObjectResolverObject` `ro`, through the object
/// resolver table's two bindings.
struct NativeObjectTownHolder<'a> {
    /// The object resolver table.
    r: &'a ResolverServices,
    /// The C++ object.
    ro: *mut NativeResolverObject,
}
impl TownHolder for NativeObjectTownHolder<'_> {
    type Scope = *mut NativeScopeResolver;
    fn existing(&mut self) -> Option<*mut NativeScopeResolver> {
        let town = (self.r.existing_town)(self.ro);
        (!town.is_null()).then_some(town)
    }
    fn emplace(&mut self, t: *mut TownHandle, readonly: bool) -> *mut NativeScopeResolver {
        (self.r.make_town)(self.ro, t, readonly)
    }
}

/// `ObjectResolverObject::GetTown` of the C++-built object `ro`, whose object scope is
/// `object_scope`: its C++ town scope, or null.
fn native_town(
    s: &ObjectServices,
    ro: *mut NativeResolverObject,
    object_scope: &ObjectScope,
) -> Option<*mut NativeScopeResolver> {
    let holder = NativeObjectTownHolder {
        r: table(s.resolver),
        ro,
    };
    get_town(s, object_scope, holder)
}

/// `ObjectResolverObject::GetScope`, for the C++ object's override, which C++ calls on an
/// object that may never have been evaluated: the C++ addresses of the object scope `own`,
/// its town scope or `default_scope`.
///
/// # Safety
/// `ro` is the live C++ object whose scope `own` holds `object_scope`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's records")]
pub unsafe extern "C" fn openttd_rust_object_scope(
    object_scope: *const ObjectScope,
    ro: *mut NativeResolverObject,
    own: *mut NativeScopeResolver,
    default_scope: *mut NativeScopeResolver,
    scope: u8,
) -> *mut NativeScopeResolver {
    let s = services();
    object_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        own,
        // SAFETY: The caller's contract.
        || native_town(s, ro, unsafe { &*object_scope }),
        default_scope,
    )
}

/// `ObjectResolverObject::GetTown` of the evaluating object `ro`, whose object scope is
/// `object_scope`, as a scope value: the town scope a Rust-built object holds, or the C++
/// object's, whose address `bind` turns into a value.
///
/// # Safety
/// `ro` is the evaluating object's live record with its scopes bound.
#[allow(unsafe_code, reason = "the evaluating record and its state")]
pub(crate) unsafe fn evaluating_town(
    s: &ObjectServices,
    ro: *mut ResolverObject,
    object_scope: &ObjectScope,
    bind: impl FnOnce(*mut NativeScopeResolver) -> ScopeResolver,
) -> Option<ScopeResolver> {
    // SAFETY: The caller's contract.
    let (native, state) = unsafe { ((*ro).native, (*ro).scopes.state) };
    if native.is_null() {
        let object = state.cast::<ObjectResolverObject>();
        // SAFETY: A Rust-built object's state is the object itself, live through its
        // evaluation.
        let holder = RustTownHolder::new(unsafe { &raw mut (*object).town_scope });
        get_town(s, object_scope, holder)
    } else {
        native_town(s, native, object_scope).map(bind)
    }
}

/// `ObjectResolverObject::GetDebugID`: the object's local ID.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
)]
pub(crate) fn get_debug_id(scope: &ObjectScope) -> u32 {
    u32::from(read_field!(scope.spec, grf_prop.local_id))
}

/// `ObjectResolverObject::GetDebugID`, for the C++ object's override.
///
/// # Safety
/// `scope` is the C++ object's live object scope.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's member")]
pub unsafe extern "C" fn openttd_rust_object_debug_id(scope: *const ObjectScope) -> u32 {
    // SAFETY: The caller's contract.
    get_debug_id(unsafe { &*scope })
}

/// The body of `ObjectResolverObject`'s constructor: the root group of `ro`.
fn object_resolver_object_body(ro: &mut ResolverObject, spec: *const ObjectSpec, obj: *mut Object) {
    let group = object_spec_sprite_group(spec, !obj.is_null());
    ro.root_spritegroup = group;
}

/// The body of `ObjectResolverObject`'s constructor, for the C++ object.
///
/// # Safety
/// `ro` is the C++ object's live record.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's record")]
pub unsafe extern "C" fn openttd_rust_object_resolver_object(
    ro: *mut ResolverObject,
    spec: *const ObjectSpec,
    obj: *mut Object,
) {
    // SAFETY: The caller's contract.
    object_resolver_object_body(unsafe { &mut *ro }, spec, obj);
}

/// `ObjectResolverObject`: a resolver object to be used with feature 0F spritegroups.
pub(crate) struct ObjectResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// The object scope resolver.
    object_scope: ObjectScope,
    /// The town scope resolver (created on the first call).
    town_scope: Option<crate::town::resolver::TownScope>,
}

impl ObjectResolverObject {
    /// `ObjectResolverObject::ObjectResolverObject`: constructor of the object resolver.
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn new(args: &ObjectResolverArgs) -> Self {
        let mut object = Self {
            base: ResolverObject::new(
                read_field!(args.spec, grf_prop.grffile).cast(),
                args.callback,
                args.param1,
                args.param2,
            ),
            object_scope: ObjectScope::new(args.obj, args.spec, args.tile, args.view),
            town_scope: None,
        };
        object_resolver_object_body(&mut object.base, args.spec, args.obj);
        object
    }
}

impl ResolverObjectMethods<'static> for ObjectResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        table(services().shared).sprite_groups()
    }
    /// The record, with the object's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut *self).cast::<c_void>();
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::OBJECT,
                ScopeData {
                    object: &raw const self.object_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::OBJECT, state)
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}

/// `GetObjectCallback`: perform a callback for an object. `args` holds the callback to
/// perform, its two parameters, the specification of the object (the entry point), the
/// object to call the callback for, the tile the callback is called for and the view of the
/// object (only used when the object is null); `regs100` receives additional result values
/// from registers 100+. Returns the result of the callback.
pub(crate) fn get_object_callback(args: &ObjectResolverArgs, regs100: RegisterSpan) -> u16 {
    let mut object = ObjectResolverObject::new(args);
    object.resolve_callback(regs100)
}

/// `GetObjectCallback`, for the C++ facade.
///
/// # Safety
/// `args` is live, and `registers` holds `count` writable values or is null with `count`
/// zero.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and the caller's records")]
pub unsafe extern "C" fn openttd_rust_object_callback(
    args: *const ObjectResolverArgs,
    registers: *mut i32,
    count: usize,
) -> u16 {
    // SAFETY: The caller's contract: `registers` addresses `count` writable registers for the call.
    let regs100 = unsafe { RegisterSpan::from_raw(registers, count) };
    // SAFETY: The caller's contract.
    get_object_callback(unsafe { &*args }, regs100)
}

/// Helper class for animation control.
pub(crate) struct ObjectAnimationBase;

impl crate::newgrf_animation_base::AnimationBase for ObjectAnimationBase {
    type Tspec = ObjectSpec;
    type Tobj = Object;
    type Textra = i32;
    type Tframehelper = crate::newgrf_animation_base::TileAnimationFrameAnimationHelper;
    type CallbackMasks = ObjectCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: ObjectCallbackMask = ObjectCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: ObjectCallbackMask = ObjectCallbackMask::AnimationNextFrame;

    /// `StubGetObjectCallback`: a stub to get the object callback for the animation, which
    /// does not use the extra data.
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const ObjectSpec,
        obj: *mut Object,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        get_object_callback(
            &ObjectResolverArgs {
                callback,
                param1,
                param2,
                ..ObjectResolverArgs::new(spec, obj, tile)
            },
            RegisterSpan::EMPTY,
        )
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn animation_speed(spec: *const ObjectSpec) -> u8 {
        read_field!(spec, animation.speed)
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn animation_frames(spec: *const ObjectSpec) -> u8 {
        read_field!(spec, animation.frames)
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn animation_status(spec: *const ObjectSpec) -> crate::newgrf_animation_type::AnimationStatus {
        read_field!(spec, animation.status)
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn callback_mask(spec: *const ObjectSpec) -> ObjectCallbackMasks {
        read_field!(spec, callback_mask)
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn grffile(spec: *const ObjectSpec) -> *const crate::newgrf::GRFFile {
        read_field!(spec, grf_prop.grffile).cast()
    }
    #[expect(
        unsafe_code,
        reason = "field-sized loads and stores of a live spec (the module contract)"
    )]
    fn grfid(spec: *const ObjectSpec) -> u32 {
        read_field!(spec, grf_prop.grfid)
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDObjectHiddenArea" ["landscape"] => HiddenArea { index, first_tile };
    "OpenTTDObjectResolverServices" ["landscape"] => ResolverServices {
        existing_town,
        make_town,
    };
    "OpenTTDObjectServices" ["landscape"] => ObjectServices {
        authority,
        build_date,
        can_allocate_item,
        cargo,
        colour,
        command,
        company,
        cost,
        delete_object,
        get_by_tile,
        get_company_recolour_offset,
        get_object_index,
        get_object_random_bits,
        get_object_type,
        index,
        location,
        make_object,
        new_object,
        next,
        resolver,
        restoration,
        shared,
        town,
        towns,
        r#type => type,
        view,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_counts_and_nested_industry_tunnel_scratch_follow_source_scope() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_type_counts();
        dec_type_count(ObjectType::from_base(63999));
        assert_eq!(get_type_count(ObjectType::from_base(63999)), u16::MAX);
        inc_type_count(ObjectType::from_base(63999));
        assert_eq!(get_type_count(ObjectType::from_base(63999)), 0);
        inc_type_count(ObjectType::from_base(3));
        std::thread::spawn(|| {
            assert_eq!(get_type_count(ObjectType::from_base(3)), 1);
            inc_type_count(ObjectType::from_base(3));
        })
        .join()
        .unwrap();
        assert_eq!(get_type_count(ObjectType::from_base(3)), 2);

        let map = Map::from_log_x(6);
        clear_areas();
        let area = TileArea::new(TileIndex::from_base(10), 2, 2);
        let index = emplace_cleared_object(TileIndex::from_base(10), area);
        let industry = snapshot_areas();
        // Tunnel hides its first tile while nested terraform appends/reallocates.
        set_first_tile(index, TileIndex::INVALID_TILE);
        for _ in 0..4096 {
            emplace_cleared_object(TileIndex::from_base(10), area);
        }
        set_first_tile(index, TileIndex::from_base(10));
        assert_eq!(
            find_cleared_object(map, TileIndex::from_base(11)),
            Some(index)
        );
        // Industry's original copy/restore point restores the whole ordered list.
        restore_areas(industry);
        assert_eq!(snapshot_areas().len(), 1);
        assert_eq!(first_tile(index), TileIndex::from_base(10));
        assert_eq!(
            find_cleared_object(map, TileIndex::from_base(75)),
            Some(index)
        );
        assert_eq!(find_cleared_object(map, TileIndex::from_base(76)), None);
        clear_areas();
        reset_type_counts();
    }
}
