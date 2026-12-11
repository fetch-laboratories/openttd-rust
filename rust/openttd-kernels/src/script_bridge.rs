/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build bridges (`script_bridge.cpp`): bridge specifications and
//! lengths, the bridge tile queries, the `BuildBridge` preconditions and the road pieces
//! connecting a built road bridge. The module contract is `script_tile.rs`'s. The bridge
//! specifications stay in C++ and are read through the tunnel/bridge command table at each
//! original call.

use crate::bridge_type::BridgeType;
use crate::direction_func::reverse_diag_dir;
use crate::economy_type::Price;
use crate::map_func::World;
use crate::road_type::RoadBits;
use crate::script_error::enforce_precondition;
use crate::script_host::{self, Services};
use crate::script_vehicle::VehicleType;
use crate::tile_type::TileIndex;
use crate::tunnelbridge_cmd::TunnelBridgeServices;

/// `ScriptBridge::IsValidBridge`: checks whether the given bridge type is valid.
pub(crate) fn is_valid_bridge(tb: &TunnelBridgeServices, bridge_type: BridgeType) -> bool {
    bridge_type < crate::bridge::MAX_BRIDGES
        && (tb.availability)(bridge_type).avail_year
            <= crate::timer_game_common::calendar_year().base()
}

/// `ScriptBridge::IsBridgeTile`: checks whether the given tile is actually a bridge start or
/// end tile.
pub(crate) fn is_bridge_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    w.is_bridge_tile(tile)
}

/// `ScriptBridge::GetBridgeType`: get the `BridgeType` of a bridge on a tile, or
/// `(BridgeType)-1` for any other tile.
pub(crate) fn get_bridge_type(w: &World<'_>, tile: TileIndex) -> BridgeType {
    if !is_bridge_tile(w, tile) {
        return BridgeType::MAX;
    }
    w.get_bridge_type(tile)
}

/// `ScriptBridge::BuildBridge`'s preconditions after the native mode check.
pub(crate) fn build_bridge(
    w: &World<'_>,
    vehicle_type: VehicleType,
    start: TileIndex,
    end: TileIndex,
) -> bool {
    let m = w.dimensions;
    if !enforce_precondition(start != end) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start) && w.is_valid_tile(end)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(start) == m.tile_x(end) || m.tile_y(start) == m.tile_y(end)) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type == VehicleType::VT_ROAD
            || vehicle_type == VehicleType::VT_RAIL
            || vehicle_type == VehicleType::VT_WATER,
    ) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type != VehicleType::VT_RAIL
            || crate::script_rail::is_rail_type_available(
                w.shared,
                crate::script_rail::get_current_rail_type(),
            ),
    ) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type != VehicleType::VT_ROAD
            || crate::script_road::is_road_type_available(
                w.shared,
                crate::script_road::get_current_road_type(),
            ),
    ) {
        return false;
    }
    enforce_precondition(
        crate::script_companymode::is_valid(w.shared) || vehicle_type == VehicleType::VT_ROAD,
    )
}

/// `ScriptBridge::_BuildBridgeRoad1`'s arguments after the native mode check: build the piece
/// of road on the 'start' side of the bridge. Returns the tile the command takes and writes
/// its road bits.
pub(crate) fn _build_bridge_road1(
    w: &World<'_>,
    end: TileIndex,
    start: TileIndex,
    road_bits: &mut RoadBits,
) -> TileIndex {
    /* Build the piece of road on the 'start' side of the bridge */
    let check = |ok| w.check(ok);
    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1, check);

    *road_bits = crate::road_func::diag_dir_to_road_bits(dir_2, check);
    start + w.dimensions.tile_offs_by_diag_dir(dir_1, check)
}

/// `ScriptBridge::_BuildBridgeRoad2`'s arguments after the native mode check: build the piece
/// of road on the 'end' side of the bridge. Returns the tile the command takes and writes its
/// road bits.
pub(crate) fn _build_bridge_road2(
    w: &World<'_>,
    end: TileIndex,
    start: TileIndex,
    road_bits: &mut RoadBits,
) -> TileIndex {
    /* Build the piece of road on the 'end' side of the bridge */
    let check = |ok| w.check(ok);
    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1, check);

    *road_bits = crate::road_func::diag_dir_to_road_bits(dir_1, check);
    end + w.dimensions.tile_offs_by_diag_dir(dir_2, check)
}

/// `ScriptBridge::GetMaxSpeed`: get the maximum speed of a bridge, in km-ish/h.
pub(crate) fn get_max_speed(tb: &TunnelBridgeServices, bridge_type: BridgeType) -> i64 {
    if !is_valid_bridge(tb, bridge_type) {
        return -1;
    }

    i64::from((tb.speed)(bridge_type)) // km-ish/h
}

/// `ScriptBridge::GetPrice`: get the new cost of a bridge, excluding the road and/or rail, in
/// saturating `Money` arithmetic.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptBridge::GetPrice passes the clamped SQInteger length to CalcBridgeLenCostFactor's int"
)]
pub(crate) fn get_price(tb: &TunnelBridgeServices, bridge_type: BridgeType, length: i64) -> i64 {
    if !is_valid_bridge(tb, bridge_type) {
        return -1;
    }

    let length = length.clamp(0, i64::from(i32::MAX));

    i64::from(crate::bridge::calc_bridge_len_cost_factor(length as i32))
        .saturating_mul(crate::company::price(Price::PR_BUILD_BRIDGE))
        .saturating_mul(i64::from((tb.price)(bridge_type)))
        >> 8
}

/// `ScriptBridge::GetMaxLength`: get the maximum length of a bridge.
pub(crate) fn get_max_length(
    shared: &crate::services::Services,
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
) -> i64 {
    if !is_valid_bridge(tb, bridge_type) {
        return -1;
    }

    i64::from(
        (tb.availability)(bridge_type)
            .max_length
            .min(shared.settings().max_bridge_length()),
    ) + 2
}

/// `ScriptBridge::GetMinLength`: get the minimum length of a bridge.
pub(crate) fn get_min_length(tb: &TunnelBridgeServices, bridge_type: BridgeType) -> i64 {
    if !is_valid_bridge(tb, bridge_type) {
        return -1;
    }

    i64::from((tb.availability)(bridge_type).min_length) + 2
}

/// `ScriptBridge::GetOtherBridgeEnd`: get the tile that is on the other end of a bridge
/// starting at tile.
pub(crate) fn get_other_bridge_end(w: &World<'_>, tile: TileIndex) -> TileIndex {
    if !w.is_valid_tile(tile) {
        return TileIndex::INVALID;
    }
    if !is_bridge_tile(w, tile) {
        return TileIndex::INVALID;
    }

    w.get_other_bridge_end(tile)
}

// The exports below are the native `ScriptBridge` facade's shims: each builds the entry's
// `World` and calls the body. `script_bridge.hpp` and `script_bridge.cpp` pass tiles and
// script enums as their base integers and read the results back the same way.

/// `ScriptBridge::IsValidBridge`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_is_valid(
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
) -> u8 {
    u8::from(is_valid_bridge(tb, bridge_type))
}

/// `ScriptBridge::IsBridgeTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_is_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_bridge_tile(&script_host::world(s), tile))
}

/// `ScriptBridge::GetBridgeType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_type(s: &Services, tile: TileIndex) -> BridgeType {
    get_bridge_type(&script_host::world(s), tile)
}

/// `ScriptBridge::BuildBridge`'s preconditions, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build(
    s: &Services,
    vehicle_type: VehicleType,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_bridge(
        &script_host::world(s),
        vehicle_type,
        start,
        end,
    ))
}

/// `ScriptBridge::_BuildBridgeRoad1`'s tile, with its road bits written in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildBridgeRoad1`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build_bridge_road1(
    s: &Services,
    end: TileIndex,
    start: TileIndex,
    road_bits: &mut RoadBits,
) -> u32 {
    _build_bridge_road1(&script_host::world(s), end, start, road_bits).base()
}

/// `ScriptBridge::_BuildBridgeRoad2`'s tile, with its road bits written in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildBridgeRoad2`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build_bridge_road2(
    s: &Services,
    end: TileIndex,
    start: TileIndex,
    road_bits: &mut RoadBits,
) -> u32 {
    _build_bridge_road2(&script_host::world(s), end, start, road_bits).base()
}

/// `ScriptBridge::GetMaxSpeed`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_max_speed(
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
) -> i64 {
    get_max_speed(tb, bridge_type)
}

/// `ScriptBridge::GetPrice`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_price(
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
    length: i64,
) -> i64 {
    get_price(tb, bridge_type, length)
}

/// `ScriptBridge::GetMaxLength`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_max_length(
    s: &Services,
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
) -> i64 {
    get_max_length(s.command.shared, tb, bridge_type)
}

/// `ScriptBridge::GetMinLength`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_min_length(
    tb: &TunnelBridgeServices,
    bridge_type: BridgeType,
) -> i64 {
    get_min_length(tb, bridge_type)
}

/// `ScriptBridge::GetOtherBridgeEnd`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_other_end(s: &Services, tile: TileIndex) -> u32 {
    get_other_bridge_end(&script_host::world(s), tile).base()
}
