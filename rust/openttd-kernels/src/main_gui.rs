/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of the main viewport (`main_gui.cpp`), as far as it names no window. The main window is
//! in `openttd-gui`.

use crate::command_type::Commands;
use crate::gfx_type::{Colours, PixelColour, SpriteType};
use crate::palette::set_colour_gradient;
use crate::palette_func::ColourShade;
use crate::services::Cost;
use crate::services_assert::{native_assert, shared};
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::sprite::get_colour_palette;
use crate::spritecache::get_non_sprite;
use crate::tile_type::TileIndex;

/// `CcPlaySound_EXPLOSION`.
pub(crate) fn cc_play_sound_explosion(_: Commands, result: Cost<'_>, tile: TileIndex) {
    if result.succeeded() && settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_12_EXPLOSION.into(), tile);
    }
}

/// The first part of `SetupColoursAndInitialWindow`: initialise the default colours (remaps and the
/// likes).
#[expect(unsafe_code, reason = "reads the bytes of a recolour sprite")]
pub fn setup_colour_gradients() {
    for i in Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying() {
        let i = Colours::from_underlying(i);
        let b = get_non_sprite(get_colour_palette(i), SpriteType::Recolour).wrapping_add(1);
        native_assert!(!b.is_null());
        for j in ColourShade::SHADE_BEGIN.to_underlying()..ColourShade::SHADE_END.to_underlying() {
            // SAFETY: A recolour sprite has a byte for each of 256 colours after its first.
            let p = unsafe { b.add(0xC6 + usize::from(j)).read() };
            set_colour_gradient(i, ColourShade::from_underlying(j), PixelColour { p });
        }
    }
}
