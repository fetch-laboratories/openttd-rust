/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List tiles (`script_tilelist.cpp`): the rectangle and single-tile edits of
//! `ScriptTileList`, and the constructors of the lists around an industry and of a station.
//!
//! The list is the Rust owner of the calling or constructing `ScriptTileList`; native code
//! passes it from `GetRustListOwner` for the duration of the call, and no other reference to it
//! is live. Stations follow the contract of `script_station.rs` and industries that of
//! `script_industry.rs`.

use crate::base_station_base;
use crate::bitmap_type::{BitmapTileArea, BitmapTileIterator};
use crate::cargo_type::is_valid_cargo_type;
use crate::geometry_type::{rect_height, rect_width};
use crate::industry::{self, Industry, tile_belongs_to_industry};
use crate::industry_type::IndustryID;
use crate::map_func::{Map, World};
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_station::{StationType, get_valid_station};
use crate::settings_type::settings_game;
use crate::station::{Ctx, acceptance_around_tiles};
use crate::station_type::{CA_UNMODIFIED, StationID, StationType as GameStationType};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;

/// `ScriptTileList::AddRectangle`: adds the rectangle between `t1` and `t2` to the
/// to-be-evaluated tiles.
pub(crate) fn add_rectangle(w: &World<'_>, list: &mut List, t1: TileIndex, t2: TileIndex) {
    if !w.is_valid_tile(t1) {
        return;
    }
    if !w.is_valid_tile(t2) {
        return;
    }

    let ta = TileArea::from_corners(w.dimensions, w.types.count(), t1, t2);
    for t in ta.tiles(w.dimensions) {
        list.add_item(i64::from(t.base()), 0);
    }
}

/// `ScriptTileList::AddTile`: add a tile to the to-be-evaluated tiles.
pub(crate) fn add_tile(w: &World<'_>, list: &mut List, tile: TileIndex) {
    if !w.is_valid_tile(tile) {
        return;
    }

    list.add_item(i64::from(tile.base()), 0);
}

/// `ScriptTileList::RemoveRectangle`: remove the tiles inside the rectangle between `t1` and
/// `t2` from the list.
pub(crate) fn remove_rectangle(w: &World<'_>, list: &mut List, t1: TileIndex, t2: TileIndex) {
    if !w.is_valid_tile(t1) {
        return;
    }
    if !w.is_valid_tile(t2) {
        return;
    }

    let ta = TileArea::from_corners(w.dimensions, w.types.count(), t1, t2);
    for t in ta.tiles(w.dimensions) {
        list.remove_item(i64::from(t.base()));
    }
}

/// `ScriptTileList::RemoveTile`: remove a tile from the list.
pub(crate) fn remove_tile(w: &World<'_>, list: &mut List, tile: TileIndex) {
    if !w.is_valid_tile(tile) {
        return;
    }

    list.remove_item(i64::from(tile.base()));
}

/// `FillIndustryCatchment`: helper to get list of tiles that will cover an industry's production
/// or acceptance. The `SQInteger` radius narrows to the `int` offsets, which count up to it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "FillIndustryCatchment's int coordinates and offsets"
)]
fn fill_industry_catchment(
    w: &World<'_>,
    i: *const Industry,
    radius: i64,
    bta: &mut BitmapTileArea,
) {
    let map = w.dimensions;
    let index = industry::industry_index(i);
    let offsets = || (radius.wrapping_neg() as i32..).take_while(|&d| i64::from(d) <= radius);
    for cur_tile in industry::location(i).tiles(map) {
        if !tile_belongs_to_industry(w, cur_tile, index) {
            continue;
        }

        let tx = map.tile_x(cur_tile) as i32;
        let ty = map.tile_y(cur_tile) as i32;
        for y in offsets() {
            if ty + y < 0 || ty + y > Map::max_y(w.size_y()) as i32 {
                continue;
            }
            for x in offsets() {
                if tx + x < 0 || tx + x > map.max_x() as i32 {
                    continue;
                }
                let tile = map.tile_xy((tx + x) as u32, (ty + y) as u32);
                if !w.is_valid_tile(tile) {
                    continue;
                }
                if tile_belongs_to_industry(w, tile, index) {
                    continue;
                }
                bta.set_tile(tile, map);
            }
        }
    }
}

/// The steps `ScriptTileList_IndustryAccepting` and `ScriptTileList_IndustryProducing` share:
/// each tile of the catchment of an industry that a station may serve and that `has_cargo`
/// holds for, with the radius the settings give, which the visits take.
#[expect(unsafe_code, reason = "iterates the call's own bitmap")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "TileArea::Expand's int parameter takes the SQInteger radius"
)]
fn for_each_industry_catchment_tile(
    w: &World<'_>,
    industry_id: IndustryID,
    mut radius: i64,
    has_cargo: impl FnOnce(*mut Industry) -> bool,
    mut visit: impl FnMut(*mut Industry, i64, TileIndex),
) {
    // `ScriptIndustry::IsValidIndustry(industry_id)`.
    let Some(i) = industry::INDUSTRY_POOL.get_if_valid(industry_id) else {
        return;
    };
    if radius <= 0 {
        return;
    }

    // Check if this industry is only served by its neutral station
    if !industry::neutral_station(i).is_null()
        && !settings_game().station.serve_neutral_industries.get()
    {
        return;
    }

    if !has_cargo(i) {
        return;
    }

    if !settings_game().station.modified_catchment.get() {
        radius = i64::from(CA_UNMODIFIED);
    }

    let map = w.dimensions;
    let mut ta = industry::location(i);
    ta.expand(radius as i32, map, w.size_y());
    let mut bta = BitmapTileArea::new();
    bta.initialize(ta);
    fill_industry_catchment(w, i, radius, &mut bta);

    // SAFETY: The bitmap is this call's own, and nothing changes it from here.
    let mut it = unsafe { BitmapTileIterator::new(&raw const bta, map) };
    while it.tile() != TileIndex::INVALID_TILE {
        visit(i, radius, it.tile());
        // SAFETY: As above.
        unsafe { it.advance(&raw const bta, map) };
    }
}

/// `ScriptTileList_IndustryAccepting::ScriptTileList_IndustryAccepting`: create a list of tiles
/// that will accept cargo for the given industry.
#[expect(unsafe_code, reason = "field-sized loads of the live industry's slots")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetAcceptanceAroundTiles' int parameter takes the SQInteger radius"
)]
pub(crate) fn script_tile_list_industry_accepting(
    s: &Services,
    industry_id: IndustryID,
    radius: i64,
    list: &mut List,
) {
    let w = script_host::world(s);
    let c = Ctx::from_world(&w);
    for_each_industry_catchment_tile(
        &w,
        industry_id,
        radius,
        // Check if this industry accepts anything
        industry::is_cargo_accepted,
        |i, radius, cur_tile| {
            // Only add the tile if it accepts the cargo (sometimes just 1 tile of an
            //  industry triggers the acceptance).
            let acceptance = acceptance_around_tiles(
                cur_tile,
                1,
                1,
                radius as i32,
                std::ptr::null_mut(),
                &c,
                &w,
            );
            let accepts = (0..industry::accepted_count(i)).any(|slot| {
                // SAFETY: A live slot of the live industry.
                let cargo = unsafe { (*industry::accepted(i, slot)).cargo };
                is_valid_cargo_type(cargo) && acceptance[usize::from(cargo.base())] != 0
            });
            if !accepts {
                return;
            }

            add_tile(&w, list, cur_tile);
        },
    );
}

/// `ScriptTileList_IndustryProducing::ScriptTileList_IndustryProducing`: create a list of tiles
/// which the industry checks to see if a station is there to receive cargo produced by this
/// industry.
pub(crate) fn script_tile_list_industry_producing(
    s: &Services,
    industry_id: IndustryID,
    radius: i64,
    list: &mut List,
) {
    let w = script_host::world(s);
    for_each_industry_catchment_tile(
        &w,
        industry_id,
        radius,
        // Check if this industry produces anything
        industry::is_cargo_produced,
        |_, _, cur_tile| add_tile(&w, list, cur_tile),
    );
}

/// `ScriptTileList_StationType::ScriptTileList_StationType`: create a list of tiles which have
/// the requested `StationType` of the `StationID`.
#[expect(unsafe_code, reason = "copies the live station's rectangle")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TileXY(rect->left, rect->top) and TileArea's uint16_t extents"
)]
pub(crate) fn script_tile_list_station_type(
    s: &Services,
    station_id: StationID,
    station_type: StationType,
    list: &mut List,
) {
    let Some(st) = get_valid_station(s.command.shared, station_id) else {
        return;
    };

    // SAFETY: The live station's rectangle, copied out.
    let rect = unsafe { base_station_base::rect(st).read() };

    // The `::StationType`s each `ScriptStation::StationType` asks for; a script may ask for
    // multiple at the same time.
    let has_type = |tile_type| match tile_type {
        GameStationType::Rail => station_type.has(StationType::STATION_TRAIN),
        GameStationType::Truck => station_type.has(StationType::STATION_TRUCK_STOP),
        GameStationType::Bus => station_type.has(StationType::STATION_BUS_STOP),
        GameStationType::Airport => station_type.has(StationType::STATION_AIRPORT),
        GameStationType::Dock => station_type.has(StationType::STATION_DOCK),
        GameStationType::Oilrig => {
            station_type.has(StationType::STATION_AIRPORT)
                || station_type.has(StationType::STATION_DOCK)
        }
        _ => false,
    };

    let w = script_host::world(s);
    let ta = TileArea::new(
        w.dimensions.tile_xy(rect.left as u32, rect.top as u32),
        rect_width(rect.left, rect.right) as u16,
        rect_height(rect.top, rect.bottom) as u16,
    );
    for cur_tile in ta.tiles(w.dimensions) {
        if !w.is_tile_type(cur_tile, TileType::MP_STATION) {
            continue;
        }
        if w.get_station_index(cur_tile) != station_id {
            continue;
        }
        if !has_type(w.get_station_type(cur_tile)) {
            continue;
        }
        add_tile(&w, list, cur_tile);
    }
}

/// `ScriptTileList_StationCoverage::ScriptTileList_StationCoverage`: create a list of tiles in
/// the catchment area of the `StationID`.
#[expect(unsafe_code, reason = "walks the live station's catchment")]
pub(crate) fn script_tile_list_station_coverage(
    s: &Services,
    station_id: StationID,
    list: &mut List,
) {
    let Some(st) = get_valid_station(s.command.shared, station_id) else {
        return;
    };

    // SAFETY: A live station, whose catchment the visits do not reset.
    unsafe {
        if crate::station::catchment_is_empty(st) {
            return;
        }

        let w = script_host::world(s);
        crate::station::for_each_catchment_tile(st, &Ctx::from_world(&w), |tile| {
            add_tile(&w, list, tile);
        });
    }
}

// The exports below are the native `ScriptTileList` facade's shims. Each borrows the list the
// facade passes for the call.

/// `ScriptTileList::AddRectangle`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_add_rectangle(
    s: &Services,
    list: *mut List,
    t1: TileIndex,
    t2: TileIndex,
) {
    // SAFETY: caller contract.
    add_rectangle(&script_host::world(s), unsafe { &mut *list }, t1, t2);
}

/// `ScriptTileList::AddTile`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_add_tile(
    s: &Services,
    list: *mut List,
    tile: TileIndex,
) {
    // SAFETY: caller contract.
    add_tile(&script_host::world(s), unsafe { &mut *list }, tile);
}

/// `ScriptTileList::RemoveRectangle`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_remove_rectangle(
    s: &Services,
    list: *mut List,
    t1: TileIndex,
    t2: TileIndex,
) {
    // SAFETY: caller contract.
    remove_rectangle(&script_host::world(s), unsafe { &mut *list }, t1, t2);
}

/// `ScriptTileList::RemoveTile`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_remove_tile(
    s: &Services,
    list: *mut List,
    tile: TileIndex,
) {
    // SAFETY: caller contract.
    remove_tile(&script_host::world(s), unsafe { &mut *list }, tile);
}

/// [`script_tile_list_industry_accepting`] for the native constructor.
/// # Safety
/// `list` is the live list of the constructing object, with no other reference to it.
#[expect(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_industry_accepting(
    s: &Services,
    list: *mut List,
    industry_id: u16,
    radius: i64,
) {
    // SAFETY: caller contract.
    script_tile_list_industry_accepting(s, IndustryID::from_base(industry_id), radius, unsafe {
        &mut *list
    });
}

/// [`script_tile_list_industry_producing`] for the native constructor.
/// # Safety
/// `list` is the live list of the constructing object, with no other reference to it.
#[expect(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_industry_producing(
    s: &Services,
    list: *mut List,
    industry_id: u16,
    radius: i64,
) {
    // SAFETY: caller contract.
    script_tile_list_industry_producing(s, IndustryID::from_base(industry_id), radius, unsafe {
        &mut *list
    });
}

/// [`script_tile_list_station_type`] for the native constructor.
/// # Safety
/// `list` is the live list of the constructing object, with no other reference to it.
#[expect(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_station_type(
    s: &Services,
    list: *mut List,
    station_id: u16,
    station_type: StationType,
) {
    // SAFETY: caller contract.
    script_tile_list_station_type(s, StationID::from_base(station_id), station_type, unsafe {
        &mut *list
    });
}

/// [`script_tile_list_station_coverage`] for the native constructor.
/// # Safety
/// `list` is the live list of the constructing object, with no other reference to it.
#[expect(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_station_coverage(
    s: &Services,
    list: *mut List,
    station_id: u16,
) {
    // SAFETY: caller contract.
    script_tile_list_station_coverage(s, StationID::from_base(station_id), unsafe { &mut *list });
}
