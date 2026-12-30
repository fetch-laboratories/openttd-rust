/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing custom stations (`newgrf_station.cpp`): the sprites of a layout with
//! registers, and the pictures of stations in the windows that place them.

use super::{
    StationClass, StationClassID, StationResolverObject, StationSpec, StationSpecFlag,
    get_custom_station_relocation, get_station_callback,
};
use crate::base_station_base::BaseStation;
use crate::bitmath_func::has_bit;
use crate::company_func::{get_company_palette, local_company};
use crate::direction_type::Axis;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, StationCallbackMask};
use crate::newgrf_commons::{SpriteLayoutProcessor, needs_preprocessing};
use crate::newgrf_spritegroup::{RegisterSpan, ResolverObjectMethods, result_sprite};
use crate::rail::get_rail_type_info;
use crate::rail_type::RailType;
use crate::services_assert::shared;
use crate::sprite::draw_rail_tile_seq_in_gui;
use crate::sprites::{SPR_RAIL_PLATFORM_Y_FRONT, SPRITE_MODIFIER_CUSTOM_SPRITE};
use crate::station_cmd::draw::{
    draw_split_ground_in_gui, get_station_tile_layout, preprocess, relocated_rail_ground,
    with_station_spec,
};
use crate::station_type::StationType;
use crate::tile_type::TileIndex;
use std::ptr;

/// `GetCustomStationRelocation(processor, ...)`: resolve the sprites of a layout with registers for
/// each value of variable 10 that it asks for. `st` is null in the GUI, where `tile` is
/// `INVALID_TILE`.
pub(crate) fn process_custom_station_relocation(
    processor: &mut SpriteLayoutProcessor<'_>,
    statspec: *const StationSpec,
    st: *mut BaseStation,
    tile: TileIndex,
) {
    let mut object =
        StationResolverObject::new(statspec, st, tile, CallbackID::CBID_NO_CALLBACK, 0, 0);
    for var10 in processor.var10_values() {
        object.set_callback_param1(var10.into());
        let group = object.resolve_result_sprite_group();

        /* process_registers must be called no matter the type of the sprite resolve result or whether it is valid.
         * The sprite offset is only used for layouts with the SPRITE_MODIFIER_CUSTOM_SPRITE flag, however other aspects of layouts
         * such as register operations must still be processed even if this flag is not set and the sprite offset is never used.
         * A zero-length ResultSpriteGroup is valid because the output value is an offset, not a sprite ID within the ResultSpriteGroup. */
        let resolved_sprite = if group.is_null() {
            0
        } else {
            result_sprite(group).wrapping_sub(SPR_RAIL_PLATFORM_Y_FRONT)
        };
        processor.process_registers(var10, resolved_sprite);
    }
}

/// `DrawStationTile`: draw representation of a station tile for GUI purposes. `x` and `y` are the
/// position of the image, `sclass` the type of station and `spec_index` its ID within the class.
/// Returns true if the tile was drawn (allows for fallback to default graphic).
pub(crate) fn draw_station_tile(
    x: i32,
    y: i32,
    railtype: RailType,
    axis: Axis,
    sclass: StationClassID,
    spec_index: u32,
) -> bool {
    let statspec = StationClass::get(sclass).get_spec(spec_index);
    with_station_spec(statspec, |statspec| {
        let Some(statspec) = statspec else {
            return false;
        };
        draw_station_tile_of(x, y, railtype, axis, statspec);
        true
    })
}

/// [`draw_station_tile`] with its spec.
fn draw_station_tile_of(x: i32, y: i32, railtype: RailType, axis: Axis, statspec: &StationSpec) {
    let rti = get_rail_type_info(railtype);
    let palette = get_company_palette(local_company(shared()));
    let axis = u32::from(axis.to_underlying());
    let mut tile = 2;

    let st = ptr::null_mut();
    if statspec
        .callback_mask
        .test(StationCallbackMask::DrawTileLayout)
    {
        let cbid = CallbackID::CBID_STATION_DRAW_TILE_LAYOUT;
        let regs100 = RegisterSpan::EMPTY;
        let callback =
            get_station_callback(cbid, 0, 0, statspec, st, TileIndex::INVALID_TILE, regs100);
        if callback != CALLBACK_FAILED {
            tile = u32::from(callback & !1);
        }
    }

    let mut total_offset = rti.get_railtype_sprite_offset();
    let layouts = statspec.renderdata.as_slice();
    let layout = (!layouts.is_empty()).then(|| {
        let chosen = if (tile as usize) < layouts.len() {
            tile + axis
        } else {
            axis
        };
        &layouts[chosen as usize]
    });

    let mut processor = None;
    let mut relocation = 0;
    let mut ground_relocation = 0;
    if let Some(layout) = layout.filter(|layout| needs_preprocessing(layout)) {
        // Sprite layout which needs preprocessing
        let separate_ground = statspec.flags.test(StationSpecFlag::SeparateGround);
        let processor = processor.insert(preprocess(layout, total_offset, rti, separate_ground));
        process_custom_station_relocation(processor, statspec, st, TileIndex::INVALID_TILE);
        total_offset = 0;
    }
    // The processor owns heap, borrowed by the sequence.
    let (ground, seq) = match (&processor, layout) {
        (Some(processor), _) => processor.get_layout(),
        // The layout is drawn as it is.
        (None, Some(layout)) => (layout.ground, layout.seq.as_slice()),
        (None, None) => {
            let sprites = get_station_tile_layout(StationType::Rail, layout_gfx(tile + axis));
            (sprites.ground, sprites.seq)
        }
    };
    if processor.is_none() {
        // Simple sprite layout
        relocation = get_custom_station_relocation(statspec, st, TileIndex::INVALID_TILE, 0);
        ground_relocation = relocation;
        if has_bit(ground.sprite, SPRITE_MODIFIER_CUSTOM_SPRITE) {
            ground_relocation =
                get_custom_station_relocation(statspec, st, TileIndex::INVALID_TILE, 1);
        }
        ground_relocation = ground_relocation.wrapping_add(rti.fallback_railtype().into());
    }

    if !draw_split_ground_in_gui(x, y, rti, ground.sprite) {
        let offsets = [total_offset, ground_relocation];
        let ground = relocated_rail_ground(ground, offsets, palette);
        draw_sprite(ground.sprite, ground.pal, x, y, None, gui_zoom());
    }

    let total_offset = total_offset.cast_signed();
    draw_rail_tile_seq_in_gui(x, y, seq, total_offset, relocation, palette);
}

/// The `uint8_t gfx` of `GetStationTileLayout(StationType::Rail, tile + axis)`, and the `StationGfx`
/// of `DrawCustomStationFoundations`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original passes the uint of a layout as a uint8_t"
)]
pub(crate) const fn layout_gfx(layout: u32) -> u8 {
    layout as u8
}

/// `DrawStationTile`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_station_tile(
    x: i32,
    y: i32,
    railtype: RailType,
    axis: Axis,
    sclass: StationClassID,
    spec_index: u32,
) -> u8 {
    draw_station_tile(x, y, railtype, axis, sclass, spec_index).into()
}
