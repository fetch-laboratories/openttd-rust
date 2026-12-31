/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for airports (`airport_gui.cpp`, `airport_cmd.h`): the callback of the command, which is
//! what the core has of it. The windows stand in `airport_gui.rs` of `openttd-gui`.

use crate::command_type::Commands;
use crate::services::Cost;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::tile_type::TileIndex;
use crate::viewport::placing::reset_object_to_place;

/// `CcBuildAirport`.
pub(crate) fn cc_build_airport(_: Commands, result: Cost<'_>, tile: TileIndex) {
    if result.failed() {
        return;
    }

    if settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_1F_CONSTRUCTION_OTHER.into(), tile);
    }
    if !settings_client().gui.persistent_buildingtools.get() {
        reset_object_to_place();
    }
}
