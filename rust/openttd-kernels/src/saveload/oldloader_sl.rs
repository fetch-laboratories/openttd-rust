/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The map parts of `oldloader_sl.cpp`: reading the old map arrays, the `TTDPatch` flags kept in
//! them, and converting the TTD and TTO map arrays; with `LoadOldOrder`,
//! `LoadOldCustomString` and `LoadTTDPatchExtraChunks`.
//!
//! The map, order, custom string and extra chunk procedures stand in the native `main_chunk` as their
//! own exports; the native
//! procedures that still call `ReadTTDPatchFlags`, `FixTTDMapArray` and `FixTTOMapArray` call
//! their exports where the original calls them. Each body reads and writes the map through
//! one `map_func::World`. The old loader allocates the map before the first part only for TTO,
//! through `Map::Allocate` in `LoadOldMapPart1`, before that body builds its `World`; nothing
//! else these bodies call allocates the map or yields the game-state mutex. The calls out are
//! `Random`, `Map::Allocate` and the native file read. `SetTileType`'s assertion reads
//! `construction.freeform_edges`, which the load cleared, at the call.

use super::SavegameType;
use super::oldloader::{
    LoadgameState, OLD_CHUNK_DONE, OLD_CHUNK_THREW, OLD_MAP_SIZE, OldChunkStatus, State, Threw,
    read_uint16, read_uint32,
};
use super::order_sl::{allocate_old_order, get_old_order, unpack_old_order};
use crate::bitmath_func::{gb, gb_u8, has_bit, sb_u16};
use crate::company_type::Owner;
use crate::debug::debug;
use crate::map_func::{Map, World};
use crate::order_type::OrderType;
use crate::services::Services;
use crate::tile_map::set_tile_type;
use crate::tile_type::{TileIndex, TileType};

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
            map_allocate: unused_allocate,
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
            map_allocate: unused_allocate,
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
                map_allocate: unused_allocate,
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
}
