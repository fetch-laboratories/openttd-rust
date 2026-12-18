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

use crate::cargo_type::CargoType;
use crate::debug::{Bytes, debug};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::Price;
use crate::industry_type::IndustryType;
use crate::map_func::World;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_callbacks::CALLBACK_FAILED;
use crate::newgrf_class::{ClassIndex, ClassSpec};
use crate::newgrf_generic::{
    AIConstructionEvent, AiPurchaseCallback, get_ai_purchase_callback_result,
};
use crate::newgrf_station::{StationClass, StationClassID};
use crate::rail_cmd::{
    CmdBuildRailroadTrack, CmdBuildSingleSignal, CmdBuildTrainDepot, CmdConvertRail,
    CmdRemoveRailroadTrack, CmdRemoveSingleSignal,
};
use crate::rail_type::RailType as GameRailType;
use crate::script_cargo::is_valid_cargo;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_industrytype::{INDUSTRYTYPE_TOWN, INDUSTRYTYPE_UNKNOWN, is_valid_industry_type};
use crate::script_map;
use crate::script_object::CommandPlan;
use crate::script_station::{STATION_JOIN_ADJACENT, STATION_NEW, is_valid_station};
use crate::script_tile::{self, TransportType};
use crate::signal_type::SignalVariant;
use crate::station_cmd::waypoint::CmdBuildRailWaypoint;
use crate::station_cmd::{
    CmdBuildRailStation, CmdRemoveFromRailStation, CmdRemoveFromRailWaypoint, RailSpec,
};
use crate::station_type::StationID;
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::{Track, TrackBits, Trackdir};

/// `ScriptRail::RailType`: types of rail known to the game, over the enum's signed `int` (it
/// holds `RAILTYPE_INVALID = -1`); the C++ facade passes its bits as `uint32_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailType(i32);
impl RailType {
    /// Invalid `RailType`.
    pub const RAILTYPE_INVALID: Self = Self(-1);
}

/// `ScriptRail::RailTrack`: a bitmap with all possible rail tracks on a tile. These values
/// represent part of the in-game `TrackBits` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailTrack(u32);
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
pub struct SignalType(u32);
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
pub struct BuildType(u32);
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

/// `(::RailType)rail_type`: the script `RailType` as the game's.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the script API's (::RailType) casts of the script RailType"
)]
pub(crate) fn game_rail_type(rail_type: RailType) -> GameRailType {
    GameRailType::from_underlying(rail_type.0 as u8)
}

/// `(::RailType)GetCurrentRailType()`: the current `RailType` as the command's argument.
pub(crate) fn current_rail_type() -> GameRailType {
    game_rail_type(get_current_rail_type())
}

/// The script `RailType`'s integer, where the original uses it as an index.
pub(crate) fn rail_type_index(rail_type: RailType) -> i32 {
    rail_type.0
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

/// `ScriptRail::ConvertRailType`: convert the tracks on all tiles within a rectangle to
/// another `RailType`.
pub(crate) fn convert_rail_type(
    w: &World<'_>,
    start_tile: TileIndex,
    end_tile: TileIndex,
    convert_to: RailType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start_tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end_tile)) {
        return false;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, convert_to)) {
        return false;
    }

    plan.write(&CmdConvertRail {
        tile: start_tile,
        area_start: end_tile,
        totype: game_rail_type(convert_to),
        diagonal: false,
    });
    true
}

/// `ScriptRail::GetRailDepotFrontTile`: gets the tile in front of a rail depot.
pub(crate) fn get_rail_depot_front_tile(w: &World<'_>, depot: TileIndex) -> TileIndex {
    if !is_rail_depot_tile(w, depot) {
        return TileIndex::INVALID_TILE;
    }

    depot
        + w.dimensions
            .tile_offs_by_diag_dir(w.get_rail_depot_direction(depot))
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

/// `ScriptRail::BuildRailDepot`: build a rail depot.
pub(crate) fn build_rail_depot(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(tile != front) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(front)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(tile) == m.tile_x(front) || m.tile_y(tile) == m.tile_y(front))
    {
        return false;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return false;
    }

    let entrance_dir = match m.tile_x(tile).cmp(&m.tile_x(front)) {
        std::cmp::Ordering::Equal => {
            if m.tile_y(tile) < m.tile_y(front) {
                DiagDirection::DIAGDIR_SE
            } else {
                DiagDirection::DIAGDIR_NW
            }
        }
        std::cmp::Ordering::Less => DiagDirection::DIAGDIR_SW,
        std::cmp::Ordering::Greater => DiagDirection::DIAGDIR_NE,
    };

    plan.write(&CmdBuildTrainDepot {
        tile,
        railtype: script_host::get_rail_type(),
        dir: entrance_dir,
    });
    true
}

/// `ScriptRail::BuildRailStation`: build a rail station.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::BuildRailStation passes SQInteger counts to the command's uint8_t parameters"
)]
pub(crate) fn build_rail_station(
    w: &World<'_>,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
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
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return false;
    }
    if !enforce_precondition(
        station_id == STATION_NEW
            || station_id == STATION_JOIN_ADJACENT
            || is_valid_station(w.shared, station_id),
    ) {
        return false;
    }

    let adjacent = station_id != STATION_JOIN_ADJACENT;
    plan.write(&CmdBuildRailStation {
        tile_org: tile,
        rt: current_rail_type(),
        axis: if direction == RailTrack::RAILTRACK_NW_SE {
            Axis::AXIS_Y
        } else {
            Axis::AXIS_X
        },
        numtracks: num_platforms as u8,
        plat_len: platform_length as u8,
        spec_class: StationClassID::STAT_CLASS_DFLT,
        spec_index: 0,
        station_to_join: if is_valid_station(w.shared, station_id) {
            station_id
        } else {
            StationID::Invalid
        },
        adjacent,
    });
    true
}

/// `ScriptRail::BuildNewGRFRailStation`'s parameters, in its order.
#[derive(Clone, Copy)]
pub(crate) struct BuildNewGRFRailStation {
    /// Place to build the station.
    pub(crate) tile: TileIndex,
    /// The direction to build the station.
    pub(crate) direction: RailTrack,
    /// The number of platforms to build.
    pub(crate) num_platforms: i64,
    /// The length of each platform.
    pub(crate) platform_length: i64,
    /// The station to join, `ScriptStation::STATION_NEW` or
    /// `ScriptStation::STATION_JOIN_ADJACENT`.
    pub(crate) station_id: StationID,
    /// The `CargoType` of the cargo that will be transported from / to this station.
    pub(crate) cargo_type: CargoType,
    /// The `IndustryType` of the industry you'll transport goods from,
    /// `ScriptIndustryType::INDUSTRYTYPE_UNKNOWN` or `ScriptIndustryType::INDUSTRYTYPE_TOWN`.
    pub(crate) source_industry: IndustryType,
    /// The `IndustryType` of the industry you'll transport goods to,
    /// `ScriptIndustryType::INDUSTRYTYPE_UNKNOWN` or `ScriptIndustryType::INDUSTRYTYPE_TOWN`.
    pub(crate) goal_industry: IndustryType,
    /// The manhattan distance you'll transport the cargo over.
    pub(crate) distance: i64,
    /// True if this is the source station, false otherwise.
    pub(crate) source_station: bool,
}

/// `ScriptRail::BuildNewGRFRailStation`: build a `NewGRF` rail station. This calls callback 18
/// to let a `NewGRF` provide the station class / id to build, so we don't end up with
/// only the default stations on the map.
///
/// Its command tail stays native: the `NewGRF` station is built first, and the default
/// station only when that command returned false. This writes the `NewGRF` station's plan to
/// `spec_plan` when the callback named one, then the default station's to `default_plan`, and
/// returns the number of plans written: 0 when a precondition refused, 1 for the default
/// station alone, 2 for both. The default plan's `GetCurrentRailType()` is read here, before
/// the first command, where the original reads it after that command returned false. Between
/// the two positions lie only `DoCommandPrep`, `Execute` and `DoCommandProcessResult`'s
/// failed or done arm, which run no script code and no callback, and the storage's rail type
/// is written only by `ScriptRail::SetCurrentRailType`.
#[expect(
    unsafe_code,
    reason = "the answering GRF file, used before the loader's next reset"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "BuildNewGRFRailStation passes SQInteger counts and its std::min station size to uint8_t parameters"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one original body, `ScriptRail::BuildNewGRFRailStation`"
)]
pub(crate) fn build_new_grf_rail_station(
    w: &World<'_>,
    args: &BuildNewGRFRailStation,
    spec_plan: &mut CommandPlan,
    default_plan: &mut CommandPlan,
) -> u8 {
    let BuildNewGRFRailStation {
        tile,
        direction,
        num_platforms,
        platform_length,
        station_id,
        cargo_type,
        source_industry,
        goal_industry,
        distance,
        source_station,
    } = *args;
    if !enforce_company_mode_valid(w.shared) {
        return 0;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return 0;
    }
    if !enforce_precondition(
        direction == RailTrack::RAILTRACK_NW_SE || direction == RailTrack::RAILTRACK_NE_SW,
    ) {
        return 0;
    }
    if !enforce_precondition(num_platforms > 0 && num_platforms <= 0xFF) {
        return 0;
    }
    if !enforce_precondition(platform_length > 0 && platform_length <= 0xFF) {
        return 0;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return 0;
    }
    if !enforce_precondition(
        station_id == STATION_NEW
            || station_id == STATION_JOIN_ADJACENT
            || is_valid_station(w.shared, station_id),
    ) {
        return 0;
    }
    if !enforce_precondition(is_valid_cargo(cargo_type)) {
        return 0;
    }
    if !enforce_precondition(
        source_industry == INDUSTRYTYPE_UNKNOWN
            || source_industry == INDUSTRYTYPE_TOWN
            || is_valid_industry_type(source_industry),
    ) {
        return 0;
    }
    if !enforce_precondition(
        goal_industry == INDUSTRYTYPE_UNKNOWN
            || goal_industry == INDUSTRYTYPE_TOWN
            || is_valid_industry_type(goal_industry),
    ) {
        return 0;
    }

    // SAFETY: The answering file is read below, before anything can reset the loader.
    let res = unsafe {
        get_ai_purchase_callback_result(&AiPurchaseCallback {
            feature: GrfSpecFeature::GSF_STATIONS,
            cargo_type,
            default_selection: 0,
            src_industry: source_industry,
            dst_industry: goal_industry,
            distance: crate::math::clamp_to_u8(distance / 2),
            event: AIConstructionEvent::AICE_STATION_GET_STATION_ID,
            count: u8::from(!source_station),
            station_size: (num_platforms.min(15) << 4 | platform_length.min(15)) as u8,
        })
    };

    let axis = if direction == RailTrack::RAILTRACK_NW_SE {
        Axis::AXIS_Y
    } else {
        Axis::AXIS_X
    };
    let adjacent = station_id != STATION_JOIN_ADJACENT;
    let to_join = if is_valid_station(w.shared, station_id) {
        station_id
    } else {
        StationID::Invalid
    };
    let mut plans = 1;
    if res.1 != CALLBACK_FAILED {
        let file = res.0.expect("an answering file with the callback's result");
        let found = StationClass::get_by_grf(file.grfid(), res.1);
        if found.spec.is_null() {
            debug!(
                grf,
                1,
                "{} returned an invalid station ID for 'AI construction/purchase selection (18)' callback",
                Bytes(file.filename())
            );
        } else {
            /* We might have gotten an usable station spec. Try to build it, but if it fails we'll fall back to the original station. */
            // SAFETY: `GetByGrf` returned a live spec of the class registry, and the class
            // table lives until the next reset. `spec->index` is the slot `GetByGrf` found the
            // spec at, which `Insert` stored.
            let (spec_class, spec_index) = (
                StationClassID::from_index(unsafe {
                    (RailSpec::services().class_index)(found.spec)
                }),
                found.index,
            );
            spec_plan.write(&CmdBuildRailStation {
                tile_org: tile,
                rt: current_rail_type(),
                axis,
                numtracks: num_platforms as u8,
                plat_len: platform_length as u8,
                spec_class,
                spec_index,
                station_to_join: to_join,
                adjacent,
            });
            plans = 2;
        }
    }

    default_plan.write(&CmdBuildRailStation {
        tile_org: tile,
        rt: current_rail_type(),
        axis,
        numtracks: num_platforms as u8,
        plat_len: platform_length as u8,
        spec_class: StationClassID::STAT_CLASS_DFLT,
        spec_index: 0,
        station_to_join: to_join,
        adjacent,
    });
    plans
}

/// `ScriptRail::BuildRailWaypoint`: build a rail waypoint.
pub(crate) fn build_rail_waypoint(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_rail_tile(w, tile)) {
        return false;
    }
    if !enforce_precondition(
        get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NE_SW.0
            || get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NW_SE.0,
    ) {
        return false;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return false;
    }

    plan.write(&CmdBuildRailWaypoint {
        start_tile: tile,
        axis: if get_rail_tracks(w, tile) == RailTrack::RAILTRACK_NE_SW.0 {
            Axis::AXIS_X
        } else {
            Axis::AXIS_Y
        },
        width: 1,
        height: 1,
        spec_class: StationClassID::STAT_CLASS_WAYP,
        spec_index: 0,
        station_to_join: StationID::Invalid,
        adjacent: false,
    });
    true
}

/// `ScriptRail::RemoveRailWaypointTileRectangle`: remove all rail waypoint pieces within a
/// rectangle on the map.
pub(crate) fn remove_rail_waypoint_tile_rectangle(
    w: &World<'_>,
    tile: TileIndex,
    tile2: TileIndex,
    keep_rail: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile2)) {
        return false;
    }

    plan.write(&CmdRemoveFromRailWaypoint {
        start: tile,
        end: tile2,
        keep_rail,
    });
    true
}

/// `ScriptRail::RemoveRailStationTileRectangle`: remove all rail station platform pieces
/// within a rectangle on the map.
pub(crate) fn remove_rail_station_tile_rectangle(
    w: &World<'_>,
    tile: TileIndex,
    tile2: TileIndex,
    keep_rail: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile2)) {
        return false;
    }

    plan.write(&CmdRemoveFromRailStation {
        start: tile,
        end: tile2,
        keep_rail,
    });
    true
}

/// `ScriptRail::GetRailTracks`: get all `RailTrack`s on the tile.
pub(crate) fn get_rail_tracks(w: &World<'_>, tile: TileIndex) -> u32 {
    if !is_rail_tile(w, tile) {
        return RailTrack::RAILTRACK_INVALID.0;
    }

    if is_rail_station_tile(w, tile) || is_rail_waypoint_tile(w, tile) {
        return u32::from(
            crate::track_func::track_to_track_bits(w.get_rail_station_track(tile)).to_underlying(),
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

/// `ScriptRail::BuildRailTrack`: build rail on the given tile.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptRail::BuildRailTrack's (::TrackBits)rail_track"
)]
pub(crate) fn build_rail_track(
    w: &World<'_>,
    tile: TileIndex,
    rail_track: RailTrack,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(rail_track.0 != 0) {
        return false;
    }
    if !enforce_precondition(
        (rail_track.0 & !u32::from(TrackBits::TRACK_BIT_ALL.to_underlying())) == 0,
    ) {
        return false;
    }
    if !enforce_precondition(crate::bitmath_func::kill_first_bit_u32(rail_track.0) == 0) {
        return false;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return false;
    }

    plan.write(&CmdBuildRailroadTrack {
        end_tile: tile,
        start_tile: tile,
        railtype: current_rail_type(),
        track: crate::track_func::find_first_track(TrackBits::from_underlying(rail_track.0 as u8)),
        auto_remove_signals: false,
        fail_on_obstacle: false,
    });
    true
}

/// `ScriptRail::RemoveRailTrack`: remove rail on the given tile.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptRail::RemoveRailTrack's (::TrackBits)rail_track"
)]
pub(crate) fn remove_rail_track(
    w: &World<'_>,
    tile: TileIndex,
    rail_track: RailTrack,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_plain_rail_tile(tile) || w.is_level_crossing_tile(tile)) {
        return false;
    }
    if !enforce_precondition(get_rail_tracks(w, tile) & rail_track.0 != 0) {
        return false;
    }
    if !enforce_precondition(crate::bitmath_func::kill_first_bit_u32(rail_track.0) == 0) {
        return false;
    }

    plan.write(&CmdRemoveRailroadTrack {
        end_tile: tile,
        start_tile: tile,
        track: crate::track_func::find_first_track(TrackBits::from_underlying(rail_track.0 as u8)),
    });
    true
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
    let step = crate::math::clamp(tile_x(w, *to).wrapping_sub(tile_x(w, tile)), -1, 1);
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

/// `ScriptRail::BuildRail`: build a rail connection between two tiles.
pub(crate) fn build_rail(
    w: &World<'_>,
    from: TileIndex,
    tile: TileIndex,
    mut to: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(w.is_valid_tile(from)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(to)) {
        return false;
    }
    if !enforce_precondition(m.distance_manhattan(from, tile) == 1) {
        return false;
    }
    if !enforce_precondition(m.distance_manhattan(tile, to) >= 1) {
        return false;
    }
    if !enforce_precondition(is_rail_type_available(w.shared, get_current_rail_type())) {
        return false;
    }
    let diag_offset = tile_x(w, to)
        .wrapping_sub(tile_x(w, tile))
        .wrapping_abs()
        .wrapping_sub(tile_y(w, to).wrapping_sub(tile_y(w, tile)).wrapping_abs())
        .wrapping_abs();
    if !enforce_precondition(
        diag_offset <= 1
            || (m.tile_x(from) == m.tile_x(tile) && m.tile_x(tile) == m.tile_x(to))
            || (m.tile_y(from) == m.tile_y(tile) && m.tile_y(tile) == m.tile_y(to)),
    ) {
        return false;
    }

    let track = simulate_drag(w, from, tile, &mut to);
    plan.write(&CmdBuildRailroadTrack {
        end_tile: to,
        start_tile: tile,
        railtype: current_rail_type(),
        track,
        auto_remove_signals: false,
        fail_on_obstacle: true,
    });
    true
}

/// `ScriptRail::RemoveRail`: remove a rail connection between two tiles.
pub(crate) fn remove_rail(
    w: &World<'_>,
    from: TileIndex,
    tile: TileIndex,
    mut to: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(w.is_valid_tile(from)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(to)) {
        return false;
    }
    if !enforce_precondition(m.distance_manhattan(from, tile) == 1) {
        return false;
    }
    if !enforce_precondition(m.distance_manhattan(tile, to) >= 1) {
        return false;
    }
    let diag_offset = tile_x(w, to)
        .wrapping_sub(tile_x(w, tile))
        .wrapping_abs()
        .wrapping_sub(tile_y(w, to).wrapping_sub(tile_y(w, tile)).wrapping_abs())
        .wrapping_abs();
    if !enforce_precondition(
        diag_offset <= 1
            || (m.tile_x(from) == m.tile_x(tile) && m.tile_x(tile) == m.tile_x(to))
            || (m.tile_y(from) == m.tile_y(tile) && m.tile_y(tile) == m.tile_y(to)),
    ) {
        return false;
    }

    let track = simulate_drag(w, from, tile, &mut to);
    plan.write(&CmdRemoveRailroadTrack {
        end_tile: to,
        start_tile: tile,
        track,
    });
    true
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
        if u32::from(crate::track_func::track_to_track_bits(track).to_underlying())
            & get_rail_tracks(w, tile)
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
        if w.has_signal_on_trackdir(tile, crate::track_func::reverse_trackdir(data.trackdir)) {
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

/// `ScriptRail::BuildSignal`: build a signal on a tile.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptRail::BuildSignal's (::SignalType) cast, its int data_index, used as an array index, and its uint signal_cycles passed to the command's uint8_t"
)]
pub(crate) fn build_signal(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    signal: SignalType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(script_map::distance_manhattan(w, tile, front) == 1) {
        return false;
    }
    if !enforce_precondition(w.is_plain_rail_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_valid_signal_type(signal.0.cast_signed())) {
        return false;
    }

    let mut track = Track::INVALID_TRACK;
    let mut signal_cycles: u32 = 0;

    let m = w.dimensions;
    let data_index = 2_u32
        .wrapping_add(m.tile_x(front).wrapping_sub(m.tile_x(tile)))
        .wrapping_add(2_u32.wrapping_mul(m.tile_y(front).wrapping_sub(m.tile_y(tile))))
        .cast_signed();
    for data in &POSSIBLE_TRACKDIRS[data_index as usize] {
        let t = data.track;
        if u32::from(crate::track_func::track_to_track_bits(t).to_underlying())
            & get_rail_tracks(w, tile)
            == 0
        {
            continue;
        }
        track = t;
        signal_cycles = data.signal_cycles;
        break;
    }
    if !enforce_precondition(track != Track::INVALID_TRACK) {
        return false;
    }

    if signal.0 < SignalType::SIGNALTYPE_TWOWAY.0 {
        if signal != SignalType::SIGNALTYPE_PBS && signal != SignalType::SIGNALTYPE_PBS_ONEWAY {
            signal_cycles = signal_cycles.wrapping_add(1);
        }
    } else {
        signal_cycles = 0;
    }
    let sig_type = crate::signal_type::SignalType::from_underlying(if signal.0
        >= SignalType::SIGNALTYPE_TWOWAY.0
    {
        signal.0 ^ SignalType::SIGNALTYPE_TWOWAY.0
    } else {
        signal.0
    } as u8);

    plan.write(&CmdBuildSingleSignal {
        tile,
        track,
        sigtype: sig_type,
        sigvar: SignalVariant::SIG_ELECTRIC,
        convert_signal: false,
        skip_existing_signals: false,
        ctrl_pressed: false,
        cycle_start: crate::signal_type::SignalType::SIGTYPE_BLOCK,
        cycle_stop: crate::signal_type::SignalType::SIGTYPE_BLOCK,
        num_dir_cycle: signal_cycles as u8,
        signals_copy: 0,
    });
    true
}

/// `ScriptRail::RemoveSignal`: remove a signal.
#[allow(
    clippy::cast_sign_loss,
    reason = "RemoveSignal's int data_index, used as an array index"
)]
pub(crate) fn remove_signal(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(script_map::distance_manhattan(w, tile, front) == 1) {
        return false;
    }
    if !enforce_precondition(get_signal_type(w, tile, front) != SignalType::SIGNALTYPE_NONE) {
        return false;
    }

    let mut track = Track::INVALID_TRACK;
    let m = w.dimensions;
    let data_index = 2_u32
        .wrapping_add(m.tile_x(front).wrapping_sub(m.tile_x(tile)))
        .wrapping_add(2_u32.wrapping_mul(m.tile_y(front).wrapping_sub(m.tile_y(tile))))
        .cast_signed();
    for data in &POSSIBLE_TRACKDIRS[data_index as usize] {
        let t = data.track;
        if u32::from(crate::track_func::track_to_track_bits(t).to_underlying())
            & get_rail_tracks(w, tile)
            == 0
        {
            continue;
        }
        track = t;
        break;
    }
    if !enforce_precondition(track != Track::INVALID_TRACK) {
        return false;
    }

    plan.write(&CmdRemoveSingleSignal { tile, track });
    true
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

/// `ScriptRail::GetMaintenanceCostFactor`: get the maintenance cost factor of a railtype.
pub(crate) fn get_maintenance_cost_factor(
    shared: &crate::services::Services,
    railtype: RailType,
) -> i64 {
    if !is_rail_type_available(shared, railtype) {
        return 0;
    }

    i64::from(
        crate::rail::get_rail_type_info(shared, game_rail_type(railtype)).maintenance_multiplier(),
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

/// `ScriptRail::ConvertRailType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_convert_rail_type(
    plan: &mut CommandPlan,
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
        plan,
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

/// `ScriptRail::BuildRailDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail_depot(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> u8 {
    u8::from(build_rail_depot(&script_host::world(s), tile, front, plan))
}

/// `ScriptRail::BuildRailStation`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail_station(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
    station_id: u16,
) -> u8 {
    u8::from(build_rail_station(
        &script_host::world(s),
        tile,
        direction,
        num_platforms,
        platform_length,
        StationID::from_base(station_id),
        plan,
    ))
}

/// `ScriptRail::BuildNewGRFRailStation`, with its parameters in its order as their base
/// integers; the number of plans written.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_new_grf_rail_station(
    spec_plan: &mut CommandPlan,
    default_plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    direction: RailTrack,
    num_platforms: i64,
    platform_length: i64,
    station_id: u16,
    cargo_type: u8,
    source_industry: u8,
    goal_industry: u8,
    distance: i64,
    source_station: bool,
) -> u8 {
    build_new_grf_rail_station(
        &script_host::world(s),
        &BuildNewGRFRailStation {
            tile,
            direction,
            num_platforms,
            platform_length,
            station_id: StationID::from_base(station_id),
            cargo_type: CargoType::from_base(cargo_type),
            source_industry: IndustryType::from_base(source_industry),
            goal_industry: IndustryType::from_base(goal_industry),
            distance,
            source_station,
        },
        spec_plan,
        default_plan,
    )
}

/// `ScriptRail::BuildRailWaypoint`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail_waypoint(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(build_rail_waypoint(&script_host::world(s), tile, plan))
}

/// `ScriptRail::RemoveRailWaypointTileRectangle`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_rail_waypoint_tile_rectangle(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    tile2: TileIndex,
    keep_rail: bool,
) -> u8 {
    u8::from(remove_rail_waypoint_tile_rectangle(
        &script_host::world(s),
        tile,
        tile2,
        keep_rail,
        plan,
    ))
}

/// `ScriptRail::RemoveRailStationTileRectangle`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_rail_station_tile_rectangle(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    tile2: TileIndex,
    keep_rail: bool,
) -> u8 {
    u8::from(remove_rail_station_tile_rectangle(
        &script_host::world(s),
        tile,
        tile2,
        keep_rail,
        plan,
    ))
}

/// `ScriptRail::GetRailTracks`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_tracks(s: &Services, tile: TileIndex) -> u32 {
    get_rail_tracks(&script_host::world(s), tile)
}

/// `ScriptRail::BuildRailTrack`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail_track(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    rail_track: RailTrack,
) -> u8 {
    u8::from(build_rail_track(
        &script_host::world(s),
        tile,
        rail_track,
        plan,
    ))
}

/// `ScriptRail::RemoveRailTrack`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_rail_track(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    rail_track: RailTrack,
) -> u8 {
    u8::from(remove_rail_track(
        &script_host::world(s),
        tile,
        rail_track,
        plan,
    ))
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

/// `ScriptRail::BuildRail`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_rail(
    plan: &mut CommandPlan,
    s: &Services,
    from: TileIndex,
    tile: TileIndex,
    to: TileIndex,
) -> u8 {
    u8::from(build_rail(&script_host::world(s), from, tile, to, plan))
}

/// `ScriptRail::RemoveRail`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_rail(
    plan: &mut CommandPlan,
    s: &Services,
    from: TileIndex,
    tile: TileIndex,
    to: TileIndex,
) -> u8 {
    u8::from(remove_rail(&script_host::world(s), from, tile, to, plan))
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

/// `ScriptRail::BuildSignal`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_build_signal(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
    signal: SignalType,
) -> u8 {
    u8::from(build_signal(
        &script_host::world(s),
        tile,
        front,
        signal,
        plan,
    ))
}

/// `ScriptRail::RemoveSignal`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_remove_signal(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> u8 {
    u8::from(remove_signal(&script_host::world(s), tile, front, plan))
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

/// `ScriptRail::GetMaintenanceCostFactor`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_rail_maintenance_cost_factor(
    s: &Services,
    railtype: RailType,
) -> i64 {
    get_maintenance_cost_factor(s.command.shared, railtype)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_host::test_support::{last_error, with_active_host};
    use crate::script_object::test_support::STATION_LOOKUPS;
    use crate::script_object::test_support::{COMPANY, Fixture};
    use crate::script_types::ScriptErrorType;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// How many cargo specifications the bodies read.
    static SPEC_READS: AtomicU32 = AtomicU32::new(0);
    extern "C" fn spec(_: u8) -> *const crate::cargotype::CargoSpec {
        SPEC_READS.fetch_add(1, Ordering::Relaxed);
        std::ptr::NonNull::dangling().as_ptr()
    }
    extern "C" fn bitnum(_: *const crate::cargotype::CargoSpec) -> u8 {
        0
    }

    /// `BuildNewGRFRailStation`'s arguments that pass every precondition before its four
    /// last ones, with `f`'s changes.
    fn args(f: impl FnOnce(&mut BuildNewGRFRailStation)) -> BuildNewGRFRailStation {
        let mut args = BuildNewGRFRailStation {
            tile: TileIndex::from_base(10 * 64 + 10),
            direction: RailTrack::RAILTRACK_NW_SE,
            num_platforms: 2,
            platform_length: 3,
            station_id: STATION_NEW,
            cargo_type: CargoType::from_base(4),
            source_industry: INDUSTRYTYPE_UNKNOWN,
            goal_industry: INDUSTRYTYPE_TOWN,
            distance: 20,
            source_station: true,
        };
        f(&mut args);
        args
    }

    /// Each of the station, cargo, source and goal preconditions refuses with
    /// `ERR_PRECONDITION_FAILED` and writes no plan; a refused station is decided before the
    /// cargo is read.
    #[test]
    fn each_of_the_last_four_preconditions_refuses_in_order() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let fixture = Fixture::new();
        let w = fixture.world();
        let mut table = crate::cargo_registry::TEST_TABLE;
        table.spec = spec;
        table.bitnum = bitnum;
        crate::cargo_registry::install_test_table(table);
        // Industry type 0's specification is not enabled.
        let disabled = IndustryType::from_base(0);
        let cases: [(BuildNewGRFRailStation, u32, u32); 4] = [
            (args(|a| a.station_id = StationID::from_base(5)), 1, 0),
            (args(|a| a.cargo_type = CargoType::NUM_CARGO), 0, 0),
            (args(|a| a.source_industry = disabled), 0, 1),
            (args(|a| a.goal_industry = disabled), 0, 1),
        ];
        for (args, lookups, spec_reads) in cases {
            STATION_LOOKUPS.store(0, Ordering::Relaxed);
            SPEC_READS.store(0, Ordering::Relaxed);
            with_active_host(COMPANY, || {
                let mut spec_plan = CommandPlan::new();
                let mut default_plan = CommandPlan::new();
                assert_eq!(
                    build_new_grf_rail_station(&w, &args, &mut spec_plan, &mut default_plan),
                    0
                );
                assert_eq!(last_error(), ScriptErrorType::ERR_PRECONDITION_FAILED);
                assert!(spec_plan.packed().is_empty() && default_plan.packed().is_empty());
            });
            assert_eq!(STATION_LOOKUPS.load(Ordering::Relaxed), lookups);
            assert_eq!(SPEC_READS.load(Ordering::Relaxed), spec_reads);
        }
        crate::cargo_registry::clear_test_labels();
    }
}
