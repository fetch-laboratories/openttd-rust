/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build rails (`script_rail.cpp`): the rail tile queries, rail type
//! availability, signals, build costs and the preconditions of the command wrappers. The
//! module contract is `script_tile.rs`'s.
//!
//! The native command wrappers keep `EnforceCompanyModeValid` and their
//! `ScriptObject::Command<...>::Do` call, which may throw `Script_Suspend`, so it never runs on
//! a Rust frame: each precondition entry returns what the command needs, or the type's invalid
//! value when a precondition fails, which the original's command arguments never hold.

use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::Price;
use crate::map_func::World;
use crate::rail_type::RailType as GameRailType;
use crate::script_error::{enforce_deity_or_company_mode_valid, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_map;
use crate::script_tile::{self, TransportType};
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::{Track, TrackBits, Trackdir};

/// `ScriptRail::RailType`: types of rail known to the game, over the enum's signed `int` (it
/// holds `RAILTYPE_INVALID = -1`); the C++ facade passes its bits as `uint32_t`. The field is
/// crate-visible only, so that the ABI generator, which resolves wrappers by name, keeps the
/// game's `RailType` for that name.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailType(pub(crate) i32);
crate::enum_type::impl_underlying!(RailType, i32);
impl RailType {
    /// Invalid `RailType`.
    pub const RAILTYPE_INVALID: Self = Self(-1);
}

/// `ScriptRail::RailTrack`: a bitmap with all possible rail tracks on a tile. These values
/// represent part of the in-game `TrackBits` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailTrack(pub(crate) u32);
crate::enum_type::impl_underlying!(RailTrack, u32);
impl RailTrack {
    /// Track along the x-axis (north-east to south-west).
    pub const RAILTRACK_NE_SW: Self = Self(TrackBits::TRACK_BIT_X.to_underlying() as u32);
    /// Track along the y-axis (north-west to south-east).
    pub const RAILTRACK_NW_SE: Self = Self(TrackBits::TRACK_BIT_Y.to_underlying() as u32);
    /// Track in the upper corner of the tile (north).
    pub const RAILTRACK_NW_NE: Self = Self(TrackBits::TRACK_BIT_UPPER.to_underlying() as u32);
    /// Track in the lower corner of the tile (south).
    pub const RAILTRACK_SW_SE: Self = Self(TrackBits::TRACK_BIT_LOWER.to_underlying() as u32);
    /// Track in the left corner of the tile (west).
    pub const RAILTRACK_NW_SW: Self = Self(TrackBits::TRACK_BIT_LEFT.to_underlying() as u32);
    /// Track in the right corner of the tile (east).
    pub const RAILTRACK_NE_SE: Self = Self(TrackBits::TRACK_BIT_RIGHT.to_underlying() as u32);
    /// Flag for an invalid track.
    pub const RAILTRACK_INVALID: Self = Self(0xFF);
}

/// `ScriptRail::SignalType`: types of signal known to the game. These values represent part
/// of the in-game `SignalType` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalType(pub(crate) u32);
crate::enum_type::impl_underlying!(SignalType, u32);
impl SignalType {
    /// Block signal.
    pub const SIGNALTYPE_NORMAL: Self =
        Self(crate::signal_type::SignalType::SIGTYPE_BLOCK.to_underlying() as u32);
    /// Normal PBS signal.
    pub const SIGNALTYPE_PBS: Self =
        Self(crate::signal_type::SignalType::SIGTYPE_PBS.to_underlying() as u32);
    /// No-entry PBS signal.
    pub const SIGNALTYPE_PBS_ONEWAY: Self =
        Self(crate::signal_type::SignalType::SIGTYPE_PBS_ONEWAY.to_underlying() as u32);
    /// Combo signal.
    pub const SIGNALTYPE_COMBO: Self =
        Self(crate::signal_type::SignalType::SIGTYPE_COMBO.to_underlying() as u32);
    /// Bit mask for twoway signal.
    pub const SIGNALTYPE_TWOWAY: Self = Self(8);
    /// Normal twoway signal.
    pub const SIGNALTYPE_NORMAL_TWOWAY: Self =
        Self(Self::SIGNALTYPE_NORMAL.0 | Self::SIGNALTYPE_TWOWAY.0);
    /// Combo twoway signal.
    pub const SIGNALTYPE_COMBO_TWOWAY: Self =
        Self(Self::SIGNALTYPE_COMBO.0 | Self::SIGNALTYPE_TWOWAY.0);
    /// No signal.
    pub const SIGNALTYPE_NONE: Self = Self(0xFF);
}

/// `ScriptRail::BuildType`: types of rail-related objects in the game.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildType(pub(crate) u32);
crate::enum_type::impl_underlying!(BuildType, u32);
impl BuildType {
    /// Build a track.
    pub const BT_TRACK: Self = Self(0);
    /// Build a signal.
    pub const BT_SIGNAL: Self = Self(1);
    /// Build a depot.
    pub const BT_DEPOT: Self = Self(2);
    /// Build a station.
    pub const BT_STATION: Self = Self(3);
    /// Build a rail waypoint.
    pub const BT_WAYPOINT: Self = Self(4);
}

/// `ScriptRail::IsRailTile`: checks whether the given tile is actually a tile with rail that
/// can be used to traverse a tile. This excludes rail depots but includes stations and
/// waypoints.
pub(crate) fn is_rail_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    (w.is_tile_type(tile, TileType::MP_RAILWAY) && !w.is_rail_depot(tile))
        || (w.has_station_tile_rail(tile) && !w.is_station_tile_blocked(tile))
        || w.is_level_crossing_tile(tile)
}

/// `ScriptRail::IsLevelCrossingTile`: checks whether there is a road / rail crossing on a
/// tile.
pub(crate) fn is_level_crossing_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_level_crossing_tile(tile)
}

/// `ScriptRail::IsRailDepotTile`: checks whether the given tile is actually a tile with a rail
/// depot.
pub(crate) fn is_rail_depot_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_rail_depot_tile(tile)
}

/// `ScriptRail::IsRailStationTile`: checks whether the given tile is actually a tile with a
/// rail station.
pub(crate) fn is_rail_station_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_rail_station_tile(tile)
}

/// `ScriptRail::IsRailWaypointTile`: checks whether the given tile is actually a tile with a
/// rail waypoint.
pub(crate) fn is_rail_waypoint_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_rail_waypoint_tile(tile)
}

/// `ScriptRail::IsRailTypeAvailable`: check if a given `RailType` is available.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::IsRailTypeAvailable's (::RailType)rail_type"
)]
pub(crate) fn is_rail_type_available(
    shared: &crate::services::Services,
    rail_type: RailType,
) -> bool {
    if !enforce_deity_or_company_mode_valid(shared) {
        return false;
    }
    if GameRailType::from_underlying(rail_type.0 as u8) >= GameRailType::RAILTYPE_END {
        return false;
    }

    crate::script_companymode::is_deity()
        || crate::rail::has_rail_type_avail(
            crate::type_availability::services(shared),
            script_host::get_company(),
            GameRailType::from_underlying(rail_type.0 as u8),
        )
}

/// `ScriptRail::GetCurrentRailType`: get the current `RailType`.
pub(crate) fn get_current_rail_type() -> RailType {
    RailType(i32::from(script_host::get_rail_type().to_underlying()))
}

/// `ScriptRail::SetCurrentRailType`: set the `RailType` for all further `Build*Rail` calls.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::SetCurrentRailType's (::RailType)rail_type"
)]
pub(crate) fn set_current_rail_type(shared: &crate::services::Services, rail_type: RailType) {
    if !is_rail_type_available(shared, rail_type) {
        return;
    }

    script_host::set_rail_type(GameRailType::from_underlying(rail_type.0 as u8));
}

/// `ScriptRail::TrainCanRunOnRail`: check if a train build for a rail type can run on another
/// rail type.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::TrainCanRunOnRail's (::RailType) casts"
)]
pub(crate) fn train_can_run_on_rail(
    shared: &crate::services::Services,
    engine_rail_type: RailType,
    track_rail_type: RailType,
) -> bool {
    if !is_rail_type_available(shared, engine_rail_type) {
        return false;
    }
    if !is_rail_type_available(shared, track_rail_type) {
        return false;
    }

    crate::rail::is_compatible_rail(
        shared,
        GameRailType::from_underlying(engine_rail_type.0 as u8),
        GameRailType::from_underlying(track_rail_type.0 as u8),
    )
}

/// `ScriptRail::TrainHasPowerOnRail`: check if a train build for a rail type has power on
/// another rail type.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::TrainHasPowerOnRail's (::RailType) casts"
)]
pub(crate) fn train_has_power_on_rail(
    shared: &crate::services::Services,
    engine_rail_type: RailType,
    track_rail_type: RailType,
) -> bool {
    if !is_rail_type_available(shared, engine_rail_type) {
        return false;
    }
    if !is_rail_type_available(shared, track_rail_type) {
        return false;
    }

    crate::rail::has_power_on_rail(
        shared,
        GameRailType::from_underlying(engine_rail_type.0 as u8),
        GameRailType::from_underlying(track_rail_type.0 as u8),
    )
}

/// `ScriptRail::GetRailType`: get the `RailType` that is used on a tile.
pub(crate) fn get_rail_type(w: &World<'_>, tile: TileIndex) -> RailType {
    if !script_tile::has_transport_type(w, tile, TransportType::TRANSPORT_RAIL) {
        return RailType::RAILTYPE_INVALID;
    }

    RailType(i32::from(w.get_rail_type(tile).to_underlying()))
}

/// `ScriptRail::ConvertRailType`'s preconditions after the native company-mode check.
pub(crate) fn convert_rail_type(
    w: &World<'_>,
    start_tile: TileIndex,
    end_tile: TileIndex,
    convert_to: RailType,
) -> bool {
    if !enforce_precondition(w.is_valid_tile(start_tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end_tile)) {
        return false;
    }
    enforce_precondition(is_rail_type_available(w.shared, convert_to))
}

/// `ScriptRail::GetRailDepotFrontTile`: gets the tile in front of a rail depot.
pub(crate) fn get_rail_depot_front_tile(w: &World<'_>, depot: TileIndex) -> TileIndex {
    if !is_rail_depot_tile(w, depot) {
        return TileIndex::INVALID;
    }

    depot
        + w.dimensions.tile_offs_by_diag_dir(
            w.get_rail_depot_direction(depot),
            crate::map_func::native_check,
        )
}

/// `ScriptRail::GetRailStationDirection`: gets the direction of a rail station tile.
pub(crate) fn get_rail_station_direction(w: &World<'_>, tile: TileIndex) -> RailTrack {
    if !is_rail_station_tile(w, tile) {
        return RailTrack::RAILTRACK_INVALID;
    }

    RailTrack(u32::from(
        w.get_rail_station_track_bits(tile).to_underlying(),
    ))
}

/// `ScriptRail::BuildRailDepot`'s preconditions after the native company-mode check: the
/// entrance direction the command takes, or `INVALID_DIAGDIR` when a precondition fails.
pub(crate) fn build_rail_depot(w: &World<'_>, tile: TileIndex, front: TileIndex) -> DiagDirection {
    let m = w.dimensions;
    if !enforce_precondition(tile != front) {
        return DiagDirection::INVALID_DIAGDIR;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return DiagDirection::INVALID_DIAGDIR;
    }
    if !enforce_precondition(w.is_valid_tile(front)) {
        return DiagDirection::INVALID_DIAGDIR;
    }
    if !enforce_precondition(m.tile_x(tile) == m.tile_x(front) || m.tile_y(tile) == m.tile_y(front))
    {
        return DiagDirection::INVALID_DIAGDIR;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return DiagDirection::INVALID_DIAGDIR;
    }

    match m.tile_x(tile).cmp(&m.tile_x(front)) {
        std::cmp::Ordering::Equal => {
            if m.tile_y(tile) < m.tile_y(front) {
                DiagDirection::DIAGDIR_SE
            } else {
                DiagDirection::DIAGDIR_NW
            }
        }
        std::cmp::Ordering::Less => DiagDirection::DIAGDIR_SW,
        std::cmp::Ordering::Greater => DiagDirection::DIAGDIR_NE,
    }
}

/// `ScriptRail::BuildRailStation`'s preconditions after the native company-mode check and
/// before its `station_id` check.
pub(crate) fn build_rail_station(
    w: &World<'_>,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
) -> bool {
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(
        direction == RailTrack::RAILTRACK_NW_SE || direction == RailTrack::RAILTRACK_NE_SW,
    ) {
        return false;
    }
    if !enforce_precondition(num_platforms > 0 && num_platforms <= 0xFF) {
        return false;
    }
    if !enforce_precondition(platform_length > 0 && platform_length <= 0xFF) {
        return false;
    }
    enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type()))
}

/// `ScriptRail::BuildNewGRFRailStation`'s preconditions after the native company-mode check
/// and before its `station_id` check.
pub(crate) fn build_new_grf_rail_station(
    w: &World<'_>,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
) -> bool {
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(
        direction == RailTrack::RAILTRACK_NW_SE || direction == RailTrack::RAILTRACK_NE_SW,
    ) {
        return false;
    }
    if !enforce_precondition(num_platforms > 0 && num_platforms <= 0xFF) {
        return false;
    }
    if !enforce_precondition(platform_length > 0 && platform_length <= 0xFF) {
        return false;
    }
    enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type()))
}

/// `ScriptRail::BuildRailWaypoint`'s preconditions after the native company-mode check: the
/// waypoint's axis the command takes, or `INVALID_AXIS` when a precondition fails.
pub(crate) fn build_rail_waypoint(w: &World<'_>, tile: TileIndex) -> Axis {
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return Axis::INVALID_AXIS;
    }
    if !enforce_precondition(is_rail_tile(w, tile)) {
        return Axis::INVALID_AXIS;
    }
    if !enforce_precondition(
        get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NE_SW.0
            || get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NW_SE.0,
    ) {
        return Axis::INVALID_AXIS;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return Axis::INVALID_AXIS;
    }

    if get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NE_SW.0 {
        Axis::AXIS_X
    } else {
        Axis::AXIS_Y
    }
}

/// `ScriptRail::GetRailTracks`: get all `RailTrack`s on the tile.
pub(crate) fn get_rail_tracks(w: &World<'_>, tile: TileIndex) -> u32 {
    if !is_rail_tile(w, tile) {
        return RailTrack::RAILTRACK_INVALID.0;
    }

    if is_rail_station_tile(w, tile) || is_rail_waypoint_tile(w, tile) {
        return u32::from(
            crate::track_func::track_to_track_bits(w.get_rail_station_track(tile), |ok| {
                w.check(ok);
            })
            .to_underlying(),
        );
    }
    if is_level_crossing_tile(w, tile) {
        return u32::from(w.get_crossing_rail_bits(tile).to_underlying());
    }
    if is_rail_depot_tile(w, tile) {
        return u32::from(TrackBits::TRACK_BIT_NONE.to_underlying());
    }
    u32::from(w.get_track_bits(tile).to_underlying())
}

/// `ScriptRail::BuildRailTrack`'s preconditions after the native company-mode check: the
/// track the command takes, or `INVALID_TRACK` when a precondition fails.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptRail::BuildRailTrack's (::TrackBits)rail_track"
)]
pub(crate) fn build_rail_track(w: &World<'_>, tile: TileIndex, rail_track: RailTrack) -> Track {
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(rail_track.0 != 0) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(
        (rail_track.0 & !u32::from(TrackBits::TRACK_BIT_ALL.to_underlying())) == 0,
    ) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(crate::bitmath_func::kill_first_bit_u32(rail_track.0) == 0) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return Track::INVALID_TRACK;
    }

    crate::track_func::find_first_track(TrackBits::from_underlying(rail_track.0 as u8))
}

/// `ScriptRail::RemoveRailTrack`'s preconditions after the native company-mode check: the
/// track the command takes, or `INVALID_TRACK` when a precondition fails.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptRail::RemoveRailTrack's (::TrackBits)rail_track"
)]
pub(crate) fn remove_rail_track(w: &World<'_>, tile: TileIndex, rail_track: RailTrack) -> Track {
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_plain_rail_tile(tile) || w.is_level_crossing_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(get_rail_tracks(w, tile) & rail_track.0 != 0) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(crate::bitmath_func::kill_first_bit_u32(rail_track.0) == 0) {
        return Track::INVALID_TRACK;
    }

    crate::track_func::find_first_track(TrackBits::from_underlying(rail_track.0 as u8))
}

/// `ScriptRail::AreTilesConnected`: check if a tile connects two adjacent tiles. The tile
/// differences are unsigned `TileIndex` arithmetic, and `(int)ScriptMap::GetMapSizeX()`
/// converts back to it for each comparison.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::AreTilesConnected's (int)ScriptMap::GetMapSizeX(), compared as TileIndex"
)]
pub(crate) fn are_tiles_connected(
    w: &World<'_>,
    mut from: TileIndex,
    tile: TileIndex,
    mut to: TileIndex,
) -> bool {
    if !is_rail_tile(w, tile) {
        return false;
    }
    if from == to
        || script_map::distance_manhattan(w, from, tile) != 1
        || script_map::distance_manhattan(w, tile, to) != 1
    {
        return false;
    }

    if to < from {
        std::mem::swap(&mut from, &mut to);
    }

    let map_size_x = script_map::get_map_size_x(w) as i32 as u32;
    if tile - from == 1 {
        if to - tile == 1 {
            return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_NE_SW.0) != 0;
        }
        if to - tile == map_size_x {
            return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_NE_SE.0) != 0;
        }
    } else if tile - from == map_size_x {
        if tile - to == 1 {
            return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_NW_NE.0) != 0;
        }
        if to - tile == 1 {
            return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_NW_SW.0) != 0;
        }
        if to - tile == map_size_x {
            return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_NW_SE.0) != 0;
        }
    } else {
        return (get_rail_tracks(w, tile) & RailTrack::RAILTRACK_SW_SE.0) != 0;
    }

    crate::services_assert::not_reached()
}

/// `(int)::TileX(t)`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "script_rail.cpp's (int)::TileX and (int)::TileY casts"
)]
fn tile_x(w: &World<'_>, t: TileIndex) -> i32 {
    w.dimensions.tile_x(t) as i32
}

/// `(int)::TileY(t)`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "script_rail.cpp's (int)::TileX and (int)::TileY casts"
)]
fn tile_y(w: &World<'_>, t: TileIndex) -> i32 {
    w.dimensions.tile_y(t) as i32
}

/// `*to -= Clamp((int)::TileX(*to) - (int)::TileX(tile), -1, 1)`, in unsigned `TileIndex`
/// arithmetic.
#[allow(
    clippy::cast_sign_loss,
    reason = "SimulateDrag's int subtracted from the unsigned TileIndex"
)]
fn step_x(w: &World<'_>, tile: TileIndex, to: &mut TileIndex) {
    let step = crate::math::clamp(tile_x(w, *to).wrapping_sub(tile_x(w, tile)), -1, 1, |ok| {
        w.check(ok);
    });
    *to = *to - step as u32;
}

/// `*to -= ScriptMap::GetMapSizeX() * Clamp((int)::TileY(*to) - (int)::TileY(tile), -1, 1)`:
/// the `SQInteger` product, subtracted from the unsigned `TileIndex`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "SimulateDrag's SQInteger subtracted from the unsigned TileIndex"
)]
fn step_y(w: &World<'_>, tile: TileIndex, to: &mut TileIndex) {
    let step = script_map::get_map_size_x(w).wrapping_mul(i64::from(crate::math::clamp(
        tile_y(w, *to).wrapping_sub(tile_y(w, tile)),
        -1,
        1,
        |ok| w.check(ok),
    )));
    *to = *to - step as u32;
}

/// `SimulateDrag`: prepare the second parameter for `CmdBuildRailroadTrack` and
/// `CmdRemoveRailroadTrack`. The direction depends on all three tiles. Sometimes the third
/// tile needs to be adjusted.
fn simulate_drag(w: &World<'_>, from: TileIndex, tile: TileIndex, to: &mut TileIndex) -> Track {
    let diag_offset = tile_x(w, *to)
        .wrapping_sub(tile_x(w, tile))
        .wrapping_abs()
        .wrapping_sub(tile_y(w, *to).wrapping_sub(tile_y(w, tile)).wrapping_abs())
        .wrapping_abs();
    let mut track = Track::TRACK_BEGIN;
    if w.dimensions.tile_y(from) == w.dimensions.tile_y(*to) {
        track = Track::TRACK_X;
        step_x(w, tile, to);
    } else if w.dimensions.tile_x(from) == w.dimensions.tile_x(*to) {
        track = Track::TRACK_Y;
        step_y(w, tile, to);
    } else if w.dimensions.tile_y(from) < w.dimensions.tile_y(tile) {
        if w.dimensions.tile_x(*to) < w.dimensions.tile_x(tile) {
            track = Track::TRACK_UPPER;
        } else {
            track = Track::TRACK_LEFT;
        }
        if diag_offset != 0 {
            step_x(w, tile, to);
        } else {
            step_y(w, tile, to);
        }
    } else if w.dimensions.tile_y(from) > w.dimensions.tile_y(tile) {
        if w.dimensions.tile_x(*to) < w.dimensions.tile_x(tile) {
            track = Track::TRACK_RIGHT;
        } else {
            track = Track::TRACK_LOWER;
        }
        if diag_offset != 0 {
            step_x(w, tile, to);
        } else {
            step_y(w, tile, to);
        }
    } else if w.dimensions.tile_x(from) < w.dimensions.tile_x(tile) {
        if w.dimensions.tile_y(*to) < w.dimensions.tile_y(tile) {
            track = Track::TRACK_UPPER;
        } else {
            track = Track::TRACK_RIGHT;
        }
        if diag_offset == 0 {
            step_x(w, tile, to);
        } else {
            step_y(w, tile, to);
        }
    } else if w.dimensions.tile_x(from) > w.dimensions.tile_x(tile) {
        if w.dimensions.tile_y(*to) < w.dimensions.tile_y(tile) {
            track = Track::TRACK_LEFT;
        } else {
            track = Track::TRACK_LOWER;
        }
        if diag_offset == 0 {
            step_x(w, tile, to);
        } else {
            step_y(w, tile, to);
        }
    }
    track
}

/// `ScriptRail::BuildRail`'s preconditions after the native company-mode check, then
/// `SimulateDrag`: the track the command takes, with `to` adjusted, or `INVALID_TRACK` when a
/// precondition fails.
pub(crate) fn build_rail(
    w: &World<'_>,
    from: TileIndex,
    tile: TileIndex,
    to: &mut TileIndex,
) -> Track {
    let m = w.dimensions;
    if !enforce_precondition(w.is_valid_tile(from)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_valid_tile(*to)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(m.distance_manhattan(from, tile) == 1) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(m.distance_manhattan(tile, *to) >= 1) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return Track::INVALID_TRACK;
    }
    let diag_offset = tile_x(w, *to)
        .wrapping_sub(tile_x(w, tile))
        .wrapping_abs()
        .wrapping_sub(tile_y(w, *to).wrapping_sub(tile_y(w, tile)).wrapping_abs())
        .wrapping_abs();
    if !enforce_precondition(
        diag_offset <= 1
            || (m.tile_x(from) == m.tile_x(tile) && m.tile_x(tile) == m.tile_x(*to))
            || (m.tile_y(from) == m.tile_y(tile) && m.tile_y(tile) == m.tile_y(*to)),
    ) {
        return Track::INVALID_TRACK;
    }

    simulate_drag(w, from, tile, to)
}

/// `ScriptRail::RemoveRail`'s preconditions after the native company-mode check, then
/// `SimulateDrag`: the track the command takes, with `to` adjusted, or `INVALID_TRACK` when a
/// precondition fails.
pub(crate) fn remove_rail(
    w: &World<'_>,
    from: TileIndex,
    tile: TileIndex,
    to: &mut TileIndex,
) -> Track {
    let m = w.dimensions;
    if !enforce_precondition(w.is_valid_tile(from)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_valid_tile(*to)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(m.distance_manhattan(from, tile) == 1) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(m.distance_manhattan(tile, *to) >= 1) {
        return Track::INVALID_TRACK;
    }
    let diag_offset = tile_x(w, *to)
        .wrapping_sub(tile_x(w, tile))
        .wrapping_abs()
        .wrapping_sub(tile_y(w, *to).wrapping_sub(tile_y(w, tile)).wrapping_abs())
        .wrapping_abs();
    if !enforce_precondition(
        diag_offset <= 1
            || (m.tile_x(from) == m.tile_x(tile) && m.tile_x(tile) == m.tile_x(*to))
            || (m.tile_y(from) == m.tile_y(tile) && m.tile_y(tile) == m.tile_y(*to)),
    ) {
        return Track::INVALID_TRACK;
    }

    simulate_drag(w, from, tile, to)
}

/// `ScriptRailSignalData`: contains information about the trackdir that belongs to a track
/// when entering from a specific direction.
#[derive(Clone, Copy)]
struct ScriptRailSignalData {
    /// The track that will be taken to travel.
    track: Track,
    /// The Trackdir belonging to that track.
    trackdir: Trackdir,
    /// How many times the signal should be cycled in order to build it in the correct
    /// direction.
    signal_cycles: u32,
}

/// `NUM_TRACK_DIRECTIONS`: the number of directions you can go when entering a tile.
const NUM_TRACK_DIRECTIONS: usize = 3;

/// `ScriptRailSignalData` initializer of `_possible_trackdirs`.
const fn signal_data(track: Track, trackdir: Trackdir, signal_cycles: u32) -> ScriptRailSignalData {
    ScriptRailSignalData {
        track,
        trackdir,
        signal_cycles,
    }
}

/// `_possible_trackdirs`: list information about the trackdir and number of needed cycles for
/// building signals when entering a track from a specific direction. The first index is the
/// difference between the `TileIndex` of the previous and current tile, where (-)`MapSizeX`
/// is replaced with -2 / 2 and 2 it added.
const POSSIBLE_TRACKDIRS: [[ScriptRailSignalData; NUM_TRACK_DIRECTIONS]; 5] = [
    [
        signal_data(Track::TRACK_UPPER, Trackdir::TRACKDIR_UPPER_E, 0),
        signal_data(Track::TRACK_Y, Trackdir::TRACKDIR_Y_SE, 0),
        signal_data(Track::TRACK_LEFT, Trackdir::TRACKDIR_LEFT_S, 1),
    ],
    [
        signal_data(Track::TRACK_RIGHT, Trackdir::TRACKDIR_RIGHT_S, 1),
        signal_data(Track::TRACK_X, Trackdir::TRACKDIR_X_SW, 1),
        signal_data(Track::TRACK_UPPER, Trackdir::TRACKDIR_UPPER_W, 1),
    ],
    [
        signal_data(Track::INVALID_TRACK, Trackdir::INVALID_TRACKDIR, 0),
        signal_data(Track::INVALID_TRACK, Trackdir::INVALID_TRACKDIR, 0),
        signal_data(Track::INVALID_TRACK, Trackdir::INVALID_TRACKDIR, 0),
    ],
    [
        signal_data(Track::TRACK_LOWER, Trackdir::TRACKDIR_LOWER_E, 0),
        signal_data(Track::TRACK_X, Trackdir::TRACKDIR_X_NE, 0),
        signal_data(Track::TRACK_LEFT, Trackdir::TRACKDIR_LEFT_N, 0),
    ],
    [
        signal_data(Track::TRACK_RIGHT, Trackdir::TRACKDIR_RIGHT_N, 0),
        signal_data(Track::TRACK_Y, Trackdir::TRACKDIR_Y_NW, 1),
        signal_data(Track::TRACK_LOWER, Trackdir::TRACKDIR_LOWER_W, 1),
    ],
];

/// `ScriptRail::GetSignalType`: get the `SignalType` of the signal on a tile facing to a
/// given tile.
#[allow(
    clippy::cast_sign_loss,
    reason = "GetSignalType's int data_index, used as an array index"
)]
pub(crate) fn get_signal_type(w: &World<'_>, tile: TileIndex, front: TileIndex) -> SignalType {
    if script_map::distance_manhattan(w, tile, front) != 1 {
        return SignalType::SIGNALTYPE_NONE;
    }
    if !w.is_tile_type(tile, TileType::MP_RAILWAY) || !w.has_signals(tile) {
        return SignalType::SIGNALTYPE_NONE;
    }

    let m = w.dimensions;
    let data_index = 2_u32
        .wrapping_add(m.tile_x(front).wrapping_sub(m.tile_x(tile)))
        .wrapping_add(2_u32.wrapping_mul(m.tile_y(front).wrapping_sub(m.tile_y(tile))))
        .cast_signed();

    for data in &POSSIBLE_TRACKDIRS[data_index as usize] {
        let track = data.track;
        if u32::from(
            crate::track_func::track_to_track_bits(track, |ok| w.check(ok)).to_underlying(),
        ) & get_rail_tracks(w, tile)
            == 0
        {
            continue;
        }
        if !w.has_signal_on_track(tile, track) {
            continue;
        }
        if !w.has_signal_on_trackdir(tile, data.trackdir) {
            continue;
        }
        let mut st = SignalType(u32::from(w.get_signal_type(tile, track).to_underlying()));
        if w.has_signal_on_trackdir(
            tile,
            crate::track_func::reverse_trackdir(data.trackdir, |ok| w.check(ok)),
        ) {
            st = SignalType(st.0 | SignalType::SIGNALTYPE_TWOWAY.0);
        }
        return st;
    }

    SignalType::SIGNALTYPE_NONE
}

/// `IsValidSignalType`: check if `signal_type` is a valid `SignalType`.
fn is_valid_signal_type(signal_type: i32) -> bool {
    if signal_type < SignalType::SIGNALTYPE_NORMAL.0.cast_signed()
        || signal_type > SignalType::SIGNALTYPE_COMBO_TWOWAY.0.cast_signed()
    {
        return false;
    }
    if signal_type > SignalType::SIGNALTYPE_PBS_ONEWAY.0.cast_signed()
        && signal_type < SignalType::SIGNALTYPE_NORMAL_TWOWAY.0.cast_signed()
    {
        return false;
    }
    true
}

/// `ScriptRail::BuildSignal`'s preconditions after the native company-mode check: the track
/// the command takes, with its signal type and cycle count, or `INVALID_TRACK` when a
/// precondition fails.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::BuildSignal's (::SignalType) cast and its int data_index, used as an array index"
)]
pub(crate) fn build_signal(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    signal: SignalType,
    sig_type: &mut crate::signal_type::SignalType,
    signal_cycles: &mut u32,
) -> Track {
    if !enforce_precondition(script_map::distance_manhattan(w, tile, front) == 1) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(w.is_plain_rail_tile(tile)) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(is_valid_signal_type(signal.0.cast_signed())) {
        return Track::INVALID_TRACK;
    }

    let mut track = Track::INVALID_TRACK;
    *signal_cycles = 0;

    let m = w.dimensions;
    let data_index = 2_u32
        .wrapping_add(m.tile_x(front).wrapping_sub(m.tile_x(tile)))
        .wrapping_add(2_u32.wrapping_mul(m.tile_y(front).wrapping_sub(m.tile_y(tile))))
        .cast_signed();
    for data in &POSSIBLE_TRACKDIRS[data_index as usize] {
        let t = data.track;
        if u32::from(crate::track_func::track_to_track_bits(t, |ok| w.check(ok)).to_underlying())
            & get_rail_tracks(w, tile)
            == 0
        {
            continue;
        }
        track = t;
        *signal_cycles = data.signal_cycles;
        break;
    }
    if !enforce_precondition(track != Track::INVALID_TRACK) {
        return Track::INVALID_TRACK;
    }

    if signal.0 < SignalType::SIGNALTYPE_TWOWAY.0 {
        if signal != SignalType::SIGNALTYPE_PBS && signal != SignalType::SIGNALTYPE_PBS_ONEWAY {
            *signal_cycles = signal_cycles.wrapping_add(1);
        }
    } else {
        *signal_cycles = 0;
    }
    *sig_type = crate::signal_type::SignalType::from_underlying(if signal.0
        >= SignalType::SIGNALTYPE_TWOWAY.0
    {
        signal.0 ^ SignalType::SIGNALTYPE_TWOWAY.0
    } else {
        signal.0
    } as u8);

    track
}

/// `ScriptRail::RemoveSignal`'s preconditions after the native company-mode check: the track
/// the command takes, or `INVALID_TRACK` when a precondition fails.
#[allow(
    clippy::cast_sign_loss,
    reason = "RemoveSignal's int data_index, used as an array index"
)]
pub(crate) fn remove_signal(w: &World<'_>, tile: TileIndex, front: TileIndex) -> Track {
    if !enforce_precondition(script_map::distance_manhattan(w, tile, front) == 1) {
        return Track::INVALID_TRACK;
    }
    if !enforce_precondition(get_signal_type(w, tile, front) != SignalType::SIGNALTYPE_NONE) {
        return Track::INVALID_TRACK;
    }

    let mut track = Track::INVALID_TRACK;
    let m = w.dimensions;
    let data_index = 2_u32
        .wrapping_add(m.tile_x(front).wrapping_sub(m.tile_x(tile)))
        .wrapping_add(2_u32.wrapping_mul(m.tile_y(front).wrapping_sub(m.tile_y(tile))))
        .cast_signed();
    for data in &POSSIBLE_TRACKDIRS[data_index as usize] {
        let t = data.track;
        if u32::from(crate::track_func::track_to_track_bits(t, |ok| w.check(ok)).to_underlying())
            & get_rail_tracks(w, tile)
            == 0
        {
            continue;
        }
        track = t;
        break;
    }
    if !enforce_precondition(track != Track::INVALID_TRACK) {
        return Track::INVALID_TRACK;
    }

    track
}

/// `ScriptRail::GetBuildCost`: get the base cost of building/clearing several things.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::GetBuildCost's (::RailType)railtype"
)]
pub(crate) fn get_build_cost(
    shared: &crate::services::Services,
    railtype: RailType,
    build_type: BuildType,
) -> i64 {
    if !is_rail_type_available(shared, railtype) {
        return -1;
    }

    let price = |index| crate::economy_func::get_price(shared, index, 1, None, 0);
    match build_type {
        BuildType::BT_TRACK => {
            crate::rail::rail_build_cost(shared, GameRailType::from_underlying(railtype.0 as u8))
        }
        BuildType::BT_SIGNAL => price(Price::PR_BUILD_SIGNALS),
        BuildType::BT_DEPOT => price(Price::PR_BUILD_DEPOT_TRAIN),
        BuildType::BT_STATION => price(Price::PR_BUILD_STATION_RAIL)
            .saturating_add(price(Price::PR_BUILD_STATION_RAIL_LENGTH)),
        BuildType::BT_WAYPOINT => price(Price::PR_BUILD_WAYPOINT_RAIL),
        _ => -1,
    }
}

/// `ScriptRail::GetMaxSpeed`: get the maximum speed of trains running on this railtype.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::GetMaxSpeed's (::RailType)railtype"
)]
pub(crate) fn get_max_speed(shared: &crate::services::Services, railtype: RailType) -> i64 {
    if !is_rail_type_available(shared, railtype) {
        return -1;
    }

    i64::from(
        crate::rail::get_rail_type_info(shared, GameRailType::from_underlying(railtype.0 as u8))
            .max_speed(),
    )
}

// The exports below are the native `ScriptRail` facade's shims: each builds the entry's
// `World` and calls the body. `script_rail.hpp` and `script_rail.cpp` pass tiles and script
// enums as their base integers and read the results back the same way; the script `RailType`
// crosses as its `int32_t`.

/// `ScriptRail::IsRailTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_rail_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rail_tile(&script_host::world(s), tile))
}

/// `ScriptRail::IsLevelCrossingTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_level_crossing_tile(
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(is_level_crossing_tile(&script_host::world(s), tile))
}

/// `ScriptRail::IsRailDepotTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_depot_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rail_depot_tile(&script_host::world(s), tile))
}

/// `ScriptRail::IsRailStationTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_station_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rail_station_tile(&script_host::world(s), tile))
}

/// `ScriptRail::IsRailWaypointTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_waypoint_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rail_waypoint_tile(&script_host::world(s), tile))
}

/// `ScriptRail::IsRailTypeAvailable`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_is_type_available(
    s: &Services,
    rail_type: RailType,
) -> u8 {
    u8::from(is_rail_type_available(s.command.shared, rail_type))
}

/// `ScriptRail::GetCurrentRailType`, as the bits of its `int`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_current_type() -> u32 {
    get_current_rail_type().0.cast_unsigned()
}

/// `ScriptRail::SetCurrentRailType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_set_current_type(s: &Services, rail_type: RailType) {
    set_current_rail_type(s.command.shared, rail_type);
}

/// `ScriptRail::TrainCanRunOnRail`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_train_can_run(
    s: &Services,
    engine_rail_type: RailType,
    track_rail_type: RailType,
) -> u8 {
    u8::from(train_can_run_on_rail(
        s.command.shared,
        engine_rail_type,
        track_rail_type,
    ))
}

/// `ScriptRail::TrainHasPowerOnRail`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_train_has_power(
    s: &Services,
    engine_rail_type: RailType,
    track_rail_type: RailType,
) -> u8 {
    u8::from(train_has_power_on_rail(
        s.command.shared,
        engine_rail_type,
        track_rail_type,
    ))
}

/// `ScriptRail::GetRailType`, as the bits of its `int`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_type(s: &Services, tile: TileIndex) -> u32 {
    get_rail_type(&script_host::world(s), tile)
        .0
        .cast_unsigned()
}

/// `ScriptRail::ConvertRailType`'s preconditions, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_convert(
    s: &Services,
    start_tile: TileIndex,
    end_tile: TileIndex,
    convert_to: RailType,
) -> u8 {
    u8::from(convert_rail_type(
        &script_host::world(s),
        start_tile,
        end_tile,
        convert_to,
    ))
}

/// `ScriptRail::GetRailDepotFrontTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_depot_front_tile(s: &Services, depot: TileIndex) -> u32 {
    get_rail_depot_front_tile(&script_host::world(s), depot).base()
}

/// `ScriptRail::GetRailStationDirection`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_station_direction(s: &Services, tile: TileIndex) -> u32 {
    get_rail_station_direction(&script_host::world(s), tile).0
}

/// `ScriptRail::BuildRailDepot`'s preconditions; the entrance direction, or `INVALID_DIAGDIR`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_depot(
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> DiagDirection {
    build_rail_depot(&script_host::world(s), tile, front)
}

/// `ScriptRail::BuildRailStation`'s preconditions before its `station_id` check, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail_station(
    s: &Services,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
) -> u8 {
    u8::from(build_rail_station(
        &script_host::world(s),
        tile,
        direction,
        num_platforms,
        platform_length,
    ))
}

/// `ScriptRail::BuildNewGRFRailStation`'s preconditions before its `station_id` check, as a C
/// byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_new_grf_rail_station(
    s: &Services,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
) -> u8 {
    u8::from(build_new_grf_rail_station(
        &script_host::world(s),
        tile,
        direction,
        num_platforms,
        platform_length,
    ))
}

/// `ScriptRail::BuildRailWaypoint`'s preconditions; the waypoint's axis, or `INVALID_AXIS`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_waypoint(s: &Services, tile: TileIndex) -> Axis {
    build_rail_waypoint(&script_host::world(s), tile)
}

/// `ScriptRail::GetRailTracks`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_tracks(s: &Services, tile: TileIndex) -> u32 {
    get_rail_tracks(&script_host::world(s), tile)
}

/// `ScriptRail::BuildRailTrack`'s preconditions; the track, or `INVALID_TRACK`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_track(
    s: &Services,
    tile: TileIndex,
    rail_track: RailTrack,
) -> Track {
    build_rail_track(&script_host::world(s), tile, rail_track)
}

/// `ScriptRail::RemoveRailTrack`'s preconditions; the track, or `INVALID_TRACK`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_track(
    s: &Services,
    tile: TileIndex,
    rail_track: RailTrack,
) -> Track {
    remove_rail_track(&script_host::world(s), tile, rail_track)
}

/// `ScriptRail::AreTilesConnected`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_tiles_connected(
    s: &Services,
    from: TileIndex,
    tile: TileIndex,
    to: TileIndex,
) -> u8 {
    u8::from(are_tiles_connected(&script_host::world(s), from, tile, to))
}

/// `ScriptRail::BuildRail`'s preconditions and `SimulateDrag`; the track, or
/// `INVALID_TRACK`, with `to` adjusted in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail(
    s: &Services,
    from: TileIndex,
    tile: TileIndex,
    to: &mut TileIndex,
) -> Track {
    build_rail(&script_host::world(s), from, tile, to)
}

/// `ScriptRail::RemoveRail`'s preconditions and `SimulateDrag`; the track, or
/// `INVALID_TRACK`, with `to` adjusted in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_rail(
    s: &Services,
    from: TileIndex,
    tile: TileIndex,
    to: &mut TileIndex,
) -> Track {
    remove_rail(&script_host::world(s), from, tile, to)
}

/// `ScriptRail::GetSignalType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_signal_type(
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> u32 {
    get_signal_type(&script_host::world(s), tile, front).0
}

/// `ScriptRail::BuildSignal`'s preconditions; the track, or `INVALID_TRACK`, with the in-game
/// signal type and the cycle count written through the two pointers.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_signal(
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
    signal: SignalType,
    sig_type: &mut crate::signal_type::SignalType,
    signal_cycles: &mut u32,
) -> Track {
    build_signal(
        &script_host::world(s),
        tile,
        front,
        signal,
        sig_type,
        signal_cycles,
    )
}

/// `ScriptRail::RemoveSignal`'s preconditions; the track, or `INVALID_TRACK`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_signal(
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> Track {
    remove_signal(&script_host::world(s), tile, front)
}

/// `ScriptRail::GetBuildCost`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_cost(
    s: &Services,
    railtype: RailType,
    build_type: BuildType,
) -> i64 {
    get_build_cost(s.command.shared, railtype, build_type)
}

/// `ScriptRail::GetMaxSpeed`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_max_speed(s: &Services, railtype: RailType) -> i64 {
    get_max_speed(s.command.shared, railtype)
}
