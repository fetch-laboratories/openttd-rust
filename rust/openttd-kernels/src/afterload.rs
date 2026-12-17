/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The map-only conversions of `AfterLoadGame` (`saveload/afterload.cpp`): code updating
//! the map array of an old savegame after it is loaded.
//!
//! `AfterLoadGame` keeps each conversion's savegame version gate and calls one export here
//! per conversion, in its own order, so the conversions of other records still run between
//! them. Each export runs over the loaded map through one `map_func::World`: a load
//! allocates the map before `AfterLoadGame` and nothing these bodies call allocates it again
//! or yields the game-state mutex. The only calls out of a body are `Random`,
//! `MarkTileDirtyByTile`, `GetIndustryGfx` and the house spec reads.
//!
//! Several conversions read raw map bits because the accessor already has the new meaning;
//! the original's comments at those reads say so. A conversion that reached
//! `SlErrorCorrupt` in the original returns its message at the point of the throw, null on
//! success, and the C++ caller raises it: the tiles converted before it stay converted.

use std::ffi::{CStr, c_char};

use crate::bitmath_func::{assign_bit8, clr_bit8, gb, gb_u8, has_bit, sb_u8, sb_u16, set_bit8};
use crate::company_type::{MAX_COMPANIES, Owner};
use crate::direction_type::DiagDirection;
use crate::house::{HouseExtraFlag, HouseExtraFlags, HouseSpec, NEW_HOUSE_OFFSET};
use crate::industry_type::IndustryGfx;
use crate::map_func::{Map, World};
use crate::object_type::ObjectType;
use crate::rail_map::RailGroundType;
use crate::road_map::RoadTileType;
use crate::road_type::{RoadTramType, RoadType};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::signal_type::{SignalType, SignalVariant};
use crate::station_map::{GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET, StationGfx};
use crate::station_type::StationType;
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::{Track, TrackBits};
use crate::transport_type::TransportType;
use crate::tree_map::TreeGround;
use crate::water_map::{WaterClass, WaterTileType};

/// An `SlErrorCorrupt` message the C++ caller raises; null where the conversion finished.
type Corrupt = *const c_char;

/// The message of an `SlErrorCorrupt` the conversion reached.
fn corrupt(message: &'static CStr) -> Corrupt {
    message.as_ptr()
}

/// `_settings_game.construction.freeform_edges`, read by `SetTileType`'s assertion at the
/// call.
fn freeform_edges(s: &Services) -> impl FnOnce() -> bool + '_ {
    || s.settings().freeform_edges()
}

/// `MayHaveBridgeAbove`: checks for the possibility that a bridge may be on this tile. These
/// are in fact all the tile types on which a bridge can be found. Returns true if a bridge
/// might have been present prior to savegame 194.
fn may_have_bridge_above(w: &World<'_>, t: TileIndex) -> bool {
    w.is_tile_type(t, TileType::MP_CLEAR)
        || w.is_tile_type(t, TileType::MP_RAILWAY)
        || w.is_tile_type(t, TileType::MP_ROAD)
        || w.is_tile_type(t, TileType::MP_WATER)
        || w.is_tile_type(t, TileType::MP_TUNNELBRIDGE)
        || w.is_tile_type(t, TileType::MP_OBJECT)
}

/// `SetWaterClassDependingOnSurroundings`: makes a tile canal or water depending on the
/// surroundings.
///
/// Must only be used for converting old savegames. Use `WaterClass` now.
///
/// This as for example docks and shipdepots do not store whether the tile used to be canal
/// or 'normal' water. `include_invalid_water_class` also considers `WaterClass::Invalid`,
/// i.e. industry tiles on land.
fn set_water_class_depending_on_surroundings(
    s: &Services,
    w: &World<'_>,
    t: TileIndex,
    include_invalid_water_class: bool,
) -> Result<(), &'static CStr> {
    /* If the slope is not flat, we always assume 'land' (if allowed). Also for one-corner-raised-shores.
     * Note: Wrt. autosloping under industry tiles this is the most fool-proof behaviour. */
    if !w.tile_flat(t) {
        if include_invalid_water_class {
            w.set_water_class(t, WaterClass::Invalid);
            return Ok(());
        }
        return Err(c"Invalid water class for dry tile");
    }

    /* Mark tile dirty in all cases */
    (s.mark_dirty)(t.base());

    let map = w.dimensions;
    let max_y = Map::max_y(w.size_y());
    if map.tile_x(t) == 0
        || map.tile_y(t) == 0
        || map.tile_x(t) == map.max_x().wrapping_sub(1)
        || map.tile_y(t) == max_y.wrapping_sub(1)
    {
        /* tiles at map borders are always WaterClass::Sea */
        w.set_water_class(t, WaterClass::Sea);
        return Ok(());
    }

    let mut has_water = false;
    let mut has_canal = false;
    let mut has_river = false;

    for dir in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let neighbour = map.tile_add_by_diag_dir(t, dir);
        match w.kind(neighbour) {
            TileType::MP_WATER => {
                /* clear water and shipdepots have already a WaterClass associated */
                if w.is_coast(neighbour) {
                    has_water = true;
                } else if !w.is_lock(neighbour) {
                    match w.get_water_class(neighbour) {
                        WaterClass::Sea => has_water = true,
                        WaterClass::Canal => has_canal = true,
                        WaterClass::River => has_river = true,
                        _ => return Err(c"Invalid water class for tile"),
                    }
                }
            }

            TileType::MP_RAILWAY => {
                /* Shore or flooded halftile */
                has_water |= w.get_rail_ground_type(neighbour) == RailGroundType::HalfTileWater;
            }

            TileType::MP_TREES => {
                /* trees on shore */
                has_water |= gb(u32::from(World::word(w.types.m2(neighbour))), 4, 2)
                    == u32::from(TreeGround::TREE_GROUND_SHORE.to_underlying());
            }

            _ => {}
        }
    }

    if !has_water && !has_canal && !has_river && include_invalid_water_class {
        w.set_water_class(t, WaterClass::Invalid);
        return Ok(());
    }

    if has_river && !has_canal {
        w.set_water_class(t, WaterClass::River);
    } else if has_canal || !has_water {
        w.set_water_class(t, WaterClass::Canal);
    } else {
        w.set_water_class(t, WaterClass::Sea);
    }
    Ok(())
}

/// `SetWaterClassDependingOnSurroundings(t, include_invalid_water_class)`, which
/// `AfterLoadGame`'s `SLV_99` conversion still calls in C++. Returns the `SlErrorCorrupt`
/// message it reached, or null.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_set_water_class_depending_on_surroundings(
    s: &Services,
    t: u32,
    include_invalid_water_class: bool,
) -> Corrupt {
    let w = World::new(s);
    match set_water_class_depending_on_surroundings(
        s,
        &w,
        TileIndex::from_base(t),
        include_invalid_water_class,
    ) {
        Ok(()) => std::ptr::null(),
        Err(message) => corrupt(message),
    }
}

/// `SLV_194`: in old savegame versions, the heightlevel was coded in bits 0..3 of the type
/// field. The C++ caller sets `map_height_limit` first.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_move_height_level(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        let _ = m.set_height(t, gb_u8(World::byte(m.kind(t)), 0, 4));
        let mut kind = World::byte(m.kind(t));
        sb_u8(&mut kind, 0, 2, gb_u8(World::byte(m.m6(t)), 0, 2));
        let _ = m.set_kind(t, kind);
        let mut m6 = World::byte(m.m6(t));
        sb_u8(&mut m6, 0, 2, 0);
        let _ = m.set_m6(t, m6);
        if may_have_bridge_above(&w, t) {
            let mut kind = World::byte(m.kind(t));
            sb_u8(&mut kind, 2, 2, gb_u8(World::byte(m.m6(t)), 6, 2));
            let _ = m.set_kind(t, kind);
            let mut m6 = World::byte(m.m6(t));
            sb_u8(&mut m6, 6, 2, 0);
            let _ = m.set_m6(t, m6);
        } else {
            let mut kind = World::byte(m.kind(t));
            sb_u8(&mut kind, 2, 2, 0);
            let _ = m.set_kind(t, kind);
        }
    }
}

/// `ConvertTownOwner` (`SLV_2`, minor 1): in version 2.1 of the savegame, town owner was
/// unified.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_convert_town_owner(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for tile in Map::iterate(m.count()) {
        let kind = w.kind(tile);
        if kind == TileType::MP_ROAD
            && gb_u8(World::byte(m.m5(tile)), 4, 2) == RoadTileType::Crossing.to_underlying()
            && has_bit(World::byte(m.m3(tile)), 7)
        {
            let _ = m.set_m3(tile, Owner::OWNER_TOWN.base());
        }
        // `MP_ROAD` falls through to the `MP_TUNNELBRIDGE` case.
        if (kind == TileType::MP_ROAD || kind == TileType::MP_TUNNELBRIDGE)
            && World::byte(m.m1(tile)) & 0x80 != 0
        {
            w.set_tile_owner(tile, Owner::OWNER_TOWN);
        }
    }
}

/// `SLV_4`, minor 3: in old version there seems to be a problem that water is owned by
/// `OWNER_NONE`, not `OWNER_WATER`.. I can't replicate it for the current (4.3) version, so I
/// just check when versions are older, and then walk through the whole map..
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_owner(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_WATER) && w.owner(t).base() >= MAX_COMPANIES {
            w.set_tile_owner(t, Owner::OWNER_WATER);
        }
    }
}

/// `UpdateVoidTiles` (`SLV_87`): up to revision 1413 the invisible tiles at the southern
/// border have not been `MP_VOID`, even though they should have. This is fixed by this
/// function.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_update_void_tiles(s: &Services) {
    let w = World::new(s);
    let map = w.dimensions;
    let max_y = Map::max_y(w.size_y());
    for x in 0..map.size_x() {
        crate::void_map::make_void(&w, map.tile_xy(x, max_y), freeform_edges(s));
    }
    for y in 0..w.size_y() {
        crate::void_map::make_void(&w, map.tile_xy(map.max_x(), y), freeform_edges(s));
    }
}

/// `SLV_WATER_TILE_TYPE`: prior to `SLV_WATER_TILE_TYPE`, the water tile type was stored
/// differently from the enumeration. This has to be converted before `SLV_72` and `SLV_82`
/// conversions which use `GetWaterTileType`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_tile_type(s: &Services) {
    /// Flag for coast.
    const WBL_COAST_FLAG: u8 = 0;

    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_tile_type(t, TileType::MP_WATER) {
            continue;
        }

        let m5 = World::byte(w.types.m5(t));
        match gb_u8(m5, 4, 4) {
            /* Previously WBL_TYPE_NORMAL, Clear water or coast. */
            0x0 => w.set_water_tile_type(
                t,
                if has_bit(m5, WBL_COAST_FLAG) {
                    WaterTileType::Coast
                } else {
                    WaterTileType::Clear
                },
            ),
            0x1 => w.set_water_tile_type(t, WaterTileType::Lock), /* Previously WBL_TYPE_LOCK */
            0x8 => w.set_water_tile_type(t, WaterTileType::Depot), /* Previously WBL_TYPE_DEPOT */
            _ => w.set_water_tile_type(t, WaterTileType::Clear),  /* Shouldn't happen... */
        }
    }
}

/// `SLV_72`: locks in very old savegames had `OWNER_WATER` as owner, and the station types
/// move into `m6`. Returns 0 at a station graphic no range covers, where the original
/// restores the signal handlers and fails the load, and 1 otherwise.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "SetStationGfx narrows each int gfx expression to the uint8_t StationGfx"
)]
#[allow(
    clippy::cast_sign_loss,
    reason = "SetStationGfx narrows each int gfx expression to the uint8_t StationGfx"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_types(s: &Services) -> u8 {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_WATER => {
                if w.get_water_tile_type(t) == WaterTileType::Lock
                    && w.owner(t) == Owner::OWNER_WATER
                {
                    w.set_tile_owner(t, Owner::OWNER_NONE);
                }
            }

            TileType::MP_STATION => {
                if has_bit(World::byte(m.m6(t)), 3) {
                    let mut m6 = World::byte(m.m6(t));
                    set_bit8(&mut m6, 2);
                    let _ = m.set_m6(t, m6);
                }
                let gfx = i32::from(w.get_station_gfx(t).base());
                let set = |value: i32| w.set_station_gfx(t, StationGfx::from_base(value as u8));
                let st = if (0..8).contains(&gfx) {
                    // Rail station: `gfx - 0`.
                    set(gfx);
                    StationType::Rail
                } else if (8..67).contains(&gfx) {
                    // Airport
                    set(gfx - 8);
                    StationType::Airport
                } else if (67..71).contains(&gfx) {
                    // Truck
                    set(gfx - 67);
                    StationType::Truck
                } else if (71..75).contains(&gfx) {
                    // Bus
                    set(gfx - 71);
                    StationType::Bus
                } else if gfx == 75 {
                    // Oil rig
                    set(gfx - 75);
                    StationType::Oilrig
                } else if (76..82).contains(&gfx) {
                    // Dock
                    set(gfx - 76);
                    StationType::Dock
                } else if gfx == 82 {
                    // Buoy
                    set(gfx - 82);
                    StationType::Buoy
                } else if (83..168).contains(&gfx) {
                    // Extended airport
                    set(gfx - 83 + 67 - 8);
                    StationType::Airport
                } else if (168..170).contains(&gfx) {
                    // Drive through truck
                    set(gfx - 168 + i32::from(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET));
                    StationType::Truck
                } else if (170..172).contains(&gfx) {
                    // Drive through bus
                    set(gfx - 170 + i32::from(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET));
                    StationType::Bus
                } else {
                    /* Restore the signals */
                    return 0;
                };
                let mut m6 = World::byte(m.m6(t));
                sb_u8(&mut m6, 3, 3, st.to_underlying());
                let _ = m.set_m6(t, m6);
            }

            _ => {}
        }
    }
    1
}

/// `SLV_INCREASE_STATION_TYPE_FIELD_SIZE`: expansion of station type field in `m6`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_type_field_size(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_STATION) {
            let mut m6 = World::byte(m.m6(t));
            clr_bit8(&mut m6, 6);
            let _ = m.set_m6(t, m6);
        }
    }
}

/// `SLV_48`: swap the rail ground and signal type bits, and road `m3` and `m4`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "SB<uint8_t> stores GB(t.m2(), 0, 4) into m4"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_ground_bits(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_RAILWAY => {
                if w.is_plain_rail(t) {
                    /* Swap ground type and signal type for plain rail tiles, so the
                     * ground type uses the same bits as for depots and waypoints. */
                    let tmp = gb_u8(World::byte(m.m4(t)), 0, 4);
                    let mut m4 = World::byte(m.m4(t));
                    sb_u8(&mut m4, 0, 4, (World::word(m.m2(t)) & 0xF) as u8);
                    let _ = m.set_m4(t, m4);
                    let mut m2 = World::word(m.m2(t));
                    sb_u16(&mut m2, 0, 4, u16::from(tmp));
                    let _ = m.set_m2(t, m2);
                } else if has_bit(World::byte(m.m5(t)), 2) {
                    /* Split waypoint and depot rail type and remove the subtype. */
                    let mut m5 = World::byte(m.m5(t));
                    clr_bit8(&mut m5, 2);
                    let _ = m.set_m5(t, m5);
                    let mut m5 = World::byte(m.m5(t));
                    clr_bit8(&mut m5, 6);
                    let _ = m.set_m5(t, m5);
                }
            }

            TileType::MP_ROAD => {
                /* Swap m3 and m4, so the track type for rail crossings is the
                 * same as for normal rail. */
                let m3 = World::byte(m.m3(t));
                let m4 = World::byte(m.m4(t));
                let _ = m.set_m3(t, m4);
                let _ = m.set_m4(t, m3);
            }

            _ => {}
        }
    }
}

/// `SLV_61`: added the `RoadType`. `old_bridge` is `IsSavegameVersionBefore(SLV_42)`.
/// Returns `Invalid road tile type` where the original raised it, or null.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_type_bits(s: &Services, old_bridge: bool) -> Corrupt {
    let w = World::new(s);
    let m = &w.types;
    let set_pre_nrt_road = |t: TileIndex| {
        let mut m7 = World::byte(m.m7(t));
        sb_u8(&mut m7, 6, 2, 1); // Set pre-NRT road type bits for conversion later.
        let _ = m.set_m7(t, m7);
    };
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_ROAD => {
                let mut m5 = World::byte(m.m5(t));
                let stage = gb_u8(m5, 4, 2);
                sb_u8(&mut m5, 6, 2, stage);
                let _ = m.set_m5(t, m5);
                match w.get_road_tile_type(t) {
                    RoadTileType::Normal => {
                        let mut m4 = World::byte(m.m4(t));
                        sb_u8(&mut m4, 0, 4, gb_u8(World::byte(m.m5(t)), 0, 4));
                        let _ = m.set_m4(t, m4);
                        let mut m4 = World::byte(m.m4(t));
                        sb_u8(&mut m4, 4, 4, 0);
                        let _ = m.set_m4(t, m4);
                        let mut m6 = World::byte(m.m6(t));
                        sb_u8(&mut m6, 2, 4, 0);
                        let _ = m.set_m6(t, m6);
                    }
                    RoadTileType::Crossing => {
                        let mut m4 = World::byte(m.m4(t));
                        sb_u8(&mut m4, 5, 2, gb_u8(World::byte(m.m5(t)), 2, 2));
                        let _ = m.set_m4(t, m4);
                    }
                    RoadTileType::Depot => {}
                    _ => return corrupt(c"Invalid road tile type"),
                }
                set_pre_nrt_road(t);
            }

            TileType::MP_STATION => {
                if w.asserted(move |m| crate::station_map::is_station_road_stop(m, t)) {
                    set_pre_nrt_road(t);
                }
            }

            TileType::MP_TUNNELBRIDGE => {
                /* Middle part of "old" bridges */
                if old_bridge && w.is_bridge(t) && has_bit(World::byte(m.m5(t)), 6) {
                    continue;
                }
                let transport = if old_bridge && w.is_bridge(t) {
                    TransportType::from_underlying(gb_u8(World::byte(m.m5(t)), 1, 2))
                } else {
                    w.get_tunnel_bridge_transport_type(t)
                };
                if transport == TransportType::TRANSPORT_ROAD {
                    set_pre_nrt_road(t);
                }
            }

            _ => {}
        }
    }
    std::ptr::null()
}

/// `SLV_EXTEND_RAILTYPES`: railtype moved from `m3` to `m8`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_type_to_m8(s: &Services) {
    let w = World::new(s);
    let old_rail_type = |t: TileIndex| {
        crate::rail_type::RailType::from_underlying(gb_u8(World::byte(w.types.m3(t)), 0, 4))
    };
    for t in Map::iterate(w.types.count()) {
        match w.kind(t) {
            TileType::MP_RAILWAY => w.set_rail_type(t, old_rail_type(t)),

            TileType::MP_ROAD => {
                if w.is_level_crossing(t) {
                    w.set_rail_type(t, old_rail_type(t));
                }
            }

            TileType::MP_STATION => {
                if w.has_station_rail(t) {
                    w.set_rail_type(t, old_rail_type(t));
                }
            }

            TileType::MP_TUNNELBRIDGE
                if w.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL =>
            {
                w.set_rail_type(t, old_rail_type(t));
            }

            _ => {}
        }
    }
}

/// `SLV_ROAD_TYPES`: add road subtypes.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_subtypes(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        let has_road = match w.kind(t) {
            TileType::MP_ROAD => true,
            TileType::MP_STATION => w.asserted(move |m| crate::station_map::is_any_road_stop(m, t)),
            TileType::MP_TUNNELBRIDGE => {
                w.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_ROAD
            }
            _ => false,
        };

        if has_road {
            let road_rt = if has_bit(World::byte(m.m7(t)), 6) {
                RoadType::ROADTYPE_ROAD
            } else {
                RoadType::INVALID_ROADTYPE
            };
            let tram_rt = if has_bit(World::byte(m.m7(t)), 7) {
                RoadType::ROADTYPE_TRAM
            } else {
                RoadType::INVALID_ROADTYPE
            };

            native_assert!(w.assertions() => road_rt != RoadType::INVALID_ROADTYPE || tram_rt != RoadType::INVALID_ROADTYPE);
            w.set_road_types(t, road_rt, tram_rt);
            let mut m7 = World::byte(m.m7(t));
            sb_u8(&mut m7, 6, 2, 0); // Clear pre-NRT road type bits.
            let _ = m.set_m7(t, m7);
        }
    }
}

/// `SLV_21` from `SLV_15`: from version 15, we moved a semaphore bit from bit 2 to bit 3 in
/// `m4`, making room for PBS. Now in version 21 move it back :P.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_semaphore_bit(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_RAILWAY => {
                if w.has_signals(t) {
                    /* Original signal type/variant was stored in m4 but since saveload
                     * version 48 they are in m2. The bits has been already moved to m2
                     * (see the code somewhere above) so don't use m4, use m2 instead. */

                    /* convert PBS signals to combo-signals */
                    if has_bit(World::word(m.m2(t)), 2) {
                        let mut m2 = World::word(m.m2(t));
                        sb_u16(
                            &mut m2,
                            0,
                            2,
                            u16::from(SignalType::SIGTYPE_COMBO.to_underlying()),
                        );
                        let _ = m.set_m2(t, m2);
                    }

                    /* move the signal variant back */
                    let variant = if has_bit(World::word(m.m2(t)), 3) {
                        SignalVariant::SIG_SEMAPHORE
                    } else {
                        SignalVariant::SIG_ELECTRIC
                    };
                    let mut m2 = World::word(m.m2(t));
                    sb_u16(&mut m2, 2, 1, u16::from(variant.to_underlying()));
                    let _ = m.set_m2(t, m2);
                    let m2 = World::word(m.m2(t)) & !(1 << 3);
                    let _ = m.set_m2(t, m2);
                }

                /* Clear PBS reservation on track */
                if w.is_rail_depot_tile(t) {
                    let mut m3 = World::byte(m.m3(t));
                    clr_bit8(&mut m3, 6);
                    let _ = m.set_m3(t, m3);
                } else {
                    let mut m4 = World::byte(m.m4(t));
                    sb_u8(&mut m4, 4, 4, 0);
                    let _ = m.set_m4(t, m4);
                }
            }

            TileType::MP_STATION => {
                // Clear PBS reservation on station
                let mut m3 = World::byte(m.m3(t));
                clr_bit8(&mut m3, 6);
                let _ = m.set_m3(t, m3);
            }

            _ => {}
        }
    }
}

/// `SLV_53`: from version 53, the map array was changed for house tiles to allow space for
/// newhouses grf features. A new byte, `m7`, was also added.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_construction_bits(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if !w.is_tile_type(t, TileType::MP_HOUSE) {
            continue;
        }
        // The original tests the stage `!= TOWN_HOUSE_COMPLETED` first.
        if gb_u8(World::byte(m.m3(t)), 6, 2) == crate::house::TOWN_HOUSE_COMPLETED {
            /* The "lift has destination" bit has been moved from
             * m5[7] to m7[0]. */
            let mut m7 = World::byte(m.m7(t));
            assign_bit8(&mut m7, 0, has_bit(World::byte(m.m5(t)), 7));
            let _ = m.set_m7(t, m7);
            let mut m5 = World::byte(m.m5(t));
            clr_bit8(&mut m5, 7);
            let _ = m.set_m5(t, m5);

            /* The "lift is moving" bit has been removed, as it does
             * the same job as the "lift has destination" bit. */
            let mut m1 = World::byte(m.m1(t));
            clr_bit8(&mut m1, 7);
            let _ = m.set_m1(t, m1);

            /* The position of the lift goes from m1[7..0] to m6[7..2],
             * making m1 totally free, now. The lift position does not
             * have to be a full byte since the maximum value is 36. */
            w.set_lift_position(t, gb_u8(World::byte(m.m1(t)), 0, 6));

            let _ = m.set_m1(t, 0);
            let _ = m.set_m3(t, 0);
            w.set_house_completed(t, true);
        } else {
            /* Move the construction stage from m3[7..6] to m5[5..4].
             * The construction counter does not have to move. */
            let mut m5 = World::byte(m.m5(t));
            sb_u8(&mut m5, 3, 2, gb_u8(World::byte(m.m3(t)), 6, 2));
            let _ = m.set_m5(t, m5);
            let mut m3 = World::byte(m.m3(t));
            sb_u8(&mut m3, 6, 2, 0);
            let _ = m.set_m3(t, m3);

            /* The "house is completed" bit is now in m6[2]. */
            w.set_house_completed(t, false);
        }
    }
}

/// `SLV_INCREASE_HOUSE_LIMIT`: house type is moved from `m4` + `m3[6]` to `m8`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_type_to_m8(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_HOUSE) {
            /* House type is moved from m4 + m3[6] to m8. */
            w.set_house_type(
                t,
                u16::from(World::byte(m.m4(t)))
                    | (u16::from(gb_u8(World::byte(m.m3(t)), 6, 1)) << 8),
            );
            let _ = m.set_m4(t, 0);
            let mut m3 = World::byte(m.m3(t));
            clr_bit8(&mut m3, 6);
            let _ = m.set_m3(t, m3);
        }
    }
}

/// `SLV_PROTECT_PLACED_HOUSES`: we now store house protection status in the map. Set this
/// based on the house spec flags, read through the town table's house table.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_protection(
    s: &Services,
    towns: &crate::town::Leaves,
) {
    // SAFETY: The town table names its process-lifetime house table.
    let houses = unsafe { &*towns.houses };
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_HOUSE) {
            /* We now store house protection status in the map. Set this based on the house spec flags. */
            let hs = HouseSpec::get(s, w.get_house_type(t));
            w.set_house_protected(
                t,
                HouseExtraFlags::from_base((houses.extra_flags)(hs))
                    .test(HouseExtraFlag::BuildingIsProtected),
            );
        }
    }
}

/// `SLV_43`: the industry animation states move from `m1` to `m3`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_animation_state(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if !w.is_tile_type(t, TileType::MP_INDUSTRY) {
            continue;
        }
        match crate::industry_map::get_industry_gfx(s, t) {
            IndustryGfx::GFX_POWERPLANT_SPARKS => {
                let _ = m.set_m3(t, gb_u8(World::byte(m.m1(t)), 2, 5));
            }

            IndustryGfx::GFX_OILWELL_ANIMATED_1
            | IndustryGfx::GFX_OILWELL_ANIMATED_2
            | IndustryGfx::GFX_OILWELL_ANIMATED_3 => {
                let _ = m.set_m3(t, gb_u8(World::byte(m.m1(t)), 0, 2));
            }

            IndustryGfx::GFX_COAL_MINE_TOWER_ANIMATED
            | IndustryGfx::GFX_COPPER_MINE_TOWER_ANIMATED
            | IndustryGfx::GFX_GOLD_MINE_TOWER_ANIMATED => {
                let _ = m.set_m3(t, World::byte(m.m1(t)));
            }

            _ => {} // No animation states to change
        }
    }
}

/// `SLV_64`: since now we allow different signal types and variants on a single tile. Move
/// signal states to `m4` to make room and clone the signal type/variant.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_signal_states(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_RAILWAY) && w.has_signals(t) {
            /* move signal states */
            w.set_signal_states(t, gb(u32::from(World::word(m.m2(t))), 4, 4));
            let mut m2 = World::word(m.m2(t));
            sb_u16(&mut m2, 4, 4, 0);
            let _ = m.set_m2(t, m2);
            /* clone signal type and variant */
            let mut m2 = World::word(m.m2(t));
            let kind = m2 & 7;
            sb_u16(&mut m2, 4, 3, kind);
            let _ = m.set_m2(t, m2);
        }
    }
}

/// `SLV_82`: old style canals (above sealevel (0), WATER owner) are no longer supported.
/// Replace the owner for those by `OWNER_NONE`.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_canal_owner(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_WATER)
            && w.get_water_tile_type(t) == WaterTileType::Clear
            && w.owner(t) == Owner::OWNER_WATER
            && crate::tile_map::tile_height_in(&w, t) != 0
        {
            w.set_tile_owner(t, Owner::OWNER_NONE);
        }
    }
}

/// `SLV_83`: add the 'previous' owner to the ship depots so we can reset it with the correct
/// values when it gets destroyed. This prevents that someone can remove canals owned by
/// somebody else and it prevents making floods using the removal of ship depots.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_ship_depot_owner(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_ship_depot_tile(t) {
            let owner = if crate::tile_map::tile_height_in(&w, t) == 0 {
                Owner::OWNER_WATER
            } else {
                Owner::OWNER_NONE
            };
            let _ = w.types.set_m4(t, owner.base());
        }
    }
}

/// `SLV_81`: grassy/rough land trees used to have zero density, now they have full density.
/// Therefore, make all grassy/rough land trees have a density of 3.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_tree_density(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.kind(t) == TileType::MP_TREES {
            let ground_type = gb(u32::from(World::word(m.m2(t))), 4, 2);
            if ground_type != u32::from(TreeGround::TREE_GROUND_SNOW_DESERT.to_underlying()) {
                let mut m2 = World::word(m.m2(t));
                sb_u16(&mut m2, 6, 2, 3);
                let _ = m.set_m2(t, m2);
            }
        }
    }
}

/// `SLV_146`: the water class was moved/unified.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_class(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    let move_water_class = |t: TileIndex| {
        w.set_water_class(
            t,
            WaterClass::from_underlying(gb_u8(World::byte(m.m3(t)), 0, 2)),
        );
        let mut m3 = World::byte(m.m3(t));
        sb_u8(&mut m3, 0, 2, 0);
        let _ = m.set_m3(t, m3);
    };
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_STATION => match w.get_station_type(t) {
                StationType::Oilrig | StationType::Dock | StationType::Buoy => move_water_class(t),
                _ => w.set_water_class(t, WaterClass::Invalid),
            },

            TileType::MP_WATER => move_water_class(t),

            TileType::MP_OBJECT => w.set_water_class(t, WaterClass::Invalid),

            _ => {} /* No water class. */
        }
    }
}

/// `SLV_86`: move the river flag and update canals to use the water class, then give locks,
/// docks and buoys a water class from their neighbours. Returns the `SlErrorCorrupt` message
/// a lock, dock or buoy reached, or null.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "MakeCanal takes Random() as uint8_t random_bits"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_canal_water_class(s: &Services) -> Corrupt {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        /* Move river flag and update canals to use water class */
        if w.is_tile_type(t, TileType::MP_WATER) && w.get_water_class(t) != WaterClass::River {
            if w.is_water(t) {
                let o = w.owner(t);
                if o == Owner::OWNER_WATER {
                    w.make_sea(t, freeform_edges(s));
                } else {
                    let random_bits = s.random() as u8;
                    w.make_canal(t, o, random_bits, freeform_edges(s));
                }
            } else if w.is_ship_depot(t) {
                let o = Owner::from_base(World::byte(w.types.m4(t))); // Original water owner
                w.set_water_class(
                    t,
                    if o == Owner::OWNER_WATER {
                        WaterClass::Sea
                    } else {
                        WaterClass::Canal
                    },
                );
            }
        }
    }

    /* Update locks, depots, docks and buoys to have a water class based
     * on its neighbouring tiles. Done after river and canal updates to
     * ensure neighbours are correct. */
    for t in Map::iterate(w.types.count()) {
        if !w.tile_flat(t) {
            continue;
        }

        if w.is_tile_type(t, TileType::MP_WATER)
            && w.is_lock(t)
            && let Err(message) = set_water_class_depending_on_surroundings(s, &w, t, false)
        {
            return corrupt(message);
        }
        if w.is_tile_type(t, TileType::MP_STATION)
            && (w.is_dock(t) || w.is_buoy(t))
            && let Err(message) = set_water_class_depending_on_surroundings(s, &w, t, false)
        {
            return corrupt(message);
        }
    }
    std::ptr::null()
}

/// `SLV_91`: increase `HouseAnimationFrame` from 5 to 7 bits.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_animation_frame(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_HOUSE) && w.get_house_type(t) >= NEW_HOUSE_OFFSET {
            let mut m6 = World::byte(m.m6(t));
            let frame = gb_u8(m6, 3, 5);
            sb_u8(&mut m6, 2, 6, frame);
            let _ = m.set_m6(t, m6);
            let mut m3 = World::byte(m.m3(t));
            sb_u8(&mut m3, 5, 1, 0);
            let _ = m.set_m3(t, m3);
        }
    }
}

/// `SLV_100`: move the signal variant back up one bit for PBS. We don't convert the old PBS
/// format here, as an old layout wouldn't work properly anyway. To be safe, we clear any
/// possible PBS reservations as well.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_pbs_signal_variant(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_RAILWAY => {
                if w.has_signals(t) {
                    /* move the signal variant */
                    let variant = |bit: u8| {
                        if has_bit(World::word(m.m2(t)), bit) {
                            SignalVariant::SIG_SEMAPHORE
                        } else {
                            SignalVariant::SIG_ELECTRIC
                        }
                    };
                    w.set_signal_variant(t, Track::TRACK_UPPER, variant(2));
                    w.set_signal_variant(t, Track::TRACK_LOWER, variant(6));
                    let m2 = World::word(m.m2(t)) & !(1 << 2);
                    let _ = m.set_m2(t, m2);
                    let m2 = World::word(m.m2(t)) & !(1 << 6);
                    let _ = m.set_m2(t, m2);
                }

                /* Clear PBS reservation on track */
                if w.is_rail_depot(t) {
                    w.set_depot_reservation(t, false);
                } else {
                    w.set_track_reservation(t, TrackBits::TRACK_BIT_NONE);
                }
            }

            TileType::MP_ROAD => {
                // Clear PBS reservation on crossing
                if w.is_level_crossing(t) {
                    w.set_crossing_reservation(t, false);
                }
            }

            TileType::MP_STATION => {
                // Clear PBS reservation on station
                if w.has_station_rail(t) {
                    w.set_rail_station_reservation(t, false);
                }
            }

            // Clear PBS reservation on tunnels/bridges
            TileType::MP_TUNNELBRIDGE
                if w.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL =>
            {
                w.set_tunnel_bridge_reservation(t, false);
            }

            _ => {}
        }
    }
}

/// `SLV_112`: move size and part identification of HQ out of the `m5` attribute, on new
/// locations.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "t.m5() = OBJECT_HQ stores the ObjectType in the uint8_t m5"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_hq_bits(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        /* Check for HQ bit being set, instead of using map accessor,
         * since we've already changed it code-wise */
        if w.is_tile_type(t, TileType::MP_OBJECT) && has_bit(World::byte(m.m5(t)), 7) {
            /* Move size and part identification of HQ out of the m5 attribute,
             * on new locations */
            let _ = m.set_m3(t, gb_u8(World::byte(m.m5(t)), 0, 5));
            let _ = m.set_m5(t, ObjectType::OBJECT_HQ.base() as u8);
        }
    }
}

/// `SLV_144`: reordering/generalisation of the object bits.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_object_bits(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if !w.is_tile_type(t, TileType::MP_OBJECT) {
            continue;
        }

        /* Reordering/generalisation of the object bits. */
        let r#type = ObjectType::from_base(u16::from(World::byte(m.m5(t))));
        let hq = r#type == ObjectType::OBJECT_HQ;
        let mut m6 = World::byte(m.m6(t));
        sb_u8(
            &mut m6,
            2,
            4,
            if hq {
                gb_u8(World::byte(m.m3(t)), 2, 3)
            } else {
                0
            },
        );
        let _ = m.set_m6(t, m6);
        let m3 = World::byte(m.m3(t));
        let _ = m.set_m3(
            t,
            if hq {
                gb_u8(m3, 1, 1) | (gb_u8(m3, 0, 1) << 4)
            } else {
                0
            },
        );

        /* Make sure those bits are clear as well! */
        let _ = m.set_m4(t, 0);
        let _ = m.set_m7(t, 0);
    }
}

/// `SLV_NONFLOODING_WATER_TILES`: water tiles start flooding.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_non_flooding_water(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_tile_type(t, TileType::MP_WATER) {
            continue;
        }
        w.set_non_flooding_water_tile(t, false);
    }
}

/// `SLV_135`: the bits for the tree ground and tree density have been swapped (`m2` bits
/// 7..6 and 5..4), and `CLEAR_SNOW` becomes `CLEAR_GRASS` with `IsSnowTile()` set.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "t.m2() = ground << 6 | density << 4 stores the uint into the uint16_t m2"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_snow_and_tree_bits(s: &Services) {
    use crate::clear_map::{
        ClearGround, get_clear_density, get_clear_ground, set_clear_ground_density,
    };
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_CLEAR) {
            let mut m3 = World::byte(m.m3(t));
            if w.asserted(move |m| get_clear_ground(m, t)) == ClearGround::CLEAR_SNOW {
                // CLEAR_SNOW becomes CLEAR_GRASS with IsSnowTile() set.
                let density = u32::from(w.asserted(move |m| get_clear_density(m, t)));
                w.asserted(move |m| {
                    set_clear_ground_density(m, t, ClearGround::CLEAR_GRASS, density)
                });
                m3 = World::byte(m.m3(t));
                set_bit8(&mut m3, 4);
            } else {
                clr_bit8(&mut m3, 4);
            }
            let _ = m.set_m3(t, m3);
        }
        if w.is_tile_type(t, TileType::MP_TREES) {
            let m2 = u32::from(World::word(m.m2(t)));
            let density = gb(m2, 6, 2);
            let ground = gb(m2, 4, 2);
            let _ = m.set_m2(t, (ground << 6 | density << 4) as u16);
        }
    }
}

/// `SLV_137`: airport tile animation uses animation frame instead of other graphics id.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "SetStationGfx and SetAnimationFrame narrow the int differences to uint8_t"
)]
#[allow(
    clippy::cast_sign_loss,
    reason = "SetStationGfx and SetAnimationFrame narrow the int differences to uint8_t"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_airport_animation_frame(s: &Services) {
    /// One run of old airport graphics that became an animated tile.
    struct AirportTileConversion {
        old_start: u8,
        num_frames: u8,
    }
    const ATCS: [AirportTileConversion; 9] = [
        AirportTileConversion {
            old_start: 31,
            num_frames: 12,
        }, // APT_RADAR_GRASS_FENCE_SW
        AirportTileConversion {
            old_start: 50,
            num_frames: 4,
        }, // APT_GRASS_FENCE_NE_FLAG
        AirportTileConversion {
            old_start: 62,
            num_frames: 2,
        }, // 1 unused tile
        AirportTileConversion {
            old_start: 66,
            num_frames: 12,
        }, // APT_RADAR_FENCE_SW
        AirportTileConversion {
            old_start: 78,
            num_frames: 12,
        }, // APT_RADAR_FENCE_NE
        AirportTileConversion {
            old_start: 101,
            num_frames: 10,
        }, // 9 unused tiles
        AirportTileConversion {
            old_start: 111,
            num_frames: 8,
        }, // 7 unused tiles
        AirportTileConversion {
            old_start: 119,
            num_frames: 15,
        }, // 14 unused tiles (radar)
        AirportTileConversion {
            old_start: 140,
            num_frames: 4,
        }, // APT_GRASS_FENCE_NE_FLAG_2
    ];
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_airport_tile(t) {
            continue;
        }
        let old_gfx = i32::from(w.get_station_gfx(t).base());
        let mut offset: u8 = 0;
        for atc in &ATCS {
            if old_gfx < i32::from(atc.old_start) {
                w.set_station_gfx(
                    t,
                    StationGfx::from_base((old_gfx - i32::from(offset)) as u8),
                );
                break;
            }
            if old_gfx < i32::from(atc.old_start) + i32::from(atc.num_frames) {
                w.set_animation_frame(t, (old_gfx - i32::from(atc.old_start)) as u8);
                w.set_station_gfx(
                    t,
                    StationGfx::from_base((i32::from(atc.old_start) - i32::from(offset)) as u8),
                );
                break;
            }
            offset = offset.wrapping_add(atc.num_frames.wrapping_sub(1));
        }
    }
}

/// `SLV_147`: move the animation frame to the same location (`m7`) for all objects.
#[allow(unsafe_code, reason = "a C ABI export")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "SB stores std::min(per_proc, 63U) into the uint8_t m6"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_animation_frame_to_m7(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_HOUSE => {
                if w.get_house_type(t) >= NEW_HOUSE_OFFSET {
                    let per_proc = u32::from(World::byte(m.m7(t)));
                    let _ = m.set_m7(
                        t,
                        gb_u8(World::byte(m.m6(t)), 2, 6)
                            | (gb_u8(World::byte(m.m3(t)), 5, 1) << 6),
                    );
                    let mut m3 = World::byte(m.m3(t));
                    sb_u8(&mut m3, 5, 1, 0);
                    let _ = m.set_m3(t, m3);
                    let mut m6 = World::byte(m.m6(t));
                    sb_u8(&mut m6, 2, 6, per_proc.min(63) as u8);
                    let _ = m.set_m6(t, m6);
                }
            }

            TileType::MP_INDUSTRY => {
                let rand = World::byte(m.m7(t));
                let _ = m.set_m7(t, World::byte(m.m3(t)));
                let _ = m.set_m3(t, rand);
            }

            TileType::MP_OBJECT => {
                let _ = m.set_m7(t, World::byte(m.m3(t)));
                let _ = m.set_m3(t, 0);
            }

            _ => {} /* For stations/airports it's already at m7 */
        }
    }
}

/// `SLV_164` from `SLV_32`: we store 4 fences in the field tiles instead of only SE and SW.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_field_fences(s: &Services) {
    use crate::clear_map::{ClearGround, is_clear_ground};
    let w = World::new(s);
    let m = &w.types;
    let map = w.dimensions;
    let is_field = |t: TileIndex| {
        w.is_tile_type(t, TileType::MP_CLEAR)
            && w.asserted(move |m| is_clear_ground(m, t, ClearGround::CLEAR_FIELDS))
    };
    for t in Map::iterate(m.count()) {
        if !w.is_tile_type(t, TileType::MP_CLEAR) && !w.is_tile_type(t, TileType::MP_TREES) {
            continue;
        }
        if is_field(t) {
            continue;
        }
        let mut fence = u32::from(gb_u8(World::byte(m.m4(t)), 5, 3));
        if fence != 0 && is_field(map.tile_add_xy(t, 1, 0)) {
            w.set_fence(map.tile_add_xy(t, 1, 0), DiagDirection::DIAGDIR_NE, fence);
        }
        fence = u32::from(gb_u8(World::byte(m.m4(t)), 2, 3));
        if fence != 0 && is_field(map.tile_add_xy(t, 0, 1)) {
            w.set_fence(map.tile_add_xy(t, 0, 1), DiagDirection::DIAGDIR_NW, fence);
        }
        let mut m4 = World::byte(m.m4(t));
        sb_u8(&mut m4, 2, 3, 0);
        let _ = m.set_m4(t, m4);
        let mut m4 = World::byte(m.m4(t));
        sb_u8(&mut m4, 5, 3, 0);
        let _ = m.set_m4(t, m4);
    }
}

/// `SLV_172`: the road owner of standard road stops was not properly accounted for.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_stop_owner(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_bay_road_stop_tile(t) {
            continue;
        }
        let o = w.owner(t);
        w.set_road_owner(t, RoadTramType::RTT_ROAD, o);
        w.set_road_owner(t, RoadTramType::RTT_TRAM, o);
    }
}

/// `SLV_TREES_WATER_CLASS`: update water class for trees.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_tree_water_class(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_TREES) {
            let shore = w.asserted(move |m| crate::tree_map::get_tree_ground(m, t))
                == TreeGround::TREE_GROUND_SHORE;
            w.set_water_class(
                t,
                if shore {
                    WaterClass::Sea
                } else {
                    WaterClass::Invalid
                },
            );
        }
    }
}
