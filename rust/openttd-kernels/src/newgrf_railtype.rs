/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_railtype.h` and `newgrf_railtype.cpp`: `NewGRF` handling of rail types, without the
//! translations and the label list, which `type_registry.rs` holds.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex. A rail type's file and groups are live while a
//! lookup resolves them, and a scope's record is live for its object's evaluation, whose map
//! does not change. A lookup changes nothing but the registers, which each resolve clears.
use crate::bitmath_func::gb;
use crate::debug::debug;
use crate::depot_base::DepotRef;
use crate::gfx_type::SpriteID;
use crate::house::HouseZone;
use crate::map_func::World;
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::{TileContext, get_terrain_type};
use crate::newgrf_roadtype::get_track_types;
use crate::newgrf_spritegroup::{
    ResolverClass, ResolverObject, ResolverObjectMethods, ResolverScopes, ScopeClass, ScopeData,
    ScopeResolver, result_num_sprites, result_sprite,
};
use crate::rail::{RailTypeInfo, RailTypeInfoRef, RailTypeSpriteGroup};
use crate::services_assert::{native_assert, shared};
use crate::signal_type::{SignalState, SignalType, SignalVariant};
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::timer_game_common::calendar_date;
use crate::type_registry::get_reverse_rail_type_translation;
use std::ptr::{self, NonNull};

/// `RailTypeScopeResolver`: resolver for the railtype scope.
#[derive(Clone, Copy)]
pub struct RailTypeScopeResolver {
    /// Tracktile. For track on a bridge this is the southern bridgehead.
    tile: TileIndex,
    /// Are we resolving sprites for the upper halftile, or on a bridge?
    context: TileContext,
    /// The rail type, or `None` in `NewGRF` Inspect window.
    rti: Option<RailTypeInfoRef>,
}

/// The random bits of a rail or road type's tile: `GetRandomBits` of both scopes.
pub(crate) fn tile_random_bits(tile: TileIndex) -> u32 {
    let map = World::new(shared()).dimensions;
    let tmp = tile
        .base()
        .wrapping_add(
            map.tile_x(tile)
                .wrapping_add(map.tile_y(tile))
                .wrapping_mul(TILE_SIZE),
        )
        .count_ones();
    gb(tmp, 0, 2)
}

/// `to_underlying(t != nullptr ? GetTownRadiusGroup(t, tile) : HouseZone::TownEdge)`.
#[expect(unsafe_code, reason = "a live town, under the module's contract")]
pub(crate) fn town_zone(world: &World<'_>, t: *const crate::town::Town, tile: TileIndex) -> u32 {
    let zone = if t.is_null() {
        HouseZone::TownEdge
    } else {
        // SAFETY: The module's contract: a depot's town and the closest town are live.
        unsafe { crate::town::get_town_radius_group(t, tile, world.dimensions) }
    };
    u32::from(zone.to_underlying())
}

/// `TimerGameCalendar::date.base()`, as the variable's `uint32_t`.
pub(crate) fn current_date() -> u32 {
    calendar_date().base().cast_unsigned()
}

impl RailTypeScopeResolver {
    /// `RailTypeScopeResolver::GetRandomBits`.
    pub(crate) fn get_random_bits(&self) -> u32 {
        tile_random_bits(self.tile)
    }

    /// `RailTypeScopeResolver::GetVariable`. `grffile` is the object's file, and `available` is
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
                    let mut local = get_reverse_rail_type_translation(rti.index(), grffile);
                    if local == 0xFF {
                        local = 0xFE;
                    }
                    return 0xFFFF | u32::from(local) << 16;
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
                if world.is_rail_depot_tile(self.tile) {
                    return DepotRef::get_by_tile(world.shared, self.tile)
                        .build_date()
                        .base()
                        .cast_unsigned();
                }
                return current_date();
            }
            0x44 => {
                let mut t = ptr::null();
                if world.is_rail_depot_tile(self.tile) {
                    t = DepotRef::get_by_tile(world.shared, self.tile)
                        .town()
                        .cast_const();
                } else if world.is_level_crossing_tile(self.tile) {
                    t = crate::town::spatial::closest_town_from_tile_in(
                        &world,
                        self.tile,
                        u32::MAX,
                    );
                }
                return town_zone(&world, t, self.tile);
            }
            0x45 => return get_track_types(&world, self.tile, grffile),
            _ => {}
        }

        debug!(grf, 1, "Unhandled rail type tile variable 0x{:X}", variable);

        *available = false;
        u32::MAX
    }

    /// `RailTypeResolverObject::GetDebugID`, of the object with this scope.
    pub(crate) fn get_debug_id(&self) -> u32 {
        let rti = self.rti.expect("a lookup resolves a rail type");
        rti.label().base()
    }
}

/// `RailTypeResolverObject`: resolver object for rail types.
struct RailTypeResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// Resolver for the railtype scope.
    railtype_scope: RailTypeScopeResolver,
}

impl RailTypeResolverObject {
    /// `RailTypeResolverObject::RailTypeResolverObject`: resolver object for rail types. `rti`
    /// is the railtype, `tile` the %Tile containing the track (for track on a bridge this is
    /// the southern bridgehead), `context` whether we are resolving sprites for the upper
    /// halftile, or on a bridge, `rtsg` the railpart of interest, and `param1` and `param2`
    /// extra parameters (the parameters of the callback, except railtypes do not have
    /// callbacks). The caller writes the original's defaults, `0` and `0`.
    fn new(
        rti: RailTypeInfoRef,
        tile: TileIndex,
        context: TileContext,
        rtsg: RailTypeSpriteGroup,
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
            railtype_scope: RailTypeScopeResolver {
                tile,
                context,
                rti: Some(rti),
            },
        }
    }
}

impl ResolverObjectMethods<'static> for RailTypeResolverObject {
    fn sprite_groups(&self) -> &'static crate::newgrf_spritegroup::Services {
        shared().sprite_groups()
    }
    /// The record, with the rail type's scope bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject {
        self.base.scopes = ResolverScopes {
            self_scope: ScopeResolver::new(
                ScopeClass::RAIL_TYPE,
                ScopeData {
                    rail_type: &raw const self.railtype_scope,
                },
            ),
            ..ResolverScopes::of(ResolverClass::RAIL_TYPE, ptr::null_mut())
        };
        &raw mut self.base
    }
    fn resolver_object(&self) -> &ResolverObject {
        &self.base
    }
}

/// `GetCustomRailSprite`: get the sprite to draw for the given tile. `rti` is the rail type
/// data (spec), `tile` the tile to get the sprite for, `rtsg` the type of sprite to draw and
/// `context` where we are drawing the tile. If `num_results` is given, it receives the number
/// of sprites in the spriteset. Returns the sprite to draw.
pub(crate) fn get_custom_rail_sprite(
    rti: RailTypeInfoRef,
    tile: TileIndex,
    rtsg: RailTypeSpriteGroup,
    context: TileContext,
    num_results: Option<&mut u32>,
) -> SpriteID {
    native_assert!(rtsg < RailTypeSpriteGroup::RTSG_END);

    if rti.group(rtsg).is_null() {
        return 0;
    }

    let mut object = RailTypeResolverObject::new(rti, tile, context, rtsg, 0, 0);
    let group = object.resolve_result_sprite_group();
    if group.is_null() || result_num_sprites(group) == 0 {
        return 0;
    }

    if let Some(num_results) = num_results {
        *num_results = u32::from(result_num_sprites(group));
    }

    result_sprite(group)
}

/// `GetCustomSignalSprite`: get the sprite to draw for a given signal. `rti` is the rail type
/// data (spec), `tile` the tile to get the sprite for, `type` the signal type, `var` the signal
/// variant, `state` the signal state and `gui` whether the sprite is being used on the map or
/// in the GUI. Returns the sprite to draw.
pub(crate) fn get_custom_signal_sprite(
    rti: RailTypeInfoRef,
    tile: TileIndex,
    r#type: SignalType,
    var: SignalVariant,
    state: SignalState,
    gui: bool,
) -> SpriteID {
    if rti.group(RailTypeSpriteGroup::RTSG_SIGNALS).is_null() {
        return 0;
    }

    let param1 = if gui { 0x10 } else { 0x00 };
    let param2 = u32::from(r#type.to_underlying()) << 16
        | u32::from(var.to_underlying()) << 8
        | u32::from(state.to_underlying());
    let mut object = RailTypeResolverObject::new(
        rti,
        tile,
        TileContext::TCX_NORMAL,
        RailTypeSpriteGroup::RTSG_SIGNALS,
        param1,
        param2,
    );

    let group = object.resolve_result_sprite_group();
    if group.is_null() || result_num_sprites(group) == 0 {
        return 0;
    }

    result_sprite(group)
}

/// `GetCustomRailSprite`, for the C++ drawing.
///
/// # Safety
/// `rti` is an element of `_railtypes`, and `num_results` null or writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_custom_rail_sprite(
    rti: *const RailTypeInfo,
    tile: u32,
    rtsg: u8,
    context: u8,
    num_results: *mut u32,
) -> SpriteID {
    get_custom_rail_sprite(
        RailTypeInfoRef(rti.cast_mut()),
        TileIndex::from_base(tile),
        RailTypeSpriteGroup::from_underlying(rtsg),
        TileContext::from_underlying(context),
        // SAFETY: The caller's contract.
        unsafe { num_results.as_mut() },
    )
}

/// `GetCustomSignalSprite` of a tile on the map, for the C++ drawing.
///
/// # Safety
/// `rti` is an element of `_railtypes`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_custom_signal_sprite(
    rti: *const RailTypeInfo,
    tile: u32,
    r#type: u8,
    var: u8,
    state: u8,
) -> SpriteID {
    get_custom_signal_sprite(
        RailTypeInfoRef(rti.cast_mut()),
        TileIndex::from_base(tile),
        SignalType::from_underlying(r#type),
        SignalVariant::from_underlying(var),
        SignalState::from_underlying(state),
        false,
    )
}

/// `RailTypeScopeResolver::GetVariable` of an object without a rail type, for the `NewGRF`
/// inspect window.
///
/// # Safety
/// `available` is writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_inspect_rail_type(
    tile: u32,
    variable: u8,
    available: NonNull<bool>,
) -> u32 {
    let scope = RailTypeScopeResolver {
        tile: TileIndex::from_base(tile),
        context: TileContext::TCX_NORMAL,
        rti: None,
    };
    // SAFETY: The caller's contract.
    scope.get_variable(None, variable, unsafe { &mut *available.as_ptr() })
}

#[cfg(test)]
mod tests;
