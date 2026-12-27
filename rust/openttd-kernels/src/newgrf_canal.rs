/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_canal.h` and `newgrf_canal.cpp`: implementation of `NewGRF` canals, with
//! `FinaliseCanals` (`newgrf.cpp`). C++ views `_water_feature` in place through the generated
//! declaration.
//!
//! # Contract
//!
//! Every access holds the game-state mutex, and each member is loaded or stored at the
//! original's point. A water feature's file and group are live while a lookup resolves them,
//! and a scope's record is live for its object's evaluation, whose map does not change. A
//! lookup changes nothing but the registers, which each resolve clears.
use crate::bitmath_func::has_bit;
use crate::debug::debug;
use crate::direction_type::Direction;
use crate::game_state::GameState;
use crate::gfx_type::SpriteID;
use crate::map_func::World;
use crate::newgrf::{CanalFeature, GRFFile, GRFFileRef};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, CanalCallbackMask, CanalCallbackMasks};
use crate::newgrf_commons::{TileContext, get_terrain_type};
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass,
    ScopeData, ScopeResolver, SpriteGroup, result_num_sprites, result_sprite,
};
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services::Services as Shared;
use crate::services_assert::shared;
use crate::tile_type::{TileIndex, TileType};
use crate::water::is_watered_tile;
use crate::water_map::LockPart;
use std::ffi::c_void;

/// `CF_END`, as an array length.
use crate::newgrf::NUM_CANAL_FEATURES as CF_END;

crate::abi::shared_records! {
    fn abi_record;
    /// `WaterFeature`: information about a water feature.
    #[derive(Clone, Copy, Debug)]
    "WaterFeature" ["newgrf_canal"] => pub struct WaterFeature {
        /// Sprite group to start resolving.
        pub group: *const SpriteGroup => "const SpriteGroup *",
        /// `NewGRF` where 'group' belongs to.
        pub grffile: *const GRFFile => "const GRFFile *",
        /// Bitmask of canal callbacks that have to be called.
        pub callback_mask: CanalCallbackMasks => "CanalCallbackMasks",
        /// Flags controlling display.
        pub flags: u8,
    }
}

/// `CanalFeatureFlag`: flags controlling the display of canals, by their bit.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CanalFeatureFlag(u8);
impl CanalFeatureFlag {
    /// Additional flat ground sprite in the beginning.
    pub(crate) const CFF_HAS_FLAT_SPRITE: Self = Self(0);
}

/// `WaterFeature{}`.
const EMPTY: WaterFeature = WaterFeature {
    group: std::ptr::null(),
    grffile: std::ptr::null(),
    callback_mask: CanalCallbackMasks::from_base(0),
    flags: 0,
};

/// `_water_feature`: table of canal 'feature' sprite groups.
static WATER_FEATURE: GameState<[WaterFeature; CF_END]> = GameState::new([EMPTY; CF_END]);

/// The storage C++ aliases as `_water_feature`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_feature() -> *mut WaterFeature {
    WATER_FEATURE.get().cast()
}

/// `&_water_feature[feature]`, for a feature below `CF_END`.
fn element(feature: usize) -> *mut WaterFeature {
    WATER_FEATURE
        .get()
        .cast::<WaterFeature>()
        .wrapping_add(feature)
}

/// An element of `_water_feature`.
#[derive(Clone, Copy)]
pub(crate) struct WaterFeatureRef {
    water_feature: *mut WaterFeature,
}

/// `&_water_feature[feature]`: the water feature of a canal feature below `CF_END`.
pub(crate) fn water_feature(feature: CanalFeature) -> WaterFeatureRef {
    WaterFeatureRef {
        water_feature: element(usize::from(feature.to_underlying())),
    }
}

impl WaterFeatureRef {
    record_accessors! {
        self => self.water_feature;
        /// `WaterFeature::group`: the sprite group to start resolving.
        both group, set_group: *const SpriteGroup;
        /// `WaterFeature::grffile`: the `NewGRF` where `group` belongs to.
        both grffile, set_grffile: *const GRFFile;
        /// `WaterFeature::callback_mask`: bitmask of canal callbacks that have to be called.
        get callback_mask: CanalCallbackMasks;
        /// `WaterFeature::flags`: flags controlling display.
        get flags: u8;
    }

    /// `HasBit(this->flags, flag)`.
    pub(crate) fn has_flag(self, flag: CanalFeatureFlag) -> bool {
        has_bit(self.flags(), flag.0)
    }
}

/// `_water_feature.fill({})`: reset canal sprite groups and flags.
#[expect(unsafe_code, reason = "a store of the process-wide array")]
pub(crate) fn reset_water_features() {
    // SAFETY: The game-state mutex is held; the store forms no reference.
    unsafe { WATER_FEATURE.get().write([EMPTY; CF_END]) };
}

/// `FinaliseCanals`: set to use the correct action0 properties for each canal feature.
#[expect(
    unsafe_code,
    reason = "loads and stores of the process-wide array's members"
)]
pub(crate) fn finalise_canals(shared: &Shared) {
    for i in 0..CF_END {
        let wf = element(i);
        let grffile = read_field!(wf, grffile);
        // SAFETY: A non-null file of a water feature is a live record of `_grf_files`.
        if let Some(grffile) = unsafe { GRFFileRef::new(shared, grffile) } {
            write_field!(
                wf,
                callback_mask,
                grffile.canal_local_properties_callback_mask(i)
            );
            write_field!(wf, flags, grffile.canal_local_properties_flags(i));
        }
    }
}

/// `CanalScopeResolver`: scope resolver of a canal tile.
#[derive(Clone, Copy)]
pub struct CanalScopeResolver<'w> {
    /// Tile containing the canal.
    pub(crate) tile: TileIndex,
    /// The map of the lookup, which does not change it.
    pub(crate) world: &'w World<'w>,
}

impl std::fmt::Debug for CanalScopeResolver<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanalScopeResolver")
            .field("tile", &self.tile)
            .finish_non_exhaustive()
    }
}

impl CanalScopeResolver<'_> {
    /// `CanalScopeResolver::GetRandomBits`.
    pub(crate) fn get_random_bits(self) -> u32 {
        /* Return random bits only for water tiles, not station tiles */
        random_bits(self.world, self.tile)
    }

    /// `CanalScopeResolver::GetVariable`; `available` is set to false where the variable does
    /// not exist.
    pub(crate) fn get_variable(self, variable: u8, available: &mut bool) -> u32 {
        let world = self.world;
        match variable {
            /* Height of tile */
            0x80 => {
                let mut z = world.tile_z(self.tile);
                /* Return consistent height within locks */
                if world.is_tile_type(self.tile, TileType::MP_WATER)
                    && world.is_lock(self.tile)
                    && world.get_lock_part(self.tile) == LockPart::Upper
                {
                    z -= 1;
                }
                return z.cast_unsigned();
            }

            /* Terrain type */
            0x81 => return get_terrain_type(world, self.tile, TileContext::TCX_NORMAL),

            /* Dike map: Connectivity info for river and canal tiles
             *
             * Assignment of bits to directions defined in agreement with
             * http://projects.tt-forums.net/projects/ttdpatch/repository/revisions/2367/entry/trunk/patches/water.asm#L879
             *         7
             *      3     0
             *   6     *     4
             *      2     1
             *         5
             */
            0x82 => {
                let dike = |x, y, from| {
                    let tile = world.dimensions.tile_add_xy(self.tile, x, y);
                    u32::from(!is_watered_tile(world, tile, from))
                };
                return dike(-1, 0, Direction::DIR_SW) // NE
                    + (dike(0, 1, Direction::DIR_NW) << 1) // SE
                    + (dike(1, 0, Direction::DIR_NE) << 2) // SW
                    + (dike(0, -1, Direction::DIR_SE) << 3) // NW
                    + (dike(-1, 1, Direction::DIR_W) << 4) // E
                    + (dike(1, 1, Direction::DIR_N) << 5) // S
                    + (dike(1, -1, Direction::DIR_E) << 6) // W
                    + (dike(-1, -1, Direction::DIR_S) << 7); // N
            }

            /* Random data for river or canal tiles, otherwise zero */
            0x83 => return random_bits(world, self.tile),

            _ => {}
        }

        debug!(grf, 1, "Unhandled canal variable 0x{:02X}", variable);

        *available = false;
        u32::MAX
    }
}

/// `IsTileType(tile, MP_WATER) ? GetWaterTileRandomBits(tile) : 0`.
fn random_bits(world: &World<'_>, tile: TileIndex) -> u32 {
    if world.is_tile_type(tile, TileType::MP_WATER) {
        u32::from(world.get_water_tile_random_bits(tile))
    } else {
        0
    }
}

/// `CanalResolverObject`: resolver object for canals.
struct CanalResolverObject<'w> {
    /// The base resolver.
    base: ResolverObject,
    /// The canal's scope.
    canal_scope: CanalScopeResolver<'w>,
    /// Which canal feature we want.
    feature: CanalFeature,
}

impl<'w> CanalResolverObject<'w> {
    /// `CanalResolverObject::CanalResolverObject`: canal resolver constructor. `feature` is
    /// which canal feature we want, `tile` the tile index of the canal, `callback` the callback
    /// ID, and `callback_param1` and `callback_param2` the first (var 10) and second (var 18)
    /// parameters of the callback. The caller writes the original's defaults,
    /// `CBID_NO_CALLBACK`, `0` and `0`.
    fn new(
        world: &'w World<'w>,
        feature: CanalFeature,
        tile: TileIndex,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        let wf = water_feature(feature);
        let mut base =
            ResolverObject::new(wf.grffile(), callback, callback_param1, callback_param2);
        base.root_spritegroup = wf.group();
        Self {
            base,
            canal_scope: CanalScopeResolver { tile, world },
            feature,
        }
    }
}

impl ResolverObjectMethods<'static> for CanalResolverObject<'_> {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        shared().sprite_groups()
    }
    /// The record, with the canal's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        let state = (&raw mut self.feature).cast::<c_void>();
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::CANAL,
                ScopeData {
                    canal: (&raw const self.canal_scope).cast(),
                },
            ),
            ..ResolverScopes::of(ResolverClass::CANAL, state)
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}

/// `CanalResolverObject::GetDebugID` of the object whose `feature` is at `feature`.
///
/// # Safety
/// `feature` is the evaluating object's live member.
#[expect(unsafe_code, reason = "a load of the evaluating object's member")]
pub(crate) unsafe fn get_debug_id(feature: *const CanalFeature) -> u32 {
    // SAFETY: The caller's contract.
    u32::from(unsafe { *feature }.to_underlying())
}

/// `GetCanalSprite`: lookup the base sprite to use for a canal. `feature` is which canal
/// feature we want, and `tile` the tile index of the canal, if appropriate. Returns the base
/// sprite returned by GRF, or `0` if none.
pub(crate) fn get_canal_sprite(
    world: &World<'_>,
    feature: CanalFeature,
    tile: TileIndex,
) -> SpriteID {
    let mut object =
        CanalResolverObject::new(world, feature, tile, CallbackID::CBID_NO_CALLBACK, 0, 0);
    let group = object.resolve_result_sprite_group();
    if group.is_null() || result_num_sprites(group) == 0 {
        return 0;
    }

    result_sprite(group)
}

/// `GetCanalCallback`: run a specific callback for canals. `callback` is the callback ID,
/// `param1` and `param2` its parameters, `feature` for which feature to run the callback and
/// `tile` the tile index of the canal. Returns the callback result or `CALLBACK_FAILED` if the
/// callback failed. The one caller asks for no additional result values.
fn get_canal_callback(
    world: &World<'_>,
    callback: CallbackID,
    param1: u32,
    param2: u32,
    feature: CanalFeature,
    tile: TileIndex,
) -> u16 {
    let mut object = CanalResolverObject::new(world, feature, tile, callback, param1, param2);
    object.resolve_callback(RegisterSpan::EMPTY)
}

/// `GetCanalSpriteOffset`: get the new sprite offset for a water tile. `feature` is for which
/// feature to get the new sprite offset, `tile` the tile index of the canal/water tile and
/// `cur_offset` the current sprite offset. Returns the new sprite offset.
pub(crate) fn get_canal_sprite_offset(
    world: &World<'_>,
    feature: CanalFeature,
    tile: TileIndex,
    cur_offset: u32,
) -> u32 {
    if water_feature(feature)
        .callback_mask()
        .test(CanalCallbackMask::SpriteOffset)
    {
        let cb = get_canal_callback(
            world,
            CallbackID::CBID_CANALS_SPRITE_OFFSET,
            cur_offset,
            0,
            feature,
            tile,
        );
        if cb != CALLBACK_FAILED {
            return cur_offset.wrapping_add(u32::from(cb));
        }
    }
    cur_offset
}

/// `GetCanalSprite`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_canal_sprite(feature: u8, tile: TileIndex) -> SpriteID {
    let world = World::new(shared());
    get_canal_sprite(&world, CanalFeature::from_underlying(feature), tile)
}

#[cfg(test)]
mod tests;
