/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build tunnels (`script_tunnel.cpp`): the tunnel tile queries, the
//! other tunnel end, the `BuildTunnel` preconditions and the road pieces connecting a built
//! road tunnel. The module contract is `script_tile.rs`'s.

use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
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
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::transport_type::TransportType;
use crate::tunnelbridge_cmd::CmdBuildTunnel;

/// `ScriptTunnel::IsTunnelTile`: check whether the tile is an entrance to a tunnel.
pub(crate) fn is_tunnel_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    w.is_tunnel_tile(tile)
}

/// `ScriptTunnel::GetOtherTunnelEnd`: get the tile that exits on the other end of a (would
/// be) tunnel starting at tile.
pub(crate) fn get_other_tunnel_end(w: &World<'_>, mut tile: TileIndex) -> TileIndex {
    if !w.is_valid_tile(tile) {
        return TileIndex::INVALID_TILE;
    }

    /* If it's a tunnel already, take the easy way out! */
    if is_tunnel_tile(w, tile) {
        return w.get_other_tunnel_end(tile);
    }

    let (start_tileh, start_z) = w.tile_slope_z(tile);
    let direction = crate::slope_func::get_inclined_slope_direction(start_tileh);
    if direction == DiagDirection::INVALID_DIAGDIR {
        return TileIndex::INVALID_TILE;
    }

    let delta = w.dimensions.tile_offs_by_diag_dir(direction);
    loop {
        tile += delta;
        if !w.is_valid_tile(tile) {
            return TileIndex::INVALID_TILE;
        }

        let (_, end_z) = w.tile_slope_z(tile);
        if start_z == end_z {
            break;
        }
    }

    tile
}

/// `ScriptTunnel::BuildTunnel`: builds a tunnel starting at start. For road, the two
/// continuations build the road pieces at both ends.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "BuildTunnel's SetCallbackVariable(0, start.base()) and its script types passed to the uint8_t road_rail_type"
)]
pub(crate) fn build_tunnel(
    w: &World<'_>,
    vehicle_type: VehicleType,
    start: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start)) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type == VehicleType::VT_RAIL || vehicle_type == VehicleType::VT_ROAD,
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

    if vehicle_type == VehicleType::VT_RAIL {
        /* For rail we do nothing special */
        plan.write(&CmdBuildTunnel {
            start_tile: start,
            transport_type: TransportType::TRANSPORT_RAIL,
            road_rail_type: crate::script_rail::current_rail_type().to_underlying(),
        });
    } else {
        script_host::set_callback_variable(0, start.base() as i32);
        plan.write_with_callback(&CmdBuildTunnel {
            start_tile: start,
            transport_type: TransportType::TRANSPORT_ROAD,
            road_rail_type: crate::script_road::game_road_type(
                crate::script_road::get_current_road_type(),
            )
            .to_underlying(),
        });
    }
    true
}

/// `ScriptTunnel::_BuildTunnelRoad1`: internal function to help `BuildTunnel` in case of road.
#[allow(
    clippy::cast_sign_loss,
    reason = "_BuildTunnelRoad1's TileIndex(ScriptObject::GetCallbackVariable(0))"
)]
pub(crate) fn _build_tunnel_road1(w: &World<'_>, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }

    /* Build the piece of road on the 'start' side of the tunnel */
    let end = TileIndex::from_base(script_host::get_callback_variable(0) as u32);
    let start = get_other_tunnel_end(w, end);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1);

    plan.write_with_callback(&CmdBuildRoad {
        tile: start + w.dimensions.tile_offs_by_diag_dir(dir_1),
        pieces: crate::road_func::diag_dir_to_road_bits(dir_2),
        rt: script_host::get_road_type(),
        toggle_drd: DisallowedRoadDirections::DRD_NONE,
        town_id: TownID::Invalid,
    });
    true
}

/// `ScriptTunnel::_BuildTunnelRoad2`: internal function to help `BuildTunnel` in case of road.
#[allow(
    clippy::cast_sign_loss,
    reason = "_BuildTunnelRoad2's TileIndex(ScriptObject::GetCallbackVariable(0))"
)]
pub(crate) fn _build_tunnel_road2(w: &World<'_>, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }

    /* Build the piece of road on the 'end' side of the tunnel */
    let end = TileIndex::from_base(script_host::get_callback_variable(0) as u32);
    let start = get_other_tunnel_end(w, end);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1);

    plan.write(&CmdBuildRoad {
        tile: end + w.dimensions.tile_offs_by_diag_dir(dir_2),
        pieces: crate::road_func::diag_dir_to_road_bits(dir_1),
        rt: script_host::get_road_type(),
        toggle_drd: DisallowedRoadDirections::DRD_NONE,
        town_id: TownID::Invalid,
    });
    true
}

/// `ScriptTunnel::RemoveTunnel`: remove the tunnel on the given tile.
pub(crate) fn remove_tunnel(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(is_tunnel_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

// The exports below are the native `ScriptTunnel` facade's shims: each builds the entry's
// `World` and calls the body. `script_tunnel.hpp` and `script_tunnel.cpp` pass tiles and
// script enums as their base integers and read the results back the same way.

/// `ScriptTunnel::IsTunnelTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_is_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_tunnel_tile(&script_host::world(s), tile))
}

/// `ScriptTunnel::GetOtherTunnelEnd`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_other_end(s: &Services, tile: TileIndex) -> u32 {
    get_other_tunnel_end(&script_host::world(s), tile).base()
}

/// `ScriptTunnel::BuildTunnel`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build_tunnel(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_type: VehicleType,
    start: TileIndex,
) -> u8 {
    u8::from(build_tunnel(
        &script_host::world(s),
        vehicle_type,
        start,
        plan,
    ))
}

/// `ScriptTunnel::_BuildTunnelRoad1`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildTunnelRoad1`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build_tunnel_road1(
    plan: &mut CommandPlan,
    s: &Services,
) -> u8 {
    u8::from(_build_tunnel_road1(&script_host::world(s), plan))
}

/// `ScriptTunnel::_BuildTunnelRoad2`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildTunnelRoad2`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build_tunnel_road2(
    plan: &mut CommandPlan,
    s: &Services,
) -> u8 {
    u8::from(_build_tunnel_road2(&script_host::world(s), plan))
}

/// `ScriptTunnel::RemoveTunnel`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_remove_tunnel(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_tunnel(&script_host::world(s), tile, plan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_host::test_support::{callback_values, with_active_host};
    use crate::script_object::packed;
    use crate::script_object::test_support::{COMPANY, Fixture};

    /// `BuildTunnel` for road sets the one callback variable to the start and plans the tunnel
    /// with the road continuation; rail sets none and takes no callback.
    #[test]
    fn road_tunnels_take_the_continuation_and_set_the_start() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let fixture = Fixture::new();
        let w = fixture.world();
        let start = TileIndex::from_base(10 * 64 + 10);
        let tunnel = |transport_type| CmdBuildTunnel {
            start_tile: start,
            transport_type,
            road_rail_type: 0,
        };
        with_active_host(COMPANY, || {
            let mut plan = CommandPlan::new();
            assert!(build_tunnel(&w, VehicleType::VT_ROAD, start, &mut plan));
            assert!(plan.use_callback);
            assert_eq!(
                plan.packed(),
                packed(&tunnel(TransportType::TRANSPORT_ROAD))
            );
            assert_eq!(callback_values(), [start.base().cast_signed()]);
        });
        with_active_host(COMPANY, || {
            let mut plan = CommandPlan::new();
            assert!(build_tunnel(&w, VehicleType::VT_RAIL, start, &mut plan));
            assert!(!plan.use_callback);
            assert_eq!(
                plan.packed(),
                packed(&tunnel(TransportType::TRANSPORT_RAIL))
            );
            assert!(callback_values().is_empty());
        });
    }
}
