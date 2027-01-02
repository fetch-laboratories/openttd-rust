/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for railroads (`rail_gui.cpp`, `rail_gui.h`): what the core has of it. The windows stand in
//! `rail_gui.rs` of `openttd-gui`.
//!
//! Here are the callbacks of the commands, with the two selections that they read: the rail type of
//! the toolbar and the station of the picker.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store of a member each.

use crate::base_station_base::{self, BaseStation, Station, Waypoint};
use crate::command::PostedCommand;
use crate::command_type::{CommandCost, Commands};
use crate::company_func::local_company;
use crate::direction_type::{Axis, DiagDirection};
use crate::game_state::GameState;
use crate::map_func::World;
use crate::network_command::CommandCallback;
use crate::newgrf_station::{RailStationTiles, StationClassID, StationSpecRef};
use crate::picker_gui::{PickerItem, PickerItems};
use crate::rail_cmd::CmdBuildSingleRail;
use crate::rail_map::RailTileType;
use crate::rail_type::RailType;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::table::strings::STR_NULL;
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::diagdir_reaches_tracks;
use crate::track_type::{Track, TrackBits};
use crate::tunnelbridge_cmd::get_build_tunnel_end_tile;
use crate::viewport::placing::{reset_object_to_place, set_red_error_square};
use crate::waypoint_base::is_road;
use std::cell::Cell;

/// `SignalGUISettings`: settings for which signals are shown by the signal GUI.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalGUISettings(u8);
crate::enum_type::impl_underlying!(SignalGUISettings, u8; to_underlying);
impl SignalGUISettings {
    /// Show path signals only.
    pub const SIGNAL_GUI_PATH: Self = Self(0);
    /// Show all signals, including block and presignals.
    pub const SIGNAL_GUI_ALL: Self = Self(1);
}

/// `SignalCycleSettings`: settings for which signals are cycled through by control-clicking on
/// the signal with the signal tool.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalCycleSettings(u8);
crate::enum_type::impl_underlying!(SignalCycleSettings, u8; to_underlying);
impl SignalCycleSettings {
    /// Cycle through current signal group (block or path) only.
    pub const SIGNAL_CYCLE_GROUP: Self = Self(0);
    /// Cycle through all signals visible to the player.
    pub const SIGNAL_CYCLE_ALL: Self = Self(1);
}

/// `StationPickerSelection`.
#[derive(Debug)]
pub struct StationPickerSelection {
    /// `sel_class`: selected station class.
    pub class: Cell<StationClassID>,
    /// `sel_type`: selected station type within the class.
    pub r#type: Cell<u16>,
    /// `axis`: selected orientation of the station.
    pub axis: Cell<Axis>,
}

/// The statics of the original's file that the callbacks read.
struct Selections {
    /// `_cur_railtype`.
    cur_railtype: Cell<RailType>,
    /// `_station_gui`.
    station_gui: StationPickerSelection,
}

static SELECTIONS: GameState<Selections> = GameState::new(Selections {
    cur_railtype: Cell::new(RailType::RAILTYPE_RAIL),
    station_gui: StationPickerSelection {
        class: Cell::new(StationClassID::STAT_CLASS_DFLT),
        r#type: Cell::new(0),
        axis: Cell::new(Axis::AXIS_X),
    },
});

/// The statics, whose members are loaded and stored one by one.
#[expect(unsafe_code, reason = "names the module's static")]
fn selections() -> &'static Selections {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*SELECTIONS.get() }
}

/// `_cur_railtype`: rail type of the current build-rail toolbar.
#[must_use]
pub fn cur_railtype() -> RailType {
    selections().cur_railtype.get()
}

/// Store `_cur_railtype`.
pub fn set_cur_railtype(railtype: RailType) {
    selections().cur_railtype.set(railtype);
}

/// `_station_gui`: settings of the station picker.
#[must_use]
pub fn station_gui() -> &'static StationPickerSelection {
    &selections().station_gui
}

/// The sound of a rail that was built, if the player wants to hear it.
fn play_construction_sound(tile: TileIndex) {
    if settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_20_CONSTRUCTION_RAIL.into(), tile);
    }
}

/// `CcPlaySound_CONSTRUCTION_RAIL`.
pub(crate) fn cc_play_sound_construction_rail(_: Commands, result: &CommandCost, tile: TileIndex) {
    if result.succeeded() {
        play_construction_sound(tile);
    }
}

/// `PlaceExtraDepotRail`: try to add an additional rail-track at the entrance of a depot.
///
/// `tile` is the tile to use for adding the rail-track, `dir` the direction to check for already
/// present tracks, and `track` the track to add. See [`cc_rail_depot`].
fn place_extra_depot_rail(world: &World<'_>, tile: TileIndex, dir: DiagDirection, track: Track) {
    let gui = &settings_client().gui;
    if world.get_rail_tile_type(tile) == RailTileType::Depot {
        return;
    }
    if world.get_rail_tile_type(tile) == RailTileType::Signals && !gui.auto_remove_signals.get() {
        return;
    }
    if world.get_track_bits(tile) & diagdir_reaches_tracks(dir) == TrackBits::TRACK_BIT_NONE {
        return;
    }

    CmdBuildSingleRail {
        tile,
        railtype: cur_railtype(),
        track,
        auto_remove_signals: gui.auto_remove_signals.get(),
    }
    .post(STR_NULL, CommandCallback::NONE);
}

/// `_place_depot_extra_track`: additional pieces of track to add at the entrance of a depot.
const PLACE_DEPOT_EXTRA_TRACK: [Track; 12] = [
    // First additional track for directions 0..3
    Track::TRACK_LEFT,
    Track::TRACK_UPPER,
    Track::TRACK_UPPER,
    Track::TRACK_RIGHT,
    // Second additional track
    Track::TRACK_X,
    Track::TRACK_Y,
    Track::TRACK_X,
    Track::TRACK_Y,
    // Third additional track
    Track::TRACK_LOWER,
    Track::TRACK_LEFT,
    Track::TRACK_RIGHT,
    Track::TRACK_LOWER,
];

/// `_place_depot_extra_dir`: direction to check for existing track pieces.
const PLACE_DEPOT_EXTRA_DIR: [DiagDirection; 12] = [
    DiagDirection::DIAGDIR_SE,
    DiagDirection::DIAGDIR_SW,
    DiagDirection::DIAGDIR_SE,
    DiagDirection::DIAGDIR_SW,
    DiagDirection::DIAGDIR_SW,
    DiagDirection::DIAGDIR_NW,
    DiagDirection::DIAGDIR_NE,
    DiagDirection::DIAGDIR_SE,
    DiagDirection::DIAGDIR_NW,
    DiagDirection::DIAGDIR_NE,
    DiagDirection::DIAGDIR_NW,
    DiagDirection::DIAGDIR_NE,
];

/// `CcRailDepot`.
pub(crate) fn cc_rail_depot(
    _: Commands,
    result: &CommandCost,
    tile: TileIndex,
    _: RailType,
    dir: DiagDirection,
) {
    if result.failed() {
        return;
    }

    play_construction_sound(tile);
    if !settings_client().gui.persistent_buildingtools.get() {
        reset_object_to_place();
    }

    let world = World::new(shared());
    let offset = world.dimensions.tile_offs_by_diag_dir(dir);
    let tile = tile + offset;

    if world.is_tile_type(tile, TileType::MP_RAILWAY) {
        let place = |turn: usize| {
            let at = usize::from(dir.to_underlying()) + turn;
            place_extra_depot_rail(
                &world,
                tile,
                PLACE_DEPOT_EXTRA_DIR[at],
                PLACE_DEPOT_EXTRA_TRACK[at],
            );
        };
        place(0);

        /* Don't place the rail straight out of the depot of there is another depot across from it. */
        let double_depot_tile = tile + offset;
        let is_double_depot =
            world.is_valid_tile(double_depot_tile) && world.is_rail_depot_tile(double_depot_tile);
        if !is_double_depot {
            place(4);
        }

        place(8);
    }
}

/// `CcStation`.
pub(crate) fn cc_station(_: Commands, result: &CommandCost, tile: TileIndex) {
    if result.failed() {
        return;
    }

    play_construction_sound(tile);
    /* Only close the station builder window if the default station and non persistent building is chosen. */
    let selection = station_gui();
    if selection.class.get() == StationClassID::STAT_CLASS_DFLT
        && selection.r#type.get() == 0
        && !settings_client().gui.persistent_buildingtools.get()
    {
        reset_object_to_place();
    }
}

/// `CcBuildRailTunnel`: command callback for building a tunnel.
pub(crate) fn cc_build_rail_tunnel(_: Commands, result: &CommandCost, tile: TileIndex) {
    if result.succeeded() {
        play_construction_sound(tile);
        if !settings_client().gui.persistent_buildingtools.get() {
            reset_object_to_place();
        }
    } else {
        set_red_error_square(get_build_tunnel_end_tile());
    }
}

/// `StationUsesDefaultType`: test if a station/waypoint uses the default graphics. Returns true if
/// at least one of its rail station tiles uses the default graphics.
fn station_uses_default_type(world: &World<'_>, bst: *mut BaseStation) -> bool {
    let tiles = RailStationTiles::of(world, bst);
    base_station_base::train_station(bst)
        .tiles(world.dimensions)
        .any(|t| {
            tiles.tile_belongs_to_rail_station(t)
                && world.has_station_rail(t)
                && world.get_custom_station_spec_index(t) == 0
        })
}

/// The items of `stations`, whose tiles without a spec are of the type `default`.
fn used_items(
    stations: impl Iterator<Item = *mut BaseStation>,
    default: StationClassID,
) -> PickerItems {
    let world = World::new(shared());
    let mut items = PickerItems::new();
    let mut default_added = false;
    for st in stations {
        if base_station_base::owner(st) != local_company(shared()) {
            continue;
        }
        if !default_added && station_uses_default_type(&world, st) {
            items.insert(PickerItem {
                grfid: 0,
                local_id: 0,
                class_index: default.to_underlying().into(),
                index: 0,
            });
            default_added = true;
        }
        let speclist = base_station_base::speclist(st);
        for slot in 0..speclist.size() {
            let sm = speclist.get(slot);
            let Some(spec) = StationSpecRef::from_ptr(sm.spec) else {
                continue;
            };
            items.insert(PickerItem {
                grfid: sm.grfid,
                local_id: sm.localidx,
                class_index: spec.class_index().to_underlying().into(),
                index: spec.index().into(),
            });
        }
    }
    items
}

/// `StationPickerCallbacks::FillUsedItems`, of an empty set: the types of the rail stations of the
/// local company.
#[must_use]
pub fn used_station_items() -> PickerItems {
    used_items(Station::iterate(shared()), StationClassID::STAT_CLASS_DFLT)
}

/// `WaypointPickerCallbacks::FillUsedItems`, of an empty set: the types of the rail waypoints of the
/// local company.
#[must_use]
pub fn used_waypoint_items() -> PickerItems {
    let rail = Waypoint::iterate(shared()).filter(|&wp| !is_road(wp));
    used_items(rail, StationClassID::STAT_CLASS_WAYP)
}
