/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Industry and industry-tile `NewGRF` resolvers (`src/newgrf_industries.cpp`,
//! `src/newgrf_industrytiles.cpp`).
//!
//! Implements `Action2` variable resolution, scope construction, persistent-storage writes,
//! callbacks, probability evaluation, temporary cargo refusal, and animation metadata.
//!
//! Rust owns `ResolverContext` (shared fields for `IndustriesScopeResolver` and
//! `IndustryTileScopeResolver`), `IndustriesResolverObject<'a>`,
//! `IndustryTileResolverObject<'a>`, `map_new_grf_industry_type`, `get_relative_position`,
//! `industries_get_variable`, `industry_tile_get_variable`, `store_psa`, `get_town` (generic
//! over `TownHolder` from `town::resolver`), scope selectors (`industries_get_scope`,
//! `industry_tile_get_scope`), debug ID lookup, `get_industry_callback`,
//! `get_industry_tile_callback`, `get_industry_probability_callback`,
//! `industry_temporarily_refuses_cargo`, and `IndustryAnimationBase` (implementing
//! `crate::newgrf_animation_base::AnimationBase`).
//!
//! `ResolverServices` bundles shared `Services`, `LifecycleServices`, `TileServices`,
//! industry/town/founder lookups, `PersistentStorageArray<256>` accessors (`psa`/`set_psa`),
//! unhandled-callback reporting, and hooks (`existing_town`, `make_town`) for C++-built objects
//! holding an optional town scope, backing the `extern "C"` exports
//! (`openttd_rust_storage_industry`, `openttd_rust_industry_*`,
//! `openttd_rust_industries_scope_new`, `openttd_rust_industry_tile_*`). `IndustrySpec` and
//! `IndustryTileSpec` (`crate::industrytype`) and `GRFFile` (`crate::newgrf`) records live in
//! Rust and are viewed in place by C++; industry and town pool shells, persistent-storage backing
//! objects, and C++-constructed resolver objects (bridged via `NativeTownHolder`) stay native.
//!
//! There are no module-level mutable statics; contexts are stack values and `ResolverServices`
//! tables are immutable for each synchronous entry. Under the game-state mutex, industry state,
//! `World`, and ordered registries are read directly, and `grffile` pointers must stay live for
//! the active resolution; `Action2`, town, and storage calls may reenter, so no mutable borrow
//! survives across them.
use super::{Builder, Industry, LifecycleServices, ShellHandle, TileServices, TownHandle};
use crate::bitmath_func::{gb, has_bit, set_bit};
use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::CargoType;
use crate::company_type::{CompanyID, Owner};
use crate::debug::debug;
use crate::direction_type::Axis;
use crate::history_type::{LAST_MONTH, THIS_MONTH};
use crate::industry_type::{IndustryGfx, IndustryID, IndustryRandomTriggers, IndustryType};
use crate::industrytype::{
    IndustryBehaviour, behaviour, callback_mask, get_industry_spec, get_industry_tile_spec,
};
use crate::map_func::World;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::{
    CALLBACK_FAILED, CallbackID, IndustryCallbackMask, IndustryCallbackMasks,
    IndustryTileCallbackMask, IndustryTileCallbackMasks,
};
use crate::newgrf_commons::get_nearby_tile;
use crate::newgrf_industries::IndustryAvailabilityCallType;
use crate::newgrf_spritegroup::{
    RandomTriggersBase, RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods,
    ResolverScopes, ScopeClass, ScopeData, ScopeResolver, SpecializedResolverObject, SpriteGroup,
    VarSpriteGroupScope,
};
use crate::newgrf_storage::PersistentStorageRef;
use crate::services_assert::native_assert;
use crate::tile_type::{TILE_HEIGHT, TileIndex};
use crate::timer_game_calendar::{CalendarDate, CalendarTime};
use crate::timer_game_economy::{EconomyDate, EconomyTime, EconomyYear};
use crate::town::resolver::{NativeTownHolder, TownHolder, TownScope};
use crate::town_type::TownID;
use crate::witness;
use std::{ffi::c_void, ptr};

/// The scope state shared by `IndustriesScopeResolver` and `IndustryTileScopeResolver`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ResolverContext {
    pub owner: *mut Industry,
    pub industry: *mut ShellHandle,
    pub town: *mut TownHandle,
    pub tile: u32,
    pub random_bits: u32,
    pub id: u16,
    pub kind: u8,
}
impl ResolverContext {
    /// `tile`: the tile related to the object.
    fn tile(&self) -> TileIndex {
        TileIndex::from_base(self.tile)
    }
    /// `industry->index`, or `IndustryID::Invalid()` for a construction check.
    fn index(&self) -> IndustryID {
        IndustryID::from_base(self.id)
    }
    /// `IndustriesScopeResolver::type`: the type of the industry.
    fn r#type(&self) -> IndustryType {
        IndustryType::from_base(self.kind)
    }
}
#[repr(C)]
pub struct ResolverRef {
    pub owner: *mut Industry,
    pub town: *mut TownHandle,
}
#[repr(C)]
pub struct ResolverServices {
    pub shared: *const crate::services::Services,
    pub lifecycle: *const LifecycleServices,
    pub tile: *const TileServices,
    pub get: unsafe extern "C" fn(u16) -> ResolverRef,
    pub clean_gfx: unsafe extern "C" fn(u32) -> u16,
    pub water_distance: unsafe extern "C" fn(u32, bool) -> u32,
    pub town_id: unsafe extern "C" fn(*const crate::town_type::TownHandle) -> u16,
    /// `Industry::psa`.
    pub psa: unsafe extern "C" fn(
        *mut ShellHandle,
    ) -> *mut crate::newgrf_storage::PersistentStorageArray<256>,
    /// `Industry::psa = psa`.
    pub set_psa:
        unsafe extern "C" fn(*mut ShellHandle, *mut crate::newgrf_storage::PersistentStorage),
    pub unhandled: unsafe extern "C" fn(u8, bool, bool, u16),
    /// `IndustriesResolverObject::town_scope.has_value()` of a C++-built object: the scope, or
    /// null.
    pub existing_town: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    /// `IndustriesResolverObject::town_scope.emplace` of a C++-built object.
    pub make_town: unsafe extern "C" fn(*mut c_void, *mut TownHandle, bool) -> *mut c_void,
    /// `Industry::town`.
    pub town: unsafe extern "C" fn(*mut ShellHandle) -> *const TownHandle,
}
impl ResolverServices {
    pub(crate) fn shared(&self) -> &crate::services::Services {
        unsafe { &*self.shared }
    }
    /// `ro.grffile`, the file of a resolver the original dereferences.
    fn resolver_grffile(&self, ro: *const ResolverObject) -> GRFFileRef<'_> {
        // SAFETY: The evaluating record; a resolver's file is live while it resolves.
        unsafe { GRFFileRef::of(self.shared(), (*ro).grffile) }
    }
    pub(crate) fn lifecycle(&self) -> &LifecycleServices {
        unsafe { &*self.lifecycle }
    }
    pub(crate) fn tile(&self) -> &TileServices {
        unsafe { &*self.tile }
    }
    /// The station-catchment table, whose `industry_owner` and `industry_id` read a shell.
    fn catchment(&self) -> &crate::station::CatchmentServices {
        // SAFETY: The catchment table lives for the process.
        unsafe { &*(self.shared().station_catchment)() }
    }
    /// `industry->index`.
    pub(crate) fn index(&self, industry: *mut ShellHandle) -> IndustryID {
        (self.catchment().industry_id)(industry)
    }
    /// `Industry::town`.
    pub(crate) fn town(&self, industry: *mut ShellHandle) -> *const TownHandle {
        // SAFETY: A live shell.
        unsafe { (self.town)(industry) }
    }
    fn map(&self) -> crate::map_func::Map {
        self.shared().map()
    }
    /// `IsTileType(tile, MP_INDUSTRY)`.
    fn is_industry_tile(&self, tile: TileIndex) -> bool {
        crate::tile_map::is_tile_type(self.shared(), tile, crate::tile_type::TileType::MP_INDUSTRY)
    }
    /// `Industry::TileBelongsToIndustry`, for the industry with this index.
    fn tile_belongs_to_industry(&self, tile: TileIndex, index: IndustryID) -> bool {
        super::tile_belongs_to_industry(&crate::map_func::World::new(self.shared()), tile, index)
    }
    /// `GetCleanIndustryGfx`.
    fn get_clean_industry_gfx(&self, tile: TileIndex) -> IndustryGfx {
        IndustryGfx::from_base(unsafe { (self.clean_gfx)(tile.base()) })
    }
    /// `GetClosestWaterDistance`.
    fn get_closest_water_distance(&self, tile: TileIndex, water: bool) -> u32 {
        unsafe { (self.water_distance)(tile.base(), water) }
    }
    /// `GetAnimationFrame` of an industry tile.
    fn get_animation_frame(&self, tile: TileIndex) -> u8 {
        crate::map_func::World::new(self.shared()).get_animation_frame(tile)
    }
    /// `GetIndustryRandomBits`.
    fn get_industry_random_bits(&self, tile: TileIndex) -> u8 {
        unsafe { (self.lifecycle().random_bits)(tile.base()) }
    }
    /// `industry->psa`.
    ///
    /// # Safety
    /// `industry` is a live industry, whose storage stays live while the handle is used.
    unsafe fn psa(&self, industry: *mut ShellHandle) -> Option<PersistentStorageRef> {
        // SAFETY: the caller's contract.
        unsafe { PersistentStorageRef::of((self.psa)(industry)) }
    }
}
/// `Town::xy`, read from the town's Rust owner.
fn xy(town: *const TownHandle, s: &ResolverServices) -> TileIndex {
    // SAFETY: `town` is the resolved industry's live town; the owner outlives this read.
    unsafe { crate::town::position((s.shared().town_owner)(town)) }
}
/// `Town::index`.
pub(crate) fn index(town: *const TownHandle, s: &ResolverServices) -> TownID {
    TownID::from_base(unsafe { (s.town_id)(town.cast()) })
}

/// `MapNewGRFIndustryType`: map the GRF local type `grf_type` of the GRF `grf_id` to an
/// industry type in the global scope.
#[allow(
    clippy::cast_possible_truncation,
    reason = "MapNewGRFIndustryType keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn map_new_grf_industry_type(grf_type: IndustryType, grf_id: u32) -> IndustryType {
    if grf_type == IndustryType::IT_INVALID {
        return IndustryType::IT_INVALID;
    }
    if !has_bit(grf_type.base(), 7) {
        return IndustryType::from_base(gb(u32::from(grf_type.base()), 0, 7) as u8);
    }
    IndustryType::from_base(
        (unsafe {
            (*crate::override_manager::industry_mngr())
                .industry_get_id(gb(u32::from(grf_type.base()), 0, 7) as u16, grf_id)
        }) as u8,
    )
}
/// `GetIndustryIDAtOffset`: make an analysis of a tile and check for its belonging to the
/// same industry, and/or the same grf file. `tile` is the tile to query, `i` the industry to
/// compare the tile to and `cur_grfid` the GRFID of the current callback chain. Returns the
/// value encoded as per NFO specs.
fn get_industry_id_at_offset(
    tile: TileIndex,
    i: IndustryID,
    cur_grfid: u32,
    s: &ResolverServices,
) -> u32 {
    if !s.tile_belongs_to_industry(tile, i) {
        // No industry and/or the tile does not have the same industry as the one we match it with
        return 0xFFFF;
    }
    let gfx = s.get_clean_industry_gfx(tile);
    let indtsp = unsafe { (*get_industry_tile_spec(gfx)).grf_prop };
    // Does it belongs to an old type?
    if gfx < IndustryGfx::NEW_INDUSTRYTILEOFFSET {
        // It is an old tile.  We have to see if it's been overridden
        // has it been overridden?
        if IndustryGfx::from_base(indtsp.override_id) == IndustryGfx::INVALID_INDUSTRYTILE {
            // no. Tag FF + the gfx id of that tile
            return 0xFF << 8 | u32::from(gfx.base());
        }
        // Overridden
        let tile_ovr = unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(indtsp.override_id))).grf_prop
        };
        return if tile_ovr.grfid == cur_grfid {
            // same grf file
            u32::from(tile_ovr.local_id)
        } else {
            // not the same grf file
            0xFFFE
        };
    }
    // Not an 'old type' tile
    if indtsp.has_sprite_groups() {
        // same industry, same grf ?
        if indtsp.grfid == cur_grfid {
            u32::from(indtsp.local_id)
        } else {
            // Defined in another grf file
            0xFFFE
        }
    } else {
        // The tile has no spritegroup
        // so just give it the substitute
        0xFF << 8 | u32::from(indtsp.subst_id)
    }
}
/// `GetNearbyIndustryTileInformation`: based on newhouses equivalent, but adapted for
/// newindustries. `parameter` from the callback is in fact a pair of coordinates; `tile` is the
/// tile from which the callback was initiated and `index` the industry being queried for.
/// `signed_offsets` tells whether the x and y offsets encoded in `parameter` are signed, and
/// `grf_version8` whether we are dealing with a new `NewGRF` which uses GRF version >= 8.
/// Returns a construction of bits obeying the newgrf format.
fn get_nearby_industry_tile_information(
    parameter: u8,
    mut tile: TileIndex,
    index: IndustryID,
    signed_offsets: bool,
    grf_version8: bool,
    s: &ResolverServices,
) -> u32 {
    // only perform if it is required
    if parameter != 0 {
        tile = get_nearby_tile(
            &World::new(s.shared()),
            parameter,
            tile,
            signed_offsets,
            Axis::INVALID_AXIS,
        );
    }
    let is_same_industry = s.tile_belongs_to_industry(tile, index);
    crate::newgrf_commons::get_nearby_tile_information(&World::new(s.shared()), tile, grf_version8)
        | (u32::from(is_same_industry) << 8)
}
/// `GetRelativePosition`: the position of `tile` relative to `ind_tile`, the northernmost tile
/// of the industry.
///
/// ```text
/// Format: 00yxYYXX
/// Variable  Content
/// x         the x offset from the northernmost tile
/// XX        same, but stored in a byte instead of a nibble
/// y         the y offset from the northernmost tile
/// YY        same, but stored in a byte instead of a nibble
/// ```
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetRelativePosition keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn get_relative_position(
    tile: TileIndex,
    ind_tile: TileIndex,
    map: crate::map_func::Map,
) -> u32 {
    let x = map.tile_x(tile).wrapping_sub(map.tile_x(ind_tile)) as u8;
    let y = map.tile_y(tile).wrapping_sub(map.tile_y(ind_tile)) as u8;
    (u32::from(y & 0xF) << 20) | (u32::from(x & 0xF) << 16) | (u32::from(y) << 8) | u32::from(x)
}
/// `Industry::industries[type].size()`.
unsafe fn industries_of_type_count(builder: *const Builder, kind: IndustryType) -> usize {
    unsafe { (&(*builder).registry)[usize::from(kind.base())].len() }
}
/// `Industry::industries[type][n]`.
unsafe fn industries_of_type_at(
    builder: *const Builder,
    kind: IndustryType,
    n: usize,
) -> IndustryID {
    unsafe { (&(*builder).registry)[usize::from(kind.base())][n] }
}
/// `GetClosestIndustry`.
fn get_closest_industry(
    tile: TileIndex,
    kind: IndustryType,
    current: &ResolverContext,
    builder: *const Builder,
    s: &ResolverServices,
    map: crate::map_func::Map,
) -> u32 {
    let mut best_dist = u32::MAX;
    for n in 0..unsafe { industries_of_type_count(builder, kind) } {
        let industry = unsafe { industries_of_type_at(builder, kind, n) };
        if industry == current.index() {
            continue;
        }
        let other = unsafe { (s.get)(industry.base()) };
        best_dist = best_dist
            .min(map.distance_manhattan(tile, unsafe { super::location_tile(other.owner) }));
    }
    best_dist
}
/// `GetCountAndDistanceOfClosestInstance`: implementation of both var 67 and 68, since the
/// mechanism is almost the same, it is easier to regroup them on the same function.
/// `param_set_id` is the parameter given to the callback, which is the set id, or the local
/// id, in our terminology. `layout_filter` is the layout to filter on, `town_filter` whether
/// to filter on the same town as the current industry, and `current` the industry for which
/// the inquiry is made. Returns the formatted answer to the callback: rr(reserved) cc(count)
/// dddd(manhattan distance of closest sister).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GetCountAndDistanceOfClosestInstance keeps the original's implicit C++ integer conversions"
)]
fn get_count_and_distance_of_closest_instance(
    param_set_id: u8,
    layout_filter: u8,
    town_filter: bool,
    current: &ResolverContext,
    builder: *const Builder,
    s: &ResolverServices,
) -> u32 {
    // Get the GRFID of the definition to look for in register 100h
    let mut grf_id = crate::newgrf_spritegroup::get_register(0x100) as u32;
    // Determine what will be the industry type to look for
    let industry_type = if grf_id == 0 {
        // this is a default industry type
        IndustryType::from_base(param_set_id)
    } else {
        // current grf
        if grf_id == 0xFFFF_FFFF {
            grf_id = unsafe {
                (*get_industry_spec(IndustryType::from_base((*current.owner).metadata.kind)))
                    .grf_prop
                    .props
                    .grfid
            };
        }
        // use the grfid specified in register 100h
        let mut param_set_id = u32::from(param_set_id);
        // bit 7 means it is not an old type
        set_bit(&mut param_set_id, 7);
        map_new_grf_industry_type(IndustryType::from_base(param_set_id as u8), grf_id)
    };
    // If the industry type is invalid, there is none and the closest is far away.
    if industry_type >= IndustryType::NUM_INDUSTRYTYPES {
        return 0xFFFF;
    }
    let map = s.map();
    let tile = unsafe { super::location_tile(current.owner) };
    let mut count: u8 = 0;
    let mut closest_dist = u32::MAX;
    if layout_filter == 0 && !town_filter {
        // If the filter is 0, it could be because none was specified as well as being really a 0.
        // In either case, just do the regular var67
        witness::hit(witness::INDUSTRY_RESOLVER_COUNT);
        closest_dist = get_closest_industry(tile, industry_type, current, builder, s, map);
        count = unsafe { industries_of_type_count(builder, industry_type) }
            .min(usize::from(u8::MAX)) as u8;
    } else {
        // Count only those who match the same industry type and layout filter
        // Unfortunately, we have to do it manually
        witness::hit(witness::INDUSTRY_RESOLVER_FILTERED_COUNT);
        for n in 0..unsafe { industries_of_type_count(builder, industry_type) } {
            let industry = unsafe { industries_of_type_at(builder, industry_type, n) };
            if industry == current.index() {
                continue;
            }
            let i = unsafe { (s.get)(industry.base()) };
            if (layout_filter == 0
                || unsafe { (*i.owner).metadata.selected_layout } == layout_filter)
                && (!town_filter || i.town == current.town)
            {
                closest_dist = closest_dist
                    .min(map.distance_manhattan(tile, unsafe { super::location_tile(i.owner) }));
                count = count.wrapping_add(1);
            }
        }
    }
    (u32::from(count) << 16) | gb(closest_dist, 0, 16)
}
/// The `Debug(grf, 1, "Unhandled ...")` tail of the scope resolvers: report the
/// unhandled variable, mark it unavailable and return `UINT_MAX`.
fn unhandled_variable(
    variable: u8,
    available: *mut bool,
    tile: bool,
    missing: bool,
    callback: CallbackID,
    s: &ResolverServices,
) -> u32 {
    unsafe {
        (s.unhandled)(variable, tile, missing, callback.to_underlying());
        *available = false;
    }
    u32::MAX
}
/// `IndustriesScopeResolver::GetVariable`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "IndustriesScopeResolver::GetVariable keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "IndustriesScopeResolver::GetVariable is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
pub(crate) fn industries_get_variable(
    c: &ResolverContext,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
    builder: *const Builder,
    s: &ResolverServices,
) -> u32 {
    witness::hit(witness::INDUSTRY_RESOLVER_VARIABLE);
    // SAFETY: The evaluating record.
    let callback = unsafe { (*ro).callback };
    let i = c.owner;
    if callback == CallbackID::CBID_INDUSTRY_LOCATION {
        // Variables available during construction check.
        witness::hit(witness::INDUSTRY_RESOLVER_LOCATION);
        match variable {
            0x7A => {
                let badges = unsafe { (*get_industry_spec(c.r#type())).badges.badge_view() };
                return badges.get_badge_variable_result(s.resolver_grffile(ro), parameter);
            }
            0x80 => return c.tile().base(),
            0x81 => return gb(c.tile().base(), 8, 8),
            // Pointer to the town the industry is associated with
            0x82 => return u32::from(index(c.town, s).base()),
            // not supported
            0x83..=0x85 => debug!(grf, 0, "NewGRFs shouldn't be doing pointer magic"),
            // Number of the layout
            0x86 => return u32::from(unsafe { (*i).metadata.selected_layout }),
            // Ground type
            0x87 => {
                return crate::newgrf_commons::get_terrain_type(
                    &crate::map_func::World::new(s.shared()),
                    c.tile(),
                    crate::newgrf_commons::TileContext::TCX_NORMAL,
                );
            }
            // Town zone
            0x88 => {
                return u32::from(
                    unsafe {
                        crate::town::get_town_radius_group(
                            (s.shared().town_owner)(c.town),
                            c.tile(),
                            s.shared().map(),
                        )
                    }
                    .to_underlying(),
                );
            }
            // Manhattan distance of the closest town
            0x89 => {
                return s
                    .map()
                    .distance_manhattan(xy(c.town, s), c.tile())
                    .min(u32::from(u8::MAX));
            }
            // Lowest height of the tile
            0x8A => {
                let z = crate::map_func::World::new(s.shared())
                    .tile_z(c.tile())
                    .wrapping_mul(if s.resolver_grffile(ro).grf_version() >= 8 {
                        1
                    } else {
                        TILE_HEIGHT as i32
                    });
                return u32::from(crate::math::clamp_to_u8(i64::from(z)));
            }
            // Distance to the nearest water/land tile
            0x8B => {
                return s.get_closest_water_distance(
                    c.tile(),
                    !behaviour(get_industry_spec(IndustryType::from_base(unsafe {
                        (*i).metadata.kind
                    })))
                    .test(IndustryBehaviour::BuiltOnWater),
                );
            }
            // Square of Euclidean distance from town
            0x8D => {
                return s
                    .map()
                    .distance_square(xy(c.town, s), c.tile())
                    .min(u32::from(u16::MAX));
            }
            // 32 random bits
            0x8F => return c.random_bits,
            _ => {}
        }
    }
    let indspec = get_industry_spec(c.r#type());
    if i.is_null() {
        return unhandled_variable(variable, available, false, true, callback, s);
    }
    match variable {
        // waiting cargo, but only if those two callback flags are set
        0x40..=0x42 => {
            let callback = callback_mask(indspec);
            if !callback.any(
                IndustryCallbackMasks::from_element(IndustryCallbackMask::ProductionCargoArrival)
                    .with(IndustryCallbackMasks::from_element(
                        IndustryCallbackMask::Production256Ticks,
                    )),
            ) {
                return 0;
            }
            let multiplier = if behaviour(indspec).test(IndustryBehaviour::ProdMultiHandling) {
                let level = unsafe { (*i).fields.prod_level };
                if level == 0 {
                    return 0;
                }
                level
            } else {
                1
            };
            u32::from(
                unsafe { (*super::get_accepted(i, usize::from(variable - 0x40))).waiting }
                    / u16::from(multiplier),
            )
        }
        // Manhattan distance of closes dry/water tile
        0x43 if c.tile() != TileIndex::INVALID_TILE => s.get_closest_water_distance(
            c.tile(),
            !behaviour(indspec).test(IndustryBehaviour::BuiltOnWater),
        ),
        // Layout number
        0x44 => u32::from(unsafe { (*i).metadata.selected_layout }),
        // Company info
        0x45 => {
            let founder: Owner = CompanyID::from_base(unsafe { (*i).metadata.founder });
            let mut colours = 0_u8;
            let mut is_ai = false;

            if let Some(c) = crate::company::CompanyRef::get_if_valid(s.shared(), founder) {
                is_ai = c.is_ai();
                colours = crate::company_base::get_company_recolour_offset(
                    c,
                    crate::livery::LiveryScheme::LS_DEFAULT,
                    true,
                );
            }

            u32::from(founder.base()) | (u32::from(is_ai) << 16) | (u32::from(colours) << 24)
        }
        // Date when built - long format - (in days)
        0x46 => (unsafe { (*i).metadata.construction_date }) as u32,
        // Override flags from GS
        0x47 => u32::from(unsafe { (*i).fields.ctlflags }),
        // Get industry ID at offset param
        0x60 => get_industry_id_at_offset(
            get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                unsafe { super::location_tile(i) },
                false,
                Axis::INVALID_AXIS,
            ),
            c.index(),
            s.resolver_grffile(ro).grfid(),
            s,
        ),
        // Get random tile bits at offset param
        0x61 if c.tile() != TileIndex::INVALID_TILE => {
            let tile = get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                false,
                Axis::INVALID_AXIS,
            );
            if s.tile_belongs_to_industry(tile, c.index()) {
                u32::from(s.get_industry_random_bits(tile))
            } else {
                0
            }
        }
        // Land info of nearby tiles
        0x62 if c.tile() != TileIndex::INVALID_TILE => get_nearby_industry_tile_information(
            parameter as u8,
            c.tile(),
            IndustryID::Invalid,
            false,
            s.resolver_grffile(ro).grf_version() >= 8,
            s,
        ),
        // Animation stage of nearby tiles
        0x63 if c.tile() != TileIndex::INVALID_TILE => {
            let tile = get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                false,
                Axis::INVALID_AXIS,
            );
            if s.tile_belongs_to_industry(tile, c.index()) {
                u32::from(s.get_animation_frame(tile))
            } else {
                0xFFFF_FFFF
            }
        }
        // Distance of nearest industry of given type
        0x64 if c.tile() != TileIndex::INVALID_TILE => {
            let kind =
                map_new_grf_industry_type(IndustryType::from_base(parameter as u8), unsafe {
                    (*indspec).grf_prop.props.grfid
                });
            if kind >= IndustryType::NUM_INDUSTRYTYPES {
                u32::MAX
            } else {
                get_closest_industry(c.tile(), kind, c, builder, s, s.map())
            }
        }
        // Get town zone and Manhattan distance of closest town
        0x65 if c.tile() != TileIndex::INVALID_TILE => {
            let tile = get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                true,
                Axis::INVALID_AXIS,
            );
            let town = (s.shared().town_owner)(c.town);
            (u32::from(
                unsafe { crate::town::get_town_radius_group(town, tile, s.shared().map()) }
                    .to_underlying(),
            ) << 16)
                | s.map()
                    // SAFETY: `town` is the resolved industry's live town owner.
                    .distance_manhattan(tile, unsafe { crate::town::position(town) })
                    .min(u32::from(u16::MAX))
        }
        // Get square of Euclidean distance of closest town
        0x66 if c.tile() != TileIndex::INVALID_TILE => {
            let tile = get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                true,
                Axis::INVALID_AXIS,
            );
            s.map().distance_square(tile, xy(c.town, s))
        }
        // Count of industry, distance of closest instance
        // 68 is the same as 67, but with a filtering on selected layout
        0x67 | 0x68 => {
            let mut layout_filter = 0;
            let mut town_filter = false;
            if variable == 0x68 {
                let reg = crate::newgrf_spritegroup::get_register(0x101) as u32;
                layout_filter = gb(reg, 0, 8) as u8;
                town_filter = has_bit(reg, 8);
            }
            get_count_and_distance_of_closest_instance(
                parameter as u8,
                layout_filter,
                town_filter,
                c,
                builder,
                s,
            )
        }
        0x69..=0x6D | 0x70 | 0x71 => {
            let cargo = get_cargo_translation(parameter as u8, s.resolver_grffile(ro), false);
            let Some(it) = (unsafe { super::get_cargo_produced(i, cargo) }) else {
                return 0; // invalid cargo
            };
            let it = unsafe { &*super::produced(i, it) };
            match variable {
                0x69 => u32::from(it.waiting),
                0x6A => u32::from(it.history[usize::from(THIS_MONTH)].first),
                0x6B => u32::from(it.history[usize::from(THIS_MONTH)].second),
                0x6C => u32::from(it.history[usize::from(LAST_MONTH)].first),
                0x6D => u32::from(it.history[usize::from(LAST_MONTH)].second),
                0x70 => u32::from(it.rate),
                _ => u32::from(it.history[usize::from(LAST_MONTH)].pct_transported()),
            }
        }
        0x6E | 0x6F => {
            let cargo = get_cargo_translation(parameter as u8, s.resolver_grffile(ro), false);
            let Some(it) = (unsafe { super::get_cargo_accepted(i, cargo) }) else {
                return 0; // invalid cargo
            };
            let it = unsafe { &*super::accepted(i, it) };
            if variable == 0x6E {
                it.last_accepted as u32
            } else {
                u32::from(it.waiting)
            }
        }
        0x7A => {
            let badges = unsafe { (*get_industry_spec(c.r#type())).badges.badge_view() };
            badges.get_badge_variable_result(s.resolver_grffile(ro), parameter)
        }
        // Get a variable from the persistent storage
        0x7C => {
            // SAFETY: the industry's storage is live while it resolves.
            match unsafe { s.psa(c.industry) } {
                Some(psa) => psa.get_value(parameter) as u32,
                None => 0,
            }
        }
        // Industry structure access
        0x80 => unsafe { super::location_tile(i) }.base(),
        0x81 => gb(unsafe { super::location_tile(i) }.base(), 8, 8),
        // Pointer to the town the industry is associated with
        0x82 => u32::from(index(c.town, s).base()),
        // not supported
        0x83..=0x85 => {
            debug!(grf, 0, "NewGRFs shouldn't be doing pointer magic");
            unhandled_variable(variable, available, false, false, callback, s)
        }
        // xy dimensions
        0x86 => u32::from(unsafe { (*i).metadata.width }),
        0x87 => u32::from(unsafe { (*i).metadata.height }),
        0x88 | 0x89 => {
            u32::from(unsafe { (*super::get_produced(i, usize::from(variable - 0x88))).cargo })
        }
        // 0x8A and 0x8C read the waiting cargo of slots 0 and 1; 0x8B and 0x8D its high byte.
        0x8A..=0x8D => {
            let p = unsafe { super::get_produced(i, usize::from((variable - 0x8A) / 2)) };
            let waiting = u32::from(unsafe { (*p).waiting });
            if has_bit(variable, 0) {
                gb(waiting, 8, 8)
            } else {
                waiting
            }
        }
        0x8E | 0x8F => {
            u32::from(unsafe { (*super::get_produced(i, usize::from(variable - 0x8E))).rate })
        }
        0x90..=0x92 => {
            u32::from(unsafe { (*super::get_accepted(i, usize::from(variable - 0x90))).cargo })
        }
        0x93 => u32::from(unsafe { (*i).fields.prod_level }),
        // 0x94 to 0x97: amount of cargo produced so far THIS month.
        // 0x98 to 0x9B: amount of cargo transported so far THIS month.
        // 0x9E to 0xA1: amount of cargo produced LAST month.
        // 0xA2 to 0xA5: amount of cargo transported last month.
        // Within each group of four, slots 0 and 1 alternate a value and its high byte.
        0x94..=0x9B | 0x9E..=0xA5 => {
            let (base, month) = if variable < 0x9C {
                (0x94, THIS_MONTH)
            } else {
                (0x9E, LAST_MONTH)
            };
            let offset = variable - base;
            let p = unsafe { super::get_produced(i, usize::from((offset % 4) / 2)) };
            let history = unsafe { (*p).history[usize::from(month)] };
            let value = u32::from(if offset < 4 {
                history.first
            } else {
                history.second
            });
            if has_bit(offset, 0) {
                gb(value, 8, 8)
            } else {
                value
            }
        }
        // fraction of cargo transported LAST month.
        0x9C | 0x9D => u32::from(unsafe {
            (*super::get_produced(i, usize::from(variable - 0x9C))).history[usize::from(LAST_MONTH)]
                .pct_transported()
        }),
        0xA6 => u32::from(unsafe { (*indspec).grf_prop.props.local_id }),
        0xA7 => u32::from(unsafe { (*i).metadata.founder }),
        0xA8 => u32::from(unsafe { (*i).metadata.random_colour }),
        0xA9 => {
            let year = (EconomyYear::from_base(unsafe { (*i).fields.last_prod_year })
                - EconomyTime::ORIGINAL_BASE_YEAR)
                .base();
            u32::from(crate::math::clamp_to_u8(i64::from(year)))
        }
        0xAA => u32::from(unsafe { (*i).fields.counter }),
        0xAB => gb(u32::from(unsafe { (*i).fields.counter }), 8, 8),
        0xAC => u32::from(unsafe { (*i).fields.was_cargo_delivered }),
        // Date when built since 1920 (in days)
        0xB0 => u32::from(crate::math::clamp_to_u16(i64::from(
            (CalendarDate::from_base(unsafe { (*i).metadata.construction_date })
                - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR)
                .base(),
        ))),
        // Construction type
        0xB3 => u32::from(unsafe { (*i).metadata.construction_type }),
        // Date last cargo accepted since 1920 (in days)
        0xB4 => {
            let accepted = unsafe { &(*i).accepted };
            accepted.iter().map(|a| a.last_accepted).max()
        }
        .map_or(0, |date| {
            u32::from(crate::math::clamp_to_u16(i64::from(
                (EconomyDate::from_base(date) - EconomyTime::DAYS_TILL_ORIGINAL_BASE_YEAR).base(),
            )))
        }),
        _ => unhandled_variable(variable, available, false, false, callback, s),
    }
}
/// `IndustryTileScopeResolver::GetVariable`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "IndustryTileScopeResolver::GetVariable keeps the original's implicit C++ integer conversions"
)]
pub(crate) fn industry_tile_get_variable(
    c: &ResolverContext,
    ro: *const ResolverObject,
    variable: u8,
    parameter: u32,
    available: *mut bool,
    s: &ResolverServices,
) -> u32 {
    witness::hit(witness::INDUSTRY_RESOLVER_TILE_VARIABLE);
    match variable {
        // Construction state of the tile: a value between 0 and 3
        0x40 => {
            if s.is_industry_tile(c.tile()) {
                u32::from(unsafe { (s.tile().construction_stage)(c.tile().base()) })
            } else {
                0
            }
        }
        // Terrain type
        0x41 => crate::newgrf_commons::get_terrain_type(
            &crate::map_func::World::new(s.shared()),
            c.tile(),
            crate::newgrf_commons::TileContext::TCX_NORMAL,
        ),
        // Current town zone of the tile in the nearest town
        0x42 => {
            let town = crate::town::spatial::closest_town_from_tile(s.shared(), c.tile(), u32::MAX);
            u32::from(
                unsafe {
                    crate::town::get_town_radius_group(
                        (s.shared().town_owner)(town),
                        c.tile(),
                        s.shared().map(),
                    )
                }
                .to_underlying(),
            )
        }
        // Relative position
        0x43 => get_relative_position(c.tile(), unsafe { super::location_tile(c.owner) }, s.map()),
        // Animation frame. Like house variable 46 but can contain anything 0..FF.
        0x44 => {
            if s.is_industry_tile(c.tile()) {
                u32::from(s.get_animation_frame(c.tile()))
            } else {
                0
            }
        }
        // Land info of nearby tiles
        0x60 => get_nearby_industry_tile_information(
            parameter as u8,
            c.tile(),
            c.index(),
            true,
            s.resolver_grffile(ro).grf_version() >= 8,
            s,
        ),
        // Animation stage of nearby tiles
        0x61 => {
            let tile = get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                true,
                Axis::INVALID_AXIS,
            );
            if s.is_industry_tile(tile)
                && unsafe { (s.tile().industry)(tile.base()).shell } == c.industry
            {
                u32::from(s.get_animation_frame(tile))
            } else {
                u32::MAX
            }
        }
        // Get industry tile ID at offset
        0x62 => get_industry_id_at_offset(
            get_nearby_tile(
                &World::new(s.shared()),
                parameter as u8,
                c.tile(),
                true,
                Axis::INVALID_AXIS,
            ),
            c.index(),
            s.resolver_grffile(ro).grfid(),
            s,
        ),
        0x7A => {
            let gfx = crate::industry_map::get_industry_gfx(s.shared(), c.tile());
            let badges = unsafe { (*get_industry_tile_spec(gfx)).badges.badge_view() };
            badges.get_badge_variable_result(s.resolver_grffile(ro), parameter)
        }
        _ => unhandled_variable(
            variable,
            available,
            true,
            false,
            CallbackID::CBID_NO_CALLBACK,
            s,
        ),
    }
}

/// `IndustriesScopeResolver::StorePSA`.
///
/// # Safety
/// `c` is a live scope's context, whose industry and storage stay live for the call.
pub(crate) unsafe fn store_psa(
    s: &ResolverServices,
    storage: &crate::newgrf_storage::Services,
    c: ResolverContext,
    pos: u32,
    value: i32,
) {
    // SAFETY: the catchment table lives for the process, and the industry for the call.
    let index = unsafe { ((*(s.shared().station_catchment)()).industry_id)(c.industry) };
    if index == IndustryID::Invalid {
        return;
    }

    // SAFETY: the caller's contract.
    let psa = if let Some(psa) = unsafe { s.psa(c.industry) } {
        psa
    } else {
        /* There is no need to create a storage if the value is zero. */
        if value == 0 {
            return;
        }

        /* Create storage on first modification. */
        // SAFETY: a valid industry's owner and spec are live.
        let indsp = unsafe { &*get_industry_spec(super::industry_type(c.owner)) };
        native_assert!(PersistentStorageRef::can_allocate_item(storage));
        let psa = PersistentStorageRef::new(
            storage,
            indsp.grf_prop.grfid,
            GrfSpecFeature::GSF_INDUSTRIES,
            unsafe { super::location_tile(c.owner) },
        );
        // SAFETY: the caller's contract; `psa` is the storage just created.
        unsafe { (s.set_psa)(c.industry, psa.shell()) };
        psa
    };

    psa.store_value(pos, value);
}

/// `IndustriesScopeResolver::StorePSA`, for the C++ scope resolver.
///
/// # Safety
/// As [`store_psa`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_storage_industry(
    s: &ResolverServices,
    storage: &crate::newgrf_storage::Services,
    c: *const ResolverContext,
    pos: u32,
    value: i32,
) {
    // SAFETY: the caller's contract.
    unsafe { store_psa(s, storage, *c, pos, value) }
}

/// # Safety
/// Live serialized invocation, resolver, builder and immutable table. No borrow
/// of canonical owner/container state spans a native callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_variable(
    c: *const ResolverContext,
    ro: *const ResolverObject,
    var: u8,
    parameter: u32,
    available: *mut bool,
    builder: *mut Builder,
    s: *const ResolverServices,
) -> u32 {
    // End the native context borrow before a synchronous service can reenter.
    let c = unsafe { *c };
    industries_get_variable(&c, ro, var, parameter, available, builder, unsafe { &*s })
}
/// # Safety
/// Live scope/resolver/table; original variable-specific map/industry preconditions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_variable(
    c: *const ResolverContext,
    ro: *const ResolverObject,
    var: u8,
    parameter: u32,
    available: *mut bool,
    s: *const ResolverServices,
) -> u32 {
    let c = unsafe { *c };
    industry_tile_get_variable(&c, ro, var, parameter, available, unsafe { &*s })
}
impl ResolverContext {
    /// `IndustriesScopeResolver::GetRandomBits`.
    pub(crate) fn random_bits(&self) -> u32 {
        if self.owner.is_null() {
            0
        } else {
            // SAFETY: A non-null owner remains live through the immediate read.
            u32::from(unsafe { (*self.owner).metadata.random })
        }
    }
    /// `IndustryTileScopeResolver`'s two assertions on its industry and tile.
    fn assert_tile(&self, s: &ResolverServices) {
        let map = crate::map_func::World::new(s.shared());
        native_assert!(!self.industry.is_null() && map.is_valid_tile(self.tile()));
        native_assert!(
            self.index() == IndustryID::Invalid
                || map.is_tile_type(self.tile(), crate::tile_type::TileType::MP_INDUSTRY)
        );
    }
    /// `IndustryTileScopeResolver::GetRandomBits`.
    pub(crate) fn tile_random_bits(&self, s: &ResolverServices) -> u32 {
        self.assert_tile(s);

        if self.index() == IndustryID::Invalid {
            0
        } else {
            u32::from(s.get_industry_random_bits(self.tile()))
        }
    }
    /// `IndustryTileScopeResolver::GetRandomTriggers`.
    pub(crate) fn tile_random_triggers(&self, s: &ResolverServices) -> u32 {
        self.assert_tile(s);
        if self.index() == IndustryID::Invalid {
            0
        } else {
            u32::from(unsafe { ((*s.lifecycle).random_triggers)(self.tile().base()) })
        }
    }
    /// `IndustriesScopeResolver::IndustriesScopeResolver`: scope resolver for industries.
    /// `tile` is the tile owned by the industry, `industry` the industry being resolved,
    /// `kind` its type and `random_bits` the random bits of a new industry.
    pub(crate) fn industries(
        tile: TileIndex,
        industry: *mut ShellHandle,
        kind: IndustryType,
        random_bits: u32,
        s: &ResolverServices,
    ) -> Self {
        let (owner, town, id) = Self::shell(industry, s);
        Self {
            owner,
            industry,
            town,
            tile: tile.base(),
            random_bits,
            id: id.base(),
            kind: kind.base(),
        }
    }
    /// `IndustryTileScopeResolver::IndustryTileScopeResolver`: scope resolver for the
    /// industry tile `tile` of `industry`.
    pub(crate) fn industry_tile(
        industry: *mut ShellHandle,
        tile: TileIndex,
        s: &ResolverServices,
    ) -> Self {
        let (owner, town, id) = Self::shell(industry, s);
        Self {
            owner,
            industry,
            town,
            tile: tile.base(),
            random_bits: 0,
            id: id.base(),
            kind: 0,
        }
    }
    /// The industry's canonical owner, town and index, which the scope constructors read once,
    /// or null, null and `IndustryID::Invalid()` for no industry.
    fn shell(
        industry: *mut ShellHandle,
        s: &ResolverServices,
    ) -> (*mut Industry, *mut TownHandle, IndustryID) {
        if industry.is_null() {
            return (ptr::null_mut(), ptr::null_mut(), IndustryID::Invalid);
        }
        (
            (s.catchment().industry_owner)(industry),
            s.town(industry).cast_mut(),
            s.index(industry),
        )
    }
}
/// `IndustriesScopeResolver::IndustriesScopeResolver`, for the C++ scope's constructor, which
/// passes its context.
///
/// # Safety
/// `out` is writable, `industry` is null or a live industry, and `s` is the resolver table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industries_scope_new(
    out: *mut ResolverContext,
    tile: TileIndex,
    industry: *mut ShellHandle,
    kind: IndustryType,
    random_bits: u32,
    s: *const ResolverServices,
) {
    // SAFETY: The caller's contract.
    unsafe {
        out.write(ResolverContext::industries(
            tile,
            industry,
            kind,
            random_bits,
            &*s,
        ));
    }
}
/// `IndustryTileScopeResolver::IndustryTileScopeResolver`, for the C++ scope's constructor,
/// which passes its context.
///
/// # Safety
/// As [`openttd_rust_industries_scope_new`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_scope_new(
    out: *mut ResolverContext,
    industry: *mut ShellHandle,
    tile: TileIndex,
    s: *const ResolverServices,
) {
    // SAFETY: The caller's contract.
    unsafe { out.write(ResolverContext::industry_tile(industry, tile, &*s)) };
}
/// # Safety
/// Live context; a non-null owner remains live through the immediate read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_resolver_random(c: *const ResolverContext) -> u32 {
    unsafe { (*c).random_bits() }
}
/// # Safety
/// Live context and table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_random(
    c: *const ResolverContext,
    s: *const ResolverServices,
) -> u32 {
    unsafe { (*c).tile_random_bits(&*s) }
}
/// # Safety
/// Live context and table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_triggers(
    c: *const ResolverContext,
    s: *const ResolverServices,
) -> u32 {
    unsafe { (*c).tile_random_triggers(&*s) }
}
/// `GetGrffile`: get the grf file associated with the given industry type, if any.
fn get_grffile(kind: IndustryType) -> *const GRFFile {
    let indspec = get_industry_spec(kind);
    if indspec.is_null() {
        ptr::null()
    } else {
        // SAFETY: A spec lives for the process.
        unsafe { (*indspec).grf_prop.props.grffile.cast() }
    }
}
/// `GetGrffile`, for the C++ `IndustriesResolverObject`'s base initialiser.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_grffile(kind: u8) -> *const GRFFile {
    get_grffile(IndustryType::from_base(kind))
}
/// `GetIndTileGrffile`: get the associated `NewGRF` file from the industry graphics, if any.
fn get_ind_tile_grffile(gfx: IndustryGfx) -> *const GRFFile {
    let its = get_industry_tile_spec(gfx);
    if its.is_null() {
        ptr::null()
    } else {
        // SAFETY: A spec lives for the process.
        unsafe { (*its).grf_prop.props.grffile.cast() }
    }
}
/// `GetIndTileGrffile`, for the C++ `IndustryTileResolverObject`'s base initialiser.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_tile_grffile(gfx: u16) -> *const GRFFile {
    get_ind_tile_grffile(IndustryGfx::from_base(gfx))
}
/// The body of `IndustriesResolverObject`'s constructor: the root group of `ro`.
///
/// # Safety
/// `ro` is the object's live record, and `indus` is null or a live industry.
unsafe fn industries_resolver_object_body(
    ro: *mut ResolverObject,
    indus: *mut ShellHandle,
    kind: IndustryType,
    s: &ResolverServices,
) {
    witness::hit(witness::INDUSTRY_RESOLVER_ROOT);
    // SAFETY: A spec lives for the process.
    let grf_prop = unsafe { &(*get_industry_spec(kind)).grf_prop };
    let group = grf_prop.sprite_group(!indus.is_null() && s.index(indus) != IndustryID::Invalid);
    // SAFETY: The caller's contract.
    unsafe { (*ro).root_spritegroup = group };
}
/// The body of `IndustriesResolverObject`'s constructor, for the C++ object.
///
/// # Safety
/// As [`industries_resolver_object_body`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_resolver_root(
    ro: *mut ResolverObject,
    indus: *mut ShellHandle,
    kind: u8,
    s: *const ResolverServices,
) {
    unsafe { industries_resolver_object_body(ro, indus, IndustryType::from_base(kind), &*s) };
}
/// The body of `IndustryTileResolverObject`'s constructor: the root group of `ro`.
///
/// # Safety
/// `ro` is the object's live record, and `indus` is a live industry.
unsafe fn industry_tile_resolver_object_body(
    ro: *mut ResolverObject,
    indus: *mut ShellHandle,
    gfx: IndustryGfx,
    s: &ResolverServices,
) {
    witness::hit(witness::INDUSTRY_RESOLVER_TILE_ROOT);
    // SAFETY: A spec lives for the process.
    let grf_prop = unsafe { &(*get_industry_tile_spec(gfx)).grf_prop };
    let group = grf_prop.sprite_group(s.index(indus) != IndustryID::Invalid);
    // SAFETY: The caller's contract.
    unsafe { (*ro).root_spritegroup = group };
}
/// The body of `IndustryTileResolverObject`'s constructor, for the C++ object.
///
/// # Safety
/// As [`industry_tile_resolver_object_body`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_root(
    ro: *mut ResolverObject,
    indus: *mut ShellHandle,
    gfx: u16,
    s: *const ResolverServices,
) {
    unsafe { industry_tile_resolver_object_body(ro, indus, IndustryGfx::from_base(gfx), &*s) };
}
crate::abi::shared_records! {
    fn abi_record;
    /// The arguments of `IndustriesResolverObject`'s constructor, under its parameter names.
    #[derive(Clone, Copy)]
    "OpenTTDIndustriesResolverArgs" ["industry_resolver"] => pub struct IndustriesResolverArgs {
        /// %Tile owned by the industry.
        pub tile: TileIndex,
        /// %Industry being resolved.
        pub indus: *mut ShellHandle => "Industry *",
        /// Type of the industry.
        pub r#type: IndustryType,
        /// Random bits of the new industry.
        pub random_bits: u32,
        /// Callback ID.
        pub callback: CallbackID => "CallbackID",
        /// First parameter (var 10) of the callback.
        pub callback_param1: u32,
        /// Second parameter (var 18) of the callback.
        pub callback_param2: u32,
    }
    /// The arguments of `IndustryTileResolverObject`'s constructor, under its parameter names.
    #[derive(Clone, Copy)]
    "OpenTTDIndustryTileResolverArgs" ["industry_resolver"] => pub struct IndustryTileResolverArgs {
        /// Graphics of the industry.
        pub gfx: IndustryGfx,
        /// %Tile of the industry.
        pub tile: TileIndex,
        /// %Industry owning the tile.
        pub indus: *mut ShellHandle => "Industry *",
        /// Callback ID.
        pub callback: CallbackID => "CallbackID",
        /// First parameter (var 10) of the callback.
        pub callback_param1: u32,
        /// Second parameter (var 18) of the callback.
        pub callback_param2: u32,
    }
}
impl IndustriesResolverArgs {
    /// The constructor's arguments with its defaults: no random bits, no callback and no
    /// parameters.
    pub(crate) const fn new(tile: TileIndex, indus: *mut ShellHandle, kind: IndustryType) -> Self {
        Self {
            tile,
            indus,
            r#type: kind,
            random_bits: 0,
            callback: CallbackID::CBID_NO_CALLBACK,
            callback_param1: 0,
            callback_param2: 0,
        }
    }
}
impl IndustryTileResolverArgs {
    /// The constructor's arguments with its defaults: no callback and no parameters.
    pub(crate) const fn new(gfx: IndustryGfx, tile: TileIndex, indus: *mut ShellHandle) -> Self {
        Self {
            gfx,
            tile,
            indus,
            callback: CallbackID::CBID_NO_CALLBACK,
            callback_param1: 0,
            callback_param2: 0,
        }
    }
}
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<IndustryRandomTriggers> keeps the original's implicit C++ integer conversions"
)]
impl RandomTriggersBase for IndustryRandomTriggers {
    fn base(self) -> u32 {
        u32::from(self.base())
    }
    fn from_base(value: u32) -> Self {
        Self::from_base(value as u8)
    }
}
/// `IndustriesResolverObject`: resolver for industries.
pub(crate) struct IndustriesResolverObject<'a> {
    /// The base resolver.
    pub(crate) base: ResolverObject,
    /// Scope resolver for the industry.
    industries_scope: ResolverContext,
    /// Scope resolver for the associated town (if needed and available, else `None`).
    pub(crate) town_scope: Option<TownScope>,
    /// The resolver table.
    s: &'a ResolverServices,
}
impl<'a> IndustriesResolverObject<'a> {
    /// `IndustriesResolverObject::IndustriesResolverObject`: constructor of the industries
    /// resolver.
    pub(crate) fn new(s: &'a ResolverServices, args: &IndustriesResolverArgs) -> Self {
        let kind = args.r#type;
        let mut object = Self {
            base: ResolverObject::new(
                get_grffile(kind),
                args.callback,
                args.callback_param1,
                args.callback_param2,
            ),
            industries_scope: ResolverContext::industries(
                args.tile,
                args.indus,
                kind,
                args.random_bits,
                s,
            ),
            town_scope: None,
            s,
        };
        // SAFETY: The object's own record; the caller's industry is null or live.
        unsafe { industries_resolver_object_body(&raw mut object.base, args.indus, kind, s) };
        object
    }
    /// `ResolverObject::Resolve<IndustryProductionSpriteGroup>`: the production group, or
    /// null.
    pub(crate) fn resolve_industry_production_sprite_group(&mut self) -> *const SpriteGroup {
        let common = self.s.shared().sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, and its spec's file and groups are live.
        unsafe { ResolverObject::resolve_industry_production_sprite_group(common, ro) }
    }
}

impl<'a> ResolverObjectMethods<'a> for IndustriesResolverObject<'a> {
    fn sprite_groups(&self) -> &'a crate::newgrf_spritegroup::Services {
        self.s.shared().sprite_groups()
    }
    /// The record, with the industry's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut *self).cast::<c_void>();
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::INDUSTRIES,
                ScopeData {
                    industry: &raw const self.industries_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::INDUSTRIES, state)
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}
/// `IndustriesResolverObject::GetTown`: get or create the town scope object associated with
/// the industry of `industries_scope`, in `holder`. Returns the associated town scope, if it
/// exists.
///
/// # Safety
/// `industries_scope` is the object's live scope, whose industry is null or live.
pub(crate) unsafe fn get_town<H: TownHolder>(
    industries_scope: *const ResolverContext,
    mut holder: H,
    s: &ResolverServices,
) -> Option<H::Scope> {
    witness::hit(witness::INDUSTRY_RESOLVER_TOWN);
    if let Some(town) = holder.existing() {
        return Some(town);
    }
    let mut t: *mut TownHandle = ptr::null_mut();
    let mut readonly = true;
    // SAFETY: The caller's contract.
    let (industry, tile) = unsafe { ((*industries_scope).industry, (*industries_scope).tile()) };
    if !industry.is_null() {
        t = s.town(industry).cast_mut();
        readonly = s.index(industry) == IndustryID::Invalid;
    } else if tile != TileIndex::INVALID_TILE {
        t = crate::town::spatial::closest_town_from_tile(s.shared(), tile, u32::MAX)
            .cast_mut()
            .cast();
    }
    if t.is_null() {
        return None;
    }
    Some(holder.emplace(t, readonly))
}
/// `IndustriesResolverObject::GetTown`, for the C++ object.
///
/// # Safety
/// Live C++ industries resolver `ro` whose scope's context is `c`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_resolver_town(
    c: *const ResolverContext,
    ro: *mut c_void,
    s: *const ResolverServices,
) -> *mut c_void {
    let s = unsafe { &*s };
    unsafe {
        get_town(
            c,
            NativeTownHolder::new(ro, s.existing_town, s.make_town),
            s,
        )
    }
    .unwrap_or(ptr::null_mut())
}
/// `IndustriesResolverObject::GetScope`'s choice: `industries_scope` for `VSG_SCOPE_SELF`,
/// `GetTown`'s scope for `VSG_SCOPE_PARENT` where there is a town, else
/// `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn industries_get_scope<T>(
    scope: VarSpriteGroupScope,
    industries_scope: T,
    get_town: impl FnOnce() -> Option<T>,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => industries_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => get_town().unwrap_or(default_scope),
        _ => default_scope,
    }
}
/// `IndustriesResolverObject::GetScope`, for the C++ object's override.
///
/// # Safety
/// Live C++ industries resolver `ro`, whose scope is `own` with the context `c`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_resolver_scope(
    c: *const ResolverContext,
    ro: *mut c_void,
    own: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
    s: *const ResolverServices,
) -> *mut c_void {
    let s = unsafe { &*s };
    industries_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        own,
        // SAFETY: The caller's contract.
        || unsafe {
            get_town(
                c,
                NativeTownHolder::new(ro, s.existing_town, s.make_town),
                s,
            )
        },
        default_scope,
    )
}
/// `IndustryTileResolverObject::GetScope`'s choice: `indtile_scope` for `VSG_SCOPE_SELF`,
/// `ind_scope` for `VSG_SCOPE_PARENT`, else `ResolverObject::GetScope`'s `default_scope`.
pub(crate) fn industry_tile_get_scope<T>(
    scope: VarSpriteGroupScope,
    indtile_scope: T,
    ind_scope: T,
    default_scope: T,
) -> T {
    match scope {
        VarSpriteGroupScope::VSG_SCOPE_SELF => indtile_scope,
        VarSpriteGroupScope::VSG_SCOPE_PARENT => ind_scope,
        _ => default_scope,
    }
}
/// `IndustryTileResolverObject::GetScope`, for the C++ object's override.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_tile_scope(
    indtile_scope: *mut c_void,
    ind_scope: *mut c_void,
    default_scope: *mut c_void,
    scope: u8,
) -> *mut c_void {
    industry_tile_get_scope(
        VarSpriteGroupScope::from_underlying(scope),
        indtile_scope,
        ind_scope,
        default_scope,
    )
}
/// `IndustriesResolverObject::GetDebugID`: the local ID of the type of `industries_scope`.
///
/// # Safety
/// `industries_scope` is a live scope.
pub(crate) unsafe fn industries_get_debug_id(industries_scope: *const ResolverContext) -> u32 {
    // SAFETY: The caller's contract; a spec lives for the process.
    unsafe {
        u32::from(
            (*get_industry_spec((*industries_scope).r#type()))
                .grf_prop
                .props
                .local_id,
        )
    }
}
/// `IndustryTileResolverObject`: resolver for industry tiles.
pub(crate) struct IndustryTileResolverObject<'a> {
    /// The base resolver.
    base: SpecializedResolverObject<IndustryRandomTriggers>,
    /// Scope resolver for the industry tile.
    indtile_scope: ResolverContext,
    /// Scope resolver for the industry owning the tile.
    ind_scope: ResolverContext,
    /// The tile's graphics.
    gfx: IndustryGfx,
    /// The resolver table.
    s: &'a ResolverServices,
}
impl<'a> IndustryTileResolverObject<'a> {
    /// `IndustryTileResolverObject::IndustryTileResolverObject`: constructor of the industry
    /// tiles scope resolver.
    pub(crate) fn new(s: &'a ResolverServices, args: &IndustryTileResolverArgs) -> Self {
        let (gfx, tile) = (args.gfx, args.tile);
        let base = SpecializedResolverObject::new(ResolverObject::new(
            get_ind_tile_grffile(gfx),
            args.callback,
            args.callback_param1,
            args.callback_param2,
        ));
        let indtile_scope = ResolverContext::industry_tile(args.indus, tile, s);
        // `indus->type`, read through the industry's canonical owner, with no null test.
        let kind = super::industry_type(indtile_scope.owner);
        let ind_scope = ResolverContext::industries(tile, args.indus, kind, 0, s);
        let mut object = Self {
            base,
            indtile_scope,
            ind_scope,
            gfx,
            s,
        };
        // SAFETY: The object's own record; the caller's industry is live.
        unsafe {
            industry_tile_resolver_object_body(&raw mut object.base.base, args.indus, gfx, s);
        }
        object
    }
    /// `SpecializedResolverObject::SetWaitingRandomTriggers`.
    pub(crate) fn set_waiting_random_triggers(&mut self, triggers: IndustryRandomTriggers) {
        // SAFETY: The object's own record.
        unsafe {
            SpecializedResolverObject::set_waiting_random_triggers(&raw mut self.base, triggers);
        }
    }
    /// `SpecializedResolverObject::GetUsedRandomTriggers`.
    pub(crate) fn get_used_random_triggers(&self) -> IndustryRandomTriggers {
        // SAFETY: The object's own record.
        unsafe { SpecializedResolverObject::get_used_random_triggers(&raw const self.base) }
    }
    /// `ResolverObject::reseed[scope]`.
    pub(crate) fn reseed(&self, scope: VarSpriteGroupScope) -> u32 {
        self.base.base.reseed[usize::from(scope.to_underlying())]
    }
}

impl<'a> ResolverObjectMethods<'a> for IndustryTileResolverObject<'a> {
    fn sprite_groups(&self) -> &'a crate::newgrf_spritegroup::Services {
        self.s.shared().sprite_groups()
    }
    /// The record, with the tile's and the industry's scopes bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut *self).cast::<c_void>();
        self.base.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::INDUSTRY_TILE,
                ScopeData {
                    industry: &raw const self.indtile_scope,
                },
            ),
            parent_scope: ScopeResolver::new(
                ScopeClass::INDUSTRIES,
                ScopeData {
                    industry: &raw const self.ind_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::INDUSTRY_TILE, state)
        };
        &raw mut self.base.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base.base
    }
}
/// `IndustryTileResolverObject::GetDebugID`: the local ID of the graphics of the Rust-built
/// object `state`.
///
/// # Safety
/// `state` is a live `IndustryTileResolverObject`.
pub(crate) unsafe fn industry_tile_get_debug_id(state: *const c_void) -> u32 {
    // SAFETY: The caller's contract; a spec lives for the process.
    unsafe {
        let gfx = (*state.cast::<IndustryTileResolverObject<'_>>()).gfx;
        u32::from((*get_industry_tile_spec(gfx)).grf_prop.props.local_id)
    }
}
/// `GetIndustryCallback`: perform an industry callback. `args` carries the callback, its two
/// parameters, the industry, its type and the tile associated with the callback, with no
/// random bits; `regs100` receives the additional result values from registers 100+.
pub(crate) fn get_industry_callback(
    s: &ResolverServices,
    args: &IndustriesResolverArgs,
    regs100: RegisterSpan,
) -> u16 {
    let mut object = IndustriesResolverObject::new(s, args);
    object.resolve_callback(regs100)
}
/// `GetIndustryCallback`, for the C++ facade.
///
/// # Safety
/// `args` is live, with a null or live industry, and `registers` holds `count` writable values
/// or is null with `count` zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_callback(
    args: *const IndustriesResolverArgs,
    registers: *mut i32,
    count: usize,
    s: *const ResolverServices,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe { get_industry_callback(&*s, &*args, RegisterSpan::from_raw(registers, count)) }
}
/// `GetIndustryTileCallback`: perform an industry tile callback for `args`, with the
/// original's two assertions on its industry and tile.
pub(crate) fn get_industry_tile_callback(
    s: &ResolverServices,
    args: &IndustryTileResolverArgs,
    regs100: RegisterSpan,
) -> u16 {
    let map = crate::map_func::World::new(s.shared());
    let (industry, tile) = (args.indus, args.tile);
    native_assert!(!industry.is_null() && map.is_valid_tile(tile));
    native_assert!(
        s.index(industry) == IndustryID::Invalid
            || map.is_tile_type(tile, crate::tile_type::TileType::MP_INDUSTRY)
    );

    let mut object = IndustryTileResolverObject::new(s, args);
    object.resolve_callback(regs100)
}
/// `GetIndustryTileCallback`, for the C++ facade.
///
/// # Safety
/// `args` is live, with a live industry, and `registers` holds `count` writable values or is
/// null with `count` zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_tile_callback(
    args: *const IndustryTileResolverArgs,
    registers: *mut i32,
    count: usize,
    s: *const ResolverServices,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe { get_industry_tile_callback(&*s, &*args, RegisterSpan::from_raw(registers, count)) }
}
/// `GetSimpleIndustryCallback`: `IndustryAnimationBase`'s wrapper of `GetIndustryTileCallback`,
/// with the graphics index taken from the spec's address.
///
/// # Safety
/// `spec` is an element of the industry tile spec table, and `ind` is a live industry.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GetSimpleIndustryCallback converts spec - GetIndustryTileSpec(0) to IndustryGfx as the original's implicit C++ integer conversion"
)]
unsafe fn get_simple_industry_callback(
    s: &ResolverServices,
    callback: CallbackID,
    param1: u32,
    param2: u32,
    spec: *const crate::industrytype::IndustryTileSpec,
    ind: *mut ShellHandle,
    tile: TileIndex,
) -> u16 {
    // SAFETY: The caller's contract: both addresses are in the one spec table.
    let gfx = IndustryGfx::from_base(unsafe {
        spec.offset_from(get_industry_tile_spec(IndustryGfx::from_base(0)))
    } as u16);
    get_industry_tile_callback(
        s,
        &IndustryTileResolverArgs {
            callback,
            callback_param1: param1,
            callback_param2: param2,
            ..IndustryTileResolverArgs::new(gfx, tile, ind)
        },
        RegisterSpan::EMPTY,
    )
}
/// Helper class for animation control.
pub(crate) struct IndustryAnimationBase;

#[allow(
    unsafe_code,
    reason = "the Rust-stored spec record and the animation table, under the animation module's contract"
)]
impl crate::newgrf_animation_base::AnimationBase for IndustryAnimationBase {
    type Tspec = crate::industrytype::IndustryTileSpec;
    type Tobj = ShellHandle;
    type Textra = i32;
    type Tframehelper = crate::newgrf_animation_base::TileAnimationFrameAnimationHelper;
    type CallbackMasks = IndustryTileCallbackMasks;

    const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_INDTILE_ANIMATION_SPEED;
    const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_INDTILE_ANIMATION_NEXT_FRAME;

    const CBM_ANIMATION_SPEED: IndustryTileCallbackMask = IndustryTileCallbackMask::AnimationSpeed;
    const CBM_ANIMATION_NEXT_FRAME: IndustryTileCallbackMask =
        IndustryTileCallbackMask::AnimationNextFrame;

    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const crate::industrytype::IndustryTileSpec,
        obj: *mut ShellHandle,
        tile: TileIndex,
        _: i32,
    ) -> u16 {
        // SAFETY: The animation table's industry production table lives for the process.
        let s = unsafe { &*(*crate::animated_tile::services().industries).resolver };
        // SAFETY: The animation module's contract: `spec` is an element of the spec table, and
        // `obj` a live industry.
        unsafe { get_simple_industry_callback(s, callback, param1, param2, spec, obj, tile) }
    }
    fn animation_speed(spec: *const crate::industrytype::IndustryTileSpec) -> u8 {
        // SAFETY: The animation module's contract: a live spec.
        unsafe { (*spec).animation.speed }
    }
    fn animation_frames(spec: *const crate::industrytype::IndustryTileSpec) -> u8 {
        // SAFETY: The animation module's contract: a live spec.
        unsafe { (*spec).animation.frames }
    }
    fn animation_status(
        spec: *const crate::industrytype::IndustryTileSpec,
    ) -> crate::newgrf_animation_type::AnimationStatus {
        // SAFETY: The animation module's contract: a live spec.
        crate::newgrf_animation_type::AnimationStatus::from_underlying(unsafe {
            (*spec).animation.status
        })
    }
    fn callback_mask(
        spec: *const crate::industrytype::IndustryTileSpec,
    ) -> IndustryTileCallbackMasks {
        // SAFETY: The animation module's contract: a live spec.
        IndustryTileCallbackMasks::from_base(unsafe { (*spec).callback_mask })
    }
    fn grffile(spec: *const crate::industrytype::IndustryTileSpec) -> *const GRFFile {
        // SAFETY: The animation module's contract: a live spec.
        unsafe { (*spec).grf_prop.props.grffile.cast() }
    }
    fn grfid(spec: *const crate::industrytype::IndustryTileSpec) -> u32 {
        // SAFETY: The animation module's contract: a live spec.
        unsafe { (*spec).grf_prop.props.grfid }
    }
}
/// `GetIndustryProbabilityCallback`: check with callback `CBID_INDUSTRY_PROBABILITY` whether
/// the industry `kind` can be built, for the reason `creation_type`. Returns `default_prob`
/// unless the callback replaces or disallows it.
pub(crate) fn get_industry_probability_callback(
    kind: IndustryType,
    creation_type: IndustryAvailabilityCallType,
    mut default_prob: u32,
    s: &ResolverServices,
) -> u32 {
    witness::hit(witness::INDUSTRY_RESOLVER_PROBABILITY);
    let indspec = get_industry_spec(kind);
    if callback_mask(indspec).test(IndustryCallbackMask::Probability) {
        let res = get_industry_callback(
            s,
            &IndustriesResolverArgs {
                callback: CallbackID::CBID_INDUSTRY_PROBABILITY,
                callback_param2: u32::from(creation_type.to_underlying()),
                ..IndustriesResolverArgs::new(TileIndex::INVALID_TILE, ptr::null_mut(), kind)
            },
            RegisterSpan::EMPTY,
        );
        if res != CALLBACK_FAILED {
            // SAFETY: A spec's file is live until the loader's next reset.
            if unsafe { GRFFileRef::of(s.shared(), (*indspec).grf_prop.props.grffile.cast()) }
                .grf_version()
                < 8
            {
                // Disallow if result != 0
                if res != 0 {
                    default_prob = 0;
                }
            // Use returned probability. 0x100 to use default
            } else if res < 0x100 {
                default_prob = u32::from(res);
            } else if res > 0x100 {
                unsafe {
                    crate::newgrf_commons::error_unknown_callback_result(
                        (*indspec).grf_prop.props.grfid,
                        CallbackID::CBID_INDUSTRY_PROBABILITY,
                        res,
                    );
                }
            }
        }
    }
    default_prob
}
/// # Safety
/// Live specs/table, callback may synchronously reenter with its own stack context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_probability(
    kind: u8,
    creation: u8,
    default: u32,
    s: *const ResolverServices,
) -> u32 {
    get_industry_probability_callback(
        IndustryType::from_base(kind),
        IndustryAvailabilityCallType::from_underlying(creation),
        default,
        unsafe { &*s },
    )
}
/// # Safety
/// Live owner and original accepted-cargo assertion, checked by the native facade.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_refuses_abi(
    industry: *mut ShellHandle,
    owner: *mut Industry,
    cargo: u8,
    s: *const ResolverServices,
) -> u8 {
    u8::from(unsafe {
        industry_temporarily_refuses_cargo(industry, owner, CargoType::from_base(cargo), &*s)
    })
}
/// `IndustryTemporarilyRefusesCargo`: check whether an industry temporarily refuses to accept
/// a certain cargo. Precondition: `cargo_type` is in the industry's accepted cargo.
///
/// # Safety
/// Live owner/shell, caller has established an accepted cargo slot.
/// Action2 may reenter; owner observations end before every native call.
pub(crate) unsafe fn industry_temporarily_refuses_cargo(
    industry: *mut ShellHandle,
    owner: *mut Industry,
    cargo_type: CargoType,
    s: &ResolverServices,
) -> bool {
    witness::hit(witness::INDUSTRY_RESOLVER_REFUSAL);
    let kind = IndustryType::from_base(unsafe { (*owner).metadata.kind });
    let indspec = get_industry_spec(kind);
    if callback_mask(indspec).test(IndustryCallbackMask::RefuseCargo) {
        // SAFETY: A spec's file is live until the loader's next reset.
        let grffile =
            unsafe { GRFFileRef::of(s.shared(), (*indspec).grf_prop.props.grffile.cast()) };
        let parameter = grffile.cargo_map(cargo_type);
        let tile = unsafe { super::location_tile(owner) };
        let res = get_industry_callback(
            s,
            &IndustriesResolverArgs {
                callback: CallbackID::CBID_INDUSTRY_REFUSE_CARGO,
                callback_param2: u32::from(parameter),
                ..IndustriesResolverArgs::new(tile, industry, kind)
            },
            RegisterSpan::EMPTY,
        );
        if res != CALLBACK_FAILED {
            return !crate::newgrf_commons::convert_boolean_callback(
                grffile,
                CallbackID::CBID_INDUSTRY_REFUSE_CARGO,
                res,
            );
        }
    }
    false
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDIndustryResolverContext" ["industry"] => ResolverContext { owner, industry, town, tile, random_bits, id, kind => type, };
    "OpenTTDIndustryResolverRef" ["industry"] => ResolverRef { owner, town, };
    "OpenTTDIndustryResolverServices" ["industry"] => ResolverServices {
        shared,
        lifecycle,
        tile,
        get,
        clean_gfx,
        water_distance,
        town_id,
        psa,
        set_psa,
        unhandled,
        existing_town,
        make_town,
        town,
    };
}

#[cfg(test)]
mod tests {
    use super::{
        IndustriesResolverArgs, IndustriesResolverObject, RegisterSpan, ResolverContext,
        ResolverObjectMethods, ResolverServices, ShellHandle, store_psa,
    };
    use crate::industry_type::{IndustryID, IndustryType};
    use crate::industrytype::get_industry_spec;
    use crate::newgrf_storage::PersistentStorageArray;
    use crate::newgrf_storage::evidence_tests::fixture;
    use crate::test_tables::{unreachable1, unreachable2, unreachable3, unreachable4};
    use std::cell::Cell;
    use std::ptr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    thread_local! {
        static PSA: Cell<*mut PersistentStorageArray<256>> = const { Cell::new(ptr::null_mut()) };
        static PSA_READS: Cell<usize> = const { Cell::new(0) };
        /// The live `Industry::index`.
        static INDEX: Cell<IndustryID> = const { Cell::new(IndustryID::from_base(4)) };
    }
    extern "C" fn industry_id(_: *mut crate::industry::tile::ShellHandle) -> IndustryID {
        INDEX.get()
    }
    static CATCHMENT: std::sync::atomic::AtomicPtr<crate::station::CatchmentServices> =
        std::sync::atomic::AtomicPtr::new(ptr::null_mut());
    extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT.load(Ordering::SeqCst)
    }
    extern "C" fn psa(_: *mut ShellHandle) -> *mut PersistentStorageArray<256> {
        PSA_READS.set(PSA_READS.get() + 1);
        PSA.get()
    }
    extern "C" fn set_psa(
        _: *mut ShellHandle,
        shell: *mut crate::newgrf_storage::PersistentStorage,
    ) {
        PSA.set(fixture::array_of(shell));
    }
    static FAILED_ASSERTIONS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::SeqCst);
    }

    thread_local! {
        /// Reads of `Industry::town` and of `Industry::index` through the bindings.
        static TOWN_READS: Cell<usize> = const { Cell::new(0) };
        static INDEX_READS: Cell<usize> = const { Cell::new(0) };
    }
    /// The industry's town, any non-null address.
    static TOWN: u8 = 0;
    fn town_handle() -> *mut crate::town_type::TownHandle {
        (&raw const TOWN).cast_mut().cast()
    }
    extern "C" fn counted_town(_: *mut ShellHandle) -> *const crate::town_type::TownHandle {
        TOWN_READS.set(TOWN_READS.get() + 1);
        town_handle()
    }
    extern "C" fn counted_industry_id(_: *mut ShellHandle) -> IndustryID {
        INDEX_READS.set(INDEX_READS.get() + 1);
        INDEX.get()
    }
    static OWNER: std::sync::atomic::AtomicPtr<crate::industry::Industry> =
        std::sync::atomic::AtomicPtr::new(ptr::null_mut());
    extern "C" fn industry_owner(_: *mut ShellHandle) -> *mut crate::industry::Industry {
        OWNER.load(Ordering::SeqCst)
    }
    extern "C" fn town_owner(_: *const crate::town_type::TownHandle) -> *mut crate::town::State {
        ptr::null_mut()
    }
    extern "C" fn town_index(_: *const crate::town_type::TownHandle) -> u16 {
        7
    }

    /// The sprite-group table the test's resolver table returns, over that resolver table.
    static COMMON: std::sync::atomic::AtomicPtr<crate::newgrf_spritegroup::Services> =
        std::sync::atomic::AtomicPtr::new(ptr::null_mut());
    extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
        COMMON.load(Ordering::SeqCst)
    }

    /// `IndustriesResolverObject::GetTown` of a Rust-built object, through the evaluator: the
    /// first resolution's parent-scope lookup reads the industry's town and index and builds
    /// the scope in the object's own member, writable for a live industry and read-only for a
    /// construction check; the object's next resolution finds that member and reads neither
    /// again.
    #[test]
    #[allow(
        unsafe_code,
        reason = "a stand-in industry owner, the borrowed spec and the process-wide house table in an isolated child"
    )]
    fn rust_built_town_scope_is_built_once_and_reused() {
        const NAME: &str =
            "industry::resolver::tests::rust_built_town_scope_is_built_once_and_reused";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        OWNER.store(
            crate::industry::openttd_rust_industry_new(),
            Ordering::SeqCst,
        );
        // The borrowed spec's root group, a deterministic group of the parent scope.
        let root = Box::leak(Box::new(crate::newgrf_spritegroup::parent_scope_group()));
        // SAFETY: The owner and the spec table, which only this child uses.
        unsafe {
            (*OWNER.load(Ordering::SeqCst)).metadata.kind = 3;
            let default = usize::try_from(
                crate::newgrf_commons::StandardSpriteGroup::Default.to_underlying(),
            )
            .unwrap();
            (*get_industry_spec(IndustryType::from_base(3)))
                .grf_prop
                .props
                .spritegroups[default] = &raw const root.base;
        }
        CATCHMENT.store(
            Box::leak(Box::new(crate::station::CatchmentServices {
                industry_id: counted_industry_id,
                industry_owner,
                ..crate::test_tables::CATCHMENT
            })),
            Ordering::SeqCst,
        );
        let shared = Box::leak(Box::new(crate::services::Services {
            station_catchment,
            town_owner,
            sprite_groups: common,
            ..crate::test_tables::SHARED
        }));
        // `TownScope::new` reads the town's owner and index through the house table.
        let authority = Box::leak(Box::new(crate::town::AuthorityServices { town_index }));
        let houses = Box::leak(Box::new(crate::town::house::HouseServices {
            authority,
            ..crate::town::house::HouseServices::TEST_TABLE
        }));
        let towns = Box::leak(Box::new(crate::town::Leaves {
            houses,
            ..crate::test_tables::TOWN_LEAVES
        }));
        let house_table = Box::leak(Box::new(crate::town::resolver::town_scope_table(
            towns, shared,
        )));
        // The leaked table lives for the child's process.
        crate::town::resolver::exchange(house_table);
        let s: &'static ResolverServices = Box::leak(Box::new(ResolverServices {
            shared,
            town: counted_town,
            ..crate::test_tables::INDUSTRY_RESOLVER
        }));
        COMMON.store(
            Box::leak(Box::new(
                crate::newgrf_spritegroup::TEST_TABLE.with_industry(s),
            )),
            Ordering::SeqCst,
        );
        for (index, readonly) in [
            (IndustryID::from_base(4), false),
            (IndustryID::Invalid, true),
        ] {
            INDEX.set(index);
            let mut object = IndustriesResolverObject::new(
                s,
                &IndustriesResolverArgs::new(
                    crate::tile_type::TileIndex::from_base(5),
                    ptr::dangling_mut(),
                    IndustryType::from_base(3),
                ),
            );
            TOWN_READS.set(0);
            INDEX_READS.set(0);
            assert_eq!(object.resolve_callback(RegisterSpan::EMPTY), 0);
            assert_eq!((TOWN_READS.get(), INDEX_READS.get()), (1, 1));
            let first = ptr::from_ref(object.town_scope.as_ref().expect("the held town scope"));
            assert_eq!(object.resolve_callback(RegisterSpan::EMPTY), 0);
            assert_eq!((TOWN_READS.get(), INDEX_READS.get()), (1, 1));
            let held = object.town_scope.as_ref().expect("the held town scope");
            assert_eq!(ptr::from_ref(held), first);
            assert_eq!((held.town(), held.readonly()), (town_handle(), readonly));
        }
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::SeqCst), 0);
    }

    /// Variable `0x67` (`newgrf_industries.cpp`) finds the industry type `_industry_mngr` maps
    /// from the GRF ID in register `0x100` and the local ID of the parameter, on the test's
    /// thread and on another: the manager is a process-wide static, as the original's global
    /// is. It counts the current industry and excludes it from the closest distance.
    #[test]
    #[expect(
        unsafe_code,
        reason = "a stand-in industry, its builder and the industry manager in an isolated child"
    )]
    fn the_mapped_industry_type_is_shared_across_serialized_threads() {
        fn check() {
            let owner = crate::industry::openttd_rust_industry_new();
            let builder = crate::industry::openttd_rust_industry_builder_new();
            let context = ResolverContext {
                owner,
                industry: ptr::null_mut(),
                town: ptr::null_mut(),
                tile: crate::tile_type::TileIndex::INVALID_TILE.base(),
                random_bits: 0,
                id: 0,
                kind: 0,
            };
            let object = crate::newgrf_spritegroup::ResolverObject::new(
                ptr::null(),
                crate::newgrf_callbacks::CallbackID::CBID_NO_CALLBACK,
                0,
                0,
            );
            let map = crate::map_func::fixture::TestMap::new(1, 1);
            let s = ResolverServices {
                shared: map.shared(),
                ..crate::test_tables::INDUSTRY_RESOLVER
            };
            let mut available = true;
            let last = IndustryType::from_base(IndustryType::NUM_INDUSTRYTYPES.base() - 1);
            // SAFETY: The live builder and context, which only this call reaches, and the
            // child's manager.
            let (count, id) = unsafe {
                crate::industry::industry_registry_insert(builder, last, IndustryID::from_base(0));
                (
                    super::industries_get_variable(
                        &context,
                        &raw const object,
                        0x67,
                        126,
                        &raw mut available,
                        builder,
                        &s,
                    ),
                    (*crate::override_manager::industry_mngr()).industry_get_id(126, 0x47_5475),
                )
            };
            assert_eq!((count, available), (0x1_FFFF, true));
            assert_eq!(id, u16::from(last.base()));
        }

        const NAME: &str = "industry::resolver::tests::the_mapped_industry_type_is_shared_across_serialized_threads";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        let _managers = crate::override_manager::fixture::Managers::install();
        crate::newgrf_spritegroup::set_register(0x100, 0x47_5475);
        // SAFETY: The child's manager; the last type is below its maximum.
        unsafe {
            *(*crate::override_manager::industry_mngr())
                .mappings(u16::from(IndustryType::NUM_INDUSTRYTYPES.base()) - 1) =
                crate::override_manager::EntityIDMapping {
                    grfid: 0x47_5475,
                    entity_id: 126,
                    substitute_id: 0,
                };
        }
        check();
        std::thread::spawn(check).join().unwrap();
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::SeqCst), 0);
    }

    /// `IndustriesScopeResolver::StorePSA`: an industry whose live index is invalid stores
    /// nothing and reads no storage, whatever index its scope captured; a zero value
    /// creates none; the first other value creates the storage with the spec's GRFID,
    /// `GSF_INDUSTRIES` and the industry's tile and publishes it in `psa`, even at a
    /// position past the array, which stores nothing; a later value goes to that storage.
    #[test]
    #[allow(
        unsafe_code,
        reason = "a stand-in industry owner and spec in an isolated child"
    )]
    fn store_psa_creates_the_storage_on_the_first_nonzero_value() {
        const NAME: &str =
            "industry::resolver::tests::store_psa_creates_the_storage_on_the_first_nonzero_value";
        if crate::services_assert::isolate_test_check(NAME, record_assertion) {
            return;
        }
        let owner = crate::industry::openttd_rust_industry_new();
        // SAFETY: a live owner, and the spec table, which only this child reads.
        unsafe {
            (*owner).metadata.kind = 3;
            (*owner).metadata.tile = 0x0102;
            (*get_industry_spec(IndustryType::from_base(3)))
                .grf_prop
                .props
                .grfid = 0x4142_4344;
        }
        CATCHMENT.store(
            Box::leak(Box::new(crate::station::CatchmentServices {
                industry_id,
                ..crate::test_tables::CATCHMENT
            })),
            Ordering::SeqCst,
        );
        let shared = Box::leak(Box::new(crate::services::Services {
            station_catchment,
            ..crate::test_tables::SHARED
        }));
        let s = ResolverServices {
            shared,
            lifecycle: ptr::null(),
            tile: ptr::null(),
            get: unreachable1,
            clean_gfx: unreachable1,
            water_distance: unreachable2,
            town_id: unreachable1,
            psa,
            set_psa,
            unhandled: unreachable4,
            existing_town: unreachable1,
            make_town: unreachable3,
            town: unreachable1,
        };
        let context = |id: IndustryID| ResolverContext {
            owner,
            industry: ptr::dangling_mut(),
            town: ptr::null_mut(),
            tile: 0,
            random_bits: 0,
            id: id.base(),
            kind: 3,
        };
        // SAFETY (each call): the context's owner lives for the test, and each storage
        // the fixture creates lives for the process.
        // A scope that captured a valid index, of an industry whose index is now invalid.
        let four = IndustryID::from_base(4);
        INDEX.set(IndustryID::Invalid);
        unsafe {
            store_psa(&s, &fixture::STORAGE.0, context(four), 15, 7);
        }
        assert_eq!(PSA_READS.get(), 0);
        INDEX.set(four);
        unsafe {
            store_psa(&s, &fixture::STORAGE.0, context(four), 15, 0);
        }
        assert_eq!((PSA_READS.get(), PSA.get()), (1, ptr::null_mut()));
        assert_eq!(fixture::created(), []);
        unsafe {
            store_psa(&s, &fixture::STORAGE.0, context(four), 256, 7);
        }
        assert_eq!(fixture::created(), [(0x4142_4344, 10, 0x0102)]);
        assert!(!PSA.get().is_null());
        // SAFETY: the storage just created.
        let get =
            |pos| unsafe { crate::newgrf_storage::openttd_rust_storage256_get(PSA.get(), pos) };
        assert_eq!(get(256), 0);
        unsafe {
            store_psa(&s, &fixture::STORAGE.0, context(four), 15, 7);
        }
        unsafe {
            store_psa(&s, &fixture::STORAGE.0, context(four), 16, -1);
        }
        assert_eq!(fixture::created(), []);
        assert_eq!((get(15), get(16), PSA_READS.get()), (7, -1, 4));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::SeqCst), 0);
    }
}
