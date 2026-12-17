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
use crate::landscape_cmd::CmdLandscapeClear;
use crate::map_func::World;
use crate::road_cmd::CmdBuildRoad;
use crate::road_type::DisallowedRoadDirections;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_object::CommandPlan;
use crate::script_vehicle::VehicleType;
use crate::services_assert::not_reached;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::transport_type::TransportType;
use crate::tunnelbridge_cmd::CmdBuildBridge;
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

/// `ScriptBridge::BuildBridge`: build a bridge from one side of the river to the other side.
/// For road, the two continuations build the road pieces at both ends.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "BuildBridge's SetCallbackVariable(index, tile.base()) and its script types passed to the uint8_t road_rail_type"
)]
pub(crate) fn build_bridge(
    w: &World<'_>,
    vehicle_type: VehicleType,
    bridge_type: BridgeType,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }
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
    if !enforce_precondition(
        crate::script_companymode::is_valid(w.shared) || vehicle_type == VehicleType::VT_ROAD,
    ) {
        return false;
    }

    match vehicle_type {
        VehicleType::VT_ROAD => {
            script_host::set_callback_variable(0, start.base() as i32);
            script_host::set_callback_variable(1, end.base() as i32);
            plan.write_with_callback(&CmdBuildBridge {
                tile_end: end,
                tile_start: start,
                transport_type: TransportType::TRANSPORT_ROAD,
                bridge_type,
                road_rail_type: crate::script_road::game_road_type(
                    crate::script_road::get_current_road_type(),
                )
                .to_underlying(),
            });
        }
        VehicleType::VT_RAIL => plan.write(&CmdBuildBridge {
            tile_end: end,
            tile_start: start,
            transport_type: TransportType::TRANSPORT_RAIL,
            bridge_type,
            road_rail_type: crate::script_rail::current_rail_type().to_underlying(),
        }),
        VehicleType::VT_WATER => plan.write(&CmdBuildBridge {
            tile_end: end,
            tile_start: start,
            transport_type: TransportType::TRANSPORT_WATER,
            bridge_type,
            road_rail_type: 0,
        }),
        _ => not_reached(),
    }
    true
}

/// `ScriptBridge::_BuildBridgeRoad1`: internal function to help `BuildBridge` in case of road.
#[allow(
    clippy::cast_sign_loss,
    reason = "_BuildBridgeRoad1's TileIndex(ScriptObject::GetCallbackVariable(index))"
)]
pub(crate) fn _build_bridge_road1(w: &World<'_>, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }

    /* Build the piece of road on the 'start' side of the bridge */
    let end = TileIndex::from_base(script_host::get_callback_variable(0) as u32);
    let start = TileIndex::from_base(script_host::get_callback_variable(1) as u32);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1);

    plan.write_with_callback(&CmdBuildRoad {
        tile: start + w.dimensions.tile_offs_by_diag_dir(dir_1),
        pieces: crate::road_func::diag_dir_to_road_bits(dir_2),
        rt: crate::script_road::game_road_type(crate::script_road::get_current_road_type()),
        toggle_drd: DisallowedRoadDirections::DRD_NONE,
        town_id: TownID::Invalid,
    });
    true
}

/// `ScriptBridge::_BuildBridgeRoad2`: internal function to help `BuildBridge` in case of road.
#[allow(
    clippy::cast_sign_loss,
    reason = "_BuildBridgeRoad2's TileIndex(ScriptObject::GetCallbackVariable(index))"
)]
pub(crate) fn _build_bridge_road2(w: &World<'_>, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }

    /* Build the piece of road on the 'end' side of the bridge */
    let end = TileIndex::from_base(script_host::get_callback_variable(0) as u32);
    let start = TileIndex::from_base(script_host::get_callback_variable(1) as u32);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1);

    plan.write(&CmdBuildRoad {
        tile: end + w.dimensions.tile_offs_by_diag_dir(dir_2),
        pieces: crate::road_func::diag_dir_to_road_bits(dir_1),
        rt: crate::script_road::game_road_type(crate::script_road::get_current_road_type()),
        toggle_drd: DisallowedRoadDirections::DRD_NONE,
        town_id: TownID::Invalid,
    });
    true
}

/// `ScriptBridge::RemoveBridge`: remove the bridge on the given tile.
pub(crate) fn remove_bridge(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(is_bridge_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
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
        return TileIndex::INVALID_TILE;
    }
    if !is_bridge_tile(w, tile) {
        return TileIndex::INVALID_TILE;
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

/// `ScriptBridge::BuildBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build_bridge(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_type: VehicleType,
    bridge_type: BridgeType,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_bridge(
        &script_host::world(s),
        vehicle_type,
        bridge_type,
        start,
        end,
        plan,
    ))
}

/// `ScriptBridge::_BuildBridgeRoad1`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildBridgeRoad1`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build_bridge_road1(
    plan: &mut CommandPlan,
    s: &Services,
) -> u8 {
    u8::from(_build_bridge_road1(&script_host::world(s), plan))
}

/// `ScriptBridge::_BuildBridgeRoad2`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildBridgeRoad2`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_build_bridge_road2(
    plan: &mut CommandPlan,
    s: &Services,
) -> u8 {
    u8::from(_build_bridge_road2(&script_host::world(s), plan))
}

/// `ScriptBridge::RemoveBridge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_bridge_remove_bridge(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_bridge(&script_host::world(s), tile, plan))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_host::test_support::{callback_values, last_error, with_active_host};
    use crate::script_object::packed;
    use crate::script_object::test_support::{COMPANY, Fixture};
    use crate::script_types::ScriptErrorType;

    /// The fixture map's tiles at (10, 10) and (14, 10): a bridge's start and end in one row.
    const START: TileIndex = TileIndex::from_base(10 * 64 + 10);
    const END: TileIndex = TileIndex::from_base(10 * 64 + 14);

    /// `BuildBridge` for road sets both callback variables, start then end, and plans the
    /// bridge with the road continuation; rail and water set neither and take no callback.
    /// The road pieces read the two variables, the first as their `end` and the second as their
    /// `start`, as the original names them: the first piece plans the road beyond the bridge's
    /// end head with the second piece as its continuation, and the second plans the road
    /// before the bridge's start head with none.
    #[test]
    #[allow(
        clippy::used_underscore_items,
        reason = "the original's `_BuildBridgeRoad1` and `_BuildBridgeRoad2`"
    )]
    fn road_bridges_take_the_continuations_and_set_both_variables() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let fixture = Fixture::new();
        let w = fixture.world();
        let bridge = |transport_type, road_rail_type| CmdBuildBridge {
            tile_end: END,
            tile_start: START,
            transport_type,
            bridge_type: 7,
            road_rail_type,
        };
        with_active_host(COMPANY, || {
            let mut plan = CommandPlan::new();
            assert!(build_bridge(
                &w,
                VehicleType::VT_ROAD,
                7,
                START,
                END,
                &mut plan
            ));
            assert!(plan.use_callback);
            assert_eq!(
                plan.packed(),
                packed(&bridge(TransportType::TRANSPORT_ROAD, 0))
            );
            assert_eq!(
                callback_values(),
                [START.base().cast_signed(), END.base().cast_signed()]
            );

            let mut plan = CommandPlan::new();
            assert!(_build_bridge_road1(&w, &mut plan));
            assert!(plan.use_callback);
            assert_eq!(
                plan.packed(),
                packed(&CmdBuildRoad {
                    tile: TileIndex::from_base(10 * 64 + 15),
                    pieces: crate::road_type::RoadBits::ROAD_NE,
                    rt: crate::road_type::RoadType::ROADTYPE_ROAD,
                    toggle_drd: DisallowedRoadDirections::DRD_NONE,
                    town_id: TownID::Invalid,
                })
            );

            let mut plan = CommandPlan::new();
            assert!(_build_bridge_road2(&w, &mut plan));
            assert!(!plan.use_callback);
            assert_eq!(
                plan.packed(),
                packed(&CmdBuildRoad {
                    tile: TileIndex::from_base(10 * 64 + 9),
                    pieces: crate::road_type::RoadBits::ROAD_SW,
                    rt: crate::road_type::RoadType::ROADTYPE_ROAD,
                    toggle_drd: DisallowedRoadDirections::DRD_NONE,
                    town_id: TownID::Invalid,
                })
            );
            assert_eq!(last_error(), ScriptErrorType::ERR_NONE);
        });
        for (vehicle_type, transport_type) in [
            (VehicleType::VT_RAIL, TransportType::TRANSPORT_RAIL),
            (VehicleType::VT_WATER, TransportType::TRANSPORT_WATER),
        ] {
            with_active_host(COMPANY, || {
                let mut plan = CommandPlan::new();
                assert!(build_bridge(&w, vehicle_type, 7, START, END, &mut plan));
                assert!(!plan.use_callback);
                assert_eq!(plan.packed(), packed(&bridge(transport_type, 0)));
                assert_eq!(callback_values(), []);
            });
        }
    }
}
