/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs related to towns (`town_gui.cpp`, `town_cmd.h`), as far as they need the core alone: the
//! command callbacks and scenario-editor multi-town generation. The windows stand in `town_gui.rs`
//! of `openttd-gui`.

use crate::command_post::{command, roads, town_founding};
use crate::command_type::Commands;
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::genworld::while_generating;
use crate::road_cmd::{update_nearest_town_for_road_tiles, with_context};
use crate::services::Cost;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::{STR_ERROR_CAN_T_GENERATE_TOWN, STR_ERROR_NO_SPACE_FOR_TOWN};
use crate::tile_type::TileIndex;
use crate::town::founding::{FoundTownContext, generate_towns};
use crate::town::record::TownRef;
use crate::town_type::{TownID, TownLayout};
use crate::viewport::movement::scroll_main_window_to_tile;
use crate::viewport::placing::reset_object_to_place;
use std::ptr;

/// `CcFoundTown`.
pub(crate) fn cc_found_town(_: Commands, result: Cost<'_>, tile: TileIndex) {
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

/// `CcFoundRandomTown`.
pub(crate) fn cc_found_random_town(_: Commands, result: Cost<'_>, _: i64, town_id: TownID) {
    if result.succeeded() {
        scroll_main_window_to_tile(TownRef::get(town_id).xy(), false);
    }
}

/// What `FoundTownWindow::OnQueryTextFinished` runs after parsing the requested town count:
/// generate `number` random towns in the scenario editor under `_generating_world`.
#[expect(
    unsafe_code,
    reason = "calls generate_towns over process-lifetime tables with a null progress frame"
)]
pub fn generate_many_random_towns(layout: TownLayout, number: u32) {
    while_generating(|| {
        update_nearest_town_for_road_tiles(roads(), true);
        let mut result = false;
        with_context(command().cost, |road| {
            let context = FoundTownContext {
                s: town_founding(),
                road,
            };
            // SAFETY: Process-lifetime tables and call-local road context. Without a modal
            // progress window, the progress callbacks return immediately without writing to the
            // frame or throwing.
            unsafe {
                generate_towns(context, ptr::null_mut(), layout, Some(number), &mut result);
            }
        });
        if !result {
            show_error_message(
                &get_encoded_string(STR_ERROR_CAN_T_GENERATE_TOWN, &[]),
                &get_encoded_string(STR_ERROR_NO_SPACE_FOR_TOWN, &[]),
                WarningLevel::WL_INFO,
                0,
                0,
                &EncodedString::default(),
                CompanyID::Invalid,
            );
        }
        update_nearest_town_for_road_tiles(roads(), false);
    });
}
