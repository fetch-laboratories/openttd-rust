/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for building roads (`road_gui.cpp`, `road_gui.h`): what the core has of it. The windows stand
//! in `road_gui.rs` of `openttd-gui`.
//!
//! Here are the callbacks of the commands, with the road type of the toolbar, which they read.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store.

use crate::base_station_base::{self, BaseStation, Station, Waypoint};
use crate::command::PostedCommand;
use crate::command_type::Commands;
use crate::company_func::local_company;
use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::game_state::GameState;
use crate::map_func::World;
use crate::network_command::CommandCallback;
use crate::newgrf_roadstop::{
    RoadStopClass, RoadStopClassID, RoadStopSpecFlag, RoadStopSpecRef, is_for_stop_type,
};
use crate::picker_gui::{PickerItem, PickerItems};
use crate::road::availability::get_road_tram_type;
use crate::road_cmd::CmdBuildRoad;
use crate::road_func::diag_dir_to_road_bits;
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadType};
use crate::services::Cost;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::station_type::{RoadStopType, StationFacility};
use crate::table::strings::STR_NULL;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town_type::TownID;
use crate::tunnelbridge_cmd::get_build_tunnel_end_tile;
use crate::viewport::placing::{reset_object_to_place, set_red_error_square};
use crate::waypoint_base::is_road;
use std::cell::Cell;

/// `_cur_roadtype`.
static CUR_ROADTYPE: GameState<Cell<RoadType>> = GameState::new(Cell::new(RoadType::ROADTYPE_ROAD));

/// `_cur_roadtype`, which is loaded and stored as a whole.
#[expect(unsafe_code, reason = "names the module's static")]
fn selected_roadtype() -> &'static Cell<RoadType> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*CUR_ROADTYPE.get() }
}

/// `_cur_roadtype`: road type of the current road toolbar.
#[must_use]
pub fn cur_roadtype() -> RoadType {
    selected_roadtype().get()
}

/// Store `_cur_roadtype`.
pub fn set_cur_roadtype(roadtype: RoadType) {
    selected_roadtype().set(roadtype);
}

/// The sound of something that was built, if the player wants to hear it.
fn play_construction_sound(tile: TileIndex) {
    if settings_client().sound.confirm.get() {
        snd_play_tile_fx(shared(), SoundFx::SND_1F_CONSTRUCTION_OTHER.into(), tile);
    }
}

/// End the tool, unless the player wants to keep it.
fn end_tool() {
    if !settings_client().gui.persistent_buildingtools.get() {
        reset_object_to_place();
    }
}

/// `CcPlaySound_CONSTRUCTION_OTHER`.
pub(crate) fn cc_play_sound_construction_other(_: Commands, result: Cost<'_>, tile: TileIndex) {
    if result.succeeded() {
        play_construction_sound(tile);
    }
}

/// `CcBuildRoadTunnel`: callback executed after a build road tunnel command has been called.
///
/// `result` is whether the build succeeded, and `start_tile` the starting tile of the tunnel.
pub(crate) fn cc_build_road_tunnel(_: Commands, result: Cost<'_>, start_tile: TileIndex) {
    if result.succeeded() {
        play_construction_sound(start_tile);
        end_tool();

        let world = World::new(shared());
        let entrance = |tile| reverse_diag_dir(world.get_tunnel_bridge_direction(tile));
        connect_road_to_structure(&world, start_tile, entrance(start_tile));

        let end_tile = world.get_other_tunnel_bridge_end(start_tile);
        connect_road_to_structure(&world, end_tile, entrance(end_tile));
    } else {
        set_red_error_square(get_build_tunnel_end_tile());
    }
}

/// `ConnectRoadToStructure`: if required, connects a new structure to an existing road or tram by
/// building the missing roadbit.
///
/// `tile` is the tile containing the structure to connect, and `direction` the direction to check.
/// `world` is the caller's view of the map.
fn connect_road_to_structure(world: &World<'_>, tile: TileIndex, direction: DiagDirection) {
    let tile = tile + world.dimensions.tile_offs_by_diag_dir(direction);
    /* if there is a roadpiece just outside of the station entrance, build a connecting route */
    if world.is_normal_road_tile(tile) {
        let rt = cur_roadtype();
        if world.get_road_bits(tile, get_road_tram_type(rt)) != RoadBits::ROAD_NONE {
            CmdBuildRoad {
                tile,
                pieces: diag_dir_to_road_bits(reverse_diag_dir(direction)),
                rt,
                toggle_drd: DisallowedRoadDirections::DRD_NONE,
                town_id: TownID::Invalid,
            }
            .post(STR_NULL, CommandCallback::NONE);
        }
    }
}

/// `ConnectRoadToStructure`, for the callback of the bridge window, which is C++ (#1514).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_connect_road_to_structure(tile: u32, direction: DiagDirection) {
    let tile = TileIndex::from_base(tile);
    connect_road_to_structure(&World::new(shared()), tile, direction);
}

/// `CcRoadDepot`.
pub(crate) fn cc_road_depot(
    _: Commands,
    result: Cost<'_>,
    tile: TileIndex,
    _: RoadType,
    dir: DiagDirection,
) {
    if result.failed() {
        return;
    }

    play_construction_sound(tile);
    end_tool();
    connect_road_to_structure(&World::new(shared()), tile, dir);
}

/// The arguments of `CmdBuildRoadStop` that `CcRoadStop` reads.
pub(crate) struct BuiltRoadStop {
    /// Start tile, width and length of the road stop.
    pub(crate) area: TileArea,
    /// False for normal stops, true for drive-through.
    pub(crate) is_drive_through: bool,
    /// Entrance direction for normal stops. Converted to the axis for drive-through stops.
    pub(crate) dir: DiagDirection,
    /// Road stop spec class.
    pub(crate) spec_class: RoadStopClassID,
    /// Road stop spec index.
    pub(crate) spec_index: u16,
}

/// `CcRoadStop`: command callback for building road stops. `result` is the result of the build road
/// stop command.
pub(crate) fn cc_road_stop(result: Cost<'_>, stop: &BuiltRoadStop) {
    if result.failed() {
        return;
    }

    play_construction_sound(stop.area.tile);
    end_tool();

    // An index past the specs of the class gives none, which connects.
    let known_class = u32::from(stop.spec_class.to_underlying()) < RoadStopClass::get_class_count();
    let roadstopspec = known_class
        .then(|| RoadStopSpecRef::in_class(stop.spec_class, stop.spec_index.into()))
        .flatten();
    let connect_to_road =
        !roadstopspec.is_some_and(|spec| spec.flags().test(RoadStopSpecFlag::NoAutoRoadConnection));

    if connect_to_road {
        let world = World::new(shared());
        for cur_tile in stop.area.tiles(world.dimensions) {
            connect_road_to_structure(&world, cur_tile, stop.dir);
            /* For a drive-through road stop build connecting road for other entrance. */
            if stop.is_drive_through {
                connect_road_to_structure(&world, cur_tile, reverse_diag_dir(stop.dir));
            }
        }
    }
}

/// The items of `stations` whose specs `accepts` takes, and the type of the original in the class
/// `default` if there is any station.
fn used_items(
    stations: impl Iterator<Item = *mut BaseStation>,
    default: RoadStopClassID,
    accepts: impl Fn(RoadStopSpecRef) -> bool,
) -> PickerItems {
    let mut items = PickerItems::new();
    for st in stations.filter(|&st| base_station_base::owner(st) == local_company(shared())) {
        // We would need to scan the map to find out if default is used.
        items.insert(PickerItem {
            grfid: 0,
            local_id: 0,
            class_index: default.to_underlying().into(),
            index: 0,
        });
        let speclist = base_station_base::roadstop_speclist(st);
        for slot in 0..speclist.size() {
            let sm = speclist.get(slot);
            let Some(spec) = RoadStopSpecRef::from_ptr(sm.spec).filter(|&spec| accepts(spec))
            else {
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

/// `RoadStopPickerCallbacks::FillUsedItems`, of an empty set: the types of the bus or lorry stations
/// of the local company.
#[must_use]
pub fn used_road_stop_items(rs: RoadStopType) -> PickerItems {
    let facility = if rs == RoadStopType::Bus {
        StationFacility::BusStop
    } else {
        StationFacility::TruckStop
    };
    let stations =
        Station::iterate(shared()).filter(|&st| base_station_base::facilities(st).test(facility));
    used_items(stations, RoadStopClassID::ROADSTOP_CLASS_DFLT, |spec| {
        is_for_stop_type(spec.stop_type(), rs)
    })
}

/// `RoadWaypointPickerCallbacks::FillUsedItems`, of an empty set: the types of the road waypoints of
/// the local company.
#[must_use]
pub fn used_road_waypoint_items() -> PickerItems {
    let road = Waypoint::iterate(shared()).filter(|&wp| is_road(wp));
    used_items(road, RoadStopClassID::ROADSTOP_CLASS_WAYP, |_| true)
}
