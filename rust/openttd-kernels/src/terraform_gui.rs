/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI stuff related to terraforming (`terraform_gui.cpp`), as far as it needs the core alone: the
//! callback of the commands, the areas of rocks and desert of the scenario editor, and the reset of
//! its landscape. The windows stand in `terraform_gui.rs` of `openttd-gui`.

use crate::base_station_base::{self, BaseStation};
use crate::clear_map::ClearGround;
use crate::command::PostedCommand;
use crate::command_type::{Commands, DoCommandFlag, DoCommandFlags};
use crate::company::{CompanyRef, change_ownership_of_company_items};
use crate::company_type::Owner;
use crate::gfx_func::screen::{ctrl_pressed, mark_whole_screen_dirty};
use crate::landscape_cmd::CmdLandscapeClear;
use crate::map_func::World;
use crate::network_command::CommandCallback;
use crate::openttd::GameMode;
use crate::services::Cost;
use crate::services_assert::shared;
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::strings_type::StringID;
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::tilearea::TileArea;
use crate::tree_map::{TreeGround, get_tree_ground};
use crate::viewport::mark_tile_dirty_by_tile;
use crate::viewport::placing::set_red_error_square;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;
use crate::{genworld, tile_owner};

/// The sound of land that changed, if the player wants to hear it.
pub fn play_terraform_sound(tile: TileIndex) {
    if settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_1F_CONSTRUCTION_OTHER.into(), tile);
    }
}

/// `CcTerraform`.
pub(crate) fn cc_terraform(_: Commands, result: Cost<'_>, _: i64, tile: TileIndex) {
    if result.succeeded() {
        play_terraform_sound(tile);
    } else {
        set_red_error_square(tile);
    }
}

/// Run `body` while `_generating_world` is true.
fn while_generating<T>(body: impl FnOnce() -> T) -> T {
    let old_generating_world = genworld::generating();
    genworld::set_generating(true);
    let result = body();
    genworld::set_generating(old_generating_world);
    result
}

/// `GenerateDesertArea`: scenario editor command that generates desert areas.
pub fn generate_desert_area(end: TileIndex, start: TileIndex) {
    if game_mode() != GameMode::GM_EDITOR {
        return;
    }

    while_generating(|| {
        let world = World::new(shared());
        let map = world.dimensions;
        let ta = TileArea::from_corners(map, world.map_size(), start, end);
        for tile in ta.tiles(map) {
            let zone = if ctrl_pressed() {
                TropicZone::TROPICZONE_NORMAL
            } else {
                TropicZone::TROPICZONE_DESERT
            };
            world.set_tropic_zone(tile, zone);
            CmdLandscapeClear { tile }.post(StringID::from_base(0), CommandCallback::NONE);
            mark_tile_dirty_by_tile(shared(), tile);
        }
    });
    invalidate_window_classes_data(WindowClass::WC_TOWN_VIEW, 0, false);
}

/// `GenerateRockyArea`: scenario editor command that generates rocky areas.
pub fn generate_rocky_area(end: TileIndex, start: TileIndex) {
    if game_mode() != GameMode::GM_EDITOR {
        return;
    }

    let mut success = false;
    let world = World::new(shared());
    let map = world.dimensions;
    let ta = TileArea::from_corners(map, world.map_size(), start, end);

    for tile in ta.tiles(map) {
        match world.kind(tile) {
            TileType::MP_TREES => {
                if world.asserted(move |m| get_tree_ground(m, tile))
                    == TreeGround::TREE_GROUND_SHORE
                {
                    continue;
                }
            }
            TileType::MP_CLEAR => {}
            _ => continue,
        }
        world.make_clear(tile, ClearGround::CLEAR_ROCKS, 3);
        mark_tile_dirty_by_tile(shared(), tile);
        success = true;
    }

    if success {
        play_terraform_sound(end);
    }
}

/// The confirmed half of `ResetLandscapeConfirmationCallback`: remove all property of companies.
#[expect(
    unsafe_code,
    reason = "the process-lifetime table that the session's names"
)]
pub fn reset_landscape() {
    // Set generating_world to true to get instant-green grass after removing company property.
    while_generating(|| {
        // Delete all companies
        let companies = crate::command_post::company();
        for c in CompanyRef::iterate(companies) {
            tile_owner::with_context(crate::command_post::command().cost, |ownership| {
                let invalid = Owner::INVALID_OWNER;
                change_ownership_of_company_items(companies, ownership, c.index(), invalid);
            });
            (companies.delete_company)(c.company());
        }
    });

    // Delete all station signs
    let session = (crate::command_post::services().session)();
    // SAFETY: The session's table names the process-lifetime table of the stations.
    let stations = unsafe { &*session.station };
    for st in BaseStation::iterate(shared()) {
        // There can be buoys, remove them
        let tile = base_station_base::xy(st);
        if World::new(shared()).is_buoy_tile(tile) {
            let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
            let flags = execute.set(DoCommandFlag::Bankrupt);
            CmdLandscapeClear { tile }.run(flags, |_, ()| ());
        }
        if !base_station_base::is_in_use(st) {
            (stations.delete_station)(st);
        }
    }

    // Now that all vehicles are gone, we can reset the engine pool. Maybe it reduces some NewGRF
    // changing-mess
    crate::engine_loading::reset_to_current_newgrf_config(session.engines());

    mark_whole_screen_dirty();
}
