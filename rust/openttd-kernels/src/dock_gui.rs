/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI to create amazing water objects (`dock_gui.cpp`, `dock_cmd.h`): the callbacks of the
//! commands, which are what the core has of it. The windows stand in `dock_gui.rs` of `openttd-gui`.

use crate::command_type::Commands;
use crate::services::Cost;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::tile_type::TileIndex;
use crate::viewport::placing::reset_object_to_place;

/// The sound of something that was built on water, if the player wants to hear it.
fn play_construction_sound(tile: TileIndex) {
    if settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_02_CONSTRUCTION_WATER.into(), tile);
    }
}

/// `CcBuildDocks`.
pub(crate) fn cc_build_docks(_: Commands, result: Cost<'_>, tile: TileIndex) {
    if result.failed() {
        return;
    }

    play_construction_sound(tile);
    if !settings_client().gui.persistent_buildingtools.get() {
        reset_object_to_place();
    }
}

/// `CcPlaySound_CONSTRUCTION_WATER`.
pub(crate) fn cc_play_sound_construction_water(_: Commands, result: Cost<'_>, tile: TileIndex) {
    if result.succeeded() {
        play_construction_sound(tile);
    }
}
