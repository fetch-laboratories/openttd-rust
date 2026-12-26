/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_roadtype.h` and `newgrf_roadtype.cpp`: `NewGRF` handling of road types, without the
//! translations and the label list, which `type_registry.rs` holds.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex. A road type's file and groups are live while a
//! lookup resolves them, and a scope's record is live for its object's evaluation, whose map
//! does not change. A lookup changes nothing but the registers, which each resolve clears.
use crate::debug::debug;
use crate::depot_base::DepotRef;
use crate::gfx_type::SpriteID;
use crate::house::HouseZone;
use crate::map_func::World;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::{TileContext, get_terrain_type};
use crate::newgrf_railtype::{current_date, tile_random_bits, town_zone};
use crate::newgrf_spritegroup::{
    ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass, ScopeData,
    ScopeResolver, result_num_sprites, result_sprite,
};
use crate::rail_type::RailType;
use crate::road::{
    RoadTypeInfo, RoadTypeInfoRef, RoadTypeSpriteGroup, get_road_tram_type, road_type_is_road,
};
use crate::road_type::{RoadTramType, RoadType};
use crate::services_assert::{native_assert, shared};
use crate::tile_type::TileIndex;
use crate::type_registry::{
    get_reverse_rail_type_translation, get_reverse_road_type_translation, get_road_type_by_label,
};
use std::ptr::{self, NonNull};

/// `GetTrackTypes`: variable 0x45 of road-/tram-/rail-types to query track types on a tile.
///
/// Format: `__RRttrr`
/// - rr: Translated roadtype.
/// - tt: Translated tramtype.
/// - RR: Translated railtype.
///
/// Special values for rr, tt, RR:
/// - 0xFF: Track not present on tile.
/// - 0xFE: Track present, but no matching entry in translation table.
pub(crate) fn get_track_types(
    world: &World<'_>,
    tile: TileIndex,
    grffile: Option<GRFFileRef<'_>>,
) -> u32 {
    let translated = |local: u8| if local == 0xFF { 0xFE } else { local };
    let mut road = 0xFF;
    let mut tram = 0xFF;
    if world.may_have_road(tile) {
        let tt = world.get_road_type_road(tile);
        if tt != RoadType::INVALID_ROADTYPE {
            road = translated(get_reverse_road_type_translation(tt, grffile));
        }
        let tt = world.get_road_type_tram(tile);
        if tt != RoadType::INVALID_ROADTYPE {
            tram = translated(get_reverse_road_type_translation(tt, grffile));
        }
    }
    let mut rail = 0xFF;
    let tt = world.get_tile_rail_type(tile);
    if tt != RailType::INVALID_RAILTYPE {
        rail = translated(get_reverse_rail_type_translation(tt, grffile));
    }
    u32::from(road) | u32::from(tram) << 8 | u32::from(rail) << 16
}

/// `RoadTypeScopeResolver`: resolver for the roadtype scope.
#[derive(Clone, Copy)]
pub struct RoadTypeScopeResolver {
    /// Tracktile. For track on a bridge this is the southern bridgehead.
    tile: TileIndex,
    /// Are we resolving sprites for the upper halftile, or on a bridge?
    context: TileContext,
    /// The road type, or `None` in `NewGRF` Inspect window.
    rti: Option<RoadTypeInfoRef>,
}

impl RoadTypeScopeResolver {
    /// `RoadTypeScopeResolver::GetRandomBits`.
    pub(crate) fn get_random_bits(&self) -> u32 {
        tile_random_bits(self.tile)
    }

    /// `RoadTypeScopeResolver::GetVariable`. `grffile` is the object's file, and `available` is
    /// set to false where the variable does not exist.
    pub(crate) fn get_variable(
        &self,
        grffile: Option<GRFFileRef<'_>>,
        variable: u8,
        available: &mut bool,
    ) -> u32 {
        if self.tile == TileIndex::INVALID_TILE {
            match variable {
                0x40..=0x42 => return 0,
                0x43 => return current_date(),
                0x44 => return u32::from(HouseZone::TownEdge.to_underlying()),
                0x45 => {
                    let rti = self.rti.expect("the inspect window asks about a tile");
                    let rt = rti.index();
                    let mut local = get_reverse_road_type_translation(rt, grffile);
                    if local == 0xFF {
                        local = 0xFE;
                    }
                    return if road_type_is_road(rt) {
                        0x00FF_FF00 | u32::from(local)
                    } else {
                        0x00FF_00FF | u32::from(local) << 8
                    };
                }
                _ => {}
            }
        }

        let world = World::new(shared());
        match variable {
            0x40 => return get_terrain_type(&world, self.tile, self.context),
            0x41 => return 0,
            0x42 => {
                return u32::from(
                    world.is_level_crossing_tile(self.tile) && world.is_crossing_barred(self.tile),
                );
            }
            0x43 => {
                if world.is_road_depot_tile(self.tile) {
                    return DepotRef::get_by_tile(world.shared, self.tile)
                        .build_date()
                        .base()
                        .cast_unsigned();
                }
                return current_date();
            }
            0x44 => {
                let t = if world.is_road_depot_tile(self.tile) {
                    DepotRef::get_by_tile(world.shared, self.tile)
                        .town()
                        .cast_const()
                } else {
                    crate::town::spatial::closest_town_from_tile_in(&world, self.tile, u32::MAX)
                };
                return town_zone(&world, t, self.tile);
            }
            0x45 => return get_track_types(&world, self.tile, grffile),
            _ => {}
        }

        debug!(grf, 1, "Unhandled road type tile variable 0x{:X}", variable);

        *available = false;
        u32::MAX
    }

    /// `RoadTypeResolverObject::GetFeature`, of the object with this scope.
    pub(crate) fn get_feature(&self) -> GrfSpecFeature {
        let rti = self.rti.expect("a lookup resolves a road type");
        let rt = get_road_type_by_label(rti.label(), false);
        match get_road_tram_type(rt) {
            RoadTramType::RTT_ROAD => GrfSpecFeature::GSF_ROADTYPES,
            RoadTramType::RTT_TRAM => GrfSpecFeature::GSF_TRAMTYPES,
        }
    }

    /// `RoadTypeResolverObject::GetDebugID`, of the object with this scope.
    pub(crate) fn get_debug_id(&self) -> u32 {
        let rti = self.rti.expect("a lookup resolves a road type");
        rti.label().base()
    }
}

/// `RoadTypeResolverObject`: resolver object for road types.
struct RoadTypeResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// Resolver for the roadtype scope.
    roadtype_scope: RoadTypeScopeResolver,
}

impl RoadTypeResolverObject {
    /// `RoadTypeResolverObject::RoadTypeResolverObject`: resolver object for road types. `rti`
    /// is the roadtype, `tile` the %Tile containing the track (for track on a bridge this is
    /// the southern bridgehead), `context` whether we are resolving sprites for the upper
    /// halftile, or on a bridge, `rtsg` the roadpart of interest, and `param1` and `param2`
    /// extra parameters (the parameters of the callback, except roadtypes do not have
    /// callbacks). The caller writes the original's defaults, `0` and `0`.
    fn new(
        rti: RoadTypeInfoRef,
        tile: TileIndex,
        context: TileContext,
        rtsg: RoadTypeSpriteGroup,
        param1: u32,
        param2: u32,
    ) -> Self {
        let mut base = ResolverObject::new(
            rti.grffile(rtsg),
            CallbackID::CBID_NO_CALLBACK,
            param1,
            param2,
        );
        base.root_spritegroup = rti.group(rtsg);
        Self {
            base,
            roadtype_scope: RoadTypeScopeResolver {
                tile,
                context,
                rti: Some(rti),
            },
        }
    }
}

impl ResolverObjectMethods<'static> for RoadTypeResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        shared().sprite_groups()
    }
    /// The record, with the road type's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::ROAD_TYPE,
                ScopeData {
                    road_type: &raw const self.roadtype_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::ROAD_TYPE, ptr::null_mut())
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}

/// `GetCustomRoadSprite`: get the sprite to draw for the given tile. `rti` is the road type
/// data (spec), `tile` the tile to get the sprite for, `rtsg` the type of sprite to draw and
/// `context` where we are drawing the tile. If `num_results` is given, it receives the number
/// of sprites in the spriteset. Returns the sprite to draw.
pub(crate) fn get_custom_road_sprite(
    rti: RoadTypeInfoRef,
    tile: TileIndex,
    rtsg: RoadTypeSpriteGroup,
    context: TileContext,
    num_results: Option<&mut u32>,
) -> SpriteID {
    native_assert!(rtsg < RoadTypeSpriteGroup::ROTSG_END);

    if rti.group(rtsg).is_null() {
        return 0;
    }

    let mut object = RoadTypeResolverObject::new(rti, tile, context, rtsg, 0, 0);
    let group = object.resolve_result_sprite_group();
    if group.is_null() || result_num_sprites(group) == 0 {
        return 0;
    }

    if let Some(num_results) = num_results {
        *num_results = u32::from(result_num_sprites(group));
    }

    result_sprite(group)
}

/// `GetCustomRoadSprite`, for the C++ drawing.
///
/// # Safety
/// `rti` is an element of `_roadtypes`, and `num_results` null or writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_custom_road_sprite(
    rti: *const RoadTypeInfo,
    tile: u32,
    rtsg: u8,
    context: u8,
    num_results: *mut u32,
) -> SpriteID {
    get_custom_road_sprite(
        RoadTypeInfoRef(rti.cast_mut()),
        TileIndex::from_base(tile),
        RoadTypeSpriteGroup::from_underlying(rtsg),
        TileContext::from_underlying(context),
        // SAFETY: The caller's contract.
        unsafe { num_results.as_mut() },
    )
}

/// `RoadTypeScopeResolver::GetVariable` of an object without a road type, for the `NewGRF`
/// inspect window.
///
/// # Safety
/// `available` is writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_inspect_road_type(
    tile: u32,
    variable: u8,
    available: NonNull<bool>,
) -> u32 {
    let scope = RoadTypeScopeResolver {
        tile: TileIndex::from_base(tile),
        context: TileContext::TCX_NORMAL,
        rti: None,
    };
    // SAFETY: The caller's contract.
    scope.get_variable(None, variable, unsafe { &mut *available.as_ptr() })
}

#[cfg(test)]
mod tests;
