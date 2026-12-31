/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to `NewGRF` debugging (`newgrf_debug.h`). The native entry point is in
//! the window table of `window_func.rs`.
//!
//! Contract of the sprite picker: the main thread draws and handles its clicks, under the
//! game-state mutex. C++ stores and reads its mode and reads its sprites, in place.

use crate::blitter::{BlitterParams, current_blitter};
use crate::flatset_type;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::screen::{mark_whole_screen_dirty, screen};
use crate::gfx_type::SpriteID;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::newgrf::GrfSpecFeature;
use crate::raw_field::{read_field, write_field};
use crate::services_assert::shared;
use crate::station_type::StationType;
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle_type::VehicleType;
use crate::window_openers::openers;
use std::ffi::c_void;

/// `NewGrfDebugSpritePickerMode`: current state of spritepicker
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewGrfDebugSpritePickerMode(u8);
impl NewGrfDebugSpritePickerMode {
    /// `SPM_NONE`.
    pub const SPM_NONE: Self = Self(0);
    /// `SPM_WAIT_CLICK`.
    pub const SPM_WAIT_CLICK: Self = Self(1);
    /// `SPM_REDRAW`.
    pub const SPM_REDRAW: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `NewGrfDebugSpritePicker`: spritepicker of `SpriteAligner`
    #[derive(Debug)]
    "NewGrfDebugSpritePicker" ["newgrf_debug"] => pub struct NewGrfDebugSpritePicker {
        /// Current state
        pub mode: NewGrfDebugSpritePickerMode => "NewGrfDebugSpritePickerMode",
        /// Clicked pixel (pointer to blitter buffer)
        pub clicked_pixel: *mut c_void,
        /// Sprites found, a `FlatSet`: sorted, and each sprite once.
        pub sprites: NativeVec<SpriteID> => "RustVector<SpriteID>",
    }
}

/// `_newgrf_debug_sprite_picker`.
#[unsafe(export_name = "_newgrf_debug_sprite_picker")]
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
static SPRITE_PICKER: GameState<NewGrfDebugSpritePicker> =
    GameState::new(NewGrfDebugSpritePicker {
        mode: NewGrfDebugSpritePickerMode::SPM_NONE,
        clicked_pixel: std::ptr::null_mut(),
        sprites: NativeVec::new(),
    });

/// Whether the picker collects the sprites that are drawn.
#[expect(unsafe_code, reason = "a field-sized load of the module's static")]
#[inline]
pub(crate) fn picks_sprites() -> bool {
    read_field!(SPRITE_PICKER.get(), mode) == NewGrfDebugSpritePickerMode::SPM_REDRAW
}

/// Stop collecting sprites after a frame. Returns whether the picker did collect them.
#[expect(unsafe_code, reason = "a field-sized store to the module's static")]
pub(crate) fn end_sprite_picking() -> bool {
    if !picks_sprites() {
        return false;
    }
    write_field!(
        SPRITE_PICKER.get(),
        mode,
        NewGrfDebugSpritePickerMode::SPM_NONE
    );
    true
}

/// Add a sprite to the picker's if the clicked pixel lies in what `bp` draws of it.
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "the one mutable borrow of the picker's set; the original computes the offset in `size_t`"
)]
#[cold]
pub(crate) fn pick_sprite(sprite_id: SpriteID, bp: &BlitterParams) {
    let blitter = current_blitter();
    let topleft = blitter.move_to(bp.dst, bp.left, bp.top);
    let bottomright = blitter.move_to(topleft, bp.width - 1, bp.height - 1);

    let clicked = read_field!(SPRITE_PICKER.get(), clicked_pixel);

    if topleft <= clicked && clicked <= bottomright {
        let pixel_size = usize::from(blitter.screen_depth() / 8);
        let offset = (clicked.addr() - topleft.addr()) / pixel_size % bp.pitch as usize;
        if offset < bp.width.cast_unsigned() as usize {
            // SAFETY: The module's contract; the borrow makes no call that leaves Rust.
            unsafe { &mut (*SPRITE_PICKER.get()).sprites }
                .edit(|sprites| flatset_type::insert(sprites, sprite_id));
        }
    }
}

/// Begin to collect the sprites at a clicked place of the screen, if the picker waits for a click.
/// Returns whether it did.
#[expect(
    unsafe_code,
    reason = "field-sized accesses to the module's static, and a borrow of its set"
)]
pub(crate) fn start_sprite_picking(pos: Point) -> bool {
    if read_field!(SPRITE_PICKER.get(), mode) != NewGrfDebugSpritePickerMode::SPM_WAIT_CLICK {
        return false;
    }
    // Mark whole screen dirty, and wait for the next realtime tick, when drawing is finished.
    let clicked_pixel = current_blitter().move_to(screen().dst_ptr, pos.x, pos.y);
    write_field!(SPRITE_PICKER.get(), clicked_pixel, clicked_pixel);
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut (*SPRITE_PICKER.get()).sprites }.clear();
    write_field!(
        SPRITE_PICKER.get(),
        mode,
        NewGrfDebugSpritePickerMode::SPM_REDRAW
    );
    mark_whole_screen_dirty();
    true
}

/// `GetGrfSpecFeature(VehicleType)`: get the `GrfSpecFeature` associated with a `VehicleType`,
/// or `GSF_INVALID`.
#[must_use]
pub fn get_grf_spec_feature(r#type: VehicleType) -> GrfSpecFeature {
    match r#type {
        VehicleType::VEH_TRAIN => GrfSpecFeature::GSF_TRAINS,
        VehicleType::VEH_ROAD => GrfSpecFeature::GSF_ROADVEHICLES,
        VehicleType::VEH_SHIP => GrfSpecFeature::GSF_SHIPS,
        VehicleType::VEH_AIRCRAFT => GrfSpecFeature::GSF_AIRCRAFT,
        _ => GrfSpecFeature::GSF_INVALID,
    }
}

/// `GetGrfSpecFeature(TileIndex)`: get the `GrfSpecFeature` associated with the tile, or
/// `GSF_INVALID`.
#[must_use]
pub fn get_grf_spec_feature_of_tile(tile: TileIndex) -> GrfSpecFeature {
    let world = World::new(shared());
    match world.kind(tile) {
        TileType::MP_RAILWAY => GrfSpecFeature::GSF_RAILTYPES,
        TileType::MP_ROAD => {
            if world.is_level_crossing(tile) {
                GrfSpecFeature::GSF_RAILTYPES
            } else {
                GrfSpecFeature::GSF_ROADTYPES
            }
        }
        TileType::MP_HOUSE => GrfSpecFeature::GSF_HOUSES,
        TileType::MP_INDUSTRY => GrfSpecFeature::GSF_INDUSTRYTILES,
        TileType::MP_OBJECT => GrfSpecFeature::GSF_OBJECTS,

        TileType::MP_STATION => match world.get_station_type(tile) {
            StationType::Rail => GrfSpecFeature::GSF_STATIONS,
            StationType::Airport => GrfSpecFeature::GSF_AIRPORTTILES,
            StationType::Bus | StationType::Truck => GrfSpecFeature::GSF_ROADSTOPS,
            _ => GrfSpecFeature::GSF_INVALID,
        },
        _ => GrfSpecFeature::GSF_INVALID,
    }
}

/// `IsNewGRFInspectable`: can we inspect the data given a certain feature and index.
///
/// The index is normally an in-game location/identifier, such as a `TileIndex` or an `IndustryID`,
/// passed as its base. It goes with #1518.
#[must_use]
pub fn is_newgrf_inspectable(feature: GrfSpecFeature, index: u32) -> bool {
    (openers().is_newgrf_inspectable)(feature.to_underlying(), index) != 0
}

/// `ShowNewGRFInspectWindow`: show the inspect window for a given feature and index, as for
/// [`is_newgrf_inspectable`]. It goes with #1518.
pub fn show_newgrf_inspect_window(feature: GrfSpecFeature, index: u32) {
    (openers().show_newgrf_inspect_window)(feature.to_underlying(), index);
}

/// `DeleteNewGRFInspectWindow`: delete inspect window for a given feature and index. The
/// index is normally an in-game location/identifier, such as a `TileIndex` or an
/// `IndustryID`, passed as its base.
pub(crate) fn delete_newgrf_inspect_window(feature: GrfSpecFeature, index: u32) {
    (crate::window_func::services().delete_newgrf_inspect_window)(feature.to_underlying(), index);
}

/// `InvalidateNewGRFInspectWindow`: invalidate the inspect window for a given feature and
/// index. The index is normally an in-game location/identifier, such as a `TileIndex` or an
/// `IndustryID`, passed as its base.
pub(crate) fn invalidate_newgrf_inspect_window(feature: GrfSpecFeature, index: u32) {
    (crate::window_func::services().invalidate_newgrf_inspect_window)(
        feature.to_underlying(),
        index,
    );
}

/// `ShowSpriteAlignerWindow` (`newgrf_debug.h`): open the window for aligning sprites. It goes with
/// #1518.
pub fn show_sprite_aligner_window() {
    (openers().show_sprite_aligner_window)();
}
