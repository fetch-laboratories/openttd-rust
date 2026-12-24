/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The map parts of `oldloader_sl.cpp`: reading the old map arrays, the `TTDPatch` flags kept in
//! them, and converting the TTD and TTO map arrays; with `LoadOldOrder`,
//! `LoadOldCustomString`, `LoadOldTown`, `LoadOldDepot`, `LoadOldStation`, `LoadOldIndustry`, `LoadOldCompany`,
//! `LoadOldSubsidy`, `LoadTTDPatchExtraChunks`, `LoadOldVehicle`, `FixOldVehicles`, `FixTTOCompanies`, `FixTTDDepots`, `FixOldTowns`, `RemapTown` and the engine procedures.
//!
//! The engines are read into the staging of `engine_sl` or, for TTO, into [`OLD_ENGINES`],
//! from which `FixTTOEngines` fills the staging. No address of a staged engine is kept across
//! a call that can append to the staging.
//!
//! A town's, depot's, station's, company's or vehicle's record is live from its allocation on, and its fields are read and written in
//! place between the reads of the file.
//!
//! The map, order, custom string, engine, town, depot, station, company, vehicle and extra chunk procedures stand in the native
//! `main_chunk` as their own exports. `LoadTTDMain` and `LoadTTOMain`, which are still native,
//! call `FixTTDMapArray`, `FixTTDDepots`, `FixTTOMapArray`, `FixTTOEngines`, `FixOldTowns`, `FixOldVehicles` and
//! `FixTTOCompanies` through
//! their exports where the original calls them. Each body reads and writes the map through
//! one `map_func::World`. The old loader allocates the map before the first part only for TTO,
//! through `Map::Allocate` in `LoadOldMapPart1`, before that body builds its `World`; nothing
//! else these bodies call allocates the map or yields the game-state mutex. The calls out are
//! `Random`, `Map::Allocate` and the native file read. `SetTileType`'s assertion reads
//! `construction.freeform_edges`, which the load cleared, at the call.

use super::SavegameType;
use super::company_sl::new_company_at;
use super::engine_sl::get_temp_data_engine;
use super::oldloader::{
    LoadgameState, OLD_CHUNK_DONE, OLD_CHUNK_FAILED, OLD_CHUNK_THREW, OLD_MAP_SIZE, OldChunkStatus,
    State, Threw, read_uint16, read_uint32,
};
use super::order_sl::{allocate_old_order, get_old_order, unpack_old_order};
use super::station_sl::new_station_at;
use super::strings_sl::{copy_from_old_name, remap_old_string_id};
use super::town_sl::append_supplied;
use super::vehicle_sl::{append_packet, new_vehicle_at};
use crate::airport::{AirportBlock, AirportBlocks};
use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::{clr_bit, clr_bit8, gb, gb_u8, gb_u16, has_bit, sb_u16, set_bit8};
use crate::cargo_storage::{CargoPacket, StationCargoList};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargopacket::CARGOPACKET_POOL;
use crate::cargotype::TownAcceptanceEffect;
use crate::company::{CompanyEconomyEntry, CompanyRef, calculate_company_value};
use crate::company_identity::set_company_colour;
use crate::company_type::{CompanyID, CompanyMask, Owner};
use crate::debug::debug;
use crate::depot_base::{DEPOT_POOL, Depot, DepotRef, iterate_depots};
use crate::depot_type::DepotID;
use crate::direction_type::Direction;
use crate::disaster::DisasterVehicle;
use crate::effect::EffectVehicle;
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
use crate::math::{is_inside_bs, is_inside_mm};
use crate::newgrf_station::commands;
use crate::order_type::{OrderType, VehicleOrderID};
use crate::orders::{consist, make_dummy};
use crate::raw_field::{read_field, write_field};
use crate::road::Part;
use crate::roadveh::RoadVehicleStates;
use crate::services::{ByteSpan, Services};
use crate::ship_control::Ship;
use crate::source_type::SourceID;
use crate::station_base::{Airport, GoodsEntry, goods_entry};
use crate::station_type::{StationFacilities, StationHadVehicleOfType, StationID};
use crate::strings_type::{SPECSTR_PRESIDENT_NAME, SPECSTR_TOWNNAME_START, StringID};
use crate::subsidy_base::{SUBSIDY_POOL, Subsidy};
use crate::subsidy_type::SubsidyID;
use crate::table::strings::{
    STR_NULL, STR_SV_AIRCRAFT_NAME, STR_SV_EMPTY, STR_SV_ROAD_VEHICLE_NAME, STR_SV_SHIP_NAME,
    STR_SV_STNAME, STR_SV_TRAIN_NAME, STR_SV_UNNAMED,
};
use crate::tile_map::set_tile_type;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, CalendarYear, convert_date_to_ymd, convert_ymd_to_date,
};
use crate::timer_game_common::{calendar_date, set_calendar_date};
use crate::timer_game_economy::{EconomyDate, EconomyTime, EconomyYear};
use crate::town::TownFlags;
use crate::town::record::{SuppliedHistory, TOWN_POOL, Town, delete_town};
use crate::town::spatial::{calc_closest_town_from_tile, rebuild_town_kdtree};
use crate::town_type::TownID;
use crate::townname_data::{NAME_FRENCH_REAL, NAME_SILLY_1, NAME_SILLY_2, NAME_SPANISH_REAL};
use crate::track_type::TrackBits;
use crate::train::{Handle, TrainForceProceeding};
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_base::{VehStates, get_if_valid, pool_id, vehicles};
use crate::vehicle_func::is_company_buildable_vehicle_type;
use crate::vehicle_type::{VehicleID, VehicleType};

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
    if ls.savegame_type() == SavegameType::SGT_TTO {
        crate::map::allocate(ls.shared(), OLD_MAP_SIZE, OLD_MAP_SIZE);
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

/// `FixTTDDepots`.
fn fix_ttd_depots(ls: State) {
    let s = ls.shared();
    let w = World::new(s);
    for d in iterate_depots().filter(|d| d.index().base() >= 252) {
        let xy = d.xy();
        if !w.is_depot_tile(xy) || DepotID::from_base((s.depot_index)(xy.base())) != d.index() {
            /* Workaround for SVXConverter bug, depots 252-255 could be invalid */
            d.delete(orders_services(s));
        }
    }
}

/// `RemapOldTownName`.
fn remap_old_town_name(townnameparts: u32, old_town_name_type: u8) -> u32 {
    let fix_num = |i: u32, n: usize, s: u8| ((i << 16) / n as u32 + 1) << s;

    match old_town_name_type {
        // English, American
        0 | 3 => {
            /* Already OK */
            townnameparts
        }

        // French
        1 => {
            /* For some reason 86 needs to be subtracted from townnameparts
             * 0000 0000 0000 0000 0000 0000 1111 1111 */
            fix_num(townnameparts.wrapping_sub(86), NAME_FRENCH_REAL.len(), 0)
        }

        // German
        2 => {
            debug!(misc, 0, "German Townnames are buggy ({})", townnameparts);
            townnameparts
        }

        // Latin-American
        4 => {
            /* 0000 0000 0000 0000 0000 0000 1111 1111 */
            fix_num(townnameparts, NAME_SPANISH_REAL.len(), 0)
        }

        // Silly
        5 => {
            /* NUM_SILLY_1 - lower 16 bits
             * NUM_SILLY_2 - upper 16 bits without leading 1 (first 8 bytes)
             * 1000 0000 2222 2222 0000 0000 1111 1111 */
            fix_num(townnameparts, NAME_SILLY_1.len(), 0)
                | fix_num(gb(townnameparts, 16, 8), NAME_SILLY_2.len(), 16)
        }

        _ => 0,
    }
}

/// `FixOldTowns`.
#[expect(unsafe_code, reason = "renames the live towns in place")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "townnametype is the uint16_t part of a StringID"
)]
fn fix_old_towns(ls: State) {
    /* Convert town-names if needed */
    for town in TOWN_POOL.iter() {
        // SAFETY: A live town, to which no reference is held; field-sized accesses.
        unsafe {
            if is_inside_mm(usize::from((*town).townnametype), 0x20C1, 0x20C3) {
                let town_name = ls.shared().settings().town_name();
                (*town).townnametype =
                    (SPECSTR_TOWNNAME_START.base() + u32::from(town_name)) as u16;
                (*town).townnameparts = remap_old_town_name((*town).townnameparts, town_name);
            }
        }
    }
}

/// `RemapTownIndex`.
fn remap_town_index(ls: State, x: u32) -> u32 {
    let offset = x.wrapping_sub(0x264);
    if ls.savegame_type() == SavegameType::SGT_TTO {
        offset / 78
    } else {
        offset / 94
    }
}

/// `RemapTown` of the town `_old_town_index` refers to.
fn remap_town(ls: State, old_town_index: u32, fallback: TileIndex) -> *mut Town {
    /* In some cases depots, industries and stations could refer to a missing town. */
    // The whole quotient is tested: only one that fits a `TownID` is narrowed to it.
    if let Some(t) = u16::try_from(remap_town_index(ls, old_town_index))
        .ok()
        .and_then(|index| TOWN_POOL.get_if_valid(TownID::from_base(index)))
    {
        return t;
    }
    /* In case the town that was referred to does not exist, find the closest.
     * However, this needs the kd-tree to be present. */
    rebuild_town_kdtree(ls.shared());
    calc_closest_town_from_tile(ls.shared(), fallback, u32::MAX).cast_mut()
}

/// `town_chunk`: the fields of the new town `t` in their order, with the TTD-only ones. Returns
/// `_old_pass_supplied` and `_old_mail_supplied`, all of which every row reads. A read that throws
/// leaves the fields read before it.
#[expect(unsafe_code, reason = "fills the town in place")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "flags, have_ratings and statues are stored narrower than the file has them"
)]
fn load_old_town_row(ls: State, t: *mut Town) -> Result<[[SuppliedHistory; 2]; 2], Threw> {
    let ttd = ls.savegame_type() != SavegameType::SGT_TTO;
    let mut pass = [SuppliedHistory::default(); 2];
    let mut mail = [SuppliedHistory::default(); 2];
    // SAFETY: The new town, which no read reaches; each statement's access ends with it.
    unsafe {
        (*t).xy = TileIndex::from_base(u32::from(read_uint16(ls)?));
        skip(ls, 2)?; // population, no longer in use
        (*t).townnametype = read_uint16(ls)?;
        (*t).townnameparts = read_uint32(ls)?;
        (*t).grow_counter = u16::from(ls.read_byte()?);
        skip(ls, 1)?; // sort_index, no longer in use
        skip(ls, 4)?; // sign-coordinates, no longer in use
        skip(ls, 2)?; // namewidth, no longer in use
        (*t).flags = TownFlags::from_base(read_uint16(ls)? as u8);
        skip(ls, 10)?; // radius, no longer in use

        for company in 0..8 {
            (*t).ratings[company] = read_uint16(ls)?.cast_signed();
        }

        (*t).have_ratings = CompanyMask::from_base(read_uint32(ls)? as u16);
        (*t).statues = CompanyMask::from_base(read_uint32(ls)? as u16);
        skip(ls, 2)?; // num_houses, no longer in use
        (*t).time_until_rebuild = u16::from(ls.read_byte()?);
        (*t).growth_rate = u16::from(ls.read_byte()?);

        /* Slots 0 and 2 are passengers and mail respectively for old saves. */
        for month in [THIS_MONTH, LAST_MONTH].map(usize::from) {
            pass[month].production = u32::from(read_uint16(ls)?);
            mail[month].production = u32::from(read_uint16(ls)?);
            pass[month].transported = u32::from(read_uint16(ls)?);
            mail[month].transported = u32::from(read_uint16(ls)?);
        }

        skip(ls, 2)?; // pct_pass_transported / pct_mail_transported, now computed on the fly

        if ttd {
            const FOOD: usize = TownAcceptanceEffect::TAE_FOOD.to_underlying() as usize;
            const WATER: usize = TownAcceptanceEffect::TAE_WATER.to_underlying() as usize;
            (*t).received[FOOD].new_act = read_uint16(ls)?;
            (*t).received[WATER].new_act = read_uint16(ls)?;
            (*t).received[FOOD].old_act = read_uint16(ls)?;
            (*t).received[WATER].old_act = read_uint16(ls)?;
        }
        (*t).road_build_months = ls.read_byte()?;
        (*t).fund_buildings_months = ls.read_byte()?;

        if ttd {
            skip(ls, 8)?; // some junk at the end of the record
        }
    }
    Ok([pass, mail])
}

/// `LoadOldTown`: the town `num`, which goes again without a tile.
#[expect(unsafe_code, reason = "names or deletes the loaded town")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TownID(num) converts the int to uint16_t"
)]
fn load_old_town(ls: State, num: i32) -> Result<(), Threw> {
    let Ok(t) = TOWN_POOL.allocate_at(TownID::from_base(num as u16), |index| {
        Town::new(index, TileIndex::INVALID_TILE)
    }) else {
        return Err(Threw);
    };

    let [pass, mail] = load_old_town_row(ls, t)?;

    // SAFETY: The loaded town, which no call below but its own deletion reaches; the command
    // table lives for the process.
    unsafe {
        if (*t).xy == TileIndex::from_base(0) {
            delete_town(t, &*ls.services().town_commands);
            return Ok(());
        }

        if ls.savegame_type() == SavegameType::SGT_TTO {
            /* 0x10B6 is auto-generated name, others are custom names */
            (*t).townnametype = if (*t).townnametype == 0x10B6 {
                0x20C1
            } else {
                (*t).townnametype.wrapping_add(0x2A00)
            };
        }
        /* Passengers and mail were always treated as slots 0 and 2 in older saves. */
        append_supplied(&raw mut (*t).supplied, CargoType::from_base(0), pass);
        append_supplied(&raw mut (*t).supplied, CargoType::from_base(2), mail);
    }
    Ok(())
}

/// `LoadOldDepot`: the `depot_chunk` fields of the depot `num`, which goes again without a tile.
#[expect(unsafe_code, reason = "fills the depot in place")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "DepotID(num) converts the int to uint16_t"
)]
fn load_old_depot(ls: State, num: i32) -> Result<(), Threw> {
    let Ok(depot) = DEPOT_POOL.allocate_at(DepotID::from_base(num as u16), Depot::new) else {
        return Err(Threw);
    };
    let d = DepotRef(depot);

    write_field!(depot, xy, TileIndex::from_base(u32::from(read_uint16(ls)?)));
    let town_index = read_uint32(ls)?;

    if d.xy() == TileIndex::from_base(0) {
        d.delete(orders_services(ls.shared()));
    } else {
        d.set_town(remap_town(ls, town_index, d.xy()));
    }
    Ok(())
}

/// `GetRustOrdersLeaves()`, which a depot's deletion takes.
#[expect(
    unsafe_code,
    reason = "reads the process-lifetime rail table's address"
)]
fn orders_services(shared: &Services) -> &'static crate::orders::Leaves {
    // SAFETY: The station command table names the process-lifetime rail command table.
    unsafe { &*commands(shared).rail }.orders()
}

/// `goods_chunk` and `LoadOldGood`: the goods entry `num` of the new station `st`.
#[expect(
    unsafe_code,
    reason = "fills the live station's goods entry and its packets in place"
)]
fn load_old_good(ls: State, st: *mut BaseStation, num: u8) -> Result<(), Threw> {
    /* for TTO games, 12th (num == 11) goods entry is created in the Station constructor */
    if ls.savegame_type() == SavegameType::SGT_TTO && num == 11 {
        return Ok(());
    }

    let ge = base_station_base::goods(st, CargoType::from_base(num));

    let waiting_acceptance = read_uint16(ls)?;
    write_field!(ge, time_since_pickup, ls.read_byte()?);
    write_field!(ge, rating, ls.read_byte()?);
    let cargo_source = ls.read_byte()?;
    let cargo_periods = ls.read_byte()?;
    write_field!(ge, last_speed, ls.read_byte()?);
    write_field!(ge, last_age, ls.read_byte()?);

    let mut status = GoodsEntry::status(ge);
    status.set_to(
        goods_entry::State::Acceptance,
        has_bit(waiting_acceptance, 15),
    );
    status.set_to(goods_entry::State::Rating, cargo_source != 0xFF);
    crate::station_service::set_goods_status(ge, status);

    let count = gb_u16(waiting_acceptance, 0, 12);
    if count != 0 && CARGOPACKET_POOL.can_allocate(1) {
        let source = if cargo_source == 0xFF {
            StationID::Invalid
        } else {
            StationID::from_base(u16::from(cargo_source))
        };
        let cp = CargoPacket::create_loaded(
            ls.shared(),
            count,
            u16::from(cargo_periods),
            source,
            TileIndex::INVALID_TILE,
            0,
        );
        // SAFETY: The live entry's list, and a new packet that no list holds.
        unsafe {
            StationCargoList::append(GoodsEntry::get_or_create_cargo(ge), cp, StationID::Invalid);
        }
    }
    Ok(())
}

/// What a row of `station_chunk` stores outside the station, all of which every row reads.
struct OldStation {
    /// `_old_town_index`.
    town_index: u32,
    /// `_old_string_id`.
    string_id: u16,
}

/// `station_chunk`: the fields of the new station `st` in their order, with the TTD and TTO
/// alternatives. A read that throws leaves the fields read before it.
#[expect(unsafe_code, reason = "fills the live station in place")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "had_vehicle_of_type is an OC_FILE_U16 | OC_VAR_U8"
)]
fn load_old_station_row(ls: State, st: *mut BaseStation) -> Result<OldStation, Threw> {
    let tto = ls.savegame_type() == SavegameType::SGT_TTO;
    let read_tile = || read_uint16(ls).map(|tile| TileIndex::from_base(u32::from(tile)));
    let read_blocks = || read_uint16(ls).map(|blocks| AirportBlocks::from_base(u64::from(blocks)));

    base_station_base::set_xy(st, read_tile()?);
    let town_index = read_uint32(ls)?;

    skip(ls, 4)?; // bus/lorry tile
    write_field!(st, members.train_station.tile, read_tile()?);
    write_field!(st, members.airport.tile, read_tile()?);
    skip(ls, 2)?; // dock tile
    write_field!(st, members.train_station.w, u16::from(ls.read_byte()?));

    skip(ls, 1)?; // sort-index, no longer in use
    skip(ls, 2)?; // sign-width, no longer in use

    let string_id = read_uint16(ls)?;

    skip(ls, 4)?; // sign left/top, no longer in use

    base_station_base::set_had_vehicle_of_type(
        st,
        StationHadVehicleOfType::from_underlying(read_uint16(ls)? as u8),
    );

    for num in 0..12 {
        load_old_good(ls, st, num)?;
    }

    write_field!(st, members.time_since_load, ls.read_byte()?);
    write_field!(st, members.time_since_unload, ls.read_byte()?);
    base_station_base::set_delete_ctr(st, ls.read_byte()?);
    base_station_base::set_owner(st, Owner::from_base(ls.read_byte()?));
    base_station_base::set_facilities(st, StationFacilities::from_base(ls.read_byte()?));
    if tto {
        Airport::set_blocks(st, read_blocks()?);
    } else {
        Airport::set_type(st, ls.read_byte()?);
    }
    skip(ls, 3)?; // bus/truck status, blocked months, no longer in use
    if !tto {
        skip(ls, 1)?; // unknown
        Airport::set_blocks(st, read_blocks()?);
        skip(ls, 2)?; // last_vehicle. now last_vehicle_type
        skip(ls, 4)?; // junk at end of chunk
    }
    Ok(OldStation {
        town_index,
        string_id,
    })
}

/// `LoadOldStation`: the station `num`, which goes again without a tile.
#[expect(
    unsafe_code,
    reason = "reads the process-lifetime station table's address"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "StationID(num) converts the int to uint16_t"
)]
fn load_old_station(ls: State, num: i32) -> Result<(), Threw> {
    let shared = ls.shared();
    let Ok(st) = new_station_at(shared, StationID::from_base(num as u16)) else {
        return Err(Threw);
    };

    let row = load_old_station_row(ls, st)?;

    let xy = base_station_base::xy(st);
    if xy == TileIndex::from_base(0) {
        // SAFETY: The command table names the process-lifetime station table.
        let stations = unsafe { &*commands(shared).station };
        (stations.delete_station)(st);
        return Ok(());
    }

    base_station_base::set_town(st, remap_town(ls, row.town_index, xy));

    let string_id = u32::from(row.string_id);
    if ls.savegame_type() == SavegameType::SGT_TTO {
        base_station_base::set_string_id(
            st,
            StringID::from_base(if is_inside_bs(string_id as usize, 0x180F, 32) {
                STR_SV_STNAME.base() + (string_id - 0x180F) // automatic name
            } else {
                string_id + 0x2800 // custom name
            }),
        );

        let blocks = Airport::blocks(st);
        Airport::set_type(
            st,
            if blocks.test(AirportBlock::from_underlying(8)) {
                1 // large airport
            } else if blocks.test(AirportBlock::from_underlying(6)) {
                3 // oil rig
            } else {
                0 // small airport
            },
        );
    } else {
        base_station_base::set_string_id(st, remap_old_string_id(StringID::from_base(string_id)));
    }
    Ok(())
}

/// `_company_yearly_chunk` and `LoadOldCompanyYearly`: the expenses of the year `num`, whose
/// property maintenance a TTO savegame does not have.
#[expect(unsafe_code, reason = "fills the live company's finances in place")]
fn load_old_company_yearly(ls: State, c: CompanyRef, num: usize) -> Result<(), Threw> {
    for i in 0..13 {
        let old_yearly = if ls.savegame_type() == SavegameType::SGT_TTO && i == 6 {
            0 // property maintenance
        } else {
            read_uint32(ls)?.cast_signed()
        };
        write_field!(c.finances(), yearly_expenses[num][i], i64::from(old_yearly));
    }
    Ok(())
}

/// `_company_economy_chunk`: one quarter of `LoadOldCompanyEconomy`. The one cargo count goes to
/// the last cargo type.
#[expect(
    unsafe_code,
    reason = "fills one entry of the live company's finances in place"
)]
fn load_old_company_economy_entry(ls: State, entry: *mut CompanyEconomyEntry) -> Result<(), Threw> {
    /* Don't ask, but the number in TTD(Patch) are inverted to OpenTTD */
    write_field!(entry, income, -i64::from(read_uint32(ls)?.cast_signed()));
    write_field!(entry, expenses, -i64::from(read_uint32(ls)?.cast_signed()));
    write_field!(
        entry,
        delivered_cargo[CargoType::NUM_CARGO.base() as usize - 1],
        read_uint32(ls)?
    );
    write_field!(entry, performance_history, read_uint32(ls)?.cast_signed());
    if ls.savegame_type() != SavegameType::SGT_TTO {
        write_field!(
            entry,
            company_value,
            i64::from(read_uint32(ls)?.cast_signed())
        );
    }
    Ok(())
}

/// `LoadOldCompanyEconomy`: the current quarter, then the 24 before it.
#[expect(unsafe_code, reason = "addresses the live company's finances")]
fn load_old_company_economy(ls: State, c: CompanyRef) -> Result<(), Threw> {
    let finances = c.finances();
    // SAFETY: The live company's own entries, of which no reference is made.
    unsafe {
        load_old_company_economy_entry(ls, &raw mut (*finances).cur_economy)?;
        for i in 0..24 {
            load_old_company_economy_entry(ls, &raw mut (*finances).old_economy[i])?;
        }
    }
    Ok(())
}

/// `_company_chunk`: the fields of the new company `c` in their order, with the TTD and TTO
/// alternatives. Returns `_old_string_id` and `_old_string_id_2`, both of which every row reads.
/// A read that throws leaves the fields read before it.
#[expect(unsafe_code, reason = "fills the live company in place")]
fn load_old_company_row(ls: State, c: CompanyRef) -> Result<(u16, u16), Threw> {
    let tto = ls.savegame_type() == SavegameType::SGT_TTO;
    let read_tile = || read_uint16(ls).map(|tile| TileIndex::from_base(u32::from(tile)));
    let finances = c.finances();

    let string_id = read_uint16(ls)?;
    c.set_name_2(read_uint32(ls)?);
    let bits = read_uint32(ls)?;
    c.edit_face(|face| face.bits = bits);
    let string_id_2 = read_uint16(ls)?;
    c.set_president_name_2(read_uint32(ls)?);

    write_field!(finances, money, i64::from(read_uint32(ls)?.cast_signed()));
    write_field!(
        finances,
        current_loan,
        i64::from(read_uint32(ls)?.cast_signed())
    );

    c.set_colour(Colours::from_underlying(ls.read_byte()?));
    write_field!(finances, money_fraction, ls.read_byte()?);
    write_field!(finances, months_of_bankruptcy, ls.read_byte()?);
    write_field!(
        finances,
        bankrupt_asked,
        CompanyMask::from_base(u16::from(ls.read_byte()?))
    );
    write_field!(finances, bankrupt_value, i64::from(read_uint32(ls)?));
    write_field!(finances, bankrupt_timeout, read_uint16(ls)?.cast_signed());

    skip(ls, if tto { 2 } else { 4 })?; // cargo_types

    for num in 0..3 {
        load_old_company_yearly(ls, c, num)?;
    }
    load_old_company_economy(ls, c)?;

    c.set_inaugurated_year(EconomyYear::from_base(i32::from(read_uint16(ls)?)));
    c.set_last_build_coordinate(read_tile()?);
    write_field!(finances, num_valid_stat_ent, ls.read_byte()?);

    skip(ls, 230)?; // Old AI

    write_field!(finances, block_preview, ls.read_byte()?);
    if !tto {
        skip(ls, 1)?; // Old AI
        skip(ls, 1)?; // avail_railtypes
    }
    let location_of_hq = read_tile()?;
    // SAFETY: The live company's member; one field-sized store.
    unsafe { c.location_of_hq().write(location_of_hq) };
    if !tto {
        skip(ls, 4)?; // Shares
        skip(ls, 8)?; // junk at end of chunk
    }
    Ok((string_id, string_id_2))
}

/// `LoadOldCompany`'s TTO conversions of the company `num`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the uint16_t _old_string_id and _old_string_id_2 hold the new string IDs"
)]
fn convert_tto_company(c: CompanyRef, num: i32, string_id: u16, string_id_2: u16) {
    /* adjust manager's face */
    c.edit_face(|face| {
        if has_bit(face.bits, 27) && gb(face.bits, 26, 1) == gb(face.bits, 19, 1) {
            /* if face would be black in TTD, adjust tie colour and thereby face colour */
            clr_bit(&mut face.bits, 27);
        }
    });

    /* Company name */
    let name_1 = if string_id == 0 || string_id == 0x4C00 {
        STR_SV_UNNAMED.base() as u16 // "Unnamed"
    } else if gb_u16(string_id, 8, 8) == 0x52 {
        string_id.wrapping_add(0x2A00) // Custom name
    } else {
        // Automatic name
        remap_old_string_id(StringID::from_base(u32::from(
            string_id.wrapping_add(0x240D),
        )))
        .base() as u16
    };
    c.set_name_1(StringID::from_base(u32::from(name_1)));

    /* Manager name */
    let president_name_1 = match string_id_2 {
        0x4CDA => SPECSTR_PRESIDENT_NAME.base() as u16, // automatic name
        0x0006 => STR_SV_EMPTY.base() as u16,           // empty name
        _ => string_id_2.wrapping_add(0x2A00),          // custom name
    };
    c.set_president_name_1(StringID::from_base(u32::from(president_name_1)));

    c.set_colour(remap_tto_colour(c.colour()));

    if num != 0 {
        c.set_is_ai(true);
    }
}

/// `LoadOldCompany`'s TTD conversions of the company `num`.
#[expect(unsafe_code, reason = "field-sized access to the live record")]
fn convert_ttd_company(c: CompanyRef, num: i32, string_id: u16, string_id_2: u16) {
    let remap = |id: u16| remap_old_string_id(StringID::from_base(u32::from(id)));
    c.set_name_1(remap(string_id));
    c.set_president_name_1(remap(string_id_2));

    if num == 0 {
        /* If the first company has no name, make sure we call it UNNAMED */
        if c.name_1() == STR_NULL {
            c.set_name_1(STR_SV_UNNAMED);
        }
    } else {
        /* Beside some multiplayer maps (1 on 1), which we don't official support,
         * all other companies are an AI.. mark them as such */
        c.set_is_ai(true);
    }

    /* Sometimes it is better to not ask.. in old scenarios, the money
     * was always 893288 pounds. In the newer versions this is correct,
     * but correct for those oldies
     * Ps: this also means that if you had exact 893288 pounds, you will go back
     * to 100000.. this is a very VERY small chance ;) */
    if read_field!(c.finances(), money) == 893_288 {
        write_field!(c.finances(), current_loan, 100_000);
        write_field!(c.finances(), money, 100_000);
    }
}

/// `LoadOldCompany`: the company `num`, which goes again without a name.
fn load_old_company(ls: State, num: i32) -> Result<(), Threw> {
    let s = crate::command_post::company(ls.shared());
    let Ok(c) = new_company_at(s, num) else {
        return Err(Threw);
    };

    let (string_id, string_id_2) = load_old_company_row(ls, c)?;

    if string_id == 0 {
        (s.delete_company)(c.company());
        return Ok(());
    }

    if ls.savegame_type() == SavegameType::SGT_TTO {
        convert_tto_company(c, num, string_id, string_id_2);
    } else {
        convert_ttd_company(c, num, string_id, string_id_2);
    }

    set_company_colour(c.index(), c.colour());
    c.set_inaugurated_year(c.inaugurated_year() - EconomyTime::ORIGINAL_BASE_YEAR);

    Ok(())
}

/// `FixTTOCompanies`.
#[expect(unsafe_code, reason = "field-sized stores to the live records")]
fn fix_tto_companies(ls: State) {
    let s = crate::command_post::company(ls.shared());
    for c in CompanyRef::iterate(s) {
        write_field!(
            c.finances(),
            cur_economy.company_value,
            calculate_company_value(s, c, true)
        ); // company value history is zeroed
    }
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
#[expect(unsafe_code, reason = "fills the industry in place")]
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

        (*i).town = remap_town(ls, town_index, tile);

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

        industry_registry_insert((*i).r#type, (*i).index);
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

/// The bytes of a row of `vehicle_chunk` after the type, in a TTO and in a TTD savegame.
const OLD_VEHICLE_SIZE: usize = 127;

/// What a row of `vehicle_chunk` stores outside the vehicle: the original's statics, all of
/// which every row reads.
struct OldVehicle {
    /// `_old_order_ptr`.
    order_ptr: u32,
    /// `_old_order`.
    order: u16,
    /// `_old_next_ptr`.
    next_ptr: u16,
    /// `_old_string_id`.
    string_id: u16,
    /// `_cargo_count`.
    cargo_count: u16,
    /// `_cargo_source`.
    cargo_source: u8,
    /// `_cargo_periods`.
    cargo_periods: u8,
}

/// Read and drop `count` bytes.
fn skip(ls: State, count: usize) -> Result<(), Threw> {
    for _ in 0..count {
        ls.read_byte()?;
    }
    Ok(())
}

/// `LoadOldVehicleUnion` for the new vehicle `v`: the fields of its type. False when they were
/// not 10 bytes.
fn load_old_vehicle_union(ls: State, v: VehicleRef) -> Result<bool, Threw> {
    let temp = ls.total_read();

    match v.r#type() {
        VehicleType::VEH_TRAIN => {
            let train = Handle::from_vehicle(v);
            train.set_track(TrackBits::from_underlying(ls.read_byte()?));
            train.set_force_proceed(TrainForceProceeding::from_underlying(ls.read_byte()?));
            train.set_crash_anim_pos(read_uint16(ls)?);
            skip(ls, 1)?; // railtype
            skip(ls, 5)?; // Junk
        }
        VehicleType::VEH_ROAD => {
            let road = Part::of(v);
            road.set_state(ls.read_byte()?);
            road.set_frame(ls.read_byte()?);
            road.set_blocked_ctr(read_uint16(ls)?);
            road.set_overtaking(ls.read_byte()?);
            road.set_overtaking_ctr(ls.read_byte()?);
            road.set_crashed_ctr(read_uint16(ls)?);
            road.set_reverse_ctr(ls.read_byte()?);
            skip(ls, 1)?; // Junk
        }
        VehicleType::VEH_SHIP => {
            Ship::from_vehicle(v).set_state(TrackBits::from_underlying(ls.read_byte()?));
            skip(ls, 9)?; // Junk
        }
        VehicleType::VEH_AIRCRAFT => {
            let aircraft = crate::aircraft::Vehicle::of(v);
            aircraft.set_pos(ls.read_byte()?);
            aircraft.set_targetairport(StationID::from_base(u16::from(ls.read_byte()?)));
            aircraft.set_crashed_counter(read_uint16(ls)?);
            aircraft.set_state(ls.read_byte()?);
            skip(ls, 5)?; // Junk
        }
        VehicleType::VEH_EFFECT => {
            let effect = EffectVehicle::of(v);
            effect.set_animation_state(read_uint16(ls)?);
            effect.set_animation_substate(ls.read_byte()?);
            skip(ls, 7)?; // Junk
        }
        VehicleType::VEH_DISASTER => {
            // `OC_UINT16` stores 16 bits in each 32-bit member; the high half stays.
            let disaster = DisasterVehicle::of(v);
            let high = disaster.image_override() & 0xFFFF_0000;
            disaster.set_image_override(high | u32::from(read_uint16(ls)?));
            let high = disaster.big_ufo_destroyer_target().base() & 0xFFFF_0000;
            disaster.set_big_ufo_destroyer_target(VehicleID::from_base(
                high | u32::from(read_uint16(ls)?),
            ));
            skip(ls, 6)?; // Junk
        }
        _ => return Err(Threw), // "Invalid vehicle type"
    }

    /* This chunk size should always be 10 bytes */
    if ls.total_read().wrapping_sub(temp) != 10 {
        debug!(
            oldloader,
            0, "Assert failed in VehicleUnion: invalid chunk size"
        );
        return Ok(false);
    }

    Ok(true)
}

/// `LoadChunk(ls, v, vehicle_chunk)` for the new vehicle `v`: the fields in their order, with
/// the TTD and TTO alternatives. `None` when the union returns false. A read that throws leaves
/// the fields read before it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "`OC_FILE_U16 | OC_VAR_U8` and the signed file types of `vehicle_chunk`"
)]
fn load_old_vehicle_row(ls: State, v: VehicleRef) -> Result<Option<OldVehicle>, Threw> {
    let tto = ls.savegame_type() == SavegameType::SGT_TTO;
    // `OC_TTO | OC_FILE_U8 | OC_VAR_U16` and `OC_TTD | OC_UINT16`.
    let read_wider = || {
        if tto {
            ls.read_byte().map(u16::from)
        } else {
            read_uint16(ls)
        }
    };
    let consist = consist(v);

    v.set_subtype(ls.read_byte()?);

    skip(ls, 2)?; // Hash, calculated automatically
    skip(ls, 2)?; // Index, calculated automatically

    let order_ptr = read_uint32(ls)?;
    let order = read_uint16(ls)?;

    skip(ls, 1)?; // num_orders, now calculated
    consist.set_cur_implicit_order_index(VehicleOrderID::from_base(ls.read_byte()?));
    v.set_dest_tile(TileIndex::from_base(u32::from(read_uint16(ls)?)));
    v.set_load_unload_ticks(read_uint16(ls)?);
    v.set_date_of_last_service(EconomyDate::from_base(i32::from(read_uint16(ls)?)));
    consist.set_service_interval(read_uint16(ls)?);
    v.set_last_station_visited(StationID::from_base(u16::from(ls.read_byte()?)));
    if !tto {
        v.set_tick_counter(ls.read_byte()?);
    }
    skip(ls, if tto { 1 } else { 2 })?; // max_speed, now it is calculated.

    v.set_x_pos(i32::from(read_uint16(ls)?));
    v.set_y_pos(i32::from(read_uint16(ls)?));
    v.set_z_pos(i32::from(ls.read_byte()?));
    v.set_direction(Direction::from_underlying(ls.read_byte()?));
    skip(ls, 2)?; // x_offs and y_offs, calculated automatically
    skip(ls, 2)?; // x_extent and y_extent, calculated automatically
    skip(ls, 1)?; // z_extent, calculated automatically

    v.set_owner(Owner::from_base(ls.read_byte()?));
    v.set_tile(TileIndex::from_base(u32::from(read_uint16(ls)?)));
    v.set_first_sprite(u32::from(read_uint16(ls)?));

    skip(ls, 8)?; // Vehicle sprite box, calculated automatically

    v.set_vehstatus(VehStates::from_base(read_uint16(ls)? as u8));
    v.set_cur_speed(read_wider()?);
    v.set_subspeed(ls.read_byte()?);
    v.set_acceleration(ls.read_byte()?);
    v.set_progress(ls.read_byte()?);

    v.set_cargo_type(CargoType::from_base(ls.read_byte()?));
    v.set_cargo_cap(read_wider()?);
    let cargo_count = read_wider()?;
    let cargo_source = ls.read_byte()?;
    let cargo_periods = ls.read_byte()?;

    if tto {
        v.set_tick_counter(ls.read_byte()?);
    }

    v.set_age(CalendarDate::from_base(i32::from(read_uint16(ls)?)));
    v.set_max_age(CalendarDate::from_base(i32::from(read_uint16(ls)?)));
    v.set_build_year(CalendarYear::from_base(i32::from(ls.read_byte()?)));
    v.set_unitnumber(u16::from(ls.read_byte()?));

    v.set_engine_type(EngineID::from_base(read_wider()?));

    v.set_spritenum(ls.read_byte()?);
    v.set_day_counter(ls.read_byte()?);

    v.set_breakdowns_since_last_service(ls.read_byte()?);
    v.set_breakdown_ctr(ls.read_byte()?);
    v.set_breakdown_delay(ls.read_byte()?);
    v.set_breakdown_chance(ls.read_byte()?);

    if tto {
        skip(ls, 1)?;
    }

    v.set_reliability(read_uint16(ls)?);
    v.set_reliability_spd_dec(read_uint16(ls)?);

    v.set_profit_this_year(i64::from(read_uint32(ls)? as i32));
    v.set_profit_last_year(i64::from(read_uint32(ls)? as i32));

    let next_ptr = read_uint16(ls)?;

    v.set_value(i64::from(read_uint32(ls)?));

    let string_id = read_uint16(ls)?;

    if !load_old_vehicle_union(ls, v)? {
        return Ok(None);
    }

    skip(ls, if tto { 24 } else { 20 })?; // junk (TTDPatch has some data in it)

    Ok(Some(OldVehicle {
        order_ptr,
        order,
        next_ptr,
        string_id,
        cargo_count,
        cargo_source,
        cargo_periods,
    }))
}

/// The conversion of a loaded TTO vehicle in `LoadOldVehicle`: false when a train's sprite set
/// is unknown.
fn convert_tto_vehicle(v: VehicleRef) -> bool {
    v.set_refit_cap(v.cargo_cap());

    let mut sprite = v.first_sprite();
    let is_inside_mm = |min, max| is_inside_mm(sprite as usize, min, max);
    /* no need to override other sprites */
    if is_inside_mm(1460, 1465) {
        sprite += 580; // aircraft smoke puff
    } else if is_inside_mm(2096, 2115) {
        sprite += 977; // special effects part 1
    } else if is_inside_mm(2396, 2436) {
        sprite += 1305; // special effects part 2
    } else if is_inside_mm(2516, 2539) {
        sprite += 1385; // rotor or disaster-related vehicles
    }
    v.set_first_sprite(sprite);

    match v.r#type() {
        VehicleType::VEH_TRAIN => {
            const SPRITESET_RAIL: [u8; 41] = [
                0, 2, 4, 4, 8, 10, 12, 14, 16, 18, 20, 22, 40, 42, 44, 46, 48, 52, 54, 66, 68, 70,
                72, 74, 76, 78, 80, 82, 84, 86, 120, 122, 124, 126, 128, 130, 132, 134, 136, 138,
                140,
            ];
            let Some(&spritenum) = SPRITESET_RAIL.get(usize::from(v.spritenum() / 2)) else {
                return false;
            };
            v.set_spritenum(spritenum); // adjust railway sprite set offset
        }

        VehicleType::VEH_ROAD => {
            if v.spritenum() >= 22 {
                v.set_spritenum(v.spritenum().wrapping_add(12));
            }
        }

        VehicleType::VEH_SHIP => {
            v.set_spritenum(v.spritenum().wrapping_add(2));

            match v.spritenum() {
                // oil tanker && cargo type != oil
                2 if v.cargo_type() != CargoType::from_base(3) => {
                    v.set_spritenum(0); // make it a coal/goods ship
                }
                // passenger ship && cargo type == mail
                4 if v.cargo_type() == CargoType::from_base(2) => {
                    v.set_spritenum(0); // make it a mail ship
                }
                _ => {}
            }
        }

        _ => {}
    }
    true
}

/// The conversion of a TTO vehicle's `_old_string_id` in `LoadOldVehicle`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores each StringID in the uint16_t _old_string_id"
)]
fn remap_tto_vehicle_name(string_id: u16) -> u16 {
    match string_id {
        0x0000 => 0,                                      // empty (invalid vehicles)
        0x0006 => STR_SV_EMPTY.base() as u16,             // empty (special vehicles)
        0x8495 => STR_SV_TRAIN_NAME.base() as u16,        // "Train X"
        0x8842 => STR_SV_ROAD_VEHICLE_NAME.base() as u16, // "Road Vehicle X"
        0x8C3B => STR_SV_SHIP_NAME.base() as u16,         // "Ship X"
        0x9047 => STR_SV_AIRCRAFT_NAME.base() as u16,     // "Aircraft X"
        custom => custom.wrapping_add(0x2A00),            // custom name
    }
}

/// `RemapOrderIndex`.
fn remap_order_index(ls: State, x: u32) -> u32 {
    if ls.savegame_type() == SavegameType::SGT_TTO {
        x.wrapping_sub(0x1AC4) / 2
    } else {
        x.wrapping_sub(0x1C18) / 2
    }
}

/// The vehicle type of an old savegame's type byte: none for an empty row, an error for a
/// type the game does not have.
fn old_vehicle_type(tto: bool, byte: u8) -> Result<Option<VehicleType>, ()> {
    Ok(Some(match (tto, byte) {
        (_, 0x00) => return Ok(None), // VEH_INVALID
        (true, 0x20 | 0x25) | (false, 0x10) => VehicleType::VEH_TRAIN, // 0x25 is MONORAIL
        (true, 0x21) | (false, 0x11) => VehicleType::VEH_ROAD,
        (true, 0x22) | (false, 0x12) => VehicleType::VEH_SHIP,
        (true, 0x23) | (false, 0x13) => VehicleType::VEH_AIRCRAFT,
        (true, 0x24) | (false, 0x14) => VehicleType::VEH_EFFECT,
        (true, 0x26) | (false, 0x15) => VehicleType::VEH_DISASTER,
        _ => return Err(()),
    }))
}

/// `LoadOldVehicle`: load the vehicles of an old style savegame, `num` of the table's rows
/// times the vehicle multiplier. False where the original returns false.
#[expect(
    unsafe_code,
    reason = "reads the clock table, a station and the live vehicle's states"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "the uint32_t _current_vehicle_id takes an int expression"
)]
fn load_old_vehicle(ls: State, num: i32) -> Result<bool, Threw> {
    /* Read the TTDPatch flags, because we need some info from it */
    read_ttdpatch_flags(ls);

    let tto = ls.savegame_type() == SavegameType::SGT_TTO;
    // SAFETY: The table names the process-lifetime clock table.
    let scheduler = unsafe { &*ls.services().clock }.scheduler();
    for i in 0..u32::from(ls.vehicle_multiplier()) {
        let current_vehicle_id =
            (num.wrapping_mul(i32::from(ls.vehicle_multiplier())) as u32).wrapping_add(i);

        /* Read the vehicle type and allocate the right vehicle */
        let kind = match old_vehicle_type(tto, ls.read_byte()?) {
            Ok(Some(kind)) => kind,
            Ok(None) => {
                skip(ls, OLD_VEHICLE_SIZE)?;
                continue;
            }
            Err(()) if tto => return Ok(false),
            Err(()) => return Err(Threw), // "Invalid vehicle type"
        };
        let Ok(v) = new_vehicle_at(scheduler, kind, VehicleID::from_base(current_vehicle_id))
        else {
            return Err(Threw);
        };

        let Some(row) = load_old_vehicle_row(ls, v)? else {
            return Ok(false);
        };

        let name = if tto {
            if !convert_tto_vehicle(v) {
                return Ok(false);
            }
            StringID::from_base(u32::from(remap_tto_vehicle_name(row.string_id)))
        } else {
            remap_old_string_id(StringID::from_base(u32::from(row.string_id)))
        };
        ls.set_vehicle_name(current_vehicle_id as usize, name);

        /* This should be consistent, else we have a big problem... */
        if !tto && v.index() != VehicleID::from_base(current_vehicle_id) {
            debug!(oldloader, 0, "Loading failed - vehicle-array is invalid");
            return Ok(false);
        }

        let r = v.0.as_ptr();
        if row.order_ptr != 0 && row.order_ptr != 0xFFFF_FFFF {
            let max = if tto { 3000 } else { 5000 };
            let old_id = remap_order_index(ls, row.order_ptr);
            if old_id < max {
                let orders = read_field!(r, orders);
                write_field!(orders, old_orders, old_id + 1);
            }
        }
        let order = unpack_old_order(row.order);
        // SAFETY: The live vehicle's current order, which nothing else borrows.
        unsafe { &mut *v.current_order_pointer() }
            .edit()
            .assign_order(order.view());

        if kind == VehicleType::VEH_DISASTER {
            DisasterVehicle::of(v).set_state(order.view().get_destination().base());
        }

        // The record link holds the next vehicle's index until `fix_old_vehicles`.
        write_field!(
            r,
            next,
            std::ptr::without_provenance_mut(usize::from(row.next_ptr))
        );

        if row.cargo_count != 0 && CARGOPACKET_POOL.can_allocate(1) {
            let source = if row.cargo_source == 0xFF {
                StationID::Invalid
            } else {
                StationID::from_base(u16::from(row.cargo_source))
            };
            let source_xy = if source == StationID::Invalid {
                TileIndex::from_base(0)
            } else {
                base_station_base::xy(Station::get(ls.shared(), source))
            };
            let cp = CargoPacket::create_loaded(
                ls.shared(),
                row.cargo_count,
                u16::from(row.cargo_periods),
                source,
                source_xy,
                0,
            );
            append_packet(v, cp);
        }
    }

    Ok(true)
}

/// `FixOldVehicles`: convert the old style vehicles into something that resembles the old new
/// style savegames. Then `AfterLoadGame` can handle the rest of the conversion.
#[expect(
    unsafe_code,
    reason = "reads the clock table and edits the live vehicles in place"
)]
fn fix_old_vehicles(ls: State) {
    let w = World::new(ls.shared());
    // SAFETY: The table names the process-lifetime clock table.
    let scheduler = unsafe { &*ls.services().clock }.scheduler();
    for v in vehicles(ls.shared()) {
        /* The old loader parks the next index, which is 16 bits wide, in the record link until here. */
        let r = v.0.as_ptr();
        let next = read_field!(r, next).addr();
        let next = if next == 0xFFFF {
            None
        } else {
            get_if_valid(scheduler.pool(), pool_id(next))
        };
        write_field!(r, next, next.map_or(std::ptr::null_mut(), |u| u.0.as_ptr()));

        /* For some reason we need to correct for this */
        match v.spritenum() {
            0xfd => {}
            0xff => v.set_spritenum(0xfe),
            spritenum => v.set_spritenum(spritenum >> 1),
        }

        /* Vehicle-subtype is different in TTD(Patch) */
        if v.r#type() == VehicleType::VEH_EFFECT {
            v.set_subtype(v.subtype() >> 1);
        }

        let name = copy_from_old_name(ls.vehicle_name(crate::pool::PoolId::index(v.index())));
        v.set_name(ByteSpan::of(&name));

        /* We haven't used this bit for stations for ages */
        if v.r#type() == VehicleType::VEH_ROAD {
            let rv = Part::of(v);
            let mut state = rv.state();
            if state != RoadVehicleStates::RVSB_IN_DEPOT.to_underlying()
                && state != RoadVehicleStates::RVSB_WORMHOLE.to_underlying()
            {
                clr_bit8(&mut state, 2);
                let tile = v.tile();
                if w.kind(tile) == TileType::MP_STATION && World::byte(w.types.m5(tile)) >= 168 {
                    /* Update the vehicle's road state to show we're in a drive through road stop. */
                    set_bit8(
                        &mut state,
                        RoadVehicleStates::RVS_IN_DT_ROAD_STOP.to_underlying(),
                    );
                }
                rv.set_state(state);
            }
        }

        /* The subtype should be 0, but it sometimes isn't :( */
        if v.r#type() == VehicleType::VEH_ROAD || v.r#type() == VehicleType::VEH_SHIP {
            v.set_subtype(0);
        }

        /* Sometimes primary vehicles would have a nothing (invalid) order
         * or vehicles that could not have an order would still have a
         * (loading) order which causes assertions and the like later on.
         */
        if !is_company_buildable_vehicle_type(v.r#type())
            || (v.is_primary_vehicle() && v.current_order().is_type(OrderType::OT_NOTHING))
        {
            make_dummy(v);
        }

        /* Shared orders are fixed in AfterLoadVehicles now */
    }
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

/// `LoadOldTown`, the `main_chunk` procedure; `num` is the town's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_town(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_town(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `LoadOldDepot`, the `main_chunk` procedure; `num` is the depot's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_depot(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_depot(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `FixTTDDepots`, which `LoadTTDMain` calls.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_fix_ttd_depots(ls: *mut LoadgameState) {
    fix_ttd_depots(State(ls));
}

/// `FixOldTowns`, which `LoadTTDMain` and `LoadTTOMain` call.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_fix_old_towns(ls: *mut LoadgameState) {
    fix_old_towns(State(ls));
}

/// `LoadOldCompany`, the `main_chunk` procedure; `num` is the company's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_company(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_company(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
}

/// `FixTTOCompanies`, which `LoadTTOMain` calls.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_fix_tto_companies(ls: *mut LoadgameState) {
    fix_tto_companies(State(ls));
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

/// `LoadOldStation`, the `main_chunk` procedure; `num` is the station's index.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_station(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    load_old_station(State(ls), num).map_or(OLD_CHUNK_THREW, |()| OLD_CHUNK_DONE)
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

/// `LoadOldVehicle`, the `main_chunk` procedure; `num` is the table's row.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_load_old_vehicle(
    ls: *mut LoadgameState,
    num: i32,
) -> OldChunkStatus {
    match load_old_vehicle(State(ls), num) {
        Ok(true) => OLD_CHUNK_DONE,
        Ok(false) => OLD_CHUNK_FAILED,
        Err(Threw) => OLD_CHUNK_THREW,
    }
}

/// `FixOldVehicles`, which `LoadTTDMain` and `LoadTTOMain` call.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_oldloader_fix_old_vehicles(ls: *mut LoadgameState) {
    fix_old_vehicles(State(ls));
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
    use super::super::vehicle_sl::tests::{Vehicles, vehicle, vehicle_next};
    use super::*;
    use crate::map_func::fixture::TestMap;

    extern "C" fn unused_main(_: *mut LoadgameState) -> OldChunkStatus {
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
            savegame_type: &raw mut savegame_type,
            shared: std::ptr::from_ref(map.shared()),
            town_commands: std::ptr::null(),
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
            savegame_type: &raw mut savegame_type,
            // The map outlives the load.
            shared: std::ptr::from_ref(map.shared()),
            town_commands: std::ptr::null(),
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
                    (t.m1(), t.m2(), t.m3(), t.m4(), t.m6(), t.r#type(), t.m5())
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
                savegame_type: &raw mut savegame_type,
                shared: std::ptr::null(),
                town_commands: std::ptr::null(),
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
            savegame_type: &raw mut savegame_type,
            shared: std::ptr::null(),
            town_commands: std::ptr::null(),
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

    /// `RemapOldTownName` of each style, worked from the original: French subtracts 86 first and
    /// wraps, Silly takes its second part from bits 16 to 23, and a style past Silly gives 0.
    #[test]
    fn old_town_names_are_remapped_by_style() {
        for (style, parts, expected) in [
            (0, 0x8000_1234, 0x8000_1234),
            (1, 100, 13_108),
            (1, 85, 61_355_740),
            (2, 0x8000_1234, 0x8000_1234),
            (3, 0x8000_1234, 0x8000_1234),
            (4, 10, 7_621),
            (5, 0x8003_0005, 0x3334_0E8C),
            (6, 0x8003_0005, 0),
        ] {
            assert_eq!(remap_old_town_name(parts, style), expected, "style {style}");
        }
    }

    /// The bytes of one row of `town_chunk`.
    fn old_town(tto: bool, xy: u16, name: u16) -> Vec<u8> {
        let mut data = xy.to_le_bytes().to_vec();
        data.extend([0xEE; 2]); // population
        data.extend(name.to_le_bytes());
        data.extend(0x8000_1234_u32.to_le_bytes()); // townnameparts
        data.push(7); // grow_counter
        data.extend([0xEE; 7]); // sort_index, sign-coordinates, namewidth
        data.extend(0x12FA_u16.to_le_bytes()); // flags
        data.extend([0xEE; 10]); // radius
        for company in 0..8_i16 {
            data.extend((company - 4).to_le_bytes()); // ratings
        }
        data.extend(0x0001_00F1_u32.to_le_bytes()); // have_ratings
        data.extend(0x0002_00F2_u32.to_le_bytes()); // statues
        data.extend([0xEE; 2]); // num_houses
        data.extend([8, 9]); // time_until_rebuild, growth_rate
        for value in 101..=108_u16 {
            data.extend(value.to_le_bytes()); // supplied
        }
        data.extend([0xEE; 2]); // transported percentages
        if !tto {
            for value in 201..=204_u16 {
                data.extend(value.to_le_bytes()); // received
            }
        }
        data.extend([10, 11]); // road_build_months, fund_buildings_months
        if !tto {
            data.extend([0xEE; 8]);
        }
        data
    }

    /// `LoadOldTown` in both formats: the narrowed members, the food and water of TTD alone, the
    /// passengers and mail in slots 0 and 2, and the name type, which only TTO moves: its generated
    /// one to TTD's and a custom one to the old custom names.
    #[test]
    #[expect(unsafe_code, reason = "reads the loaded towns")]
    fn old_towns_load_their_members_and_name_type() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (savegame_type, size, name, loaded_name) in [
            (SavegameType::SGT_TTO, 78, 0x10B6, 0x20C1),
            (SavegameType::SGT_TTO, 78, 0x5207, 0x7C07),
            (SavegameType::SGT_TTD, 94, 0x10B6, 0x10B6),
        ] {
            let _towns = crate::town::record::fixture::TestTowns::new();
            let tto = savegame_type == SavegameType::SGT_TTO;
            let data = old_town(tto, 77, name);
            let (status, length) = read(savegame_type, &data, |ls| {
                openttd_rust_oldloader_load_old_town(ls.0, 5)
            });
            assert_eq!((status, length), (OLD_CHUNK_DONE, size));
            // SAFETY: The loaded town, which nothing changes for the borrow.
            let t = unsafe { &*TOWN_POOL.get(TownID::from_base(5)) };
            assert_eq!((t.xy.base(), t.townnametype), (77, loaded_name));
            assert_eq!((t.townnameparts, t.flags.base()), (0x8000_1234, 0xFA));
            assert_eq!(
                (t.grow_counter, t.time_until_rebuild, t.growth_rate),
                (7, 8, 9)
            );
            assert_eq!((t.road_build_months, t.fund_buildings_months), (10, 11));
            assert_eq!(t.ratings[..9], [-4, -3, -2, -1, 0, 1, 2, 3, 0]);
            assert_eq!((t.have_ratings.base(), t.statues.base()), (0xF1, 0xF2));
            let received = [5, 4].map(|e| (t.received[e].new_act, t.received[e].old_act));
            let expected = if tto {
                [(0, 0); 2]
            } else {
                [(201, 203), (202, 204)]
            };
            assert_eq!(received, expected);
            let supplied: Vec<_> = t
                .supplied
                .iter()
                .map(|s| {
                    let month = |n: usize| (s.history[n].production, s.history[n].transported);
                    (s.cargo.base(), month(0), month(1))
                })
                .collect();
            assert_eq!(
                supplied,
                [(0, (101, 103), (105, 107)), (2, (102, 104), (106, 108))]
            );
        }
    }

    /// `RemapTown` in both formats: the number's town, or the closest to the tile for a dead one,
    /// for one below the array and for one whose quotient only its lower 16 bits would make live.
    #[test]
    fn a_missing_town_is_replaced_by_the_closest() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let map =
            TestMap::new(6, 6).with_shared(|s| s.kdtree_partition = crate::kdtree::test_partition);
        let towns = crate::town::record::fixture::TestTowns::new();
        let tile = TileIndex::from_base;
        let far = towns.add_at(3, |t| t.xy = tile(64 * 60 + 60));
        let near = towns.add_at(5, |t| t.xy = tile(64 * 2 + 2));
        let mut ttdp_version = 0;
        for (mut savegame_type, size) in [(SavegameType::SGT_TTO, 78), (SavegameType::SGT_TTD, 94)]
        {
            let services = OldLoaderServices {
                load_ttd_main: unused_main,
                load_tto_main: unused_main,
                clock: std::ptr::null(),
                savegame_type: &raw mut savegame_type,
                shared: std::ptr::from_ref(map.shared()),
                town_commands: std::ptr::null(),
                ttdp_version: &raw mut ttdp_version,
            };
            let mut state = reading(&services, &[0]);
            let ls = State(&raw mut state);
            for (number, town) in [
                (0x264 + size * 3, far),
                (0x264 + size * 4 - 1, far),
                (0x264 + size * 4, near),
                (0x264 + size * (65_536 + 3), near),
                (0, near),
            ] {
                assert_eq!(remap_town(ls, number, tile(64 + 1)), town, "{number:#x}");
            }
        }
        for id in [3, 5] {
            crate::town::spatial::remove(map.shared(), TownID::from_base(id));
        }
    }

    /// `FixOldTowns` renames the towns of the two old generated types alone, by the setting.
    #[test]
    #[expect(unsafe_code, reason = "reads the test's live towns")]
    fn old_generated_names_take_the_setting_s_generator() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let towns = crate::town::record::fixture::TestTowns::new();
        let names = [0x20C0, 0x20C1, 0x20C2, 0x20C3];
        let added = [0, 1, 2, 3].map(|index| {
            towns.add_at(index, |t| {
                t.townnametype = names[usize::from(index)];
                t.townnameparts = 10;
            })
        });
        let town_name = 4;
        let settings = crate::settings_type::SettingAddresses {
            town_name: &raw const town_name,
            ..crate::settings_type::SettingAddresses::NULL
        };
        let shared = Services {
            settings: &raw const settings,
            ..crate::test_tables::SHARED
        };
        let (mut savegame_type, mut ttdp_version) = (SavegameType::SGT_TTD, 0);
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: std::ptr::null(),
            savegame_type: &raw mut savegame_type,
            shared: &raw const shared,
            town_commands: std::ptr::null(),
            ttdp_version: &raw mut ttdp_version,
        };
        let mut state = reading(&services, &[0]);
        openttd_rust_oldloader_fix_old_towns(&raw mut state);
        // SAFETY: The test's live towns.
        let fixed = added.map(|t| unsafe { ((*t).townnametype, (*t).townnameparts) });
        assert_eq!(
            fixed,
            [(0x20C0, 10), (0x20C4, 7_621), (0x20C4, 7_621), (0x20C3, 10)]
        );
    }

    /// `FixTTDDepots` deletes a depot from index 252 on whose tile is no depot or is another
    /// depot's, and leaves a valid one and every depot below 252.
    #[test]
    fn invalid_depots_from_252_on_are_deleted() {
        use crate::test_kit::leak;
        use crate::test_tables as tables;
        extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
            COMMANDS.get()
        }
        extern "C" fn no_vehicle_walk(_: u32) -> Option<VehicleRef> {
            unreachable!("an invalid depot clears no order")
        }
        #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
        thread_local! {
            static COMMANDS: std::cell::Cell<*const crate::station_cmd::CommandServicesTable> =
                const { std::cell::Cell::new(std::ptr::null()) };
            static ORDERS: std::cell::Cell<*const crate::orders::Leaves> =
                const { std::cell::Cell::new(std::ptr::null()) };
        }
        extern "C" fn orders_leaves() -> *const crate::orders::Leaves {
            ORDERS.get()
        }
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let fixture = crate::orders::tests::leaves();
        let depots = crate::depot_base::fixture::TestDepots::new();
        let mut map = TestMap::new(2, 2);
        let tile = TileIndex::from_base;
        for (index, depot) in [(5, 253), (6, 253)] {
            map.set_tile_type(tile(index), TileType::MP_RAILWAY);
            map.set_m5(tile(index), 0xC0);
            map.set_m2(tile(index), depot);
        }
        // A clear tile whose index is depot 252's own, so that its type alone condemns it.
        map.set_m2(tile(2), 252);
        let airport = crate::newgrf_airport::Services::with_shared(map.shared());
        let saved = crate::newgrf_airport::exchange(&raw const airport);
        let orders = crate::depot_base::fixture::orders_over(&map, &fixture, no_vehicle_walk);
        ORDERS.set(orders);
        let vehicle = leak(crate::vehicle::VehicleServices {
            orders: orders_leaves,
            ..*orders.base
        });
        let shared = Services {
            station_commands,
            ..*orders.shared()
        };
        let rail = leak(crate::rail_cmd::RailCommandServices {
            shared: orders.shared(),
            rail: leak(tables::RAIL_MAP),
            cost: leak(tables::COMMAND_COSTS),
            command: leak(tables::COMMANDS),
            signal: std::ptr::null(),
            train: leak(crate::train::Leaves {
                vehicle,
                ..tables::TRAIN_LEAVES
            }),
            crossing_with_competitor: tables::unreachable0,
            make_crossing: tables::unreachable9,
            make_road: tables::unreachable2,
        });
        COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
            rail,
            ..tables::STATION_COMMANDS
        }));
        for (index, xy) in [(251, 2), (252, 2), (253, 5), (254, 6)] {
            depots.add_at(index, |d| d.xy = tile(xy));
        }
        let (mut savegame_type, mut ttdp_version) = (SavegameType::SGT_TTD, 0);
        let services = OldLoaderServices {
            load_ttd_main: unused_main,
            load_tto_main: unused_main,
            clock: std::ptr::null(),
            savegame_type: &raw mut savegame_type,
            shared: &raw const shared,
            town_commands: std::ptr::null(),
            ttdp_version: &raw mut ttdp_version,
        };
        let mut state = reading(&services, &[0]);
        openttd_rust_oldloader_fix_ttd_depots(&raw mut state);
        crate::newgrf_airport::exchange(saved);
        assert!(iterate_depots().map(|d| d.index().base()).eq([251, 253]));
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
        data.extend((0x264 + 78 * 7_u32).to_le_bytes()); // town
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
        let towns = crate::town::record::fixture::TestTowns::new();
        let town = towns.add_at(7, |_| {});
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
            savegame_type: &raw mut savegame_type,
            shared,
            town_commands: std::ptr::null(),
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
                assert_eq!(i.town, town, "the town of the record");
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

    /// One row of `vehicle_chunk` in a savegame, by the members the cases vary.
    #[derive(Clone, Copy, Default)]
    struct VehicleRow {
        kind: u8,
        subtype: u8,
        order_ptr: u32,
        order: u16,
        tile: u16,
        sprite: u16,
        cargo_type: u8,
        /// `_cargo_count` and `_cargo_source`.
        cargo: (u8, u8),
        spritenum: u8,
        next: u16,
        string_id: u16,
        union: [u8; 10],
    }

    impl VehicleRow {
        /// The row's 128 bytes in the TTO or the TTD format, with 0xEE in the junk.
        fn bytes(&self, tto: bool) -> Vec<u8> {
            let mut data = vec![self.kind, self.subtype];
            data.extend([0xEE; 4]); // hash, index
            data.extend(self.order_ptr.to_le_bytes());
            data.extend(self.order.to_le_bytes());
            data.extend([0xEE, 7]); // num_orders, cur_implicit_order_index
            for word in [0x0102_u16, 0x9304, 0x8506, 0x9708] {
                data.extend(word.to_le_bytes()); // dest_tile, load_unload_ticks, service, interval
            }
            data.push(9); // last_station_visited
            data.extend(if tto { &[0xEE][..] } else { &[10, 0xEE, 0xEE] }); // tick, max_speed
            data.extend([0x0B, 0x81, 0x0C, 0x82, 0xF0, 3]); // x_pos, y_pos, z_pos, direction
            data.extend([0xEE; 5]);
            data.push(4); // owner
            data.extend(self.tile.to_le_bytes());
            data.extend(self.sprite.to_le_bytes());
            data.extend([0xEE; 8]);
            data.extend([0x21, 0x01]); // vehstatus
            // A value of two bytes in TTD and of one in TTO.
            let wider = |low: u8, high: u8| {
                if tto { vec![low] } else { vec![low, high] }
            };
            data.extend(wider(0xC8, 0x0E)); // cur_speed
            data.extend([16, 17, 18, self.cargo_type]); // subspeed, acceleration, progress
            data.extend(wider(0x90, 0x01)); // cargo_cap
            data.extend(wider(self.cargo.0, 0));
            data.extend([self.cargo.1, 19]); // _cargo_source, _cargo_periods
            if tto {
                data.push(10); // tick_counter
            }
            data.extend([0x14, 0x90, 0x15, 0x91, 22, 23]); // age, max_age, build_year, unitnumber
            data.extend(wider(0x60, 0x01)); // engine_type
            data.extend([self.spritenum, 25, 26, 27, 28, 29]); // day_counter, breakdowns
            if tto {
                data.push(0xEE);
            }
            data.extend([0x1E, 0xF0, 0x1F, 0xF1]); // reliability, reliability_spd_dec
            data.extend((-32_i32).to_le_bytes());
            data.extend((-33_i32).to_le_bytes());
            data.extend(self.next.to_le_bytes());
            data.extend(0xF000_0022_u32.to_le_bytes()); // value
            data.extend(self.string_id.to_le_bytes());
            data.extend(self.union);
            data.extend(vec![0xEE; if tto { 24 } else { 20 }]);
            assert_eq!(data.len(), 1 + OLD_VEHICLE_SIZE);
            data
        }
    }

    /// The fixture of an old savegame's vehicles: their pools, a map with a drive-through stop at
    /// tile 10 and an ordinary stop at tile 11, station 5 at tile 77 and the custom names 1 to 8.
    struct OldVehicles {
        vehicles: Vehicles,
        _codec: super::super::test_codec::TestCodec,
        _map: TestMap,
        _stations: crate::test_kit::TestStations,
        shared: &'static Services,
    }

    impl OldVehicles {
        fn new() -> Self {
            let vehicles = Vehicles::new();
            let codec = super::super::test_codec::TestCodec::new(
                super::super::SaveLoadVersion::SL_MIN_VERSION,
            );
            let map = TestMap::new(6, 6);
            let mut stations = crate::test_kit::TestStations::new();
            stations.add(StationID::from_base(5), |st| {
                base_station_base::set_xy(st, TileIndex::from_base(77));
            });
            let shared = crate::test_kit::leak(Services {
                map: crate::map_func::fixture::statics(),
                station_pool: stations.slot(),
                vehicle_next,
                ..crate::test_tables::SHARED
            });
            let w = World::new(shared);
            for (tile, m5) in [(10, 168), (11, 167)].map(|(t, m5)| (TileIndex::from_base(t), m5)) {
                let _ = w
                    .types
                    .set_kind(tile, TileType::MP_STATION.to_underlying() << 4);
                let _ = w.types.set_m5(tile, m5);
            }
            super::super::strings_sl::initialize_old_names();
            super::super::strings_sl::with_old_names(|names| {
                for (i, name) in names.iter_mut().enumerate().take(9).skip(1) {
                    *name = format!("Name {i}").into_bytes();
                }
            });
            Self {
                vehicles,
                _codec: codec,
                _map: map,
                _stations: stations,
                shared,
            }
        }

        /// `f` with the state of a load of `rows` in the format of `savegame_type`, whose flags
        /// are read.
        fn load<R>(
            &self,
            mut savegame_type: SavegameType,
            rows: &[VehicleRow],
            f: impl FnOnce(State) -> R,
        ) -> R {
            let clock = crate::timer_game_common::ClockServices {
                scheduler: self.vehicles.scheduler,
                ..crate::test_tables::CLOCK
            };
            let mut ttdp_version = 0;
            let services = OldLoaderServices {
                load_ttd_main: unused_main,
                load_tto_main: unused_main,
                clock: &raw const clock,
                savegame_type: &raw mut savegame_type,
                shared: self.shared,
                town_commands: std::ptr::null(),
                ttdp_version: &raw mut ttdp_version,
            };
            let mut state = reading(&services, &[0]);
            let mut length = 0;
            for row in rows {
                // One literal run of a row's 128 bytes.
                state.buffer[length] = 127;
                let bytes = row.bytes(savegame_type == SavegameType::SGT_TTO);
                state.buffer[length + 1..length + 129].copy_from_slice(&bytes);
                length += 129;
            }
            state.buffer_count = length as u32;
            state.read_ttdpatch_flags = true;
            let ls = State(&raw mut state);
            ls.resize_vehicle_names(rows.len());
            let result = f(ls);
            ls.resize_vehicle_names(0);
            result
        }
    }

    impl Drop for OldVehicles {
        fn drop(&mut self) {
            super::super::strings_sl::reset_old_names();
        }
    }

    /// Load `rows` and convert the vehicles, checking between the two what the row alone gives.
    fn load_old_vehicles(savegame_type: SavegameType, rows: &[VehicleRow]) -> OldVehicles {
        let fixture = OldVehicles::new();
        fixture.load(savegame_type, rows, |ls| {
            for num in 0..rows.len() {
                assert_eq!(
                    openttd_rust_oldloader_load_old_vehicle(ls.0, num as i32),
                    OLD_CHUNK_DONE,
                    "row {num}"
                );
            }
            assert_eq!(ls.total_read() as usize, rows.len() * 128);
            for (index, row) in rows.iter().enumerate() {
                let next = vehicle(index).map(|v| read_field!(v.0.as_ptr(), next).addr());
                let parked = (row.kind != 0).then_some(usize::from(row.next));
                assert_eq!(next, parked, "the parked index of row {index}");
            }
            openttd_rust_oldloader_fix_old_vehicles(ls.0);
        });
        fixture
    }

    /// The vehicle row `index` made.
    fn old_vehicle(index: usize) -> VehicleRef {
        vehicle(index).expect("a vehicle of the row")
    }

    /// Every member all rows give the same value, in the format that reads `wider` high bytes.
    #[expect(unsafe_code, reason = "reads the live vehicle's states")]
    fn assert_common_members(v: VehicleRef, tto: bool) {
        let wider = |low: u16, high: u16| if tto { low } else { high << 8 | low };
        let consist = read_field!(v.0.as_ptr(), consist);
        assert_eq!(read_field!(consist, cur_implicit_order_index), 7);
        assert_eq!(read_field!(consist, service_interval), 0x9708);
        assert_eq!(v.dest_tile().base(), 0x0102);
        assert_eq!(v.load_unload_ticks(), 0x9304);
        assert_eq!(v.date_of_last_service().base(), 0x8506);
        assert_eq!(v.last_station_visited().base(), 9);
        assert_eq!(v.tick_counter(), 10);
        assert_eq!((v.x_pos(), v.y_pos(), v.z_pos()), (0x810B, 0x820C, 0xF0));
        assert_eq!(v.direction(), Direction::from_underlying(3));
        assert_eq!(v.owner().base(), 4);
        assert_eq!(v.vehstatus(), VehStates::from_base(0x21));
        assert_eq!(v.cur_speed(), wider(0xC8, 0x0E));
        assert_eq!((v.subspeed(), v.acceleration(), v.progress()), (16, 17, 18));
        assert_eq!(v.cargo_cap(), wider(0x90, 0x01));
        // Only a TTO load sets the refit capacity.
        assert_eq!(v.refit_cap(), if tto { 0x90 } else { 0 });
        assert_eq!((v.age().base(), v.max_age().base()), (0x9014, 0x9115));
        assert_eq!((v.build_year().base(), v.unitnumber()), (22, 23));
        assert_eq!(v.day_counter(), 25);
        assert_eq!(v.engine_type().base(), wider(0x60, 0x01));
        assert_eq!(v.breakdowns_since_last_service(), 26);
        assert_eq!((v.breakdown_ctr(), v.breakdown_delay()), (27, 28));
        assert_eq!(v.breakdown_chance(), 29);
        assert_eq!((v.reliability(), v.reliability_spd_dec()), (0xF01E, 0xF11F));
        assert_eq!((v.profit_this_year(), v.profit_last_year()), (-32, -33));
        assert_eq!(v.value(), 0xF000_0022);
    }

    /// A vehicle's type, subtype, sprite number, sprite, next vehicle, name, old order and current
    /// order's type and destination after the conversion.
    type Converted = (
        VehicleType,
        u8,
        u8,
        u32,
        Option<u32>,
        Vec<u8>,
        u32,
        (u8, u16),
    );

    #[expect(unsafe_code, reason = "reads the live vehicle's states")]
    fn converted(v: VehicleRef) -> Converted {
        let r = v.0.as_ptr();
        let orders = read_field!(r, orders);
        (
            v.r#type(),
            v.subtype(),
            v.spritenum(),
            v.first_sprite(),
            v.next().map(|u| u.index().base()),
            // SAFETY: The live record's name, which nothing changes while it is copied.
            unsafe { &(*r).name }.to_vec(),
            read_field!(orders, old_orders),
            (
                read_field!(orders, current_order.r#type),
                read_field!(orders, current_order.dest),
            ),
        )
    }

    /// The one packet of `v`: its count, periods, first station, source tile and feeder share.
    #[expect(unsafe_code, reason = "reads the live vehicle's packet")]
    fn packet(v: VehicleRef) -> Option<(u16, u16, u16, u32, i64)> {
        // SAFETY: The live vehicle's list and its live packets, which nothing changes.
        unsafe {
            let packets: Vec<_> = (*v.cargo()).packets().collect();
            assert!(packets.len() < 2);
            packets.first().map(|&cp| {
                let cp = *cp;
                let source = (cp.first_station, cp.source_xy);
                (
                    cp.count,
                    cp.periods_in_transit,
                    source.0,
                    source.1,
                    cp.feeder_share,
                )
            })
        }
    }

    /// The rows of both formats, whose type bytes are `kinds` from the train to the disaster and
    /// whose names are the string IDs `names`; `order_base` is the address of the first order.
    fn old_vehicle_rows(kinds: [u8; 6], order_base: u32, names: [u16; 8]) -> [VehicleRow; 9] {
        let road = |state, tile, next| VehicleRow {
            kind: kinds[1],
            subtype: 1,
            order: 0x0000, // nothing
            tile,
            spritenum: 30,
            next,
            union: [state, 40, 0x29, 0x8A, 42, 43, 0x2C, 0x8D, 45, 0xEE],
            ..VehicleRow::default()
        };
        let mut rows = [
            // A train in station 3, whose orders start at the 42nd, with cargo of station 5.
            VehicleRow {
                kind: kinds[0],
                subtype: 1,
                order_ptr: order_base + 2 * 41,
                order: 0x0321,
                tile: 1,
                sprite: 1464,
                cargo: (40, 5),
                spritenum: 24,
                next: 4,
                union: [0x81, 2, 0x34, 0x92, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE],
                ..VehicleRow::default()
            },
            // In a drive-through stop, in an ordinary stop and in a depot.
            road(0x26, 10, 0xFFFF),
            road(0x26, 11, 200),
            road(0xFE, 10, 0xFFFF),
            // A ship with no order, whose order address is one past the orders.
            VehicleRow {
                kind: kinds[2],
                subtype: 9,
                order_ptr: order_base + 2 * 5000,
                sprite: 2115,
                cargo_type: 1,
                next: 0xFFFF,
                union: [0x82, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE],
                ..VehicleRow::default()
            },
            // An empty row, which holds a row's bytes all the same.
            VehicleRow {
                order_ptr: 1,
                cargo: (50, 5),
                next: 1,
                union: [0xEE; 10],
                ..VehicleRow::default()
            },
            // An aircraft with cargo of no station.
            VehicleRow {
                kind: kinds[3],
                order_ptr: 0xFFFF_FFFF,
                order: 0x0412,
                sprite: 2435,
                cargo: (60, 0xFF),
                spritenum: 0xFD,
                next: 5,
                union: [50, 0xFE, 0x33, 0x94, 53, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE],
                ..VehicleRow::default()
            },
            // An effect vehicle and a disaster, whose state is its order's destination.
            VehicleRow {
                kind: kinds[4],
                subtype: 0x0B,
                order: 0x0301,
                sprite: 2096,
                spritenum: 0xFF,
                next: 0xFFFF,
                union: [0x36, 0x97, 56, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE],
                ..VehicleRow::default()
            },
            VehicleRow {
                kind: kinds[5],
                subtype: 3,
                order: 0x3901,
                sprite: 2538,
                spritenum: 5,
                next: 0xFFFF,
                union: [0x3A, 0x9B, 0x3C, 0x9D, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE],
                ..VehicleRow::default()
            },
        ];
        let vehicles = rows.iter_mut().filter(|row| row.kind != 0);
        for (row, string_id) in vehicles.zip(names) {
            row.string_id = string_id;
        }
        rows
    }

    /// The members of each type's own state after the conversion, the same in both formats.
    fn assert_type_members() {
        let train = read_field!(old_vehicle(0).0.as_ptr(), train);
        assert_eq!(read_field!(train, track).to_underlying(), 0x81);
        assert_eq!(
            read_field!(train, force_proceed),
            TrainForceProceeding::TFP_SIGNAL
        );
        assert_eq!(read_field!(train, crash_anim_pos), 0x9234);

        // The bit of the ordinary stops goes; a drive-through stop's tile adds its own.
        for (index, state) in [(1, 0x62), (2, 0x22), (3, 0xFE)] {
            let road = old_vehicle(index).road();
            assert_eq!(
                read_field!(road, fields.state),
                state,
                "road vehicle {index}"
            );
            assert_eq!(read_field!(road, fields.frame), 40);
            assert_eq!(read_field!(road, fields.blocked_ctr), 0x8A29);
            assert_eq!(read_field!(road, fields.overtaking), 42);
            assert_eq!(read_field!(road, fields.overtaking_ctr), 43);
            assert_eq!(read_field!(road, fields.crashed_ctr), 0x8D2C);
            assert_eq!(read_field!(road, fields.reverse_ctr), 45);
        }

        let ship = old_vehicle(4)
            .ship()
            .cast::<crate::ship_control::ShipFields>();
        assert_eq!(read_field!(ship, state).to_underlying(), 0x82);

        let aircraft = old_vehicle(6).aircraft_state();
        assert_eq!(read_field!(aircraft, pos), 50);
        assert_eq!(read_field!(aircraft, targetairport).base(), 0xFE);
        assert_eq!(read_field!(aircraft, crashed_counter), 0x9433);
        assert_eq!(read_field!(aircraft, state), 53);

        let effect = old_vehicle(7).effect();
        assert_eq!(read_field!(effect, animation_state), 0x9736);
        assert_eq!(read_field!(effect, animation_substate), 56);

        let disaster = old_vehicle(8).disaster();
        assert_eq!(read_field!(disaster, state), 0x39);
        assert_eq!(read_field!(disaster, image_override), 0x9B3A);
        // The 16-bit store leaves the high half of the invalid 0xFFFFF.
        assert_eq!(read_field!(disaster, big_ufo_destroyer_target), 0xF_9D3C);

        assert_eq!(packet(old_vehicle(0)), Some((40, 19, 5, 77, 0)));
        assert_eq!(
            packet(old_vehicle(6)),
            Some((60, 19, StationID::Invalid.base(), 0, 0))
        );
        for index in [1, 2, 3, 4, 7, 8] {
            assert_eq!(packet(old_vehicle(index)), None, "vehicle {index}");
        }
    }

    const DUMMY: u8 = OrderType::OT_DUMMY.to_underlying();

    /// `LoadOldVehicle` and `FixOldVehicles` of a TTD savegame with a vehicle of each type and an
    /// empty row. Worked by hand from the pinned `oldloader_sl.cpp`.
    #[test]
    fn ttd_vehicles_load_and_convert() {
        // Custom names, and the empty one of the special vehicles.
        let names = [
            0x7801, 0x7802, 0x7803, 0x7804, 0x7805, 0x7806, 0x0006, 0x0006,
        ];
        let rows = old_vehicle_rows([0x10, 0x11, 0x12, 0x13, 0x14, 0x15], 0x1C18, names);
        let _fixture = load_old_vehicles(SavegameType::SGT_TTD, &rows);

        assert!(vehicle(5).is_none(), "an empty row makes no vehicle");
        for index in [0, 1, 2, 3, 4, 6, 7, 8] {
            assert_common_members(old_vehicle(index), false);
        }
        assert_type_members();
        let name = |i: u8| format!("Name {i}").into_bytes();
        let all: Vec<Converted> = [0, 1, 2, 3, 4, 6, 7, 8]
            .map(|index| converted(old_vehicle(index)))
            .into();
        assert_eq!(
            all,
            [
                (
                    VehicleType::VEH_TRAIN,
                    1,
                    12,
                    1464,
                    Some(4),
                    name(1),
                    42,
                    (1, 3)
                ),
                // A cleared subtype is no front engine's, so a missing order stays.
                (VehicleType::VEH_ROAD, 0, 15, 0, None, name(2), 0, (0, 0)),
                (VehicleType::VEH_ROAD, 0, 15, 0, None, name(3), 0, (0, 0)),
                (VehicleType::VEH_ROAD, 0, 15, 0, None, name(4), 0, (0, 0)),
                (
                    VehicleType::VEH_SHIP,
                    0,
                    0,
                    2115,
                    None,
                    name(5),
                    0,
                    (DUMMY, 0)
                ),
                // The next vehicle's row was empty.
                (
                    VehicleType::VEH_AIRCRAFT,
                    0,
                    0xFD,
                    2435,
                    None,
                    name(6),
                    0,
                    (2, 4)
                ),
                (
                    VehicleType::VEH_EFFECT,
                    5,
                    0xFE,
                    2096,
                    None,
                    vec![],
                    0,
                    (DUMMY, 3)
                ),
                (
                    VehicleType::VEH_DISASTER,
                    3,
                    2,
                    2538,
                    None,
                    vec![],
                    0,
                    (DUMMY, 0x39)
                ),
            ]
        );
    }

    /// The same of a TTO savegame, with its narrower fields, its own sprites, sprite numbers and
    /// name IDs, and a monorail train.
    #[test]
    fn tto_vehicles_load_and_convert() {
        // Custom names lie 0x2A00 lower.
        let names = [
            0x4E01, 0x4E02, 0x4E03, 0x4E04, 0x4E05, 0x4E06, 0x0006, 0x0000,
        ];
        let rows = old_vehicle_rows([0x25, 0x21, 0x22, 0x23, 0x24, 0x26], 0x1AC4, names);
        let _fixture = load_old_vehicles(SavegameType::SGT_TTO, &rows);

        assert!(vehicle(5).is_none(), "an empty row makes no vehicle");
        for index in [0, 1, 2, 3, 4, 6, 7, 8] {
            assert_common_members(old_vehicle(index), true);
        }
        assert_type_members();
        let name = |i: u8| format!("Name {i}").into_bytes();
        let all: Vec<Converted> = [0, 1, 2, 3, 4, 6, 7, 8]
            .map(|index| converted(old_vehicle(index)))
            .into();
        assert_eq!(
            all,
            [
                // Sprite set 12 is 40 in TTD, halved by the conversion.
                (
                    VehicleType::VEH_TRAIN,
                    1,
                    20,
                    2044,
                    Some(4),
                    name(1),
                    42,
                    (1, 3)
                ),
                (VehicleType::VEH_ROAD, 0, 21, 0, None, name(2), 0, (0, 0)),
                (VehicleType::VEH_ROAD, 0, 21, 0, None, name(3), 0, (0, 0)),
                (VehicleType::VEH_ROAD, 0, 21, 0, None, name(4), 0, (0, 0)),
                // An oil tanker without oil becomes a goods ship; its sprite is one past a
                // converted range.
                (
                    VehicleType::VEH_SHIP,
                    0,
                    0,
                    2115,
                    None,
                    name(5),
                    0,
                    (DUMMY, 0)
                ),
                (
                    VehicleType::VEH_AIRCRAFT,
                    0,
                    0xFD,
                    3740,
                    None,
                    name(6),
                    0,
                    (2, 4)
                ),
                (
                    VehicleType::VEH_EFFECT,
                    5,
                    0xFE,
                    3073,
                    None,
                    vec![],
                    0,
                    (DUMMY, 3)
                ),
                (
                    VehicleType::VEH_DISASTER,
                    3,
                    2,
                    3923,
                    None,
                    vec![],
                    0,
                    (DUMMY, 0x39)
                ),
            ]
        );
    }

    /// The remaining TTO conversions of a sprite number and a name: road vehicles from 22 on, the
    /// ships by their cargo, and each default name.
    #[test]
    fn tto_sprite_numbers_and_default_names_are_remapped() {
        let row = |kind, cargo_type, spritenum, string_id| VehicleRow {
            kind,
            cargo_type,
            spritenum,
            string_id,
            ..VehicleRow::default()
        };
        let cases = [
            (row(0x20, 0, 81, 0x8495), 140, STR_SV_TRAIN_NAME),
            (row(0x21, 0, 21, 0x8842), 21, STR_SV_ROAD_VEHICLE_NAME),
            (row(0x21, 0, 22, 0x8842), 34, STR_SV_ROAD_VEHICLE_NAME),
            (row(0x22, 3, 0, 0x8C3B), 2, STR_SV_SHIP_NAME),
            (row(0x22, 2, 0, 0x8C3B), 0, STR_SV_SHIP_NAME),
            (row(0x22, 2, 2, 0x8C3B), 0, STR_SV_SHIP_NAME),
            (row(0x22, 0, 2, 0x8C3B), 4, STR_SV_SHIP_NAME),
            (row(0x23, 0, 7, 0x9047), 7, STR_SV_AIRCRAFT_NAME),
            (row(0x24, 0, 7, 0x0006), 7, STR_SV_EMPTY),
        ];
        let fixture = OldVehicles::new();
        fixture.load(SavegameType::SGT_TTO, &cases.map(|case| case.0), |ls| {
            for (index, (_, spritenum, name)) in cases.into_iter().enumerate() {
                assert_eq!(
                    openttd_rust_oldloader_load_old_vehicle(ls.0, index as i32),
                    OLD_CHUNK_DONE
                );
                assert_eq!(old_vehicle(index).spritenum(), spritenum, "row {index}");
                assert_eq!(ls.vehicle_name(index), name, "row {index}");
            }
        });
    }

    /// An unknown type returns false from a TTO load and throws from a TTD one; a TTO train whose
    /// sprite set is past the table's end returns false.
    #[test]
    fn unknown_old_vehicles_fail_the_load() {
        let row = |kind, spritenum| VehicleRow {
            kind,
            spritenum,
            ..VehicleRow::default()
        };
        for (savegame_type, row, expected) in [
            (SavegameType::SGT_TTO, row(0x10, 0), OLD_CHUNK_FAILED),
            (SavegameType::SGT_TTD, row(0x20, 0), OLD_CHUNK_THREW),
            (SavegameType::SGT_TTO, row(0x20, 82), OLD_CHUNK_FAILED),
        ] {
            let fixture = OldVehicles::new();
            let status = fixture.load(savegame_type, &[row], |ls| {
                openttd_rust_oldloader_load_old_vehicle(ls.0, 0)
            });
            assert_eq!(status, expected);
        }
    }
}
