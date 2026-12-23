/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The map parts of `oldloader_sl.cpp`: reading the old map arrays, the `TTDPatch` flags kept in
//! them, and converting the TTD and TTO map arrays; with `LoadOldOrder`,
//! `LoadOldCustomString`, `LoadOldIndustry`, `LoadOldSubsidy`, `LoadTTDPatchExtraChunks` and the
//! engine procedures.
//!
//! The engines are read into the staging of `engine_sl` or, for TTO, into [`OLD_ENGINES`],
//! from which `FixTTOEngines` fills the staging. No address of a staged engine is kept across
//! a call that can append to the staging.
//!
//! The map, order, custom string, engine and extra chunk procedures stand in the native `main_chunk` as their
//! own exports; the native
//! procedures that still call `ReadTTDPatchFlags`, `FixTTDMapArray` and `FixTTOMapArray` call
//! their exports where the original calls them. Each body reads and writes the map through
//! one `map_func::World`. The old loader allocates the map before the first part only for TTO,
//! through `Map::Allocate` in `LoadOldMapPart1`, before that body builds its `World`; nothing
//! else these bodies call allocates the map or yields the game-state mutex. The calls out are
//! `Random`, `Map::Allocate` and the native file read. `SetTileType`'s assertion reads
//! `construction.freeform_edges`, which the load cleared, at the call.

use super::SavegameType;
use super::engine_sl::get_temp_data_engine;
use super::oldloader::{
    LoadgameState, OLD_CHUNK_DONE, OLD_CHUNK_THREW, OLD_MAP_SIZE, OldChunkStatus, State, Threw,
    read_uint16, read_uint32,
};
use super::order_sl::{allocate_old_order, get_old_order, unpack_old_order};
use super::strings_sl::{copy_from_old_name, remap_old_string_id};
use crate::bitmath_func::{gb, gb_u8, has_bit, sb_u16};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::company_type::{CompanyID, CompanyMask, Owner};
use crate::debug::debug;
use crate::engine::{ENGINE_COUNTS, Lifecycle, calc_engine_reliability, startup_one_engine};
use crate::engine_type::{EngineFlag, EngineFlags, EngineID};
use crate::game_state::GameState;
use crate::gfx_type::Colours;
use crate::history_type::{LAST_MONTH, THIS_MONTH};
use crate::industry::{
    AcceptedCargo, INDUSTRY_POOL, Industry, ProducedCargo, delete_industry,
    industry_registry_insert, industry_services,
};
use crate::industry_type::{
    INDUSTRY_ORIGINAL_NUM_INPUTS, INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryID, IndustryType,
};
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::map_func::{Map, World};
use crate::order_type::OrderType;
use crate::services::Services;
use crate::source_type::SourceID;
use crate::strings_type::StringID;
use crate::subsidy_base::{SUBSIDY_POOL, Subsidy};
use crate::subsidy_type::SubsidyID;
use crate::tile_map::set_tile_type;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, CalendarYear, convert_date_to_ymd, convert_ymd_to_date,
};
use crate::timer_game_common::{calendar_date, set_calendar_date};
use crate::timer_game_economy::EconomyYear;
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleType;

/// `FixOldMapArray`.
fn fix_old_map_array(ls: State, w: &World<'_>) {
    /* TTO/TTD/TTDP savegames could have buoys at tile 0
     * (without assigned station struct) */
    w.make_sea(TileIndex::from_base(0), || {
        ls.shared().settings().freeform_edges()
    });
}

/// `FixTTDMapArray`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "FixTTDMapArray's uint8_t m4 takes Random()"
)]
fn fix_ttd_map_array(ls: State) {
    let s = ls.shared();
    let w = World::new(s);
    let m = &w.types;
    for tile in Map::iterate(m.count()) {
        match w.kind(tile) {
            TileType::MP_STATION => {
                let _ = m.set_m4(tile, 0); // We do not understand this TTDP station mapping (yet)
                let m5 = World::byte(m.m5(tile));
                match m5 {
                    /* We have drive through stops at a totally different place */
                    0x53 | 0x54 => {
                        let _ = m.set_m5(tile, m5.wrapping_add(170 - 0x53)); // Bus drive through
                    }
                    0x57 | 0x58 => {
                        let _ = m.set_m5(tile, m5.wrapping_add(168 - 0x57)); // Truck drive through
                    }
                    0x55 | 0x56 => {
                        let _ = m.set_m5(tile, m5.wrapping_add(170 - 0x55)); // Bus tram stop
                    }
                    0x59 | 0x5A => {
                        let _ = m.set_m5(tile, m5.wrapping_add(168 - 0x59)); // Truck tram stop
                    }
                    _ => {}
                }
            }

            TileType::MP_RAILWAY => {
                /* We save presignals different from TTDPatch, convert them */
                if gb_u8(World::byte(m.m5(tile)), 6, 2) == 1 {
                    // RailTileType::Signals
                    /* This byte is always zero in TTD for this type of tile */
                    let m4 = World::byte(m.m4(tile));
                    if m4 != 0 {
                        /* Convert the presignals to our own format */
                        let _ = m.set_m4(tile, (m4 >> 1) & 7);
                    }
                }
                /* TTDPatch stores PBS things in L6 and all elsewhere; so we'll just
                 * clear it for ourselves and let OTTD's rebuild PBS itself */
                let m4 = World::byte(m.m4(tile));
                let _ = m.set_m4(tile, m4 & 0xF); // Only keep the lower four bits; upper four is PBS
            }

            /* if water class == 3, make river there */
            TileType::MP_WATER if gb_u8(World::byte(m.m3(tile)), 0, 2) == 3 => {
                set_tile_type(&w, tile, TileType::MP_WATER, || {
                    s.settings().freeform_edges()
                });
                w.set_tile_owner(tile, Owner::OWNER_WATER);
                let _ = m.set_m2(tile, 0);
                let _ = m.set_m3(tile, 2); // WaterClass::River
                let _ = m.set_m4(tile, s.random() as u8);
                let _ = m.set_m5(tile, 0);
            }

            _ => {}
        }
    }

    fix_old_map_array(ls, &w);
}

/// `FixTTOMapArray`'s rail arm: false where TTO has no such rail tile.
fn convert_tto_railway(w: &World<'_>, tile: TileIndex) -> bool {
    let m = &w.types;
    let byte = World::byte;
    match gb_u8(byte(m.m5(tile)), 6, 2) {
        0 => {} // RailTileType::Normal
        1 => {
            // RailTileType::Signals
            let m5 = byte(m.m5(tile));
            let _ = m.set_m4(tile, (!m5 & 1) << 2); // signal variant (present only in OTTD)
            let mut m2 = World::word(m.m2(tile));
            sb_u16(&mut m2, 6, 2, u16::from(gb_u8(byte(m.m5(tile)), 3, 2))); // signal status
            let _ = m.set_m2(tile, m2);
            let _ = m.set_m3(tile, byte(m.m3(tile)) | 0xC0); // both signals are present
            let _ = m.set_m5(tile, if has_bit(byte(m.m5(tile)), 5) { 2 } else { 1 }); // track direction (only X or Y)
            let _ = m.set_m5(tile, byte(m.m5(tile)) | 0x40); // RailTileType::Signals
        }
        3 => {
            // RailTileType::Depot
            let _ = m.set_m2(tile, 0);
        }
        _ => return false,
    }
    true
}

/// `FixTTOMapArray`'s road (depot) or level crossing arm: false where TTO has no such
/// road tile.
fn convert_tto_road(w: &World<'_>, tile: TileIndex) -> bool {
    let m = &w.types;
    let byte = World::byte;
    match gb_u8(byte(m.m5(tile)), 4, 4) {
        0 => {
            // RoadTileType::Normal
            if World::word(m.m2(tile)) == 4 {
                let _ = m.set_m2(tile, 5); // 'small trees' -> Roadside::Trees
            }
        }
        1 => {
            // RoadTileType::Crossing (there aren't monorail crossings in TTO)
            let _ = m.set_m3(tile, byte(m.m1(tile))); // set owner of road = owner of rail
        }
        2 => {} // RoadTileType::Depot
        _ => return false,
    }
    true
}

/// `FixTTOMapArray`'s industry arm.
fn convert_tto_industry(w: &World<'_>, tile: TileIndex) {
    let m = &w.types;
    let byte = World::byte;
    let _ = m.set_m3(tile, 0);
    match byte(m.m5(tile)) {
        0x24 => {
            // farm silo
            let _ = m.set_m5(tile, 0x25);
        }
        // farm, factory
        0x25 | 0x27 | 0x28 | 0x29 | 0x2A | 0x2B => {
            let _ = m.set_m5(tile, byte(m.m5(tile)) - 1);
        }
        m5 => {
            if m5 >= 0x2C {
                let _ = m.set_m5(tile, m5.wrapping_add(3)); // iron ore mine, steel mill or bank
            }
        }
    }
}

/// `FixTTOMapArray`'s tunnel and bridge arm.
fn convert_tto_tunnelbridge(w: &World<'_>, tile: TileIndex) {
    let m = &w.types;
    let byte = World::byte;
    if has_bit(byte(m.m5(tile)), 7) {
        // bridge
        let m5 = byte(m.m5(tile));
        let _ = m.set_m5(tile, m5 & 0xE1); // copy bits 7..5, 1
        if gb_u8(m5, 1, 2) == 1 {
            let _ = m.set_m5(tile, byte(m.m5(tile)) | 0x02); // road bridge
        }
        if gb_u8(m5, 1, 2) == 3 {
            let _ = m.set_m2(tile, World::word(m.m2(tile)) | 0xA0); // monorail bridge -> tubular, steel bridge
        }
        if has_bit(m5, 6) {
            // middle bridge part
            let _ = m.set_m3(tile, if has_bit(m5, 2) { 0x10 } else { 0 }); // track subtype on bridge
            if gb_u8(m5, 3, 2) == 3 {
                let _ = m.set_m3(tile, byte(m.m3(tile)) | 1); // track subtype under bridge
            }
            if gb_u8(m5, 3, 2) == 1 {
                let _ = m.set_m5(tile, byte(m.m5(tile)) | 0x08); // set for road/water under (0 for rail/clear)
            }
        } else {
            // bridge head
            let _ = m.set_m3(tile, u8::from(gb_u8(m5, 1, 2) == 3)); // track subtype (1 for monorail, 0 for others)
        }
    } else {
        // tunnel entrance/exit
        let _ = m.set_m2(tile, 0);
        let _ = m.set_m3(tile, u8::from(has_bit(byte(m.m5(tile)), 3))); // monorail
        let mask = if has_bit(byte(m.m5(tile)), 3) {
            0x03
        } else {
            0x07
        };
        let _ = m.set_m5(tile, byte(m.m5(tile)) & mask); // direction, transport type (== 0 for rail)
    }
}

/// `FixTTOMapArray`'s body for one tile: false at a type TTO does not have.
fn convert_tto_tile(s: &Services, w: &World<'_>, tile: TileIndex) -> bool {
    let m = &w.types;
    let byte = World::byte;
    let mut tt = w.kind(tile);
    if tt.to_underlying() == 11 {
        /* TTO has a different way of storing monorail.
         * Instead of using bits in m3 it uses a different tile type. */
        let _ = m.set_m3(tile, 1); // rail type = monorail (in TTD)
        set_tile_type(w, tile, TileType::MP_RAILWAY, || {
            s.settings().freeform_edges()
        });
        let _ = m.set_m2(tile, 1); // set monorail ground to RailGroundType::Grass
        tt = TileType::MP_RAILWAY;
    }

    match tt {
        TileType::MP_CLEAR => {}

        TileType::MP_RAILWAY => return convert_tto_railway(w, tile),

        TileType::MP_ROAD => return convert_tto_road(w, tile),

        TileType::MP_HOUSE => {
            let _ = m.set_m3(tile, (World::word(m.m2(tile)) & 0xC0) as u8); // construction stage
            let _ = m.set_m2(tile, World::word(m.m2(tile)) & 0x3F); // building type
            if World::word(m.m2(tile)) >= 5 {
                let _ = m.set_m2(tile, World::word(m.m2(tile)).wrapping_add(1)); // skip "large office block on snow"
            }
        }

        TileType::MP_TREES => {
            let _ = m.set_m3(tile, gb_u8(byte(m.m5(tile)), 3, 3)); // type of trees
            let _ = m.set_m5(tile, byte(m.m5(tile)) & 0xC7); // number of trees and growth status
        }

        TileType::MP_STATION => {
            let m5 = byte(m.m5(tile));
            let _ = m.set_m3(tile, u8::from((0x08..=0x0F).contains(&m5))); // monorail -> 1, others 0 (rail, road, airport, dock)
            if byte(m.m5(tile)) >= 8 {
                let _ = m.set_m5(tile, byte(m.m5(tile)) - 8); // shift for monorail
            }
            if byte(m.m5(tile)) >= 0x42 {
                let _ = m.set_m5(tile, byte(m.m5(tile)).wrapping_add(1)); // skip heliport
            }
        }

        // `MP_WATER` writes `m3 = m2 = 0`: `m2` first, as `MP_OBJECT` does.
        TileType::MP_WATER | TileType::MP_OBJECT => {
            let _ = m.set_m2(tile, 0);
            let _ = m.set_m3(tile, 0);
        }

        TileType::MP_VOID => {
            let _ = m.set_m5(tile, 0);
            let _ = m.set_m3(tile, 0);
            let _ = m.set_m2(tile, 0);
        }

        TileType::MP_INDUSTRY => convert_tto_industry(w, tile),

        TileType::MP_TUNNELBRIDGE => convert_tto_tunnelbridge(w, tile),

        _ => return false,
    }
    true
}

/// `FixTTOMapArray`: false at the first tile of a type TTO does not have, with the tiles
/// before it converted.
fn fix_tto_map_array(ls: State) -> bool {
    let s = ls.shared();
    let w = World::new(s);
    for tile in Map::iterate(w.types.count()) {
        if !convert_tto_tile(s, &w, tile) {
            return false;
        }
    }

    fix_old_map_array(ls, &w);

    true
}

/// `ClearOldMap3`.
fn clear_old_map3(w: &World<'_>, t: TileIndex) {
    let _ = w.types.set_m3(t, 0);
    let _ = w.types.set_m4(t, 0);
}

/// `ReadTTDPatchFlags`.
#[expect(
    clippy::cast_sign_loss,
    reason = "ReadTTDPatchFlags' uint _bump_assert_value takes the int expression"
)]
fn read_ttdpatch_flags(ls: State) {
    if ls.read_ttdpatch_flags() {
        return;
    }

    ls.set_read_ttdpatch_flags(true);

    /* Set default values */
    ls.set_vehicle_multiplier(1);
    ls.set_ttdp_version(0);
    ls.set_old_extra_chunk_nums(0);
    ls.set_bump_assert_value(0);

    if ls.savegame_type() == SavegameType::SGT_TTO {
        ls.resize_vehicle_names(800);
        return;
    }

    let w = World::new(ls.shared());
    let m = &w.types;

    /* TTDPatch misuses old map3 (now m3/m4) for flags.. read them! */
    ls.set_vehicle_multiplier(World::byte(m.m3(TileIndex::from_base(0))));
    /* Somehow.... there was an error in some savegames, so 0 becomes 1
     * and 1 becomes 2. The rest of the values are okay */
    if ls.vehicle_multiplier() < 2 {
        ls.set_vehicle_multiplier(ls.vehicle_multiplier() + 1);
    }

    ls.resize_vehicle_names(usize::from(ls.vehicle_multiplier()) * 850);

    /* TTDPatch increases the Vehicle-part in the middle of the game,
     * so if the multiplier is anything else but 1, the assert fails..
     * bump the assert value so it doesn't!
     * (1 multiplier == 850 vehicles
     * 1 vehicle   == 128 bytes */
    ls.set_bump_assert_value(((i32::from(ls.vehicle_multiplier()) - 1) * 850 * 128) as u32);

    /* The first 17 bytes are used by TTDP1, which translates to the first 9 m3s and first 8 m4s. */
    for i in 0..=8u32 {
        // check tile 0, too
        let tile = TileIndex::from_base(i);
        if World::byte(m.m3(tile)) != 0 || (i != 8 && World::byte(m.m4(tile)) != 0) {
            ls.set_savegame_type(SavegameType::SGT_TTDP1);
        }
    }

    /* Check if we have a modern TTDPatch savegame (has extra data all around) */
    let ttdp2_header_first = TileIndex::from_base(m.count() - 3);
    let ttdp2_header_second = TileIndex::from_base(m.count() - 2);
    if World::byte(m.m3(ttdp2_header_first)) == b'T'
        && World::byte(m.m4(ttdp2_header_first)) == b'T'
        && World::byte(m.m3(ttdp2_header_second)) == b'D'
        && World::byte(m.m4(ttdp2_header_second)) == b'p'
    {
        ls.set_savegame_type(SavegameType::SGT_TTDP2);
    }

    let extra_chunk_tile = TileIndex::from_base(if ls.savegame_type() == SavegameType::SGT_TTDP2 {
        m.count() - 1
    } else {
        1
    });
    ls.set_old_extra_chunk_nums(
        u16::from(World::byte(m.m3(extra_chunk_tile)))
            | u16::from(World::byte(m.m4(extra_chunk_tile))) << 8,
    );

    /* Clean the misused places */
    for i in 0..9 {
        clear_old_map3(&w, TileIndex::from_base(i));
    }
    let first = w.dimensions.tile_xy(0, Map::max_y(w.size_y())).base();
    for i in first..m.count() {
        clear_old_map3(&w, TileIndex::from_base(i));
    }

    if ls.savegame_type() == SavegameType::SGT_TTDP2 {
        debug!(oldloader, 2, "Found TTDPatch game");
    }

    debug!(
        oldloader,
        3,
        "Vehicle-multiplier is set to {} ({} vehicles)",
        ls.vehicle_multiplier(),
        i32::from(ls.vehicle_multiplier()) * 850
    );
}

/// `LoadOldMapPart1`.
fn load_old_map_part1(ls: State) -> Result<(), Threw> {
    // `Map::Allocate` for TTO; where it throws, the exception reaches `LoadOldSaveGame`.
    if ls.savegame_type() == SavegameType::SGT_TTO
        && !(ls.services().map_allocate)(OLD_MAP_SIZE, OLD_MAP_SIZE)
    {
        return Err(Threw);
    }

    let w = World::new(ls.shared());
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        let _ = m.set_m1(t, ls.read_byte()?);
    }
    for t in Map::iterate(m.count()) {
        let _ = m.set_m2(t, u16::from(ls.read_byte()?));
    }

    if ls.savegame_type() != SavegameType::SGT_TTO {
        /* old map3 is split into to m3 and m4 */
        for t in Map::iterate(m.count()) {
            let _ = m.set_m3(t, ls.read_byte()?);
            let _ = m.set_m4(t, ls.read_byte()?);
        }
        let mut it = Map::iterate(m.count());
        while it.len() != 0 {
            let b = ls.read_byte()?;
            for i in (0..8).step_by(2) {
                if let Some(t) = it.next() {
                    let _ = m.set_m6(t, gb_u8(b, i, 2));
                }
            }
        }
    }

    Ok(())
}

/// `LoadOldMapPart2`.
fn load_old_map_part2(ls: State) -> Result<(), Threw> {
    let w = World::new(ls.shared());
    let m = &w.types;
    for t in Map::iterate(m.count()) {
        let _ = m.set_kind(t, ls.read_byte()?);
    }
    for t in Map::iterate(m.count()) {
        let _ = m.set_m5(t, ls.read_byte()?);
    }

    Ok(())
}

/// `LoadOldOrder`: read the packed order `num` into the old order pool.
#[expect(unsafe_code, reason = "writes the staged old orders")]
fn load_old_order(ls: State, num: u32) -> Result<(), Threw> {
    let packed = read_uint16(ls)?;

    let o = allocate_old_order(num as usize);
    // SAFETY: The item the allocation returned and, below, the staged item before it; nothing
    // grows or clears the old order pool while they are used.
    unsafe {
        (*o).order
            .edit()
            .assign_order(unpack_old_order(packed).view());

        if !(*o).order.view().is_type(OrderType::OT_NOTHING) && num > 0 {
            /* Relink the orders to each other (in the orders for one vehicle are behind each other,
             * with an invalid order (OT_NOTHING) as indication that it is the last order */
            let prev = get_old_order(num as usize);
            if !prev.is_null() {
                (*prev).next = num + 1; // next is 1-based.
            }
        }
    }

    Ok(())
}

/// `LoadOldCustomString`: read a single string from the savegame, the custom string `index`.
/// The cell is resized before the read and each byte stored as it is read, so a read that
/// fails leaves the cell resized with the bytes read before it.
fn load_old_custom_string(ls: State, index: usize) -> Result<(), Threw> {
    /*
     * Data is stored in fixed size "cells"; read these completely.
     * Validation and conversion to UTF-8 are happening at a later stage.
     */
    let length = if ls.savegame_type() == SavegameType::SGT_TTO {
        24
    } else {
        32
    };
    super::strings_sl::with_old_names(|names| names[index].resize(length, 0));
    for i in 0..length {
        let c = ls.read_byte()?;
        super::strings_sl::with_old_names(|names| names[index][i] = c);
    }

    Ok(())
}

/// `LoadTTDPatchExtraChunks`.
fn load_ttdpatch_extra_chunks(ls: State) -> Result<(), Threw> {
    read_ttdpatch_flags(ls);

    debug!(
        oldloader,
        2,
        "Found {} extra chunk(s)",
        ls.old_extra_chunk_nums()
    );

    let mut i = 0;
    while i != i32::from(ls.old_extra_chunk_nums()) {
        let id = read_uint16(ls)?;
        let mut len = read_uint32(ls)?;

        match id {
            /* List of GRFIDs, used in the savegame. 0x8004 is the new ID
             * They are saved in a 'GRFID:4 active:1' format, 5 bytes for each entry */
            0x2 | 0x8004 => {
                /* Skip the first element: TTDP hack for the Action D special variables (FFFF0000 01) */
                read_uint32(ls)?;
                ls.read_byte()?;
                len = len.wrapping_sub(5);

                let grfconfig = crate::newgrf_config::grfconfig();
                crate::newgrf_config::clear_grf_config_list(grfconfig);
                while len != 0 {
                    let grfid = read_uint32(ls)?;

                    if ls.read_byte()? == 1 {
                        let mut c = crate::newgrf_config::GRFConfig::new(
                            crate::industrytype::NativeVec::from_vec(
                                b"TTDP game, no information".to_vec(),
                            ),
                        );
                        c.ident.grfid = grfid;

                        debug!(
                            oldloader,
                            3,
                            "TTDPatch game using GRF file with GRFID {:08X}",
                            c.ident.grfid.swap_bytes()
                        );
                        crate::newgrf_config::append_to_grf_config_list(
                            grfconfig,
                            crate::newgrf_config::new_config(c),
                        );
                    }
                    len = len.wrapping_sub(5);
                }

                /* Append static NewGRF configuration */
                crate::newgrf_config::append_static_grf_configs(grfconfig);
            }

            /* TTDPatch version and configuration */
            0x3 => {
                let ttdp_version = read_uint32(ls)?;
                ls.set_ttdp_version(ttdp_version);
                debug!(
                    oldloader,
                    3,
                    "Game saved with TTDPatch version {}.{}.{} r{}",
                    gb(ttdp_version, 24, 8),
                    gb(ttdp_version, 20, 4),
                    gb(ttdp_version, 16, 4),
                    gb(ttdp_version, 0, 16)
                );
                len = len.wrapping_sub(4);
                while len != 0 {
                    len -= 1;
                    ls.read_byte()?; // skip the configuration
                }
            }

            _ => {
                debug!(oldloader, 4, "Skipping unknown extra chunk {}", id);
                while len != 0 {
                    len -= 1;
                    ls.read_byte()?;
                }
            }
        }
        i += 1;
    }

    Ok(())
}

/// The number of engines in a TTO savegame.
const TTO_ENGINES: usize = 103;

/// `LoadTTOMain`'s array of 103 engines, which `_old_engines` addresses. The original leaves it
/// uninitialized ("we don't want to call Engine constructor here"): `main_chunk` writes every
/// field `FixTTOEngines` reads of each of the 103 engines, or fails the load. The records have
/// no native shell and are in no pool, and nothing reads their `index`.
///
/// The original's array lives for one `LoadTTOMain` call; this storage lives for the process,
/// which needs no exports to open and close that scope. It is unobservable: only
/// `LoadOldEngine` and `FixTTOEngines` reach the records, inside `LoadTTOMain`, and a load rewrites
/// each field before reading it.
struct OldEngines {
    engines: [Option<Lifecycle>; TTO_ENGINES],
}

/// `_old_engines`.
static OLD_ENGINES: GameState<OldEngines> = GameState::new(OldEngines {
    engines: [const { None }; TTO_ENGINES],
});

/// `&_old_engines[num]`.
#[expect(unsafe_code, reason = "addresses the process-wide TTO engine data")]
fn old_engine(num: usize) -> EngineRef {
    // SAFETY: The game-state mutex serializes the old loader. The mutable borrow ends with the
    // address of the record, which the handle writes through and nothing moves.
    let engines = unsafe { &mut (*OLD_ENGINES.get()).engines };
    EngineRef::of(std::ptr::from_mut(
        engines[num].get_or_insert_with(Lifecycle::default),
    ))
}

/// TTD->TTO remapping of engines; 255 means there is no equivalent. `SVXConverter` uses
/// (almost) the same table.
static TTD_TO_TTO: [u8; 256] = [
    0, 255, 255, 255, 255, 255, 255, 255, 5, 7, 8, 9, 10, 11, 12, 13, 255, 255, 255, 255, 255, 255,
    15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 29, 28, 30, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 31, 255, 32, 33, 34, 35, 36, 37, 38, 39,
    40, 41, 42, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 44, 45, 46, 255, 255, 255,
    255, 47, 48, 255, 49, 50, 255, 255, 255, 255, 51, 52, 255, 53, 54, 255, 55, 56, 255, 57, 59,
    255, 58, 60, 255, 61, 62, 255, 63, 64, 255, 65, 66, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 67, 68, 69, 70, 71, 255, 255, 76, 77, 255, 255, 78, 79, 80, 81, 82, 83, 84, 85,
    86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 102, 255, 255,
];

/// TTO->TTD remapping of engines. `SVXConverter` uses the same table.
static TTO_TO_TTD: [u8; TTO_ENGINES] = [
    0, 0, 8, 8, 8, 8, 8, 9, 10, 11, 12, 13, 14, 15, 15, 22, 23, 24, 25, 26, 27, 29, 28, 30, 31, 32,
    33, 34, 35, 36, 37, 55, 57, 59, 58, 60, 61, 62, 63, 64, 65, 66, 67, 116, 116, 117, 118, 123,
    124, 126, 127, 132, 133, 135, 136, 138, 139, 141, 142, 144, 145, 147, 148, 150, 151, 153, 154,
    204, 205, 206, 207, 208, 211, 212, 211, 212, 211, 212, 215, 216, 217, 218, 219, 220, 221, 222,
    223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 253,
];

/// `FixTTOEngines`; false when a vehicle names an engine TTO does not have.
#[expect(
    unsafe_code,
    reason = "walks the live vehicle pool and constructs staged records"
)]
fn fix_tto_engines(s: &crate::engine::Services) -> bool {
    let pool = s.capabilities.vehicles.orders().scheduler().pool();
    let mut index = 0;
    // SAFETY: The live vehicle pool; the loop body neither allocates nor frees a vehicle.
    while let Some((id, _, v)) = unsafe { crate::vehicle_base::next_vehicle(&pool, index) } {
        index = crate::pool::PoolId::index(id) + 1;
        let engine_type = usize::from(v.engine_type().base());
        if engine_type >= TTO_TO_TTD.len() {
            return false;
        }
        v.set_engine_type(EngineID::from_base(u16::from(TTO_TO_TTD[engine_type])));
    }

    /* Load the default engine set. Many of them will be overridden later */
    let mut j = EngineID::Begin;
    for r#type in VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END) {
        for i in 0..u16::from(ENGINE_COUNTS[usize::from(r#type.to_underlying())]) {
            let e = get_temp_data_engine(j);
            let mut engine = Lifecycle::default();
            engine.index = e.index();
            // SAFETY: The staged record the call above returned; nothing else reaches the
            // staging until the construction ends.
            unsafe {
                *e.as_ptr().cast_mut() = engine;
                Lifecycle::construct(e.as_ptr().cast_mut(), r#type, i);
            }
            j.increment();
        }
    }

    let aging_date = (calendar_date() + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base())
        .min(convert_ymd_to_date(CalendarYear::from_base(2050), 0, 1));
    let aging_ymd = convert_date_to_ymd(aging_date);

    let mut i = EngineID::Begin;
    for oi in TTD_TO_TTO {
        let e = get_temp_data_engine(i);

        if oi == 255 {
            /* Default engine is used */
            set_calendar_date(calendar_date() + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base());
            startup_one_engine(s, e, aging_ymd, 0);
            calc_engine_reliability(s, e, false);
            e.set_intro_date(e.intro_date() - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base());
            set_calendar_date(calendar_date() - CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base());

            /* Make sure for example monorail and maglev are available when they should be */
            if calendar_date() >= e.intro_date()
                && e.info().climates().test(LandscapeType::Temperate)
            {
                e.set_flags(e.flags() | EngineFlags::from_element(EngineFlag::Available));
                e.set_company_avail(*CompanyMask::default().set_all());
                e.set_age(if calendar_date() > e.intro_date() {
                    calendar_date().base().wrapping_sub(e.intro_date().base()) / 30
                } else {
                    0
                });
            }
        } else {
            /* Using data from TTO savegame */
            let oe = old_engine(usize::from(oi));

            e.set_intro_date(oe.intro_date());
            e.set_age(oe.age());
            e.set_reliability(oe.reliability());
            e.set_reliability_spd_dec(oe.reliability_spd_dec());
            e.set_reliability_start(oe.reliability_start());
            e.set_reliability_max(oe.reliability_max());
            e.set_reliability_final(oe.reliability_final());
            e.set_duration_phase_1(oe.duration_phase_1());
            e.set_duration_phase_2(oe.duration_phase_2());
            e.set_duration_phase_3(oe.duration_phase_3());
            e.set_flags(oe.flags());

            e.set_company_avail(CompanyMask::default());

            /* One or more engines were remapped to this one. Make this engine available
             * if at least one of them was available. */
            for (j, &ttd) in TTO_TO_TTD.iter().enumerate() {
                if u16::from(ttd) == i.base() && old_engine(j).company_avail().any() {
                    e.set_company_avail(*CompanyMask::default().set_all());
                    e.set_flags(e.flags() | EngineFlags::from_element(EngineFlag::Available));
                    break;
                }
            }

            e.info()
                .set_climates(LandscapeTypes::from_element(LandscapeType::Temperate));
        }

        e.set_preview_company(CompanyID::Invalid);
        e.set_preview_asked(*CompanyMask::default().set_all());
        e.set_preview_wait(0);
        e.set_name(Vec::new());
        i.increment();
    }

    true
}

/// `LoadOldEngine`: `engine_chunk`'s fields in table order. A read that fails leaves the
/// fields read before it.
#[expect(
    clippy::cast_possible_wrap,
    reason = "`OC_FILE_U16 | OC_VAR_U32` stores the widened value in an `int32_t` member"
)]
fn load_old_engine(ls: State, num: i32) -> Result<(), Threw> {
    let e = if ls.savegame_type() == SavegameType::SGT_TTO {
        old_engine(num as usize)
    } else {
        get_temp_data_engine(EngineID::from_base(num as u16))
    };
    e.set_company_avail(CompanyMask::from_base(read_uint16(ls)?));
    e.set_intro_date(CalendarDate::from_base(u32::from(read_uint16(ls)?) as i32));
    e.set_age(u32::from(read_uint16(ls)?) as i32);
    e.set_reliability(read_uint16(ls)?);
    e.set_reliability_spd_dec(read_uint16(ls)?);
    e.set_reliability_start(read_uint16(ls)?);
    e.set_reliability_max(read_uint16(ls)?);
    e.set_reliability_final(read_uint16(ls)?);
    e.set_duration_phase_1(read_uint16(ls)?);
    e.set_duration_phase_2(read_uint16(ls)?);
    e.set_duration_phase_3(read_uint16(ls)?);

    ls.read_byte()?; // lifelength
    e.set_flags(EngineFlags::from_base(ls.read_byte()?));
    ls.read_byte()?; // preview_company_rank
    e.set_preview_wait(ls.read_byte()?);

    if ls.savegame_type() != SavegameType::SGT_TTO {
        read_uint16(ls)?; // railtype + junk
    }
    Ok(())
}

/// `_old_produced`: old save games always have 3 input and 2 output slots per industry. A field
/// one row does not read keeps the value of the row before it. `_old_accepted` holds only defaults,
/// as no row reads any part of it.
static OLD_PRODUCED: GameState<[ProducedCargo; INDUSTRY_ORIGINAL_NUM_OUTPUTS]> =
    GameState::new([const { ProducedCargo::new(CargoType::from_base(0)) }; 2]);

/// `RemapTTOColour`.
fn remap_tto_colour(tto: Colours) -> Colours {
    /// Lossy remapping of TTO colours to TTD colours. `SVXConverter` uses the same conversion.
    const TTO_COLOUR_REMAP: [Colours; 16] = [
        Colours::COLOUR_DARK_BLUE,
        Colours::COLOUR_GREY,
        Colours::COLOUR_YELLOW,
        Colours::COLOUR_RED,
        Colours::COLOUR_PURPLE,
        Colours::COLOUR_DARK_GREEN,
        Colours::COLOUR_ORANGE,
        Colours::COLOUR_PALE_GREEN,
        Colours::COLOUR_BLUE,
        Colours::COLOUR_GREEN,
        Colours::COLOUR_CREAM,
        Colours::COLOUR_BROWN,
        Colours::COLOUR_WHITE,
        Colours::COLOUR_LIGHT_BLUE,
        Colours::COLOUR_MAUVE,
        Colours::COLOUR_PINK,
    ];

    TTO_COLOUR_REMAP
        .get(usize::from(tto.to_underlying()))
        .copied()
        .unwrap_or(Colours::COLOUR_GREY) // this shouldn't happen
}

/// `LoadOldIndustry`: the `industry_chunk` fields in their order, with the TTD and TTO
/// alternatives. A read that throws leaves the fields read before it.
#[expect(
    unsafe_code,
    reason = "fills the industry in place, and calls the native town lookup"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IndustryID(num) converts the int to uint16_t"
)]
fn load_old_industry(ls: State, num: i32) -> Result<(), Threw> {
    let tto = ls.savegame_type() == SavegameType::SGT_TTO;
    let Ok(i) = INDUSTRY_POOL.allocate_at(IndustryID::from_base(num as u16), |index| {
        Industry::new(index, TileIndex::INVALID_TILE)
    }) else {
        return Err(Threw);
    };
    let old_produced = OLD_PRODUCED.get();

    // SAFETY: The new industry and the serialized loader's static; each statement's accesses end
    // before the next read, which reaches neither.
    let town_index = unsafe {
        (*i).location.tile = TileIndex::from_base(u32::from(read_uint16(ls)?));
        let town_index = read_uint32(ls)?;
        (*i).location.w = u16::from(ls.read_byte()?);
        (*i).location.h = u16::from(ls.read_byte()?);
        for _ in 0..2 {
            ls.read_byte()?; // used to be industry's produced_cargo
        }

        for slot in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
            (*old_produced)[slot].waiting = if tto {
                u16::from(ls.read_byte()?)
            } else {
                read_uint16(ls)?
            };
        }
        for slot in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
            (*old_produced)[slot].rate = ls.read_byte()?;
        }

        for _ in 0..3 {
            ls.read_byte()?; // used to be industry's accepts_cargo
        }

        (*i).prod_level = ls.read_byte()?;

        for month in [THIS_MONTH, LAST_MONTH].map(usize::from) {
            for slot in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
                (*old_produced)[slot].history[month].production = read_uint16(ls)?;
            }
            for slot in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
                (*old_produced)[slot].history[month].transported = read_uint16(ls)?;
            }
            if month == usize::from(THIS_MONTH) {
                for _ in 0..2 {
                    ls.read_byte()?; // last_month_pct_transported, now computed on the fly
                }
            }
        }

        (*i).r#type = IndustryType::from_base(ls.read_byte()?);
        if tto {
            (*i).counter = u16::from(ls.read_byte()?);
        }
        (*i).owner = Owner::from_base(ls.read_byte()?);
        (*i).random_colour = Colours::from_underlying(ls.read_byte()?);
        if !tto {
            (*i).last_prod_year = EconomyYear::from_base(i32::from(ls.read_byte()?));
            (*i).counter = read_uint16(ls)?;
            (*i).was_cargo_delivered = ls.read_byte()?;

            for _ in 0..9 {
                ls.read_byte()?; // Random junk at the end of this chunk
            }
        }
        town_index
    };

    // SAFETY: The loaded industry, reached by no call below but its own deletion; the town lookup
    // rebuilds the town tree at most, and the builder holds for the process.
    unsafe {
        let tile = (*i).location.tile;
        if tile == TileIndex::from_base(0) {
            delete_industry(i, industry_services());
            return Ok(());
        }

        /* Copy data from old fixed arrays to industry. */
        for _ in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
            (*i).accepted
                .push(AcceptedCargo::new(CargoType::from_base(0)));
        }
        for p in &*old_produced {
            (*i).produced.push(p.clone());
        }

        (*i).town = (ls.services().remap_town)(town_index, tile.base());

        if tto {
            let mut kind = (*i).r#type.base();
            if kind > 0x06 {
                kind = kind.wrapping_add(1); // Printing Works were added
            }
            if kind == 0x0A {
                kind = 0x12; // Iron Ore Mine has different ID
            }
            (*i).r#type = IndustryType::from_base(kind);

            (*i).last_prod_year = crate::timer_game_economy::convert_date_to_ymd(
                &*ls.services().clock,
                crate::timer_game_common::economy_date(),
            )
            .year;

            (*i).random_colour = remap_tto_colour((*i).random_colour);
        }

        industry_registry_insert(
            (ls.shared().sprite_groups().industry_builder)(),
            (*i).r#type,
            (*i).index,
        );
    }
    Ok(())
}

/// `LoadOldSubsidy`: the `subsidy_chunk` fields in their order. The source and destination are
/// one byte each, stored in `Source`'s first member. A read that throws leaves the fields read
/// before it and the subsidy in the pool.
#[expect(unsafe_code, reason = "fills the subsidy in place")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "SubsidyID(num) converts the int to uint16_t"
)]
fn load_old_subsidy(ls: State, num: i32) -> Result<(), Threw> {
    let Ok(s) = SUBSIDY_POOL.allocate_at(SubsidyID::from_base(num as u16), Subsidy::new) else {
        return Err(Threw);
    };
    // SAFETY: The new subsidy, which no read reaches and which is not read after its deletion.
    unsafe {
        (*s).cargo_type = CargoType::from_base(ls.read_byte()?);
        (*s).remaining = u16::from(ls.read_byte()?);
        (*s).src.id = SourceID::from_base(u16::from(ls.read_byte()?));
        (*s).dst.id = SourceID::from_base(u16::from(ls.read_byte()?));
        if !is_valid_cargo_type((*s).cargo_type) {
            SUBSIDY_POOL.delete(s);
        }
    }
    Ok(())
}

/// `LoadOldEngineName`.
fn load_old_engine_name(ls: State, num: i32) -> Result<(), Threw> {
    let e = get_temp_data_engine(EngineID::from_base(num as u16));
    let id = StringID::from_base(u32::from(read_uint16(ls)?));
    e.set_name(copy_from_old_name(remap_old_string_id(id)));
    Ok(())
}

/// `ReadTTDPatchFlags`, which `LoadOldVehicle` and `LoadTTDPatchExtraChunks` call.
///
/// # Safety
/// `ls` is the live state of the running load.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_oldloader_read_ttdpatch_flags(ls: *mut LoadgameState) {
    read_ttdpatch_flags(State(ls));
}

/// `FixTTDMapArray`, which `LoadTTDMain` calls.
///
/// # Safety
/// `ls` is the live state of the running load.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_oldloader_fix_ttd_map_array(ls: *mut LoadgameState) {
    fix_ttd_map_array(State(ls));
}

/// `FixTTOMapArray`, which `LoadTTOMain` calls: 1 when converted, 0 when it returns false.
///
/// # Safety
/// `ls` is the live state of the running load.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_oldloader_fix_tto_map_array(ls: *mut LoadgameState) -> u8 {
    u8::from(fix_tto_map_array(State(ls)))
}

/// `LoadOldMapPart1`, the `main_chunk` procedure.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_map_part1(
    ls: *mut LoadgameState,
    _num: i32,
) -> OldChunkStatus {
    load_old_map_part1(State(ls)).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldMapPart2`, the `main_chunk` procedure.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_map_part2(
    ls: *mut LoadgameState,
    _num: i32,
) -> OldChunkStatus {
    load_old_map_part2(State(ls)).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldOrder`, the `main_chunk` procedure; `num` is the order's zero-based index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[expect(
    clippy::cast_sign_loss,
    reason = "LoadChunk passes the uint index as an int"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_order(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_order(State(ls), num as u32).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldCustomString`, the `main_chunk` procedure; `index` is the custom string's.
#[expect(unsafe_code, reason = "a C ABI export")]
#[expect(
    clippy::cast_sign_loss,
    reason = "LoadChunk passes the uint index as an int"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_custom_string(
    ls: *mut LoadgameState,
    index: i32,
) -> OldChunkStatus {
    load_old_custom_string(State(ls), index as usize).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadTTDPatchExtraChunks`, the `main_chunk` procedure.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_ttdpatch_extra_chunks(
    ls: *mut LoadgameState,
    _num: i32,
) -> OldChunkStatus {
    load_ttdpatch_extra_chunks(State(ls)).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `FixTTOEngines`, which `LoadTTOMain` calls: 1 when converted, 0 when it returns false.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_fix_tto_engines(s: &crate::engine::Services) -> u8 {
    u8::from(fix_tto_engines(s))
}

/// `LoadOldEngine`, the `main_chunk` procedure; `num` is the engine's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_engine(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_engine(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldIndustry`, the `main_chunk` procedure; `num` is the industry's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_industry(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_industry(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldSubsidy`, the `main_chunk` procedure; `num` is the subsidy's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_subsidy(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_subsidy(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldEngineName`, the `main_chunk` procedure; `num` is the engine's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_engine_name(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_engine_name(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

#[cfg(test)]
mod tests {
    use super::super::oldloader::{BUFFER_SIZE, OldLoaderServices};
    use super::*;
    use crate::map_func::fixture::TestMap;

    extern "C" fn unused_main(_: *mut LoadgameState) -> OldChunkStatus {
        std::process::abort()
    }
    extern "C" fn unused_allocate(_: u32, _: u32) -> bool {
        std::process::abort()
    }

    /// The state of a load that reads `data`, one literal run, with `services`.
    fn reading(services: &OldLoaderServices, data: &[u8]) -> LoadgameState {
        let mut buffer = [0; BUFFER_SIZE];
        buffer[0] = u8::try_from(data.len() - 1).unwrap();
        buffer[1..=data.len()].copy_from_slice(data);
        LoadgameState {
            services: std::ptr::from_ref(services),
            file: std::ptr::null_mut(),
            chunk_size: 0,
            decoding: false,
            decode_char: 0,
            buffer_count: u32::try_from(data.len() + 1).unwrap(),
            buffer_cur: 0,
            buffer,
            total_read: 0,
            vehicle_multiplier: 1,
            read_ttdpatch_flags: false,
            old_extra_chunk_nums: 0,
            bump_assert_value: 0,
            vehicle_names: std::ptr::null_mut(),
            vehicle_names_count: 0,
        }
    }

    /// `LoadOldOrder` stages each packed order and, where it is not `OT_NOTHING`, links the
    /// item before it to it, an `OT_NOTHING` item included; an `OT_NOTHING` order links none.
    #[test]
    #[expect(unsafe_code, reason = "reads the staged old orders")]
    fn old_orders_link_the_item_before_each_valid_order() {
        // The codec's lock serializes the old order pool.
        let _codec = super::super::test_codec::TestCodec::new(
            super::super::SaveLoadVersion::SAVEGAME_VERSION,
        );
        super::super::order_sl::clear_old_orders();
        let map = TestMap::new(1, 1);
        let mut savegame_type = SavegameType::SGT_TTD;
        let mut ttdp_version = 0;
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: std::ptr::null(),
            map_allocate: unused_allocate,
            remap_town: crate::test_tables::unreachable2,
            savegame_type: &raw mut savegame_type,
            shared: std::ptr::from_ref(map.shared()),
            ttdp_version: &raw mut ttdp_version,
        };
        // A station order to 3, nothing, a depot order to 5 with flag 1, a waypoint-less type 1
        // order to 7: destination in the high byte, flags and type in the low byte's nibbles.
        let packed: [u16; 4] = [0x0301, 0x0000, 0x0512, 0x0701];
        let mut state = reading(&services, &packed.map(u16::to_le_bytes).concat());
        for num in 0..4 {
            assert_eq!(
                openttd_rust_oldloader_load_old_order(&raw mut state, num),
                OLD_CHUNK_DONE
            );
        }
        let staged: Vec<_> = (1..=4)
            .map(|reference| {
                // SAFETY: One of the four staged items, serialized by the codec's lock.
                let item = unsafe { *get_old_order(reference) };
                (
                    item.order.r#type,
                    item.order.flags,
                    item.order.dest,
                    item.next,
                )
            })
            .collect();
        assert_eq!(
            staged,
            [(1, 0, 3, 0), (0, 0, 0, 3), (2, 1, 5, 4), (1, 0, 7, 0)]
        );
        super::super::order_sl::clear_old_orders();
    }

    #[test]
    fn the_map_parts_store_every_byte_they_read() {
        let map = TestMap::new(1, 1);
        let mut savegame_type = SavegameType::SGT_TTD;
        let mut ttdp_version = 0;
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: std::ptr::null(),
            map_allocate: unused_allocate,
            remap_town: crate::test_tables::unreachable2,
            savegame_type: &raw mut savegame_type,
            // The map outlives the load.
            shared: std::ptr::from_ref(map.shared()),
            ttdp_version: &raw mut ttdp_version,
        };
        // Part 1: m1, m2, m3 and m4 pairs, and one byte of four packed m6 values;
        // part 2: the type byte, with the height in its low nibble, and m5.
        let data: [u8; 25] = [
            1,
            2,
            3,
            4,
            5,
            6,
            7,
            8,
            9,
            10,
            11,
            12,
            13,
            14,
            15,
            16,
            0b1110_0100,
            0x01,
            0x12,
            0x23,
            0x34,
            21,
            22,
            23,
            24,
        ];
        let mut state = reading(&services, &data);
        load_old_map_part1(State(&raw mut state)).expect("part 1 reads its bytes");
        load_old_map_part2(State(&raw mut state)).expect("part 2 reads its bytes");

        let fields: Vec<_> = map.with_world(|world| {
            (0..4)
                .map(|index| {
                    let tile = TileIndex::from_base(index);
                    let t = world.types.fields(tile).expect("tile in range");
                    (t.m1(), t.m2(), t.m3(), t.m4(), t.m6(), t.kind(), t.m5())
                })
                .collect()
        });
        assert_eq!(
            fields,
            [
                (1, 5, 9, 10, 0, 0x01, 21),
                (2, 6, 11, 12, 1, 0x12, 22),
                (3, 7, 13, 14, 2, 0x23, 23),
                (4, 8, 15, 16, 3, 0x34, 24),
            ]
        );
    }
    /// `LoadOldCustomString`: a TTO cell is 24 bytes and any other 32, each read whole into
    /// the old name of its index, which is resized to the cell, and nothing past the cell is
    /// read.
    #[test]
    fn custom_strings_read_whole_cells_by_savegame_type() {
        // The codec's lock serializes `_old_name_array`.
        let _codec = super::super::test_codec::TestCodec::new(
            super::super::SaveLoadVersion::SAVEGAME_VERSION,
        );
        super::super::strings_sl::initialize_old_names();
        for (mut savegame_type, length, index) in [
            (SavegameType::SGT_TTO, 24u8, 3usize),
            (SavegameType::SGT_TTD, 32, 499),
        ] {
            let mut ttdp_version = 0;
            let services = OldLoaderServices {
                load_ttd_main: unused_main,
                load_tto_main: unused_main,
                clock: std::ptr::null(),
                map_allocate: unused_allocate,
                remap_town: crate::test_tables::unreachable2,
                savegame_type: &raw mut savegame_type,
                shared: std::ptr::null(),
                ttdp_version: &raw mut ttdp_version,
            };
            let data: Vec<u8> = (1..=length).collect();
            super::super::strings_sl::with_old_names(|names| names[index] = vec![b'x'; 40]);
            let mut buffer = [0; BUFFER_SIZE];
            // One literal run of the cell and one byte past it.
            buffer[0] = length;
            buffer[1..=usize::from(length)].copy_from_slice(&data);
            buffer[usize::from(length) + 1] = 0xEE;
            let mut state = LoadgameState {
                services: &raw const services,
                file: std::ptr::null_mut(),
                chunk_size: 0,
                decoding: false,
                decode_char: 0,
                buffer_count: u32::from(length) + 2,
                buffer_cur: 0,
                buffer,
                total_read: 0,
                vehicle_multiplier: 1,
                read_ttdpatch_flags: false,
                old_extra_chunk_nums: 0,
                bump_assert_value: 0,
                vehicle_names: std::ptr::null_mut(),
                vehicle_names_count: 0,
            };
            assert_eq!(
                openttd_rust_oldloader_load_old_custom_string(&raw mut state, index as i32),
                OLD_CHUNK_DONE
            );
            assert_eq!(state.total_read, u32::from(length));
            let name = super::super::strings_sl::with_old_names(|names| names[index].clone());
            assert_eq!(name, data);
        }
        super::super::strings_sl::reset_old_names();
    }

    /// A load of a `savegame_type` savegame reading `data`, one literal run.
    fn read<R>(
        mut savegame_type: SavegameType,
        data: &[u8],
        f: impl FnOnce(State) -> R,
    ) -> (R, u32) {
        let mut ttdp_version = 0;
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: std::ptr::null(),
            map_allocate: unused_allocate,
            remap_town: crate::test_tables::unreachable2,
            savegame_type: &raw mut savegame_type,
            shared: std::ptr::null(),
            ttdp_version: &raw mut ttdp_version,
        };
        let mut buffer = [0; BUFFER_SIZE];
        buffer[0] = u8::try_from(data.len() - 1).expect("one literal run");
        buffer[1..=data.len()].copy_from_slice(data);
        let mut state = LoadgameState {
            services: &raw const services,
            file: std::ptr::null_mut(),
            chunk_size: 0,
            decoding: false,
            decode_char: 0,
            buffer_count: u32::try_from(data.len() + 1).expect("a short run"),
            buffer_cur: 0,
            buffer,
            total_read: 0,
            vehicle_multiplier: 1,
            read_ttdpatch_flags: false,
            old_extra_chunk_nums: 0,
            bump_assert_value: 0,
            vehicle_names: std::ptr::null_mut(),
            vehicle_names_count: 0,
        };
        let result = f(State(&raw mut state));
        (result, state.total_read)
    }

    /// One engine of an old savegame: `company_avail`, the ten words that follow it, and the
    /// four bytes, the first and third of them skipped.
    fn old_engine_bytes(company_avail: u16) -> Vec<u8> {
        let mut data = company_avail.to_le_bytes().to_vec();
        for word in [0xFFFE_u16, 0x8001, 1, 2, 3, 4, 5, 6, 7, 8] {
            data.extend(word.to_le_bytes());
        }
        data.extend([0xEE, 2, 0xEE, 9]);
        data
    }

    /// `LoadOldEngine`: a TTD engine is 28 bytes into the staging and a TTO one 26 bytes into
    /// the TTO engines; `intro_date` and `age` widen unsigned.
    #[test]
    fn old_engines_read_engine_chunk_by_savegame_type() {
        let _codec = super::super::test_codec::TestCodec::new(
            super::super::SaveLoadVersion::SAVEGAME_VERSION,
        );
        super::super::engine_sl::reset_temp_engine_data();
        for (savegame_type, length) in [(SavegameType::SGT_TTD, 28), (SavegameType::SGT_TTO, 26)] {
            let mut data = old_engine_bytes(0x0105);
            data.extend([0xEE; 3]);
            let (status, read) = read(savegame_type, &data, |ls| {
                openttd_rust_oldloader_load_old_engine(ls.0, 0)
            });
            assert_eq!((status, read), (OLD_CHUNK_DONE, length));
            let e = if savegame_type == SavegameType::SGT_TTO {
                old_engine(0)
            } else {
                get_temp_data_engine(EngineID::from_base(0))
            };
            assert_eq!(e.company_avail().base(), 0x0105);
            assert_eq!((e.intro_date().base(), e.age()), (0xFFFE, 0x8001));
            assert_eq!(
                [
                    e.reliability(),
                    e.reliability_spd_dec(),
                    e.reliability_start(),
                    e.reliability_max(),
                    e.reliability_final(),
                    e.duration_phase_1(),
                    e.duration_phase_2(),
                    e.duration_phase_3()
                ],
                [1, 2, 3, 4, 5, 6, 7, 8]
            );
            assert_eq!((e.flags().base(), e.preview_wait()), (2, 9));
        }
        super::super::engine_sl::reset_temp_engine_data();
    }

    /// `LoadOldSubsidy`: the two one-byte ends are the IDs, their types stay the default, and
    /// the subsidy has the index of its place. One without a valid cargo is read whole and
    /// leaves no subsidy.
    #[test]
    #[expect(unsafe_code, reason = "reads the loaded subsidy")]
    fn old_subsidies_keep_their_index_and_go_without_a_valid_cargo() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _subsidies = crate::subsidy_base::fixture::TestSubsidies::new();
        let load = |num, data: &[u8]| {
            read(SavegameType::SGT_TTD, data, |ls| {
                openttd_rust_oldloader_load_old_subsidy(ls.0, num)
            })
        };
        assert_eq!(load(0, &[0xFF, 1, 2, 3, 0xEE]), (OLD_CHUNK_DONE, 4));
        assert_eq!(SUBSIDY_POOL.num_items(), 0);
        assert_eq!(load(5, &[7, 200, 250, 251, 0xEE]), (OLD_CHUNK_DONE, 4));
        assert_eq!(SUBSIDY_POOL.num_items(), 1);
        // SAFETY: The loaded subsidy, which nothing changes for the comparison.
        let s = unsafe { &*SUBSIDY_POOL.get(SubsidyID::from_base(5)) };
        assert_eq!(
            (s.index.base(), s.cargo_type.base(), s.remaining, s.awarded),
            (5, 7, 200, CompanyID::Invalid)
        );
        assert_eq!(
            [s.src, s.dst].map(|end| (end.id.base(), end.r#type.to_underlying())),
            [(250, 0), (251, 0)]
        );
    }

    extern "C" fn failed(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("a native assertion failed");
    }
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static ORDERS: std::cell::Cell<*const crate::orders::Leaves> =
            const { std::cell::Cell::new(std::ptr::null()) };
    }
    extern "C" fn orders() -> *const crate::orders::Leaves {
        ORDERS.get()
    }
    extern "C" fn no_draw(_: *mut std::ffi::c_void) -> u32 {
        0
    }
    unsafe extern "C" fn save_seeds() -> crate::services::RandomSeeds {
        crate::services::RandomSeeds {
            random: [0; 2],
            interactive: [0; 2],
        }
    }
    unsafe extern "C" fn restore_seeds(_: crate::services::RandomSeeds) {}
    unsafe extern "C" fn set_seed(_: u32) {}

    /// The engine table in the temperate climate, with engines that never expire, and over
    /// `vehicles`.
    fn engine_services(
        vehicles: &[crate::vehicle::VehicleRef],
    ) -> &'static crate::engine::Services {
        use crate::test_kit::leak;
        let settings = leak(crate::settings_type::SettingAddresses {
            generation_seed: leak(0),
            landscape: leak(LandscapeType::Temperate.to_underlying()),
            never_expire_vehicles: leak(true),
            starting_year: leak(1950),
            ..crate::settings_type::SettingAddresses::NULL
        });
        let shared: &'static Services = leak(Services {
            random: no_draw,
            settings,
            ..crate::test_tables::SHARED
        });
        let mut capabilities = crate::engine_capabilities::test_table_with_shared(shared);
        let pool = Box::leak(Box::new(crate::test_kit::TestPool::<
            crate::vehicle_type::VehicleID,
            crate::vehicle_base::VehicleRecord,
            std::ffi::c_void,
        >::new(vehicles.len())));
        for v in vehicles {
            pool.push(std::ptr::without_provenance_mut(1), v.0.as_ptr());
        }
        ORDERS.set(leak(crate::orders::Leaves {
            scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
                pool: pool.descriptor_slot(),
                ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
            }),
            ..crate::test_tables::ORDERS
        }));
        capabilities.vehicles = leak(crate::vehicle::VehicleServices {
            orders,
            ..crate::test_tables::VEHICLE
        });
        leak(crate::engine::Services {
            capabilities: leak(capabilities),
            rng: leak(crate::services::RandomServices {
                restore: restore_seeds,
                save: save_seeds,
                set_seed,
            }),
            shared,
            ..crate::test_tables::ENGINE
        })
    }

    /// `FixTTOEngines`: vehicles take their TTD engines, and an engine TTO does not have stops
    /// it; a remapped engine takes eleven fields of its TTO engine and is available to all
    /// when any TTO engine remapped to it was available; an engine without an equivalent is
    /// started 1920 years on, with the date restored after it.
    #[test]
    fn fix_tto_engines_remaps_and_starts_the_defaults() {
        // The calendar date is process-wide, so the test runs in its own process.
        if crate::services_assert::isolate_test_check(
            "saveload::oldloader_sl::tests::fix_tto_engines_remaps_and_starts_the_defaults",
            failed,
        ) {
            return;
        }
        let v = crate::vehicle::VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_TRAIN,
        ));
        let s = engine_services(&[v]);
        set_calendar_date(CalendarDate::from_base(13000));
        // Engines 2 to 6 of TTO are TTD's 8, whose equivalent is 5; 7 is 9 and not available.
        for (num, avail) in [(5, 0), (6, 1), (7, 0)] {
            let e = old_engine(num);
            e.set_company_avail(CompanyMask::from_base(avail));
            e.set_intro_date(CalendarDate::from_base(40));
            e.set_age(41);
            e.set_reliability(42);
            e.set_reliability_spd_dec(43);
            e.set_reliability_start(44);
            e.set_reliability_max(45);
            e.set_reliability_final(46);
            e.set_duration_phase_1(47);
            e.set_duration_phase_2(48);
            e.set_duration_phase_3(49);
            e.set_flags(EngineFlags::from_element(EngineFlag::ExclusivePreview));
            e.set_preview_wait(50);
        }

        v.set_engine_type(EngineID::from_base(103));
        assert_eq!(openttd_rust_oldloader_fix_tto_engines(s), 0);
        v.set_engine_type(EngineID::from_base(102));
        assert_eq!(openttd_rust_oldloader_fix_tto_engines(s), 1);
        assert_eq!(v.engine_type(), EngineID::from_base(253));

        for (id, avail, flags) in [(8, 0xFFFF, 0b11), (9, 0, 0b10)] {
            let e = get_temp_data_engine(EngineID::from_base(id));
            assert_eq!((e.intro_date().base(), e.age()), (40, 41));
            assert_eq!(
                [
                    e.reliability(),
                    e.reliability_spd_dec(),
                    e.reliability_start(),
                    e.reliability_max(),
                    e.reliability_final(),
                    e.duration_phase_1(),
                    e.duration_phase_2(),
                    e.duration_phase_3()
                ],
                [42, 43, 44, 45, 46, 47, 48, 49]
            );
            assert_eq!((e.company_avail().base(), e.flags().base()), (avail, flags));
            assert_eq!(e.preview_wait(), 0);
            assert_eq!(e.preview_company(), CompanyID::Invalid);
            assert!(e.preview_asked().all());
        }

        // Engine 89, a temperate wagon introduced on day 1827, has no TTO equivalent. Its age is
        // in 30-day months, where `StartupOneEngine` alone counts 367 calendar months.
        let e = get_temp_data_engine(EngineID::from_base(89));
        assert_eq!(e.intro_date().base(), 1827);
        assert_eq!(e.age(), 372);
        assert!(e.company_avail().all() && e.flags().test(EngineFlag::Available));
        // Engine 1 has none either and is past its introduction, but is not of this climate, so
        // no company has it.
        let e = get_temp_data_engine(EngineID::from_base(1));
        assert_eq!(e.intro_date().base(), 12784);
        assert!(!e.company_avail().any() && e.flags().test(EngineFlag::Available));
        assert_eq!(calendar_date(), CalendarDate::from_base(13000));
        // The default set is trains, then road vehicles from 116.
        assert_eq!(e.r#type(), VehicleType::VEH_TRAIN);
        let bus = get_temp_data_engine(EngineID::from_base(116));
        assert_eq!(bus.r#type(), VehicleType::VEH_ROAD);
        assert_eq!(bus.grf_prop().local_id(), 0);
    }

    /// The tables a deletion reads: an industry of no size reaches nothing else in them.
    fn deletion_table(
        shared: &'static crate::services::Services,
    ) -> &'static crate::animated_tile::Services {
        crate::test_kit::leak(crate::animated_tile::Services {
            industries: crate::test_kit::leak(crate::industry::Services {
                shared,
                resolver: crate::test_kit::leak(crate::industry::resolver::ResolverServices {
                    lifecycle: &crate::test_tables::INDUSTRY_LIFECYCLE,
                    ..crate::test_tables::INDUSTRY_RESOLVER
                }),
                ..crate::industry::Services::TEST_TABLE
            }),
            ..crate::test_tables::ANIMATION
        })
    }

    /// An industry of a TTO savegame, of town 7.
    fn tto_industry([waiting, r#type, colour]: [u8; 3], tile: u16) -> Vec<u8> {
        let mut data = tile.to_le_bytes().to_vec();
        data.extend(7_u32.to_le_bytes()); // town
        data.extend([0, 3, 0xEE, 0xEE]); // w, h, produced_cargo
        data.extend([waiting, waiting + 1, 31, 32]); // waiting, rate
        data.extend([0xEE, 0xEE, 0xEE, 16]); // accepts_cargo, prod_level
        for word in [41_u16, 42, 51, 52] {
            data.extend(word.to_le_bytes()); // this month
        }
        data.extend([0xEE; 2]);
        for word in [61_u16, 62, 71, 72] {
            data.extend(word.to_le_bytes()); // last month
        }
        data.extend([r#type, 77, 16, colour]); // type, counter, owner, colour
        data
    }

    /// `LoadOldIndustry` of a TTO savegame: byte-wide waiting cargo, the types above 6 moved up
    /// for the printing works and iron ore mines given their own, the production year of the
    /// current economy date and the remapped colour. A record without a tile leaves no industry,
    /// but its arrays are staged for the next one all the same.
    #[test]
    #[expect(unsafe_code, reason = "reads the loaded industries")]
    fn tto_industries_remap_type_year_and_colour() {
        extern "C" fn calendar_units(_: bool) -> bool {
            false
        }
        extern "C" fn remap_town(town: u32, fallback: u32) -> *mut crate::town_type::TownHandle {
            std::ptr::without_provenance_mut((town * 1000 + fallback) as usize)
        }
        extern "C" fn no_random(_: *mut std::ffi::c_void) -> u32 {
            unreachable!()
        }
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _codec = super::super::test_codec::TestCodec::new(
            super::super::SaveLoadVersion::SAVEGAME_VERSION,
        );
        crate::window_func::testing::take();
        let _industries = crate::industry::record::fixture::TestIndustries::new();
        let shared = crate::test_kit::leak(crate::services::Services {
            sprite_groups: super::super::test_codec::test_sprite_groups,
            ..crate::services::fixture(std::ptr::null_mut(), no_random)
        });
        let previous = crate::animated_tile::exchange(deletion_table(shared));
        let clock = crate::timer_game_common::ClockServices {
            using_wallclock_units: calendar_units,
            ..crate::test_tables::CLOCK
        };
        let mut savegame_type = SavegameType::SGT_TTO;
        let mut ttdp_version = 0;
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: &raw const clock,
            map_allocate: unused_allocate,
            remap_town,
            savegame_type: &raw mut savegame_type,
            shared,
            ttdp_version: &raw mut ttdp_version,
        };
        let year = crate::timer_game_economy::convert_date_to_ymd(
            &clock,
            crate::timer_game_common::economy_date(),
        )
        .year;
        // Each record's tile, waiting cargo, type and colour.
        let cases: [(u16, u8, u8, u8); 6] = [
            (300, 5, 6, 0),
            (301, 6, 7, 3),
            // The original adds one first, so its type 9 becomes 10 and then the iron ore mine.
            (302, 7, 9, 15),
            (0, 99, 4, 1),
            (303, 8, 10, 16),
            (304, 9, 255, 1),
        ];
        for (num, (tile, waiting, r#type, colour)) in cases.into_iter().enumerate() {
            let mut data = tto_industry([waiting, r#type, colour], tile);
            let length = data.len() as u32;
            data.push(0xEE);
            let mut state = reading(&services, &data);
            assert_eq!(
                openttd_rust_oldloader_load_old_industry(&raw mut state, num as i32),
                OLD_CHUNK_DONE
            );
            assert_eq!(state.total_read, length);
        }
        crate::animated_tile::exchange(previous);
        let loaded: Vec<_> = INDUSTRY_POOL
            .iter()
            .map(|i| {
                // SAFETY: A live item, which nothing changes for the borrow.
                let i = unsafe { &*i };
                assert_eq!((i.location.h, i.prod_level, i.counter), (3, 16, 77));
                assert_eq!((i.last_prod_year, i.accepted.len()), (year, 3));
                assert_eq!(
                    i.town.addr(),
                    7000 + i.location.tile.base() as usize,
                    "the town of the record or the closest to the tile"
                );
                let p = &i.produced[1];
                assert_eq!((i.produced.len(), p.rate), (2, 32));
                let month = |n: usize| (p.history[n].production, p.history[n].transported);
                assert_eq!([month(0), month(1)], [(42, 52), (62, 72)]);
                (
                    i.index.base(),
                    i.produced[0].waiting,
                    i.r#type.base(),
                    i.random_colour,
                )
            })
            .collect();
        assert_eq!(
            loaded,
            [
                (0, 5, 6, Colours::COLOUR_DARK_BLUE),
                (1, 6, 8, Colours::COLOUR_RED),
                (2, 7, 18, Colours::COLOUR_PINK),
                (4, 8, 11, Colours::COLOUR_GREY),
                (5, 9, 0, Colours::COLOUR_GREY),
            ]
        );
    }
}
