/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The map, station, town, subsidy, industry, object, cargo payment, engine, group, order, (in
//! [`companies`]) company and (in [`vehicles`]) vehicle conversions of `AfterLoadGame`
//! (`saveload/afterload.cpp`): code updating the map array, the objects, the cargo payments,
//! the engine pool, the groups, the industries and the orders of an old savegame after it is loaded.
//!
//! `AfterLoadGame` keeps each conversion's savegame version gate and calls one export here
//! per conversion, in its own order, so the conversions of other records still run between
//! them. The engine conversions walk the engine pool, the group conversions the group and
//! company pools and the order conversions the order pools the orders table names; the others follow this contract: each export runs over the
//! loaded map through one `map_func::World`: a load
//! allocates the map before `AfterLoadGame` and nothing these bodies call allocates it again
//! or yields the game-state mutex. The only calls out of a map conversion are `Random`,
//! `MarkTileDirtyByTile`, `GetIndustryGfx` and the house spec reads; the object conversions
//! also look up towns and companies, clear squares and allocate from the object pool
//! (`object_base.rs`), and the payment ones read and write the vehicles and allocate from the
//! payment pool (`cargo_payment.rs`). `SetTileType`'s
//! assertion, reached through `MakeVoid` and `MakeWater`, reads
//! `construction.freeform_edges` at the call.
//!
//! Several conversions read raw map bits because the accessor already has the new meaning;
//! the original's comments at those reads say so. A conversion that reached
//! `SlErrorCorrupt` in the original returns its message at the point of the throw, null on
//! success, and the C++ caller raises it: the tiles converted before it stay converted.
//!
//! The town conversions walk the town pool (`town/record.rs`), and the subsidy one the subsidy
//! pool (`subsidy_base.rs`), each under its contract.
//! The industry conversions walk the industry pool (`industry/record.rs`) under its contract.
//! The station ones read and write the station records in place (`base_station_base.rs`); the oil
//! rig, docking tile and acceptance ones run the station commands' bodies.
//! Planting fields draws random numbers and clears tiles, so no reference to an industry spans it.

pub(crate) mod companies;
pub(crate) mod vehicles;

use std::ffi::{CStr, c_char};

use crate::airport::AirportTypes;
use crate::base_consist::VehicleFlag;
use crate::base_station_base::{self, BaseStation, Station, StationRectMode, Waypoint};
use crate::bitmath_func::{
    assign_bit8, clr_bit8, clr_bit16, gb, gb_u8, gb_u16, has_bit, sb_u8, sb_u16, set_bit8,
};
use crate::cargo_payment::{CARGO_PAYMENT_POOL, CargoPayment};
use crate::cargo_registry::find_first_cargo_with_town_acceptance_effect;
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::{TownAcceptanceEffect, cargo_spec_get};
use crate::clear_map::{ClearGround, ClearTile};
use crate::company::CompanyRef;
use crate::company_base::CompanyPoolSource;
use crate::company_manager_face::{
    find_company_manager_face_label, randomise_company_manager_face, set_company_manager_face_style,
};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES, Owner};
use crate::debug::debug;
use crate::depot_base::iterate_depots;
use crate::direction_type::{DiagDirection, Direction};
use crate::engine_capabilities::{Services as Capabilities, iterate};
use crate::engine_type::{EngineFlag, EngineFlags};
use crate::group::{GroupFlag, GroupFlags, GroupRef};
use crate::house::{HouseExtraFlag, HouseSpec, NEW_HOUSE_OFFSET};
use crate::industry::{self, INDUSTRY_POOL};
use crate::industry_map::get_industry_gfx;
use crate::industry_type::{IndustryGfx, IndustryType};
use crate::industrytype::{IndustryBehaviour, NativeVec, behaviour, get_industry_spec};
use crate::landscape_type::LandscapeType;
use crate::map_func::{Map, World};
use crate::math::clamp_to_u8;
use crate::newgrf_station::commands;
use crate::newgrf_storage::PersistentStorageRef;
use crate::object_base::{OBJECT_POOL, Object, ObjectRef};
use crate::object_type::{ObjectID, ObjectType};
use crate::order_type::{OrderStopLocation, OrderType};
use crate::orders::{Leaves, iterate_lists, iterate_order_backups};
use crate::override_manager::{airport_mngr, industry_mngr};
use crate::pool::RecordPool;
use crate::rail_map::RailGroundType;
use crate::raw_field::{read_field, write_field};
use crate::road_map::RoadTileType;
use crate::road_type::{RoadTramType, RoadType};
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::saveload::company_sl::convert_from_old_company_manager_face;
use crate::saveload::strings_sl::copy_from_old_name;
use crate::saveload::{SaveLoadVersion, version_before};
use crate::services::{ByteSpan, Services};
use crate::services_assert::native_assert;
use crate::signal_type::{SignalType, SignalVariant};
use crate::signs_base::iterate_signs;
use crate::source_type::{Source, SourceType};
use crate::station::Ctx;
use crate::station_base::{Airport, GoodsEntry, goods_entry, station_airport_get_spec};
use crate::station_cmd::update_station_docking_tiles;
use crate::station_map::{GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET, StationGfx};
use crate::station_service::{
    loading_vehicles_begin, loading_vehicles_erase, loading_vehicles_next,
    loading_vehicles_push_back, loading_vehicles_value, set_goods_status,
    update_station_acceptance,
};
use crate::station_type::{StationFacility, StationID, StationType};
use crate::story_base::{STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL};
use crate::strings_type::{SPECSTR_TOWNNAME_START, StringID};
use crate::subsidy_base::{SUBSIDY_POOL, Subsidy};
use crate::table::strings::STR_SV_STNAME_FALLBACK;
use crate::tile_map::{tile_hash, tile_height_in};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_economy::EconomyTime;
use crate::timer_game_tick::TOWN_GROWTH_TICKS;
use crate::town::policy::update_town_max_pass;
use crate::town::record::{TOWN_POOL, Town};
use crate::town::spatial::calc_closest_town_from_tile;
use crate::town::{
    self, DefaultName, Leaves as TownLeaves, TOWN_GROWTH_DESERT, TOWN_GROWTH_RATE_NONE,
    TOWN_GROWTH_WINTER, TownFlag, town_ticks_to_game_ticks,
};
use crate::town_type::{RATING_INITIAL, TownID, TownLayout};
use crate::track_type::{Track, TrackBits};
use crate::transport_type::TransportType;
use crate::tree_map::TreeGround;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::{VehState, VehStates, vehicles};
use crate::vehicle_type::VehicleType;
use crate::water_map::{WaterClass, WaterTileType};
use crate::waypoint_base::WaypointRef;

/// An `SlErrorCorrupt` message the C++ caller raises; null where the conversion finished.
pub(crate) type Corrupt = *const c_char;

/// The boundary form of a conversion's result.
pub(crate) fn corrupt(result: Result<(), &'static CStr>) -> Corrupt {
    result.map_or_else(CStr::as_ptr, |()| std::ptr::null())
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

/// `SLV_194`: in old savegame versions, the heightlevel was coded in bits 0..3 of the type
/// field. The C++ caller sets `map_height_limit` first.
fn move_height_level(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        let _ = m.set_height(t, gb_u8(World::byte(m.r#type(t)), 0, 4));
        let mut kind = World::byte(m.r#type(t));
        sb_u8(&mut kind, 0, 2, gb_u8(World::byte(m.m6(t)), 0, 2));
        let _ = m.set_kind(t, kind);
        let mut m6 = World::byte(m.m6(t));
        sb_u8(&mut m6, 0, 2, 0);
        let _ = m.set_m6(t, m6);
        if may_have_bridge_above(&w, t) {
            let mut kind = World::byte(m.r#type(t));
            sb_u8(&mut kind, 2, 2, gb_u8(World::byte(m.m6(t)), 6, 2));
            let _ = m.set_kind(t, kind);
            let mut m6 = World::byte(m.m6(t));
            sb_u8(&mut m6, 6, 2, 0);
            let _ = m.set_m6(t, m6);
        } else {
            let mut kind = World::byte(m.r#type(t));
            sb_u8(&mut kind, 2, 2, 0);
            let _ = m.set_kind(t, kind);
        }
    }
}

/// [`move_height_level`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_move_height_level(s: &Services) {
    move_height_level(s);
}

/// `ConvertTownOwner` (`SLV_2`, minor 1): in version 2.1 of the savegame, town owner was
/// unified.
fn convert_town_owner(s: &Services) {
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

/// [`convert_town_owner`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_convert_town_owner(s: &Services) {
    convert_town_owner(s);
}

/// `SLV_4`, minor 3: in old version there seems to be a problem that water is owned by
/// `OWNER_NONE`, not `OWNER_WATER`.. I can't replicate it for the current (4.3) version, so I
/// just check when versions are older, and then walk through the whole map..
fn water_owner(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_WATER) && w.owner(t).base() >= MAX_COMPANIES {
            w.set_tile_owner(t, Owner::OWNER_WATER);
        }
    }
}

/// [`water_owner`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_owner(s: &Services) {
    water_owner(s);
}

/// `UpdateVoidTiles` (`SLV_87`): up to revision 1413 the invisible tiles at the southern
/// border have not been `MP_VOID`, even though they should have. This is fixed by this
/// function.
fn update_void_tiles(s: &Services) {
    let w = World::new(s);
    let map = w.dimensions;
    let max_y = Map::max_y(w.size_y());
    for x in 0..map.size_x() {
        crate::void_map::make_void(&w, map.tile_xy(x, max_y), || s.settings().freeform_edges());
    }
    for y in 0..w.size_y() {
        crate::void_map::make_void(&w, map.tile_xy(map.max_x(), y), || {
            s.settings().freeform_edges()
        });
    }
}

/// [`update_void_tiles`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_update_void_tiles(s: &Services) {
    update_void_tiles(s);
}

/// `SLV_WATER_TILE_TYPE`: prior to `SLV_WATER_TILE_TYPE`, the water tile type was stored
/// differently from the enumeration. This has to be converted before `SLV_72` and `SLV_82`
/// conversions which use `GetWaterTileType`.
fn water_tile_type(s: &Services) {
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

/// [`water_tile_type`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_tile_type(s: &Services) {
    water_tile_type(s);
}

/// `SLV_72`: locks in very old savegames had `OWNER_WATER` as owner, and the station types
/// move into `m6`. Returns 0 at a station graphic no range covers, where the original
/// restores the signal handlers and fails the load, and 1 otherwise.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SetStationGfx narrows each int gfx expression to the uint8_t StationGfx"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "SetStationGfx narrows each int gfx expression to the uint8_t StationGfx"
)]
fn station_types(s: &Services) -> bool {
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
                    return false;
                };
                let mut m6 = World::byte(m.m6(t));
                sb_u8(&mut m6, 3, 3, st.to_underlying());
                let _ = m.set_m6(t, m6);
            }

            _ => {}
        }
    }
    true
}

/// [`station_types`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_types(s: &Services) -> u8 {
    u8::from(station_types(s))
}

/// `SLV_INCREASE_STATION_TYPE_FIELD_SIZE`: expansion of station type field in `m6`.
fn station_type_field_size(s: &Services) {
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

/// [`station_type_field_size`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_type_field_size(s: &Services) {
    station_type_field_size(s);
}

/// `SLV_48`: swap the rail ground and signal type bits, and road `m3` and `m4`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SB<uint8_t> stores GB(t.m2(), 0, 4) into m4"
)]
fn rail_ground_bits(s: &Services) {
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
                    sb_u8(&mut m4, 0, 4, gb_u16(World::word(m.m2(t)), 0, 4) as u8);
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

/// [`rail_ground_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_ground_bits(s: &Services) {
    rail_ground_bits(s);
}

/// The transport type of a tunnel or bridge head, whose bits an "old" bridge, of a save before
/// `SLV_42`, has elsewhere; none for the middle part of an old bridge.
fn old_tunnel_bridge_transport_type(
    w: &World<'_>,
    t: TileIndex,
    old_bridge: bool,
) -> Option<TransportType> {
    if old_bridge && w.is_bridge(t) {
        let m5 = World::byte(w.types.m5(t));
        /* Middle part of "old" bridges */
        return (!has_bit(m5, 6)).then(|| TransportType::from_underlying(gb_u8(m5, 1, 2)));
    }
    Some(w.get_tunnel_bridge_transport_type(t))
}

/// `SLV_61`: added the `RoadType`. `old_bridge` is `IsSavegameVersionBefore(SLV_42)`.
/// Returns `Invalid road tile type` as the error where the original raised it.
fn road_type_bits(s: &Services, old_bridge: bool) -> Result<(), &'static CStr> {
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
                    _ => return Err(c"Invalid road tile type"),
                }
                set_pre_nrt_road(t);
            }

            TileType::MP_STATION => {
                if w.asserted(move |m| crate::station_map::is_station_road_stop(m, t)) {
                    set_pre_nrt_road(t);
                }
            }

            TileType::MP_TUNNELBRIDGE => {
                let Some(transport) = old_tunnel_bridge_transport_type(&w, t, old_bridge) else {
                    continue;
                };
                if transport == TransportType::TRANSPORT_ROAD {
                    set_pre_nrt_road(t);
                }
            }

            _ => {}
        }
    }
    Ok(())
}

/// [`road_type_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_type_bits(s: &Services, old_bridge: bool) -> Corrupt {
    road_type_bits(s, old_bridge).map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

/// `SLV_EXTEND_RAILTYPES`: railtype moved from `m3` to `m8`.
fn rail_type_to_m8(s: &Services) {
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

/// [`rail_type_to_m8`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_type_to_m8(s: &Services) {
    rail_type_to_m8(s);
}

/// `SLV_ROAD_TYPES`: add road subtypes.
fn road_subtypes(s: &Services) {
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

/// [`road_subtypes`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_subtypes(s: &Services) {
    road_subtypes(s);
}

/// `SLV_21` from `SLV_15`: from version 15, we moved a semaphore bit from bit 2 to bit 3 in
/// `m4`, making room for PBS. Now in version 21 move it back :P.
fn semaphore_bit(s: &Services) {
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
                    let mut m2 = World::word(m.m2(t));
                    clr_bit16(&mut m2, 3);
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

/// [`semaphore_bit`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_semaphore_bit(s: &Services) {
    semaphore_bit(s);
}

/// `SLV_53`: from version 53, the map array was changed for house tiles to allow space for
/// newhouses grf features. A new byte, `m7`, was also added.
fn house_construction_bits(s: &Services) {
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
            /* Move the construction stage from m3[7..6] to m5[4..3].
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

/// [`house_construction_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_construction_bits(s: &Services) {
    house_construction_bits(s);
}

/// `SLV_INCREASE_HOUSE_LIMIT`: house type is moved from `m4` + `m3[6]` to `m8`.
fn house_type_to_m8(s: &Services) {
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

/// [`house_type_to_m8`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_type_to_m8(s: &Services) {
    house_type_to_m8(s);
}

/// `SLV_PROTECT_PLACED_HOUSES`: we now store house protection status in the map. Set this
/// based on the house spec flags.
#[expect(unsafe_code, reason = "one field-sized load of each spec (`house.rs`)")]
fn house_protection(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_HOUSE) {
            /* We now store house protection status in the map. Set this based on the house spec flags. */
            let hs = HouseSpec::get(w.get_house_type(t));
            w.set_house_protected(
                t,
                // SAFETY: The spec storage's contract (`house.rs`).
                unsafe { (*hs).extra_flags }.test(HouseExtraFlag::BuildingIsProtected),
            );
        }
    }
}

/// [`house_protection`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_protection(s: &Services) {
    house_protection(s);
}

/// `SLV_43`: the industry animation states move from `m1` to `m3`.
fn industry_animation_state(s: &Services) {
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

/// [`industry_animation_state`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_animation_state(s: &Services) {
    industry_animation_state(s);
}

/// `SLV_64`: since now we allow different signal types and variants on a single tile. Move
/// signal states to `m4` to make room and clone the signal type/variant.
fn signal_states(s: &Services) {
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
            let kind = gb_u16(m2, 0, 3);
            sb_u16(&mut m2, 4, 3, kind);
            let _ = m.set_m2(t, m2);
        }
    }
}

/// [`signal_states`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_signal_states(s: &Services) {
    signal_states(s);
}

/// `SLV_82`: old style canals (above sealevel (0), WATER owner) are no longer supported.
/// Replace the owner for those by `OWNER_NONE`.
fn canal_owner(s: &Services) {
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

/// [`canal_owner`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_canal_owner(s: &Services) {
    canal_owner(s);
}

/// `SLV_83`: add the 'previous' owner to the ship depots so we can reset it with the correct
/// values when it gets destroyed. This prevents that someone can remove canals owned by
/// somebody else and it prevents making floods using the removal of ship depots.
fn ship_depot_owner(s: &Services) {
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

/// [`ship_depot_owner`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_ship_depot_owner(s: &Services) {
    ship_depot_owner(s);
}

/// `SLV_81`: grassy/rough land trees used to have zero density, now they have full density.
/// Therefore, make all grassy/rough land trees have a density of 3.
fn tree_density(s: &Services) {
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

/// [`tree_density`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_tree_density(s: &Services) {
    tree_density(s);
}

/// `SLV_146`: the water class was moved/unified.
fn water_class(s: &Services) {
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

/// [`water_class`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_water_class(s: &Services) {
    water_class(s);
}

/// `SLV_86`: move the river flag and update canals to use the water class, then give locks,
/// docks and buoys a water class from their neighbours. Returns the `SlErrorCorrupt` message
/// a lock, dock or buoy reached as the error.
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeCanal takes Random() as uint8_t random_bits"
)]
fn canal_water_class(s: &Services) -> Result<(), &'static CStr> {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        /* Move river flag and update canals to use water class */
        if w.is_tile_type(t, TileType::MP_WATER) && w.get_water_class(t) != WaterClass::River {
            if w.is_water(t) {
                let o = w.owner(t);
                if o == Owner::OWNER_WATER {
                    w.make_sea(t, || s.settings().freeform_edges());
                } else {
                    let random_bits = s.random() as u8;
                    w.make_canal(t, o, random_bits, || s.settings().freeform_edges());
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

        if w.is_tile_type(t, TileType::MP_WATER) && w.is_lock(t) {
            set_water_class_depending_on_surroundings(s, &w, t, false)?;
        }
        if w.is_tile_type(t, TileType::MP_STATION) && (w.is_dock(t) || w.is_buoy(t)) {
            set_water_class_depending_on_surroundings(s, &w, t, false)?;
        }
    }
    Ok(())
}

/// [`canal_water_class`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_canal_water_class(s: &Services) -> Corrupt {
    canal_water_class(s).map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

/// `SLV_91`: increase `HouseAnimationFrame` from 5 to 7 bits.
fn house_animation_frame(s: &Services) {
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

/// [`house_animation_frame`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_house_animation_frame(s: &Services) {
    house_animation_frame(s);
}

/// `SLV_100`: move the signal variant back up one bit for PBS. We don't convert the old PBS
/// format here, as an old layout wouldn't work properly anyway. To be safe, we clear any
/// possible PBS reservations as well.
fn pbs_signal_variant(s: &Services) {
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
                    let mut m2 = World::word(m.m2(t));
                    clr_bit16(&mut m2, 2);
                    let _ = m.set_m2(t, m2);
                    let mut m2 = World::word(m.m2(t));
                    clr_bit16(&mut m2, 6);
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

/// [`pbs_signal_variant`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_pbs_signal_variant(s: &Services) {
    pbs_signal_variant(s);
}

/// `SLV_112`: move size and part identification of HQ out of the `m5` attribute, on new
/// locations.
#[expect(
    clippy::cast_possible_truncation,
    reason = "t.m5() = OBJECT_HQ stores the ObjectType in the uint8_t m5"
)]
fn hq_bits(s: &Services) {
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

/// [`hq_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_hq_bits(s: &Services) {
    hq_bits(s);
}

/// `SLV_144`: reordering/generalisation of the object bits.
fn object_bits(s: &Services) {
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

/// [`object_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_object_bits(s: &Services) {
    object_bits(s);
}

/// `SLV_NONFLOODING_WATER_TILES`: water tiles start flooding.
fn non_flooding_water(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_tile_type(t, TileType::MP_WATER) {
            continue;
        }
        w.set_non_flooding_water_tile(t, false);
    }
}

/// [`non_flooding_water`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_non_flooding_water(s: &Services) {
    non_flooding_water(s);
}

/// `SLV_135`: the bits for the tree ground and tree density have been swapped (`m2` bits
/// 7..6 and 5..4), and `CLEAR_SNOW` becomes `CLEAR_GRASS` with `IsSnowTile()` set.
#[expect(
    clippy::cast_possible_truncation,
    reason = "t.m2() = ground << 6 | density << 4 stores the uint into the uint16_t m2"
)]
fn snow_and_tree_bits(s: &Services) {
    use crate::clear_map::{get_clear_density, get_clear_ground, set_clear_ground_density};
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

/// [`snow_and_tree_bits`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_snow_and_tree_bits(s: &Services) {
    snow_and_tree_bits(s);
}

/// `SLV_137`: airport tile animation uses animation frame instead of other graphics id.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SetStationGfx and SetAnimationFrame narrow the int differences to uint8_t"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "SetStationGfx and SetAnimationFrame narrow the int differences to uint8_t"
)]
fn airport_animation_frame(s: &Services) {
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

/// [`airport_animation_frame`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_airport_animation_frame(s: &Services) {
    airport_animation_frame(s);
}

/// `SLV_147`: move the animation frame to the same location (`m7`) for all objects.
fn animation_frame_to_m7(s: &Services) {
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

/// [`animation_frame_to_m7`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_animation_frame_to_m7(s: &Services) {
    animation_frame_to_m7(s);
}

/// Fix the cache for cargo payments.
#[expect(unsafe_code, reason = "a C ABI export over the live payments")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_fix_cargo_payments() {
    for cp in CARGO_PAYMENT_POOL.iter() {
        let front = VehicleRef::of(read_field!(cp, front));
        front.set_cargo_payment(cp);
        write_field!(cp, current_station, front.last_station_visited());
    }
}

/// `SLV_121`: we didn't store cargo payment yet, so make them for vehicles that are
/// currently at a station and loading/unloading. If they don't get any
/// payment anymore they just removed in the next load/unload cycle.
/// However, some 0.7 versions might have cargo payment. For those we just
/// add cargopayment for the vehicles that don't have it.
#[expect(
    unsafe_code,
    reason = "a C ABI export over the stations' live loading queues"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_make_cargo_payments(s: &Services) {
    for st in Station::iterate(s) {
        // SAFETY: The station's live queue, which the body does not change; its entries hold
        // live vehicles' records.
        let mut node = unsafe { loading_vehicles_begin(st) };
        while !node.is_null() {
            // SAFETY: As above; the node is not null.
            let v = VehicleRef::of(unsafe { loading_vehicles_value(node) });
            /* There are always as many CargoPayments as Vehicles. We need to make the
             * assert() in Pool::GetNew() happy by calling CanAllocateItem(). */
            native_assert!(CARGO_PAYMENT_POOL.can_allocate(1));
            if v.cargo_payment().is_null() {
                v.set_cargo_payment(CargoPayment::create(s, v));
            }
            // SAFETY: As above.
            node = unsafe { loading_vehicles_next(node) };
        }
    }
}

/// Count number of objects per type, over the objects of `pool`.
fn count_objects(pool: &RecordPool<Object>) {
    for o in pool.iter().map(ObjectRef) {
        crate::objects::inc_type_count(o.r#type());
    }
}

/// [`count_objects`]'s export, which `InitializeWindowsAndCaches` calls after every
/// conversion.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_count_objects() {
    count_objects(&OBJECT_POOL);
}

/// `SLV_147`, where the save holds no object: make real objects for object tiles, in `pool`.
/// False where the pool is full, with the tiles before that one converted.
#[expect(
    clippy::cast_possible_truncation,
    reason = "t.m2() = o->index.base() stores the uint32_t into the uint16_t m2"
)]
fn make_objects(s: &Services, pool: &RecordPool<Object>) -> bool {
    if pool.num_items() != 0 {
        return true;
    }

    let w = World::new(s);
    let m = &w.types;
    let map = w.dimensions;
    for t in Map::iterate(m.count()) {
        if !w.is_tile_type(t, TileType::MP_OBJECT) {
            continue;
        }

        if TOWN_POOL.num_items() == 0 {
            /* No towns, so remove all objects! */
            crate::ground::do_clear_square(t, s);
        } else {
            let offset = World::byte(m.m3(t));

            /* Also move the animation state. */
            let mut m6 = World::byte(m.m6(t));
            let _ = m.set_m3(t, gb_u8(m6, 2, 4));
            sb_u8(&mut m6, 2, 4, 0);
            let _ = m.set_m6(t, m6);

            if offset == 0 {
                /* No offset, so make the object. */
                let r#type = ObjectType::from_base(u16::from(World::byte(m.m5(t))));
                let size = if r#type == ObjectType::OBJECT_HQ {
                    2
                } else {
                    1
                };

                if !pool.can_allocate(1) {
                    /* Nice... you managed to place 64k lighthouses and
                     * antennae on the map... boohoo. */
                    return false;
                }

                let o = ObjectRef(pool.allocate(s, Object::new));
                o.set_location(TileArea::new(t, size, size));
                o.set_build_date(crate::timer_game_common::calendar_date());
                o.set_town(if r#type == ObjectType::OBJECT_STATUE {
                    TOWN_POOL.get(TownID::from_base(World::word(m.m2(t))))
                } else {
                    crate::town::spatial::calc_closest_town_from_tile(s, t, u32::MAX).cast_mut()
                });
                let _ = m.set_m2(t, o.index().base() as u16);
                crate::objects::inc_type_count(r#type);
            } else {
                /* We're at an offset, so get the ID from our "root". */
                let northern_tile = t - map.tile_xy(
                    u32::from(gb_u8(offset, 0, 4)),
                    u32::from(gb_u8(offset, 4, 4)),
                );
                native_assert!(w.is_tile_type(northern_tile, TileType::MP_OBJECT));
                let _ = m.set_m2(t, World::word(m.m2(northern_tile)));
            }
        }
    }
    true
}

/// [`make_objects`]'s export, behind its version gate in `AfterLoadGame`: 0 where the caller
/// raises `SlError(STR_ERROR_TOO_MANY_OBJECTS)`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_make_objects(s: &Services) -> u8 {
    u8::from(make_objects(s, &OBJECT_POOL))
}

/// `SLV_148`: add (random) colour to all objects of `pool`.
fn object_colours(s: &Services, pool: &RecordPool<Object>) {
    let w = World::new(s);
    for o in pool.iter().map(ObjectRef) {
        let owner = w.owner(o.location_tile());
        o.set_colour(if owner == Owner::OWNER_NONE {
            gb(s.random(), 0, 4).to_le_bytes()[0]
        } else {
            /* The livery's `colour1`. */
            crate::company_base::get_company_recolour_offset(
                crate::company::CompanyRef::get(s, owner),
                crate::livery::LiveryScheme::LS_DEFAULT,
                false,
            )
        });
    }
}

/// [`object_colours`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_object_colours(s: &Services) {
    object_colours(s, &OBJECT_POOL);
}

/// `SLV_186`: move `ObjectType` from map to `pool`.
fn object_types_to_pool(s: &Services, pool: &RecordPool<Object>) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_OBJECT) {
            let o = ObjectRef(pool.get(ObjectID::from_base(u32::from(World::word(m.m2(t))))));
            o.set_type(ObjectType::from_base(u16::from(World::byte(m.m5(t)))));
            let _ = m.set_m5(t, 0); // zero upper bits of (now bigger) ObjectID
        }
    }
}

/// [`object_types_to_pool`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_object_types_to_pool(s: &Services) {
    object_types_to_pool(s, &OBJECT_POOL);
}

/// The manager faces of the loaded companies: `SLV_49` converts the oldest face bits,
/// `SLV_FACE_STYLES` the gender and ethnicity bits, and later savegames name each style.
#[expect(unsafe_code, reason = "borrows the process-lifetime identity table")]
fn company_faces(s: &Services) {
    // SAFETY: `company_identity` returns the process-lifetime company identity table.
    let identity = unsafe { &*(s.company_identity)() };
    let companies = identity.company_pool();
    let companies = || crate::company_base::iterate(&companies, 0).map(CompanyRef);
    if version_before(SaveLoadVersion::SLV_49) {
        /* Perform conversion of very old face bits. */
        for c in companies() {
            c.edit_face(|face| *face = convert_from_old_company_manager_face(face.bits));
        }
    } else if version_before(SaveLoadVersion::SLV_FACE_STYLES) {
        /* Convert old gender and ethnicity bits to face style. */
        for c in companies() {
            c.edit_face(|face| set_company_manager_face_style(face, gb(face.bits, 0, 2)));
        }
    } else {
        /* Look up each company face style by its label. */
        for c in companies() {
            c.edit_face(|face| {
                if let Some(style) = find_company_manager_face_label(face.label()) {
                    set_company_manager_face_style(face, style);
                } else {
                    /* Style no longer exists, pick an entirely new face. */
                    identity.with_randomizer(|r| randomise_company_manager_face(face, r));
                }
            });
        }
    }
}

/// [`company_faces`]' export, which tests its version gates itself.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_faces(s: &Services) {
    company_faces(s);
}

/// `SLV_GROUP_REPLACE_WAGON_REMOVAL`: propagate wagon removal flag for compatibility.
fn group_replace_flags(s: &Services) {
    /* Temporary bitmask of company wagon removal setting */
    let mut wagon_removal = CompanyMask::default();
    for c in crate::company_base::iterate(s, 0).map(CompanyRef) {
        if c.renew_keep_length() {
            wagon_removal.set(c.index());
        }
    }
    for g in GroupRef::iterate() {
        let mut flags = g.flags();
        if flags.is_any() {
            /* Convert old replace_protection value to flag. */
            flags = GroupFlags::from_element(GroupFlag::ReplaceProtection);
        }
        if wagon_removal.test(g.owner()) {
            flags.set(GroupFlag::ReplaceWagonRemoval);
        }
        g.set_flags(flags);
    }
}

/// [`group_replace_flags`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_group_replace_flags(s: &Services) {
    group_replace_flags(s);
}

/// Update free group numbers data for each company, required regardless of savegame version.
fn group_numbers(s: &Services) {
    for g in GroupRef::iterate() {
        let c = CompanyRef::get(s, g.owner());
        if version_before(SaveLoadVersion::SLV_GROUP_NUMBERS) {
            /* Use the index as group number when converting old savegames. */
            g.set_number(c.freegroups().use_id(g.index().base()));
        } else {
            c.freegroups().use_id(g.number());
        }
    }
}

/// [`group_numbers`]' export, which tests its version gate itself.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_group_numbers(s: &Services) {
    group_numbers(s);
}

/// `SLV_164` from `SLV_32`: we store 4 fences in the field tiles instead of only SE and SW.
fn field_fences(s: &Services) {
    use crate::clear_map::is_clear_ground;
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

/// [`field_fences`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_field_fences(s: &Services) {
    field_fences(s);
}

/// `SLV_172`: the road owner of standard road stops was not properly accounted for.
fn road_stop_owner(s: &Services) {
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

/// [`road_stop_owner`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_stop_owner(s: &Services) {
    road_stop_owner(s);
}

/// `SLV_TREES_WATER_CLASS`: update water class for trees.
fn tree_water_class(s: &Services) {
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

/// [`tree_water_class`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_tree_water_class(s: &Services) {
    tree_water_class(s);
}

/// `SLV_31`: time starts at 0 instead of 1920. Account for this in older games by adding an
/// offset, here to each engine's `intro_date`.
fn engine_intro_dates(s: &Capabilities) {
    for e in iterate(s) {
        e.set_intro_date(e.intro_date() + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base());
    }
}

/// [`engine_intro_dates`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_engine_intro_dates(s: &Capabilities) {
    engine_intro_dates(s);
}

/// `SLV_104`: more companies ... an engine available to all eight is available to all.
fn engine_company_avail(s: &Capabilities) {
    for e in iterate(s) {
        if e.company_avail().base() == 0xFF {
            e.set_company_avail(*CompanyMask::default().set_all());
        }
    }
}

/// [`engine_company_avail`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_engine_company_avail(s: &Capabilities) {
    engine_company_avail(s);
}

/// From `SLV_INCREASE_HOUSE_LIMIT` to `SLV_SCRIPT_SAVE_INSTANCES`: between these two versions
/// (actually from f8b1e303 to 77236258) `EngineFlags` had an off-by-one. Depending on when the
/// save was started, this may or may not affect existing engines. Here we try to detect invalid
/// flags and reset them to what they should be.
fn engine_flags(s: &Capabilities) {
    for e in iterate(s) {
        let flags = e.flags();
        if flags.test(EngineFlag::Available) {
            continue;
        }
        if flags.test(EngineFlag::OfferWindowOpen)
            || (flags.test(EngineFlag::ExclusivePreview) && !e.preview_asked().any())
        {
            e.set_flags(EngineFlags::from_base(flags.base() >> 1));
        }
    }
}

/// [`engine_flags`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export attribute only")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_engine_flags(s: &Capabilities) {
    engine_flags(s);
}

/// `AfterLoadGame`'s `SLV_117` statement: every station order stops at the far end.
fn station_order_stop_location(s: &Leaves) {
    for orderlist in iterate_lists(s) {
        for index in 0..orderlist.len() {
            let o = orderlist.order(index);
            if o.view().is_type(OrderType::OT_GOTO_STATION) {
                o.set_stop_location(OrderStopLocation::FarEnd);
            }
        }
    }
}

/// [`station_order_stop_location`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_order_stop_location(s: &Leaves) {
    station_order_stop_location(s);
}

/// `AfterLoadGame`'s `SLV_190` statement: an order's travel and wait times are timetabled
/// where they are nonzero.
fn order_timetabled_flags(s: &Leaves) {
    for orderlist in iterate_lists(s) {
        for index in 0..orderlist.len() {
            let order = orderlist.order(index);
            order.set_travel_timetabled(order.view().travel_time() > 0);
            order.set_wait_timetabled(order.view().wait_time() > 0);
        }
        orderlist.recalculate_timetable_duration();
    }
}

/// [`order_timetabled_flags`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_order_timetabled_flags(s: &Leaves) {
    order_timetabled_flags(s);
}

/// `SLV_103`: signs with invalid owner left from older savegames.
fn sign_owners(s: &Services) {
    for si in iterate_signs() {
        if si.owner() != Owner::OWNER_NONE && !crate::company_base::is_valid_id(s, si.owner()) {
            si.set_owner(Owner::OWNER_NONE);
        }
    }
}

/// [`sign_owners`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_sign_owners(s: &Services) {
    sign_owners(s);
}

/// `SLV_128`: store each depot's index on its tiles, and remove the invalid depots.
fn depot_indices(orders: &Leaves) {
    let w = World::new(orders.shared());
    let m = &w.types;
    for d in iterate_depots() {
        let tile = d.xy();
        /* At some point, invalid depots were saved into the game (possibly those removed in the past?)
         * Remove them here, so they don't cause issues further down the line */
        if !w.is_depot_tile(tile) {
            debug!(
                sl,
                0,
                "Removing invalid depot {} at {}, {}",
                d.index().base(),
                w.dimensions.tile_x(tile),
                w.dimensions.tile_y(tile)
            );
            d.delete(orders);
            continue;
        }
        let _ = m.set_m2(tile, d.index().base());
        if w.is_tile_type(tile, TileType::MP_WATER) {
            let _ = m.set_m2(w.get_other_ship_depot_tile(tile), d.index().base());
        }
    }
}

/// [`depot_indices`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_depot_indices(orders: &Leaves) {
    depot_indices(orders);
}

/// `SLV_141`: properly number/name the depots.
fn depot_names(s: &Services) {
    /* We need to properly number/name the depots.
     * The first step is making sure none of the depots uses the
     * 'default' names, after that we can assign the names. */
    for d in iterate_depots() {
        d.set_town_cn(u16::MAX);
    }

    let w = World::new(s);
    for d in iterate_depots() {
        crate::town::make_default_name(&w, d);
    }
}

/// [`depot_names`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_depot_names(s: &Services) {
    depot_names(s);
}

/// `SLV_142`: depots get a construction date.
fn depot_build_dates() {
    for d in iterate_depots() {
        d.set_build_date(crate::timer_game_common::calendar_date());
    }
}

/// [`depot_build_dates`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_depot_build_dates() {
    depot_build_dates();
}

/// `SLV_149`: waypoints with a custom name are renumbered.
fn waypoint_names(s: &Services) {
    let w = World::new(s);
    /* Waypoints with custom name may have a non-unique town_cn,
     * renumber those. First set all affected waypoints to the
     * highest possible number to get them numbered in the
     * order they have in the pool. */
    for wp in WaypointRef::iterate(s) {
        if !wp.is_name_empty(&w) {
            wp.set_town_cn(u16::MAX);
        }
    }

    for wp in WaypointRef::iterate(s) {
        if !wp.is_name_empty(&w) {
            crate::town::make_default_name(&w, wp);
        }
    }
}

/// [`waypoint_names`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_waypoint_names(s: &Services) {
    waypoint_names(s);
}

/// `AfterLoadStoryBook`'s `SLV_185` statement: trash all story pages and page elements because
/// they were saved with wrong data types.
fn trash_story_book() {
    STORY_PAGE_ELEMENT_POOL.clean();
    STORY_PAGE_POOL.clean();
}

/// [`trash_story_book`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_trash_story_book() {
    trash_story_book();
}

/// `AfterLoadGame`'s order-backup statement.
///
/// Only keep order-backups for network clients (and when replaying).
/// If we are a network server or not networking, then we just loaded a previously
/// saved-by-server savegame. There are no clients with a backup, so clear it.
/// Furthermore before savegame version `SLV_192` the actual content was always corrupt.
fn clear_order_backups(s: &Leaves) {
    if !s.networking() || s.network_server() || version_before(SaveLoadVersion::SLV_192) {
        /* Note: The original cannot use CleanPool since that skips part of the destructor
         * and then leaks un-reachable Orders in the order pool. */
        for ob in iterate_order_backups() {
            ob.delete();
        }
    }
}

/// [`clear_order_backups`] for `AfterLoadGame`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_clear_order_backups(s: &Leaves) {
    clear_order_backups(s);
}

/// `SLV_31`'s industry statement: economy years count from 0 instead of 1920.
#[expect(unsafe_code, reason = "field access of the live industries")]
fn industry_prod_years() {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*i).last_prod_year += EconomyTime::ORIGINAL_BASE_YEAR };
    }
}

/// [`industry_prod_years`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_prod_years() {
    industry_prod_years();
}

/// `SLV_32`: from 32 on we save the industry who made the farmland. To give this prettiness to
/// old savegames, we remove all farmfields and plant new ones.
#[expect(unsafe_code, reason = "the process-lifetime water table")]
fn farm_fields(industries: &industry::Services) {
    let s = industries.shared();
    // SAFETY: The shared table's process-lifetime water table.
    let clear = unsafe { &*(s.water_services)() }.clear();
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_CLEAR)
            && ClearTile::new(&w, t).is_clear_ground(ClearGround::CLEAR_FIELDS)
        {
            /* remove fields */
            (clear.make_clear)(t.base(), ClearGround::CLEAR_GRASS, 3);
        }
    }

    let map = industry::tick_map(industries);
    for i in INDUSTRY_POOL.iter() {
        if behaviour(get_industry_spec(industry::industry_type(i)))
            .test(IndustryBehaviour::PlantOnBuild)
        {
            let index = industry::industry_index(i);
            for _ in 0..50 {
                industry::plant_random_farm_field_with_settings(i, index, map, industries);
            }
        }
    }
}

/// [`farm_fields`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_farm_fields(industries: &industry::Services) {
    farm_fields(industries);
}

/// `SLV_70`: added variables to support newindustries.
#[expect(unsafe_code, reason = "field access of the live industries")]
fn industry_founders() {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*i).founder = Owner::OWNER_NONE };
    }
}

/// [`industry_founders`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_founders() {
    industry_founders();
}

/// `SLV_78`: industry cargo types can be changed, and are stored with the industry. For older
/// save versions copy the `IndustrySpec`'s cargo types over to the `Industry`.
#[expect(
    unsafe_code,
    reason = "field access of the live industries and their specs"
)]
fn industry_cargo_types() {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, whose slot borrows end in the loops, and the spec storage's
        // contract (`industrytype.rs`).
        unsafe {
            let indsp = get_industry_spec((*i).r#type);
            let produced = &mut (*i).produced;
            for (j, p) in produced.iter_mut().enumerate() {
                p.cargo = CargoType::from_base((*indsp).produced_cargo[j]);
            }
            let accepted = &mut (*i).accepted;
            for (j, a) in accepted.iter_mut().enumerate() {
                a.cargo = CargoType::from_base((*indsp).accepts_cargo[j]);
            }
        }
    }
}

/// [`industry_cargo_types`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_cargo_types() {
    industry_cargo_types();
}

/// Up to `SLV_VEHICLE_ECONOMY_AGE`: industry cargo slots were fixed size before (and including)
/// that version (either 2/3 or 16/16), after this they are dynamic. Trim excess slots.
#[expect(unsafe_code, reason = "trims the live industries")]
fn industry_cargo_slots() {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { industry::trim_industry_accepted_produced(i) };
    }
}

/// [`industry_cargo_slots`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_cargo_slots() {
    industry_cargo_slots();
}

/// `SLV_99`: the water class of industry tiles, and the age of houses. Returns the
/// `SlErrorCorrupt` message a tile reached as the error.
fn industry_water_class_and_house_age(s: &Services) -> Result<(), &'static CStr> {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        /* Set newly introduced WaterClass of industry tiles */
        if w.is_tile_type(t, TileType::MP_STATION) && w.is_oil_rig(t) {
            set_water_class_depending_on_surroundings(s, &w, t, true)?;
        }
        if w.is_tile_type(t, TileType::MP_INDUSTRY) {
            let r#type = crate::industry_map::get_industry_type(m, t);
            if behaviour(get_industry_spec(r#type)).test(IndustryBehaviour::BuiltOnWater) {
                set_water_class_depending_on_surroundings(s, &w, t, true)?;
            } else {
                w.set_water_class(t, WaterClass::Invalid);
            }
        }

        /* Replace "house construction year" with "house age" */
        if w.is_tile_type(t, TileType::MP_HOUSE) && w.is_house_completed(t) {
            let built = CalendarTime::ORIGINAL_BASE_YEAR.base() + i32::from(World::byte(m.m5(t)));
            let age = crate::timer_game_common::calendar_year().base() - built;
            let _ = m.set_m5(t, clamp_to_u8(i64::from(age)));
        }
    }
    Ok(())
}

/// [`industry_water_class_and_house_age`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_water_class_and_house_age(
    s: &Services,
) -> Corrupt {
    industry_water_class_and_house_age(s).map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

/// `SLV_152`'s `_industry_builder.Reset()`: initialize industry build data.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_build_data() {
    industry::industry_build_data_reset();
}

/// `SLV_161`'s industry statements, from `SLV_76`: before savegame version 161, persistent
/// storages were not stored in a pool.
#[expect(
    unsafe_code,
    reason = "field access of the live industries and their storages"
)]
fn industry_storages(s: &Services) {
    for ind in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held; `INDY` gave it a live storage.
        unsafe {
            let psa = (*ind).psa;
            native_assert!(!psa.is_null());
            let Some(storage) = PersistentStorageRef::of_shell(psa) else {
                crate::services_assert::not_reached()
            };

            /* Check if the old storage was empty. */
            let is_empty = (0..PersistentStorageRef::SIZE).all(|i| storage.get_value(i) == 0);

            if is_empty {
                (s.sprite_groups().storage().delete_storage)(psa);
                (*ind).psa = std::ptr::null_mut();
            } else {
                let r#type = u16::from((*ind).r#type.base());
                storage.set_grfid((*industry_mngr()).get_grfid(r#type));
            }
        }
    }
}

/// [`industry_storages`]'s export, behind its version gates in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_storages(s: &Services) {
    industry_storages(s);
}

/// `SLV_EXTEND_INDUSTRY_CARGO_SLOTS`: make sure added industry cargo slots are cleared.
#[expect(unsafe_code, reason = "field access of the live industries")]
fn industry_last_accepted() {
    for i in INDUSTRY_POOL.iter() {
        /* Make sure last_cargo_accepted_at is copied to elements for every valid input cargo.
         * The loading routine should put the original singular value into the first array element. */
        for slot in 0..industry::accepted_count(i) {
            let a = industry::accepted(i, slot);
            // SAFETY: A live slot of a live item; field-sized accesses, and the shared accessor's
            // borrow ends with its read.
            unsafe {
                (*a).last_accepted = if is_valid_cargo_type((*a).cargo) {
                    (*industry::get_accepted(i, 0)).last_accepted
                } else {
                    EconomyTime::MIN_DATE
                };
            }
        }
    }
}

/// [`industry_last_accepted`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_last_accepted() {
    industry_last_accepted();
}

/// `SLV_GS_INDUSTRY_CONTROL`: make sure all industries exclusive supplier/consumer set correctly.
#[expect(unsafe_code, reason = "field access of the live industries")]
fn industry_exclusivity() {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe {
            (*i).exclusive_supplier = Owner::INVALID_OWNER;
            (*i).exclusive_consumer = Owner::INVALID_OWNER;
        }
    }
}

/// [`industry_exclusivity`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_industry_exclusivity() {
    industry_exclusivity();
}

/// `UpdateExclusiveRights` (`SLV_4`, minor 1): since savegame version 4.1, exclusive transport
/// rights are stored at towns.
#[expect(unsafe_code, reason = "field access of the live towns")]
fn update_exclusive_rights() {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*t).exclusivity = CompanyID::Invalid };
    }
}

/// [`update_exclusive_rights`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_update_exclusive_rights() {
    update_exclusive_rights();
}

/// `SLV_84`: the old custom names of the towns.
#[expect(unsafe_code, reason = "field access of the live towns")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "townnametype is the uint16_t part of a StringID"
)]
fn town_names(s: &Services) {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no reference is held; `copy_from_old_name` reads no town.
        unsafe {
            (*t).name = NativeVec::from_vec(copy_from_old_name(StringID::from_base(u32::from(
                (*t).townnametype,
            ))));
            if !(*t).name.is_empty() {
                (*t).townnametype =
                    (SPECSTR_TOWNNAME_START.base() + u32::from(s.settings().town_name())) as u16;
            }
        }
    }
}

/// [`town_names`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_names(s: &Services) {
    town_names(s);
}

/// `SLV_6`, minor 1: in version 6.1 we put the town index in the map-array. To do this, we need
/// to use m2 (16bit big), so we need to clean m2, and that is where this is all about ;)
#[expect(
    clippy::cast_possible_truncation,
    reason = "m4 takes the lower byte of m2"
)]
fn town_indices(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    let closest = |t| town::index(calc_closest_town_from_tile(s, t, u32::MAX));
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_HOUSE => {
                let _ = m.set_m4(t, World::word(m.m2(t)) as u8);
                w.set_town_index(t, closest(t));
            }

            TileType::MP_ROAD => {
                let m2 = World::word(m.m2(t));
                let _ = m.set_m4(t, World::byte(m.m4(t)) | (m2 << 4) as u8);
                let stage = gb_u8(World::byte(m.m5(t)), 4, 2);
                if stage == RoadTileType::Depot.to_underlying() {
                    continue;
                }
                let owner = if stage == RoadTileType::Crossing.to_underlying() {
                    Owner::from_base(World::byte(m.m3(t)))
                } else {
                    w.owner(t)
                };
                w.set_town_index(
                    t,
                    if owner == Owner::OWNER_TOWN {
                        closest(t)
                    } else {
                        TownID::Begin
                    },
                );
            }

            _ => {}
        }
    }
}

/// [`town_indices`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_indices(s: &Services) {
    town_indices(s);
}

/// `SLV_9`: from version 9.0, we update the max passengers of a town (was sometimes negative
/// before that.
fn town_max_pass(leaves: &TownLeaves) {
    for t in TOWN_POOL.iter() {
        update_town_max_pass(leaves, t);
    }
}

/// [`town_max_pass`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_max_pass(leaves: &TownLeaves) {
    town_max_pass(leaves);
}

/// `SLV_114`: the owners, road works, ground, tram and road bits of the road tiles, road stops,
/// tunnels and bridges moved. `fix_roadtypes` is `!IsSavegameVersionBefore(SLV_61)`, and
/// `old_bridge` is `IsSavegameVersionBefore(SLV_42)`. Returns `Invalid road tile type` as the
/// error where the original raised it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the bridge type is in the lower byte of m2"
)]
fn road_owners(s: &Services, fix_roadtypes: bool, old_bridge: bool) -> Result<(), &'static CStr> {
    let w = World::new(s);
    let m = &w.types;
    let sb_m3 = |t, start, bits, value| {
        let mut m3 = World::byte(m.m3(t));
        sb_u8(&mut m3, start, bits, value);
        let _ = m.set_m3(t, m3);
    };
    let sb_m5 = |t, start, bits, value| {
        let mut m5 = World::byte(m.m5(t));
        sb_u8(&mut m5, start, bits, value);
        let _ = m.set_m5(t, m5);
    };
    let sb_m6 = |t, start, bits, value| {
        let mut m6 = World::byte(m.m6(t));
        sb_u8(&mut m6, start, bits, value);
        let _ = m.set_m6(t, m6);
    };
    let sb_m7 = |t, start, bits, value| {
        let mut m7 = World::byte(m.m7(t));
        sb_u8(&mut m7, start, bits, value);
        let _ = m.set_m7(t, m7);
    };
    for t in Map::iterate(m.count()) {
        match w.kind(t) {
            TileType::MP_ROAD => {
                if fix_roadtypes {
                    sb_m7(t, 6, 2, gb_u8(World::byte(m.m7(t)), 5, 3));
                }
                sb_m7(t, 5, 1, gb_u8(World::byte(m.m3(t)), 7, 1)); // snow/desert
                match w.get_road_tile_type(t) {
                    RoadTileType::Normal => {
                        sb_m7(t, 0, 4, gb_u8(World::byte(m.m3(t)), 0, 4)); // road works
                        sb_m6(t, 3, 3, gb_u8(World::byte(m.m3(t)), 4, 3)); // ground
                        sb_m3(t, 0, 4, gb_u8(World::byte(m.m4(t)), 4, 4)); // tram bits
                        sb_m3(t, 4, 4, gb_u8(World::byte(m.m5(t)), 0, 4)); // tram owner
                        sb_m5(t, 0, 4, gb_u8(World::byte(m.m4(t)), 0, 4)); // road bits
                    }
                    RoadTileType::Crossing => {
                        sb_m7(t, 0, 5, gb_u8(World::byte(m.m4(t)), 0, 5)); // road owner
                        sb_m6(t, 3, 3, gb_u8(World::byte(m.m3(t)), 4, 3)); // ground
                        sb_m3(t, 4, 4, gb_u8(World::byte(m.m5(t)), 0, 4)); // tram owner
                        sb_m5(t, 0, 1, gb_u8(World::byte(m.m4(t)), 6, 1)); // road axis
                        sb_m5(t, 5, 1, gb_u8(World::byte(m.m4(t)), 5, 1)); // crossing state
                    }
                    RoadTileType::Depot => {}
                    _ => return Err(c"Invalid road tile type"),
                }
                if !w.is_road_depot(t) && !w.has_town_owned_road(t) {
                    let town = calc_closest_town_from_tile(s, t, u32::MAX);
                    if !town.is_null() {
                        w.set_town_index(t, town::index(town));
                    }
                }
                let _ = m.set_m4(t, 0);
            }

            TileType::MP_STATION => {
                if !w.asserted(move |m| crate::station_map::is_station_road_stop(m, t)) {
                    continue;
                }

                if fix_roadtypes {
                    sb_m7(t, 6, 2, gb_u8(World::byte(m.m3(t)), 0, 3));
                }
                let owner = if has_bit(World::byte(m.m6(t)), 2) {
                    Owner::OWNER_TOWN
                } else {
                    w.owner(t)
                };
                sb_m7(t, 0, 5, owner.base());
                sb_m3(t, 4, 4, World::byte(m.m1(t)));
                let _ = m.set_m4(t, 0);
            }

            TileType::MP_TUNNELBRIDGE => {
                let Some(transport) = old_tunnel_bridge_transport_type(&w, t, old_bridge) else {
                    continue;
                };
                if transport == TransportType::TRANSPORT_ROAD {
                    if fix_roadtypes {
                        sb_m7(t, 6, 2, gb_u8(World::byte(m.m3(t)), 0, 3));
                    }

                    let o = w.owner(t);
                    sb_m7(t, 0, 5, o.base()); // road owner
                    let tram_owner = if o == Owner::OWNER_NONE {
                        Owner::OWNER_TOWN
                    } else {
                        o
                    };
                    sb_m3(t, 4, 4, tram_owner.base()); // tram owner
                }
                sb_m6(t, 2, 4, gb_u8(World::word(m.m2(t)) as u8, 4, 4)); // bridge type
                sb_m7(t, 5, 1, gb_u8(World::byte(m.m4(t)), 7, 1)); // snow/desert

                let _ = m.set_m2(t, 0);
                let _ = m.set_m4(t, 0);
            }

            _ => {}
        }
    }
    Ok(())
}

/// [`road_owners`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_road_owners(
    s: &Services,
    fix_roadtypes: bool,
    old_bridge: bool,
) -> Corrupt {
    corrupt(road_owners(s, fix_roadtypes, old_bridge))
}

/// `SLV_52`: a statue's tile holds its closest town.
fn statue_towns(s: &Services) {
    let w = World::new(s);
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        if w.is_tile_type(t, TileType::MP_OBJECT)
            && ObjectType::from_base(u16::from(World::byte(m.m5(t)))) == ObjectType::OBJECT_STATUE
        {
            let town = calc_closest_town_from_tile(s, t, u32::MAX);
            let _ = m.set_m2(t, town::index(town).base());
        }
    }
}

/// [`statue_towns`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_statue_towns(s: &Services) {
    statue_towns(s);
}

/// `SLV_56`: a setting containing the proportion of towns that grow twice as fast was added in
/// version 54. From version 56 this is now saved in the town as cities can be built specifically
/// in the scenario editor.
#[expect(unsafe_code, reason = "field access of the live towns")]
fn larger_towns(s: &Services) {
    for t in TOWN_POOL.iter() {
        let larger_towns = u16::from(s.settings().larger_towns());
        if larger_towns != 0 && town::index(t).base().is_multiple_of(larger_towns) {
            // SAFETY: A live item, to which no reference is held.
            unsafe { (*t).larger_town = true };
        }
    }
}

/// [`larger_towns`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_larger_towns(s: &Services) {
    larger_towns(s);
}

/// `SLV_104`'s town statements: more companies ...
#[expect(unsafe_code, reason = "field access of the live towns")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "RATING_INITIAL is an int16_t rating"
)]
fn town_ratings() {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no other reference is held; the borrows end here.
        unsafe {
            if (*t).have_ratings.base() == 0xFF {
                (*t).have_ratings = *CompanyMask::default().set_all();
            }
            (&mut (*t).ratings)[8..].fill(RATING_INITIAL as i16);
        }
    }
}

/// [`town_ratings`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_ratings() {
    town_ratings();
}

/// `SLV_113`'s town statements: initialize layout of all towns. Older versions were using
/// different generator for random town layout, use it if needed. The C++ caller converts
/// `town_layout` first.
#[expect(unsafe_code, reason = "field access of the live towns")]
fn town_layouts(s: &Services) {
    let map = s.map();
    for t in TOWN_POOL.iter() {
        let town_layout = s.settings().town_layout();
        let layout = if town_layout == TownLayout::TL_RANDOM {
            // SAFETY: A live item; one field-sized read.
            let xy = unsafe { town::position(t) };
            /* Use old layout randomizer code */
            let layout = match (tile_hash(map.tile_x(xy), map.tile_y(xy)) % 6) as u8 {
                5 => 1,
                0 => 2,
                layout => layout,
            };
            TownLayout::from_underlying(layout - 1)
        } else {
            town_layout
        };
        // SAFETY: A live item, to which no reference is held.
        unsafe { (*t).layout = layout };
    }
}

/// [`town_layouts`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_layouts(s: &Services) {
    town_layouts(s);
}

/// `SLV_125`: convert old subsidies.
#[expect(unsafe_code, reason = "field access of the live subsidies")]
fn subsidies(shared: &Services) {
    for s in SUBSIDY_POOL.iter() {
        // SAFETY: A live item, to which no other reference is held; the lookups below reach no
        // subsidy, and the borrow ends before the deletion.
        let valid = unsafe { convert_subsidy(shared, &mut *s) };
        if !valid {
            /* Awarded non-town subsidy or invalid source/destination, invalidate */
            // SAFETY: The visited live item, which nothing reads after.
            unsafe { SUBSIDY_POOL.delete(s) };
        }
    }
}

/// The conversion of one old subsidy; false where the original deletes it.
fn convert_subsidy(shared: &Services, s: &mut Subsidy) -> bool {
    let effect = |s: &Subsidy| cargo_spec_get(s.cargo_type).town_acceptance_effect();
    let is_town = |source: Source| TOWN_POOL.get_if_valid(source.to_town_id()).is_some();
    let is_industry = |source: Source| {
        INDUSTRY_POOL
            .get_if_valid(source.to_industry_id())
            .is_some()
    };
    if s.remaining < 12 {
        /* Converting nonawarded subsidy */
        s.remaining = 12 - s.remaining; // convert "age" to "remaining"
        s.awarded = CompanyID::Invalid; // not awarded to anyone
        match effect(s) {
            TownAcceptanceEffect::TAE_PASSENGERS | TownAcceptanceEffect::TAE_MAIL => {
                /* Town -> Town */
                s.src.r#type = SourceType::Town;
                s.dst.r#type = SourceType::Town;
                is_town(s.src) && is_town(s.dst)
            }
            TownAcceptanceEffect::TAE_GOODS | TownAcceptanceEffect::TAE_FOOD => {
                /* Industry -> Town */
                s.src.r#type = SourceType::Industry;
                s.dst.r#type = SourceType::Town;
                is_industry(s.src) && is_town(s.dst)
            }
            _ => {
                /* Industry -> Industry */
                s.src.r#type = SourceType::Industry;
                s.dst.r#type = SourceType::Industry;
                is_industry(s.src) && is_industry(s.dst)
            }
        }
    } else {
        /* Do our best for awarded subsidies. The original source or destination industry
         * can't be determined anymore for awarded subsidies, so invalidate them.
         * Town -> Town subsidies are converted using simple heuristic */
        s.remaining = 24_u16.wrapping_sub(s.remaining); // convert "age of awarded subsidy" to "remaining"
        if !matches!(
            effect(s),
            TownAcceptanceEffect::TAE_PASSENGERS | TownAcceptanceEffect::TAE_MAIL
        ) {
            return false;
        }
        /* Town -> Town */
        let station =
            |source: Source| Station::get_if_valid(shared, StationID::from_base(source.id.base()));
        let (ss, sd) = (station(s.src), station(s.dst));
        if ss.is_null()
            || sd.is_null()
            || base_station_base::owner(ss) != base_station_base::owner(sd)
            || !crate::company_base::is_valid_id(shared, base_station_base::owner(ss))
        {
            return false;
        }
        s.src = Source::town(town::index(base_station_base::town(ss)));
        s.dst = Source::town(town::index(base_station_base::town(sd)));
        s.awarded = base_station_base::owner(ss);
        true
    }
}

/// [`subsidies`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_subsidies(s: &Services) {
    subsidies(s);
}

/// `SLV_165`'s town statements: set the default cargo requirement for town growth.
#[expect(unsafe_code, reason = "field access of the live towns")]
fn town_goals(s: &Services) {
    let set_goal = |t: *mut Town, effect: TownAcceptanceEffect, goal| {
        if find_first_cargo_with_town_acceptance_effect(effect).is_some() {
            // SAFETY: A live item, to which no reference is held.
            unsafe { (*t).goal[usize::from(effect.to_underlying())] = goal };
        }
    };
    for t in TOWN_POOL.iter() {
        match s.settings().landscape() {
            LandscapeType::Arctic => {
                set_goal(t, TownAcceptanceEffect::TAE_FOOD, TOWN_GROWTH_WINTER);
            }

            LandscapeType::Tropic => {
                set_goal(t, TownAcceptanceEffect::TAE_FOOD, TOWN_GROWTH_DESERT);
                set_goal(t, TownAcceptanceEffect::TAE_WATER, TOWN_GROWTH_DESERT);
            }

            _ => {}
        }
    }
}

/// [`town_goals`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_goals(s: &Services) {
    town_goals(s);
}

/// `SLV_198`: convert towns `growth_rate` and `grow_counter` to ticks.
#[expect(unsafe_code, reason = "field access of the live towns")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "grow_counter takes the int sum"
)]
fn town_growth_ticks() {
    for t in TOWN_POOL.iter() {
        // SAFETY: A live item, to which no other reference is held; the borrow ends here.
        let t = unsafe { &mut *t };
        /* 0x8000 = TOWN_GROWTH_RATE_CUSTOM previously */
        if t.growth_rate & 0x8000 != 0 {
            t.flags.set(TownFlag::CustomGrowth);
        }
        if t.growth_rate != TOWN_GROWTH_RATE_NONE {
            t.growth_rate = town_ticks_to_game_ticks(t.growth_rate & !0x8000);
        }
        /* Add t->index % TOWN_GROWTH_TICKS to spread growth across ticks. */
        t.grow_counter = (i32::from(town_ticks_to_game_ticks(t.grow_counter))
            + i32::from(t.index.base()) % TOWN_GROWTH_TICKS) as u16;
    }
}

/// [`town_growth_ticks`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_town_growth_ticks() {
    town_growth_ticks();
}

/// `SLV_2`: in very old versions, size of train stations was stored differently.
/// They had swapped width and height if station was built along the Y axis.
/// TTO and TTD used 3 bits for width/height, while `OpenTTD` used 4.
/// Because the data stored by `TTDPatch` are unusable for rail stations > 7x7,
/// recompute the width and height. Doing this unconditionally for all old
/// savegames simplifies the code.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the original's int differences, uint maxima and uint16_t members"
)]
fn rail_station_sizes(s: &Services) {
    for st in Station::iterate(s) {
        let area = base_station_base::train_station(st);
        base_station_base::set_train_station(st, TileArea { w: 0, h: 0, ..area });
    }
    let w = World::new(s);
    let map = w.dimensions;
    for t in Map::iterate(w.types.count()) {
        if !w.is_tile_type(t, TileType::MP_STATION) {
            continue;
        }
        if World::byte(w.types.m5(t)) > 7 {
            continue; // is it a rail station tile?
        }
        let st = Station::get(s, StationID::from_base(World::word(w.types.m2(t))));
        let mut area = base_station_base::train_station(st);
        native_assert!(area.tile != TileIndex::from_base(0));
        let dx = map.tile_x(t) as i32 - map.tile_x(area.tile) as i32;
        let dy = map.tile_y(t) as i32 - map.tile_y(area.tile) as i32;
        native_assert!(dx >= 0 && dy >= 0);
        area.w = u32::from(area.w).max((dx + 1) as u32) as u16;
        area.h = u32::from(area.h).max((dy + 1) as u32) as u16;
        base_station_base::set_train_station(st, area);
    }
}

/// [`rail_station_sizes`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_rail_station_sizes(s: &Services) {
    rail_station_sizes(s);
}

/// `SLV_84`: the old custom names of the stations.
fn station_names(s: &Services) {
    for st in Station::iterate(s) {
        let name = copy_from_old_name(base_station_base::string_id(st));
        base_station_base::set_name(st, ByteSpan::of(&name));
        /* generating new name would be too much work for little effect, use the station name fallback */
        if !name.is_empty() {
            base_station_base::set_string_id(st, STR_SV_STNAME_FALLBACK);
        }
    }
}

/// [`station_names`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_names(s: &Services) {
    station_names(s);
}

/// `SLV_106`: no station is determined by 'tile == `INVALID_TILE`' now (instead of '0').
fn no_station_tiles(s: &Services) {
    let zero = TileIndex::from_base(0);
    for st in Station::iterate(s) {
        let airport = Airport::area(st);
        if airport.tile == zero {
            Airport::set_area(
                st,
                TileArea {
                    tile: TileIndex::INVALID_TILE,
                    ..airport
                },
            );
        }
        let train_station = base_station_base::train_station(st);
        if train_station.tile == zero {
            base_station_base::set_train_station(
                st,
                TileArea {
                    tile: TileIndex::INVALID_TILE,
                    ..train_station
                },
            );
        }
    }
}

/// [`no_station_tiles`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_no_station_tiles(s: &Services) {
    no_station_tiles(s);
}

/// `AfterLoadGame`'s loop over the station tiles, which every load runs: the owner check, the
/// spread rectangles, the road stops before `SLV_6` and the phantom oil rigs.
#[expect(
    unsafe_code,
    reason = "extends the live records' rectangles and deletes oil rigs"
)]
fn station_tiles(s: &Services) -> Result<(), &'static CStr> {
    let w = World::new(s);
    let catchment = Ctx::from_world(&w);
    for t in Map::iterate(w.types.count()) {
        if w.kind(t) != TileType::MP_STATION {
            continue;
        }
        let bst = BaseStation::get_by_tile(&w, t);

        /* Sanity check */
        if !w.is_buoy(t) && base_station_base::owner(bst) != w.owner(t) {
            return Err(c"Wrong owner for station tile");
        }

        /* Set up station spread */
        // SAFETY: The tile's live record, which nothing else borrows for the call.
        unsafe { &mut *base_station_base::rect(bst) }.before_add_tile(
            t,
            StationRectMode::ADD_FORCE,
            &catchment,
        );

        /* Waypoints don't have road stops/oil rigs in the old format */
        if !Station::is_expected(bst) {
            continue;
        }
        let st = Station::from(bst);

        match w.get_station_type(t) {
            r#type @ (StationType::Truck | StationType::Bus) => {
                if version_before(SaveLoadVersion::SLV_6) {
                    /* Before version 5 you could not have more than 250 stations.
                     * Version 6 adds large maps, so you could only place 253*253
                     * road stops on a map (no freeform edges) = 64009. So, yes
                     * someone could in theory create such a full map to trigger
                     * this assertion, it's safe to assume that's only something
                     * theoretical and does not happen in normal games. */
                    native_assert!(ROADSTOP_POOL.can_allocate(1));

                    /* From this version on there can be multiple road stops of the
                     * same type per station. Convert the existing stops to the new
                     * internal data structure. */
                    let rs = RoadStop::create(s, t);

                    if r#type == StationType::Truck {
                        base_station_base::set_truck_stops(st, rs);
                    } else {
                        base_station_base::set_bus_stops(st, rs);
                    }
                }
            }

            StationType::Oilrig => {
                /* The internal encoding of oil rigs was changed twice.
                 * It was 3 (till 2.2) and later 5 (till 5.1).
                 * DeleteOilRig asserts on the correct type, and
                 * setting it unconditionally does not hurt.
                 */
                Airport::set_type(
                    Station::get_by_tile(&w, t),
                    AirportTypes::AT_OILRIG.to_underlying(),
                );

                /* Very old savegames sometimes have phantom oil rigs, i.e.
                 * an oil rig which got shut down, but not completely removed from
                 * the map
                 */
                let t1 = w.dimensions.tile_add_xy(t, 0, 1);
                if !w.is_tile_type(t1, TileType::MP_INDUSTRY)
                    || get_industry_gfx(s, t1) != IndustryGfx::GFX_OILRIG_1
                {
                    // SAFETY: The process-lifetime command table. The station dies here, and
                    // the loop does not name it again.
                    unsafe { crate::station_cmd::delete_oil_rig(commands(s), t) };
                }
            }

            _ => {}
        }
    }
    Ok(())
}

/// [`station_tiles`]'s export.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_tiles(s: &Services) -> Corrupt {
    station_tiles(s).map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

/// `SLV_26`: no vehicle type was the last to visit a station.
#[expect(unsafe_code, reason = "a field-sized store to the live stations")]
fn station_last_vehicle_type(s: &Services) {
    for st in Station::iterate(s) {
        write_field!(
            st,
            members.last_vehicle_type,
            VehicleType::VEH_INVALID.to_underlying()
        );
    }
}

/// [`station_last_vehicle_type`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_last_vehicle_type(s: &Services) {
    station_last_vehicle_type(s);
}

/// `SLV_31`: time starts at 0 instead of 1920. Account for this in older games by adding an
/// offset, here to the `build_date` of each station and waypoint.
fn station_build_dates(s: &Services) {
    for st in BaseStation::iterate(s) {
        base_station_base::set_build_date(
            st,
            base_station_base::build_date(st) + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base(),
        );
    }
}

/// [`station_build_dates`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_build_dates(s: &Services) {
    station_build_dates(s);
}

/// `SLV_46`: buoys do now store the owner of the previous water tile, which can never
/// be `OWNER_NONE`. So replace `OWNER_NONE` with `OWNER_WATER`.
fn buoy_tile_owners(s: &Services) {
    let w = World::new(s);
    for wp in Waypoint::iterate(s) {
        let xy = base_station_base::xy(wp);
        if base_station_base::facilities(wp).test(StationFacility::Dock)
            && w.is_tile_owner(xy, Owner::OWNER_NONE)
            && tile_height_in(&w, xy) == 0
        {
            w.set_tile_owner(xy, Owner::OWNER_WATER);
        }
    }
}

/// [`buoy_tile_owners`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_buoy_tile_owners(s: &Services) {
    buoy_tile_owners(s);
}

/// `SLV_57`: added a FIFO queue of vehicles loading at stations.
#[expect(unsafe_code, reason = "appends to the live stations' queues")]
fn fill_loading_queues(s: &Services) {
    for v in vehicles(s) {
        if (v.r#type() != VehicleType::VEH_TRAIN || v.is_front_engine()) // for all locs
            && !v.vehstatus().any(VehStates::from_element(VehState::Stopped).with(VehStates::from_element(VehState::Crashed))) // not stopped or crashed
            && v.current_order().is_type(OrderType::OT_LOADING)
        // loading
        {
            // SAFETY: The station the vehicle loads at, whose queue nothing borrows.
            unsafe {
                loading_vehicles_push_back(Station::get(s, v.last_station_visited()), v.0.as_ptr());
            }

            /* The loading finished flag is *only* set when actually completely
             * finished. Because the vehicle is loading, it is not finished. */
            v.set_vehicle_flag(VehicleFlag::LoadingFinished, false);
        }
    }
}

/// [`fill_loading_queues`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_fill_loading_queues(s: &Services) {
    fill_loading_queues(s);
}

/// `SLV_59`: for some reason non-loading vehicles could be in the station's loading vehicle
/// list.
#[expect(unsafe_code, reason = "edits the live stations' queues")]
fn clean_loading_queues(s: &Services) {
    for st in Station::iterate(s) {
        // SAFETY: The live station's queue, whose entries hold live vehicles; an erased entry is
        // not named again.
        unsafe {
            let mut iter = loading_vehicles_begin(st);
            while !iter.is_null() {
                let v = VehicleRef::of(loading_vehicles_value(iter));
                iter = if v.current_order().is_type(OrderType::OT_LOADING) {
                    loading_vehicles_next(iter)
                } else {
                    loading_vehicles_erase(st, iter)
                };
            }
        }
    }
}

/// [`clean_loading_queues`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_clean_loading_queues(s: &Services) {
    clean_loading_queues(s);
}

/// `SLV_74`: a cargo with some waiting has a rating.
#[expect(unsafe_code, reason = "field-sized stores to the live goods entries")]
fn goods_ratings(s: &Services) {
    for st in Station::iterate(s) {
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let ge = base_station_base::goods(st, cargo);
            write_field!(ge, last_speed, 0);
            if GoodsEntry::available_count(ge) != 0 {
                let mut status = GoodsEntry::status(ge);
                status.set(goods_entry::State::Rating);
                set_goods_status(ge, status);
            }
        }
    }
}

/// [`goods_ratings`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_goods_ratings(s: &Services) {
    goods_ratings(s);
}

/// `SLV_103`: station can get named based on an industry type, but the current ones
/// are not, so mark them as if they are not named by an industry.
fn station_industry_names(s: &Services) {
    for st in Station::iterate(s) {
        base_station_base::set_indtype(st, IndustryType::IT_INVALID);
    }
}

/// [`station_industry_names`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_industry_names(s: &Services) {
    station_industry_names(s);
}

/// `SLV_114`: there could be (deleted) stations with invalid owner, set owner to OWNER NONE.
/// The conversion affects oil rigs and buoys too, but it doesn't matter as
/// they have `st->owner == OWNER_NONE` already.
fn station_owners(s: &Services) {
    for st in Station::iterate(s) {
        if !crate::company_base::is_valid_id(s, base_station_base::owner(st)) {
            base_station_base::set_owner(st, Owner::OWNER_NONE);
        }
    }
}

/// [`station_owners`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_owners(s: &Services) {
    station_owners(s);
}

/// `SLV_124`, from `SLV_1`: the train station tile area was added, but for really old
/// (`TTDPatch`) it's already valid.
fn waypoint_areas(s: &Services) {
    for wp in Waypoint::iterate(s) {
        let area = if base_station_base::facilities(wp).test(StationFacility::Train) {
            TileArea::new(base_station_base::xy(wp), 1, 1)
        } else {
            TileArea::new(TileIndex::INVALID_TILE, 0, 0)
        };
        base_station_base::set_train_station(wp, area);
    }
}

/// [`waypoint_areas`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_waypoint_areas(s: &Services) {
    waypoint_areas(s);
}

/// `SLV_139`: oilrig was moved from id 15 to 9.
fn oil_rig_type(s: &Services) {
    for st in Station::iterate(s) {
        if Airport::tile(st) != TileIndex::INVALID_TILE && Airport::r#type(st) == 15 {
            Airport::set_type(st, AirportTypes::AT_OILRIG.to_underlying());
        }
    }
}

/// [`oil_rig_type`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_oil_rig_type(s: &Services) {
    oil_rig_type(s);
}

/// `SLV_140`: the airports' areas get the size of their spec.
#[expect(unsafe_code, reason = "field-sized loads of the airports' specs")]
fn airport_sizes(s: &Services) {
    for st in Station::iterate(s) {
        let area = Airport::area(st);
        if area.tile != TileIndex::INVALID_TILE {
            let spec = station_airport_get_spec(st, crate::newgrf_airport::runtime());
            let (w, h) = (read_field!(spec, size_x), read_field!(spec, size_y));
            Airport::set_area(
                st,
                TileArea {
                    w: u16::from(w),
                    h: u16::from(h),
                    ..area
                },
            );
        }
    }
}

/// [`airport_sizes`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_airport_sizes(s: &Services) {
    airport_sizes(s);
}

/// `SLV_145`: airports were not rotated before.
fn airport_rotation(s: &Services) {
    for st in Station::iterate(s) {
        if base_station_base::facilities(st).test(StationFacility::Airport) {
            Airport::set_rotation(st, Direction::DIR_N);
        }
    }
}

/// [`airport_rotation`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_airport_rotation(s: &Services) {
    airport_rotation(s);
}

/// `SLV_161`, from `SLV_145`: before savegame version 161, persistent storages were not stored
/// in a pool.
#[expect(unsafe_code, reason = "deletes the airports' empty storages")]
fn airport_storages(s: &Services) {
    for st in Station::iterate(s) {
        if !base_station_base::facilities(st).test(StationFacility::Airport) {
            continue;
        }
        let psa = Airport::psa(st);
        native_assert!(!psa.is_null());
        // SAFETY: `STNN` gave the live airport a live storage.
        let Some(storage) = (unsafe { PersistentStorageRef::of_shell(psa) }) else {
            crate::services_assert::not_reached()
        };

        /* Check if the old storage was empty. */
        let is_empty = (0..PersistentStorageRef::SIZE).all(|i| storage.get_value(i) == 0);

        if is_empty {
            (s.sprite_groups().storage().delete_storage)(psa);
            Airport::set_psa(st, std::ptr::null_mut());
        } else {
            // SAFETY: The process-wide manager, under the module's contract.
            let grfid = unsafe { (*airport_mngr()).get_grfid(u16::from(Airport::r#type(st))) };
            storage.set_grfid(grfid);
        }
    }
}

/// [`airport_storages`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_airport_storages(s: &Services) {
    airport_storages(s);
}

/// Before `SLV_SERVE_NEUTRAL_INDUSTRIES`: link oil rigs to their industry and back.
#[expect(unsafe_code, reason = "a field-sized store to the live industries")]
fn oil_rig_links(s: &Services) {
    let w = World::new(s);
    for st in Station::iterate(s) {
        let xy = base_station_base::xy(st);
        if w.is_tile_type(xy, TileType::MP_STATION) && w.is_oil_rig(xy) {
            /* Industry tile is always adjacent during construction by TileDiffXY(0, 1) */
            let ind = industry::get_by_tile(&w.types, xy + w.dimensions.diff(0, 1));
            base_station_base::set_industry(st, ind);
            write_field!(ind, neutral_station, st);
        }
    }
}

/// [`oil_rig_links`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_oil_rig_links(s: &Services) {
    oil_rig_links(s);
}

/// From `SLV_SERVE_NEUTRAL_INDUSTRIES`: link neutral station back to industry, as this is not
/// saved.
fn neutral_station_industries() {
    for ind in INDUSTRY_POOL.iter() {
        let st = industry::neutral_station(ind);
        if !st.is_null() {
            base_station_base::set_industry(Station::from(st), ind);
        }
    }
}

/// [`neutral_station_industries`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_neutral_station_industries() {
    neutral_station_industries();
}

/// `SLV_182`: blocked tiles could be reserved due to a bug, which causes
/// other places to assert upon e.g. station reconstruction.
fn blocked_station_reservations(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.has_station_tile_rail(t) && w.is_station_tile_blocked(t) {
            w.set_rail_station_reservation(t, false);
        }
    }
}

/// [`blocked_station_reservations`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_blocked_station_reservations(s: &Services) {
    blocked_station_reservations(s);
}

/// `SLV_MULTITILE_DOCKS`: update structures for multitile docks.
#[expect(unsafe_code, reason = "extends the live stations' dock areas")]
fn multitile_docks(s: &Services) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        /* Clear docking tile flag from relevant tiles as it
         * was not previously cleared. */
        if w.is_tile_type(t, TileType::MP_WATER)
            || w.is_tile_type(t, TileType::MP_RAILWAY)
            || w.is_tile_type(t, TileType::MP_STATION)
            || w.is_tile_type(t, TileType::MP_TUNNELBRIDGE)
        {
            w.set_docking_tile(t, false);
        }
        /* Add docks and oilrigs to Station::ship_station. */
        if w.is_tile_type(t, TileType::MP_STATION) && (w.is_dock(t) || w.is_oil_rig(t)) {
            let ship_station = base_station_base::ship_station(Station::get_by_tile(&w, t));
            // SAFETY: The tile's live station; the borrow ends with the call.
            unsafe { &mut *ship_station }.add(t, w.dimensions);
        }
    }
}

/// [`multitile_docks`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_multitile_docks(s: &Services) {
    multitile_docks(s);
}

/// `SLV_REPAIR_OBJECT_DOCKING_TILES`: placing objects on docking tiles was not updating
/// adjacent station's docking tiles.
#[expect(unsafe_code, reason = "reads the live stations' dock areas")]
fn station_docking_tiles(s: &Services) {
    for st in Station::iterate(s) {
        // SAFETY: The live station; the borrow ends with the load.
        if unsafe { (*base_station_base::ship_station(st)).tile } != TileIndex::INVALID_TILE {
            update_station_docking_tiles(commands(s), st);
        }
    }
}

/// [`station_docking_tiles`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_docking_tiles(s: &Services) {
    station_docking_tiles(s);
}

/// `SLV_127`: station acceptance is some kind of cache.
#[expect(unsafe_code, reason = "recomputes the live stations' acceptance")]
fn station_acceptance(s: &Services) {
    let catchment = Ctx::from_shared(s);
    for st in Station::iterate(s) {
        // SAFETY: The live station, and the catchment table's process-lifetime station table.
        unsafe { update_station_acceptance(st, false, &*catchment.c.station) };
    }
}

/// [`station_acceptance`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_station_acceptance(s: &Services) {
    station_acceptance(s);
}

#[cfg(test)]
mod tests {
    use super::{road_type_bits, semaphore_bit};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::services::Services;
    use crate::tile_type::{TileIndex, TileType};

    /// A 2 by 2 map of `(kind, m2, m3, m4, m5)` tiles, asserting, and a shared table over it.
    fn map(tiles: [(TileType, u16, u8, u8, u8); 4]) -> &'static Services {
        let base: Box<[BaseTileLayout]> = tiles
            .iter()
            .map(|&(kind, m2, m3, m4, m5)| BaseTileLayout {
                r#type: kind.to_underlying() << 4,
                height: 0,
                m2,
                m1: 0,
                m3,
                m4,
                m5,
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        Box::leak(Box::new(Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        }))
    }

    /// `(m2, m3, m4, m5, m7)` of a tile of the fixture map.
    fn fields(s: &Services, t: u32) -> (u16, u8, u8, u8, u8) {
        let w = crate::map_func::World::new(s);
        let t = TileIndex::from_base(t);
        let m = &w.types;
        (
            crate::map_func::World::word(m.m2(t)),
            crate::map_func::World::byte(m.m3(t)),
            crate::map_func::World::byte(m.m4(t)),
            crate::map_func::World::byte(m.m5(t)),
            crate::map_func::World::byte(m.m7(t)),
        )
    }

    /// `SLV_21` from `SLV_15`, each arm against the original body: a depot clears `m3` bit 6
    /// and keeps `m4`; plain rail clears `m4` bits 4..7; a PBS semaphore signal (`m2` bits 2
    /// and 3) becomes a combo signal (`SB(m2, 0, 2, SIGTYPE_COMBO)`), keeps the semaphore
    /// variant in bit 2 and clears bit 3, and clears `m4` bits 4..7; a station clears `m3`
    /// bit 6. No later conversion runs, so each cleared field is seen as this one leaves it.
    #[test]
    fn semaphore_bit_clears_each_arm_s_fields() {
        if crate::services_assert::isolate_test_record(
            "afterload::tests::semaphore_bit_clears_each_arm_s_fields",
        ) {
            return;
        }
        let s = map([
            (TileType::MP_RAILWAY, 0, 0x45, 0xF3, 0xC0),
            (TileType::MP_RAILWAY, 0, 0x45, 0xF5, 0x01),
            (TileType::MP_RAILWAY, 0x0E, 0x80, 0xF2, 0x41),
            (TileType::MP_STATION, 0, 0x47, 0xF1, 0x00),
        ]);
        semaphore_bit(s);
        assert_eq!(fields(s, 0), (0, 0x05, 0xF3, 0xC0, 0));
        assert_eq!(fields(s, 1), (0, 0x45, 0x05, 0x01, 0));
        assert_eq!(fields(s, 2), (0x07, 0x80, 0x02, 0x41, 0));
        assert_eq!(fields(s, 3), (0, 0x07, 0xF1, 0x00, 0));
        assert_eq!(crate::services_assert::take_failure_count(), 0);
    }

    /// `SLV_61` rejects road tile type 3 at the tile that has it, after moving its bits into
    /// `m5` bits 6..7, as the original's `SlErrorCorrupt` does: the road before it is
    /// converted (`m4` from `m5`'s road bits, `m7` bits 6..7 set to 1), the one after is not.
    #[test]
    fn road_type_bits_rejects_road_tile_type_3_where_the_original_throws() {
        if crate::services_assert::isolate_test_record(
            "afterload::tests::road_type_bits_rejects_road_tile_type_3_where_the_original_throws",
        ) {
            return;
        }
        let s = map([
            (TileType::MP_ROAD, 0, 0, 0xF0, 0x05),
            (TileType::MP_ROAD, 0, 0, 0, 0x30),
            (TileType::MP_ROAD, 0, 0, 0, 0x05),
            (TileType::MP_CLEAR, 0, 0, 0, 0),
        ]);
        assert_eq!(road_type_bits(s, false), Err(c"Invalid road tile type"));
        assert_eq!(fields(s, 0), (0, 0, 0x05, 0x05, 0x40));
        assert_eq!(fields(s, 1), (0, 0, 0, 0xF0, 0));
        assert_eq!(fields(s, 2), (0, 0, 0, 0x05, 0));
        assert_eq!(crate::services_assert::take_failure_count(), 0);
    }

    use super::{
        LandscapeType, SUBSIDY_POOL, Source, StationFacility, StationID, TOWN_POOL,
        TownAcceptanceEffect, TownFlag, TownLayout, base_station_base, road_owners, statue_towns,
        town_goals, town_growth_ticks, town_layouts, update_exclusive_rights,
    };
    use super::{count_objects, make_objects, object_colours, object_types_to_pool};
    use crate::cargo_registry::TestCargoRegistry;
    use crate::cargo_type::CargoType;
    use crate::cargotype::CargoSpec;
    use crate::company_type::{CompanyID, Owner};
    use crate::map_func::fixture::TestMap;
    use crate::object_base::{Object, ObjectRef};
    use crate::object_type::ObjectType;
    use crate::pool::RecordPool;
    use crate::settings_type::SettingAddresses;
    use crate::source_type::SourceID;
    use crate::station_type::StationFacilities;
    use crate::town::record::fixture::TestTowns;
    use crate::town_type::TownID;
    use std::cell::{Cell, RefCell};

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        /// The tiles `MakeClear` cleared.
        static CLEARED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        /// The number of `Random` draws.
        static DRAWS: Cell<u32> = const { Cell::new(0) };
        /// The fixture map's water regions.
        static REGIONS: RefCell<crate::water_regions::Regions> =
            RefCell::new(crate::water_regions::Regions::new(64, 64));
    }
    /// The draws 0xF5, 0xF6 and so on, whose low nibbles are 5, 6 and so on.
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        DRAWS.set(DRAWS.get() + 1);
        0xF4 + DRAWS.get()
    }
    extern "C" fn mark_dirty(_: u32) {}
    extern "C" fn make_clear(tile: u32, _: crate::clear_map::ClearGround, _: u32) {
        CLEARED.with_borrow_mut(|tiles| tiles.push(tile));
    }
    extern "C" fn water_regions() -> *mut crate::water_regions::Regions {
        REGIONS.with(RefCell::as_ptr)
    }
    extern "C" fn water_services() -> *const crate::water::WaterServices {
        static CLEAR: crate::ground::ClearServices = crate::ground::ClearServices {
            make_clear,
            ..crate::test_tables::CLEAR_GROUND
        };
        static WATER: crate::game_state::GameState<crate::water::WaterServices> =
            crate::game_state::GameState::new(crate::water::WaterServices {
                aircraft: std::ptr::null(),
                clear: &raw const CLEAR,
                commands: std::ptr::null(),
                company: std::ptr::null(),
                cost: std::ptr::null(),
                rail: std::ptr::null(),
                rail_commands: std::ptr::null(),
                road: std::ptr::null(),
                set_tree_ground: crate::test_tables::unreachable3,
                signal_context: crate::test_tables::unreachable0,
                train: std::ptr::null(),
                vehicles: std::ptr::null(),
                water_regions,
            });
        WATER.get()
    }
    /// Companies 0 and 1; company 1's default livery is `COLOUR_GREEN` with `COLOUR_RED`.
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
        thread_local! {
            static IDENTITY: &'static crate::company_identity::Services = {
                let companies = crate::test_kit::TestCompanies::new().leak();
                companies.add(CompanyID::from_base(0), |_| {});
                companies.add(CompanyID::from_base(1), |c| {
                    c.livery[0].colour1 = crate::gfx_type::Colours::COLOUR_GREEN;
                    c.livery[0].colour2 = crate::gfx_type::Colours::COLOUR_RED;
                });
                companies.identity(&crate::test_tables::COMPANY_IDENTITY)
            };
        }
        IDENTITY.with(|i| *i)
    }

    const HQ: u32 = 130;
    /// Before the HQ in the map, so that the HQ's object is not object 0.
    const STATUE: u32 = 120;
    const TRANSMITTER: u32 = 150;

    /// A 64 by 64 map of a save before `SLV_147`: an HQ over four tiles with their offsets, a
    /// statue of town 0 and a transmitter, each with 0b1010 as animation state in `m6`.
    fn old_objects() -> TestMap {
        let mut map = TestMap::new(6, 6).with_shared(|s| {
            s.company_identity = company_identity;
            s.mark_dirty = mark_dirty;
            s.random = random;
            s.water_services = water_services;
        });
        for (tile, r#type, offset, m2) in [
            (HQ, ObjectType::OBJECT_HQ, 0x00, 0),
            (HQ + 1, ObjectType::OBJECT_HQ, 0x01, 0),
            (HQ + 64, ObjectType::OBJECT_HQ, 0x10, 0),
            (HQ + 65, ObjectType::OBJECT_HQ, 0x11, 0),
            (STATUE, ObjectType::OBJECT_STATUE, 0, 0),
            (TRANSMITTER, ObjectType::OBJECT_TRANSMITTER, 0, 0),
        ] {
            let t = TileIndex::from_base(tile);
            map.set_tile_type(t, TileType::MP_OBJECT);
            map.set_m2(t, m2);
            map.set_m3(t, offset);
            map.set_m5(t, u8::try_from(r#type.base()).unwrap());
            map.set_m6(t, 0b1110_1011);
        }
        map
    }
    /// The index in `m2`, `m3`, `m5` and `m6` of the tile `t`.
    fn tile_fields(map: &TestMap, t: u32) -> (u16, u8, u8, u8) {
        use crate::map_func::World;
        let t = TileIndex::from_base(t);
        map.with_world(|w| {
            (
                World::word(w.types.m2(t)),
                World::byte(w.types.m3(t)),
                World::byte(w.types.m5(t)),
                World::byte(w.types.m6(t)),
            )
        })
    }
    /// Each object's tile, width, height and town.
    fn made(pool: &RecordPool<Object>) -> Vec<(u32, u16, u16, u16)> {
        pool.iter()
            .map(ObjectRef)
            .map(|o| {
                let ta = o.location();
                (
                    ta.tile.base(),
                    ta.w,
                    ta.h,
                    crate::town::index(o.town()).base(),
                )
            })
            .collect()
    }
    /// The two towns: town 1 beside the objects, town 0 far from them.
    struct Towns {
        shared: crate::services::Services,
        _towns: TestTowns,
    }
    impl Towns {
        fn new(map: &TestMap) -> Self {
            let towns = TestTowns::new();
            for (id, tile) in [(0, 64 * 60 + 60), (1, 64 * 2 + 20)] {
                towns.add_at(id, |t| t.xy = TileIndex::from_base(tile));
                crate::town::spatial::insert(map.shared(), TownID::from_base(id));
            }
            Self {
                shared: *map.shared(),
                _towns: towns,
            }
        }
    }
    impl Drop for Towns {
        fn drop(&mut self) {
            for id in 0..2 {
                crate::town::spatial::remove(&self.shared, TownID::from_base(id));
            }
        }
    }

    /// `SLV_147`, `SLV_148`, `SLV_186` and the count over one old map. Each root tile gets an
    /// object of its size and town, the statue's by its `m2` and the others' the closest one;
    /// offset tiles take their root's index and the animation state moves to `m3`. The colours
    /// are one draw's low nibble for each object of no owner, in slot order, else the owner's
    /// primary livery colour. `m5` then moves into `type`, and the count adds each object to
    /// the one its creation counted.
    #[test]
    fn old_object_tiles_become_objects() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::objects::reset_type_counts();
        let map = old_objects();
        let towns = Towns::new(&map);
        let pool = RecordPool::small(8);
        assert!(make_objects(map.shared(), &pool));
        assert_eq!(
            made(&pool),
            [(STATUE, 1, 1, 0), (HQ, 2, 2, 1), (TRANSMITTER, 1, 1, 1)]
        );
        let today = crate::timer_game_common::calendar_date();
        for o in pool.iter().map(ObjectRef) {
            assert!(o.r#type() == ObjectType::INVALID_OBJECT_TYPE && o.build_date() == today);
        }
        for (tile, index, r#type) in [
            (HQ, 1, 4),
            (HQ + 1, 1, 4),
            (HQ + 64, 1, 4),
            (HQ + 65, 1, 4),
            (STATUE, 0, 2),
            (TRANSMITTER, 2, 0),
        ] {
            assert_eq!(
                tile_fields(&map, tile),
                (index, 0b1010, r#type, 0b1100_0011)
            );
        }
        // A map whose save held objects is left alone.
        assert!(make_objects(map.shared(), &pool));
        assert_eq!(pool.num_items(), 3);

        for (tile, owner) in [
            (HQ, Owner::OWNER_NONE),
            (STATUE, CompanyID::from_base(1)),
            (TRANSMITTER, Owner::OWNER_NONE),
        ] {
            map.with_world(|w| w.set_tile_owner(TileIndex::from_base(tile), owner));
        }
        DRAWS.set(0);
        object_colours(map.shared(), &pool);
        assert_eq!(DRAWS.get(), 2);
        let green = crate::gfx_type::Colours::COLOUR_GREEN.to_underlying();
        assert_eq!(
            pool.iter()
                .map(|o| ObjectRef(o).colour())
                .collect::<Vec<_>>(),
            [green, 5, 6]
        );

        object_types_to_pool(map.shared(), &pool);
        assert_eq!(
            pool.iter()
                .map(|o| ObjectRef(o).r#type())
                .collect::<Vec<_>>(),
            [
                ObjectType::OBJECT_STATUE,
                ObjectType::OBJECT_HQ,
                ObjectType::OBJECT_TRANSMITTER
            ]
        );
        assert_eq!(tile_fields(&map, HQ + 65).2, 0);
        count_objects(&pool);
        for (r#type, count) in [(0, 2), (1, 0), (2, 2), (4, 2)] {
            assert_eq!(
                crate::objects::get_type_count(ObjectType::from_base(r#type)),
                count,
                "type {type}"
            );
        }
        crate::objects::reset_type_counts();
        drop(towns);
        pool.clean();
    }

    /// `SLV_147` with a full pool stops at the object that does not fit, with the tiles before
    /// it converted; with no town it clears every object tile and makes nothing.
    #[test]
    fn old_object_tiles_without_room_or_town() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::objects::reset_type_counts();
        let map = old_objects();
        let towns = Towns::new(&map);
        let pool = RecordPool::small(2);
        assert!(!make_objects(map.shared(), &pool));
        assert_eq!(made(&pool), [(STATUE, 1, 1, 0), (HQ, 2, 2, 1)]);
        assert_eq!(tile_fields(&map, HQ + 1).0, 1);
        assert_eq!(tile_fields(&map, TRANSMITTER), (0, 0b1010, 0, 0b1100_0011));
        // The HQ's tiles below its first row come after the tile that did not fit.
        assert_eq!(tile_fields(&map, HQ + 64).1, 0x10);
        drop(towns);
        pool.clean();
        crate::objects::reset_type_counts();

        let map = old_objects();
        let animated = crate::animated_tile::Services {
            construction: std::ptr::null(),
            industries: std::ptr::null(),
            industry_tiles: std::ptr::null(),
            shared: map.shared(),
            town: std::ptr::null(),
        };
        let previous = crate::animated_tile::exchange(&raw const animated);
        assert!(make_objects(map.shared(), &pool));
        crate::animated_tile::exchange(previous);
        assert_eq!(
            CLEARED.take(),
            [STATUE, HQ, HQ + 1, TRANSMITTER, HQ + 64, HQ + 65]
        );
        assert_eq!(pool.num_items(), 0);
    }

    /// `m1` to `m7` of the tile `t`, as `[m1, m2, m3, m4, m5, m6, m7]`.
    fn all_fields(map: &TestMap, t: u32) -> [u16; 7] {
        use crate::map_func::World;
        let t = TileIndex::from_base(t);
        map.with_world(|w| {
            let m = &w.types;
            let byte = |field| u16::from(World::byte(field));
            [
                byte(m.m1(t)),
                World::word(m.m2(t)),
                byte(m.m3(t)),
                byte(m.m4(t)),
                byte(m.m5(t)),
                byte(m.m6(t)),
                byte(m.m7(t)),
            ]
        })
    }
    /// Make `t` a `kind` tile of `[m1, m2, m3, m4, m5, m6, m7]`.
    fn set_all_fields(map: &mut TestMap, t: u32, kind: TileType, fields: [u16; 7]) {
        let t = TileIndex::from_base(t);
        let [m1, m2, m3, m4, m5, m6, m7] = fields;
        let byte = |field: u16| u8::try_from(field).unwrap();
        map.set_tile_type(t, kind);
        let _ = map.with_world(|w| w.types.set_m1(t, byte(m1)));
        map.set_m2(t, m2);
        map.set_m3(t, byte(m3));
        map.set_m4(t, byte(m4));
        map.set_m5(t, byte(m5));
        map.set_m6(t, byte(m6));
        map.set_m7(t, byte(m7));
    }

    /// `SLV_114` of a save from `SLV_61`, whose pre-NRT road type bits move to `m7` bits 6 and 7
    /// and which has no old bridges, worked from the original for each road tile type, a road stop,
    /// a tunnel and a bridge. A road without a town owner gets the closest town.
    #[test]
    fn road_owners_moves_each_tile_s_fields() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut map = TestMap::new(6, 6);
        let _towns = Towns::new(&map);
        let cases = [
            // A company's road: the closest town, snow, ground 4, road works 5, tram bits 9 of
            // company 3 and road bits 10.
            (
                TileType::MP_ROAD,
                [0, 9, 0xC5, 0x9A, 0x03, 0, 0x60],
                [0, 1, 0x39, 0, 0x0A, 0x20, 0xE5],
            ),
            // The town's own road keeps its town.
            (
                TileType::MP_ROAD,
                [0x0F, 9, 0, 0x0F, 0, 0x38, 0x20],
                [0x0F, 9, 0, 0, 0x0F, 0, 0x40],
            ),
            // A level crossing of company 2's road, on the Y axis and occupied.
            (
                TileType::MP_ROAD,
                [0, 9, 0x2C, 0x62, 0x4B, 0, 0x80],
                [0, 1, 0xBC, 0, 0x6B, 0x10, 0x02],
            ),
            // A road depot takes no town.
            (
                TileType::MP_ROAD,
                [0, 9, 0x80, 0x07, 0x80, 0, 0x20],
                [0, 9, 0x80, 0, 0x80, 0, 0x60],
            ),
            // A bus stop on a town's road, and a truck stop on its station owner's.
            (
                TileType::MP_STATION,
                [4, 9, 0x02, 0x07, 0, 0x1C, 0],
                [4, 9, 0x42, 0, 0, 0x1C, 0x8F],
            ),
            (
                TileType::MP_STATION,
                [4, 9, 0x01, 0x07, 0, 0x10, 0x20],
                [4, 9, 0x41, 0, 0, 0x10, 0x64],
            ),
            // A rail station keeps everything.
            (
                TileType::MP_STATION,
                [4, 9, 0x01, 0x07, 0, 0, 0x20],
                [4, 9, 0x01, 0x07, 0, 0, 0x20],
            ),
            // A road tunnel of nobody, whose tram owner is the town.
            (
                TileType::MP_TUNNELBRIDGE,
                [0x10, 0x50, 0x03, 0x80, 0x04, 0x03, 0],
                [0x10, 0, 0xF3, 0, 0x04, 0x17, 0xF0],
            ),
            // A rail bridge moves its type and snow alone.
            (
                TileType::MP_TUNNELBRIDGE,
                [1, 0x30, 0x77, 0, 0x80, 0, 0x2A],
                [1, 0, 0x77, 0, 0x80, 0x0C, 0x0A],
            ),
            // Bit 6 of m5 marks the middle of an old bridge alone, which this save has none of.
            (
                TileType::MP_TUNNELBRIDGE,
                [2, 0, 0, 0x01, 0xC4, 0, 0],
                [2, 0, 0x20, 0, 0xC4, 0, 0x02],
            ),
        ];
        for (tile, &(kind, before, _)) in (130..).zip(&cases) {
            set_all_fields(&mut map, tile, kind, before);
        }
        assert_eq!(road_owners(map.shared(), true, false), Ok(()));
        for (tile, (_, _, after)) in (130..).zip(cases) {
            assert_eq!(all_fields(&map, tile), after, "tile {tile}");
        }
    }

    /// `SLV_114` rejects road tile type 3 at the tile that has it, after its snow bit: the road
    /// before it is converted, the one after is not.
    #[test]
    fn road_owners_rejects_road_tile_type_3_where_the_original_throws() {
        if crate::services_assert::isolate_test_record(
            "afterload::tests::road_owners_rejects_road_tile_type_3_where_the_original_throws",
        ) {
            return;
        }
        let s = map([
            (TileType::MP_ROAD, 0, 0, 0x05, 0),
            (TileType::MP_ROAD, 0, 0x80, 0x03, 0xC0),
            (TileType::MP_ROAD, 0, 0x80, 0x05, 0),
            (TileType::MP_CLEAR, 0, 0, 0, 0),
        ]);
        assert_eq!(road_owners(s, false, false), Err(c"Invalid road tile type"));
        assert_eq!(fields(s, 0), (0, 0, 0, 0x05, 0));
        assert_eq!(fields(s, 1), (0, 0x80, 0x03, 0xC0, 0x20));
        assert_eq!(fields(s, 2), (0, 0x80, 0x05, 0, 0));
        assert_eq!(crate::services_assert::take_failure_count(), 0);
    }

    /// `SLV_4`, minor 1, clears every town's exclusive company, and `SLV_52` stores the closest
    /// town at a statue alone.
    #[test]
    #[expect(unsafe_code, reason = "reads and writes the test's live towns")]
    fn exclusive_rights_are_cleared_and_statues_get_their_closest_town() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut map = old_objects();
        let _towns = Towns::new(&map);
        for t in TOWN_POOL.iter() {
            // SAFETY: The test's live town.
            unsafe { (*t).exclusivity = CompanyID::from_base(3) };
        }
        update_exclusive_rights();
        for t in TOWN_POOL.iter() {
            // SAFETY: As above.
            assert_eq!(unsafe { (*t).exclusivity }, CompanyID::Invalid);
        }

        for tile in [HQ, STATUE, TRANSMITTER] {
            map.set_m2(TileIndex::from_base(tile), 9);
        }
        statue_towns(map.shared());
        assert_eq!(
            [HQ, STATUE, TRANSMITTER].map(|tile| tile_fields(&map, tile).0),
            [9, 1, 9]
        );
    }

    /// `SLV_198`: the custom bit becomes the flag, a disabled growth rate stays disabled, and the
    /// counters become ticks, spread by the town's index and clamped at 930 town ticks.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live towns")]
    fn town_growth_becomes_ticks() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let towns = TestTowns::new();
        let cases = [
            (17, (0x8005, 61), (419, 4356, true)),
            (19, (0xFFFF, 0xFFFF), (0xFFFF, 65_188, true)),
            (71, (7, 0), (559, 70, false)),
        ];
        let added = cases.map(|(index, (rate, counter), _)| {
            towns.add_at(index, |t| {
                t.growth_rate = rate;
                t.grow_counter = counter;
            })
        });
        town_growth_ticks();
        for (t, (index, _, expected)) in added.into_iter().zip(cases) {
            // SAFETY: The test's live town.
            let t = unsafe { &*t };
            let custom = t.flags.test(TownFlag::CustomGrowth);
            assert_eq!((t.growth_rate, t.grow_counter, custom), expected, "{index}");
        }
    }

    /// `SLV_165`: food in the arctic, food and water in the tropics, and nothing elsewhere, each
    /// only where a cargo has the effect.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live town")]
    fn town_goals_follow_the_climate_and_its_cargoes() {
        const WINTER: u32 = 0xFFFF_FFFE;
        const DESERT: u32 = 0xFFFF_FFFF;
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (landscape, effects, water, food) in [
            (LandscapeType::Temperate, &[4, 5][..], 0, 0),
            (LandscapeType::Arctic, &[4, 5], 0, WINTER),
            (LandscapeType::Arctic, &[4], 0, 0),
            (LandscapeType::Tropic, &[4, 5], DESERT, DESERT),
            (LandscapeType::Tropic, &[5], 0, DESERT),
            (LandscapeType::Tropic, &[4], DESERT, 0),
        ] {
            let mut registry = TestCargoRegistry::new();
            for &effect in effects {
                registry = registry.spec(effect, cargo(effect));
            }
            let towns = TestTowns::new();
            let town = towns.add_at(3, |_| {});
            let landscape = landscape.to_underlying();
            let settings = SettingAddresses {
                landscape: &raw const landscape,
                ..SettingAddresses::NULL
            };
            town_goals(&Services {
                settings: &raw const settings,
                ..crate::test_tables::SHARED
            });
            // SAFETY: The test's live town.
            assert_eq!(unsafe { (*town).goal }, [0, 0, 0, 0, water, food]);
            drop(registry);
        }
    }

    /// `SLV_113`: every town takes the setting, or under `TL_RANDOM` the layout of the old hash of
    /// its tile, whose unsigned difference can wrap.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live towns")]
    fn town_layouts_follow_the_setting_or_the_old_hash() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut map = TestMap::new(8, 8);
        let towns = TestTowns::new();
        // Each town's position and the hash's remainder: 0, 1, 2, 3, 5, and 3 of 0xFFFFFFFF.
        let cases = [
            ((0, 0), 1),
            ((16, 0), 0),
            ((32, 0), 1),
            ((48, 0), 2),
            ((64, 0), 0),
            ((64, 80), 2),
        ];
        let added: Vec<_> = (0..)
            .zip(cases)
            .map(|(index, ((x, y), _))| {
                towns.add_at(index, |t| t.xy = TileIndex::from_base(y * 256 + x))
            })
            .collect();
        for setting in [TownLayout::TL_2X2_GRID, TownLayout::TL_RANDOM] {
            let town_layout = setting.to_underlying();
            let settings = SettingAddresses {
                town_layout: &raw const town_layout,
                ..SettingAddresses::NULL
            };
            map = map.with_shared(|s| s.settings = &raw const settings);
            town_layouts(map.shared());
            for (&t, (_, hashed)) in added.iter().zip(cases) {
                let random = setting == TownLayout::TL_RANDOM;
                let expected = if random { hashed } else { 2 };
                // SAFETY: The test's live town.
                assert_eq!(unsafe { (*t).layout }.to_underlying(), expected);
            }
        }
    }

    /// A cargo with town acceptance effect `effect`.
    fn cargo(effect: u8) -> CargoSpec {
        CargoSpec {
            bitnum: effect,
            town_acceptance_effect: TownAcceptanceEffect::from_underlying(effect),
            ..CargoSpec::DEFAULT
        }
    }

    /// `SLV_125`: each kind of offer with valid and with missing ends, and awarded town subsidies
    /// between the stations of one owner, of two, of a dead company, of a waypoint and of a missing
    /// station. An awarded industry subsidy always goes.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live subsidies")]
    fn old_subsidies_become_offers_and_awards_or_go() {
        const PASSENGERS: u8 = 1;
        const MAIL: u8 = 2;
        const GOODS: u8 = 3;
        const FOOD: u8 = 5;
        const COAL: u8 = 0;
        const INDUSTRY: u8 = 0;
        const TOWN: u8 = 1;
        const NOBODY: u8 = 0xFF;
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut registry = TestCargoRegistry::new();
        for effect in [COAL, PASSENGERS, MAIL, GOODS, FOOD] {
            registry = registry.spec(effect, cargo(effect));
        }
        let towns = TestTowns::new();
        let [one, two] = [1, 2].map(|index| towns.add_at(index, |_| {}));
        let industries = crate::industry::record::fixture::TestIndustries::new();
        industries.add_at(3, |_| {});
        let mut stations = crate::test_kit::TestStations::new();
        for (id, owner, town) in [
            (10, 0, one),
            (11, 0, two),
            (12, 1, two),
            (13, 5, one),
            (14, 5, two),
            (15, 0, two),
        ] {
            stations.add(StationID::from_base(id), |st| {
                base_station_base::set_owner(st, Owner::from_base(owner));
                base_station_base::set_town(st, town);
                if id == 15 {
                    let waypoint = StationFacilities::from_element(StationFacility::Waypoint);
                    base_station_base::set_facilities(st, waypoint);
                }
            });
        }
        let shared = Services {
            company_identity,
            station_pool: stations.slot(),
            ..crate::test_tables::SHARED
        };
        let subsidies = crate::subsidy_base::fixture::TestSubsidies::new();
        // Each subsidy's cargo, months and ends, and what it becomes: its months, company, end
        // type and end index, twice.
        let cases = [
            (
                (PASSENGERS, 3, 1, 2),
                Some((9, NOBODY, (TOWN, 1), (TOWN, 2))),
            ),
            ((MAIL, 0, 1, 7), None),
            ((MAIL, 0, 7, 1), None),
            (
                (GOODS, 11, 3, 1),
                Some((1, NOBODY, (INDUSTRY, 3), (TOWN, 1))),
            ),
            ((FOOD, 5, 3, 2), Some((7, NOBODY, (INDUSTRY, 3), (TOWN, 2)))),
            ((GOODS, 5, 1, 1), None),
            ((GOODS, 5, 3, 3), None),
            (
                (COAL, 2, 3, 3),
                Some((10, NOBODY, (INDUSTRY, 3), (INDUSTRY, 3))),
            ),
            ((COAL, 2, 3, 1), None),
            (
                (PASSENGERS, 12, 10, 11),
                Some((12, 0, (TOWN, 1), (TOWN, 2))),
            ),
            // The original's 16-bit member takes the negative difference.
            ((MAIL, 30, 11, 10), Some((65_530, 0, (TOWN, 2), (TOWN, 1)))),
            ((PASSENGERS, 20, 10, 12), None),
            ((PASSENGERS, 20, 13, 14), None),
            ((PASSENGERS, 20, 10, 15), None),
            ((PASSENGERS, 20, 10, 40), None),
            ((COAL, 13, 3, 3), None),
        ];
        for (index, ((cargo, remaining, src, dst), _)) in (0..).zip(cases) {
            subsidies.add_at(index, |s| {
                s.cargo_type = CargoType::from_base(cargo);
                s.remaining = remaining;
                s.awarded = CompanyID::from_base(4);
                s.src.id = SourceID::from_base(src);
                s.dst.id = SourceID::from_base(dst);
            });
        }
        super::subsidies(&shared);
        for (index, (case, expected)) in (0..).zip(cases) {
            let end = |s: Source| (s.r#type.to_underlying(), s.id.base());
            let s = SUBSIDY_POOL.get_if_valid(crate::subsidy_type::SubsidyID::from_base(index));
            let converted = s.map(|s| {
                // SAFETY: The test's live subsidy.
                let s = unsafe { &*s };
                (s.remaining, s.awarded.base(), end(s.src), end(s.dst))
            });
            assert_eq!(converted, expected, "{case:?}");
        }
        drop(registry);
    }

    /// The number of `RemoveOrderFromAllVehicles` walks: none, as a depot on another tile than
    /// a depot's has nothing to clear.
    extern "C" fn no_vehicle_walk(_: u32) -> Option<crate::vehicle::VehicleRef> {
        unreachable!("an invalid depot clears no order")
    }

    /// `SLV_128`: a depot on a clear tile is removed and the loop goes on to the next; a rail
    /// depot's tile and both tiles of a ship depot get the depot's index.
    #[test]
    fn depot_indices_removes_invalid_depots_and_stores_the_index() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let fixture = crate::orders::tests::leaves();
        let depots = crate::depot_base::fixture::TestDepots::new();
        let mut map = TestMap::new(2, 2);
        let tile = TileIndex::from_base;
        map.set_tile_type(tile(5), TileType::MP_RAILWAY);
        map.set_m5(tile(5), 0xC0);
        // `MakeShipDepot` along the X axis: the northern part, then the southern.
        for (index, part) in [(9, 0), (10, 1)] {
            map.set_tile_type(tile(index), TileType::MP_WATER);
            map.set_m5(tile(index), 0x30 | part);
        }
        for index in 0..16 {
            map.set_m2(tile(index), 99);
        }
        let airport = crate::newgrf_airport::Services::with_shared(map.shared());
        let saved = crate::newgrf_airport::exchange(&raw const airport);
        let orders = crate::depot_base::fixture::orders_over(&map, &fixture, no_vehicle_walk);
        for (index, xy) in [(3, 2), (4, 5), (6, 9)] {
            depots.add_at(index, |d| d.xy = tile(xy));
        }

        super::depot_indices(orders);

        assert!(
            crate::depot_base::iterate_depots()
                .map(|d| d.index().base())
                .eq([4, 6])
        );
        map.with_world(|w| {
            let m2 = |t| crate::map_func::World::word(w.types.m2(tile(t)));
            assert_eq!([2, 5, 9, 10, 11].map(m2), [99, 4, 6, 6, 99]);
        });
        crate::newgrf_airport::exchange(saved);
    }

    /// `SLV_161` from `SLV_76`: an industry's all-zero storage is deleted and its member cleared; a
    /// storage with one value set, its last, gets the GRF ID `_industry_mngr` maps the type to.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live industries and storages")]
    fn industry_storages_are_deleted_when_empty_and_get_their_grfid_otherwise() {
        use crate::newgrf_storage::{
            PersistentStorage, PersistentStorageRef, Services as Storages, test_storage,
        };
        thread_local! {
            static DELETED: std::cell::RefCell<Vec<*mut PersistentStorage>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        extern "C" fn delete_storage(psa: *mut PersistentStorage) {
            DELETED.with_borrow_mut(|d| d.push(psa));
        }
        extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
            thread_local! {
                static TABLE: &'static crate::newgrf_spritegroup::Services =
                    crate::test_kit::leak(crate::newgrf_spritegroup::TEST_TABLE.with_storage(
                        crate::test_kit::leak(Storages {
                            delete_storage,
                            ..Storages::TEST_TABLE
                        }),
                    ));
            }
            TABLE.with(|t| std::ptr::from_ref(*t))
        }
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _managers = crate::override_manager::fixture::Managers::install();
        let industries = crate::industry::record::fixture::TestIndustries::new();
        let storage = |last: i32| {
            // SAFETY: The new storage's live array.
            let psa = unsafe { PersistentStorageRef::of_live(test_storage(0, 0xFF, 0).cast()) };
            let mut values = [0; 256];
            values[255] = last;
            psa.set_first_values(values);
            psa
        };
        let (empty, used) = (storage(0), storage(-3));
        let kind = crate::industry_type::IndustryType::from_base(130);
        let add = |index, psa: PersistentStorageRef| {
            industries.add_at(index, |i| {
                i.r#type = kind;
                i.psa = psa.shell();
            })
        };
        let (first, second) = (add(0, empty), add(4, used));
        // SAFETY: The manager's own entry, under the fixture's lock.
        unsafe {
            let mapping =
                (*crate::override_manager::industry_mngr()).mappings(u16::from(kind.base()));
            (*mapping).grfid = 0x1234_5678;
        }
        super::industry_storages(&Services {
            sprite_groups,
            ..crate::test_tables::SHARED
        });
        assert_eq!(DELETED.take(), [empty.shell()]);
        // SAFETY: The test's live industries.
        unsafe {
            assert!((*first).psa.is_null());
            assert_eq!((*second).psa, used.shell());
        }
        assert_eq!((empty.grfid(), used.grfid()), (0, 0x1234_5678));
    }
}
