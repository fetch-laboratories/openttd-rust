/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Graphical user interface for bridge construction (`bridge_gui.cpp`), as far as it needs the core
//! alone: the callback of the command, and what the window lists. The window stands in
//! `bridge_gui.rs` of `openttd-gui`.

use crate::bridge::{MAX_BRIDGES, calc_bridge_len_cost_factor, get_bridge_spec};
use crate::bridge_type::BridgeType;
use crate::command::{PostedCommand, with_costs};
use crate::command_func::command_flags_to_dc_flags;
use crate::command_type::{CommandFlags, Commands, DoCommandFlag, DoCommandFlags};
use crate::company::price;
use crate::direction_func::reverse_diag_dir;
use crate::economy_type::Price;
use crate::endian_buffer::PackCommand;
use crate::error::show_command_error;
use crate::map_func::World;
use crate::overflowsafe_type::{add_i64, mul_i64};
use crate::rail::rail_build_cost;
use crate::rail_type::RailType;
use crate::road::availability::road_type_is_road;
use crate::road::road_build_cost;
use crate::road_gui::connect_road_to_structure;
use crate::road_type::RoadType;
use crate::services::Cost;
use crate::services_assert::shared;
use crate::settings_type::settings_client;
use crate::sortlist_type::GUIList;
use crate::sound::snd_play_tile_fx;
use crate::sound_type::SoundFx;
use crate::strings_func::get_encoded_string;
use crate::table::strings::STR_ERROR_CAN_T_BUILD_BRIDGE_HERE;
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::transport_type::TransportType;
use crate::tunnelbridge_cmd::{CmdBuildBridge, check_bridge_availability};

/// `BuildBridgeData`: carriage for the data we need if we want to build a bridge. Its `BridgeSpec`
/// is that of the index.
#[derive(Clone, Copy, Debug)]
pub struct BuildBridgeData {
    /// The type of the bridge.
    pub index: BridgeType,
    /// What it costs, a `Money`.
    pub cost: i64,
}

/// `CcBuildBridge`: callback executed after a build bridge CMD has been called.
///
/// `result` is whether the build succeeded, `end_tile` the end tile of the bridge, `tile_start` its
/// start tile, and `transport_type` the transport type.
pub(crate) fn cc_build_bridge(
    _: Commands,
    result: Cost<'_>,
    end_tile: TileIndex,
    tile_start: TileIndex,
    transport_type: TransportType,
    _: BridgeType,
    _: u8,
) {
    if result.failed() {
        return;
    }
    if settings_client().sound.confirm.get() {
        let sound = SoundFx::SND_27_CONSTRUCTION_BRIDGE;
        snd_play_tile_fx(shared(), sound.into(), end_tile);
    }

    if transport_type == TransportType::TRANSPORT_ROAD {
        let world = World::new(shared());
        for tile in [end_tile, tile_start] {
            let direction = reverse_diag_dir(world.get_tunnel_bridge_direction(tile));
            connect_road_to_structure(&world, tile, direction);
        }
    }
}

/// `CheckBridgeAvailability(bridge_type, bridge_len).Succeeded()`: is a bridge of the specified type
/// and length available?
#[must_use]
pub fn is_bridge_available(bridge_type: BridgeType, bridge_len: u32) -> bool {
    with_costs(crate::command_post::command().cost, |[result]| {
        check_bridge_availability(result, bridge_type, bridge_len, DoCommandFlags::EMPTY);
        result.succeeded()
    })
}

/// The cost of the rails, roads and tram tracks on a new bridge of `length` tiles with its ramps,
/// which starts at `start`.
fn infrastructure_cost(bridge: &CmdBuildBridge, length: u32) -> i64 {
    match bridge.transport_type {
        TransportType::TRANSPORT_ROAD => {
            /* In case we add a new road type as well, we must be aware of those costs. */
            let mut road_rt = RoadType::INVALID_ROADTYPE;
            let mut tram_rt = RoadType::INVALID_ROADTYPE;
            let world = World::new(shared());
            let start = bridge.tile_start;
            if world.is_bridge_tile(start) {
                road_rt = world.get_road_type_road(start);
                tram_rt = world.get_road_type_tram(start);
            }
            let roadtype = RoadType::from_underlying(bridge.road_rail_type);
            if road_type_is_road(roadtype) {
                road_rt = roadtype;
            } else {
                tram_rt = roadtype;
            }

            let pieces = length.wrapping_mul(2).cast_signed();
            let mut infra_cost = 0;
            for rt in [road_rt, tram_rt] {
                if rt != RoadType::INVALID_ROADTYPE {
                    let mut cost = road_build_cost(rt);
                    mul_i64(&mut cost, pieces);
                    add_i64(&mut infra_cost, cost);
                }
            }
            infra_cost
        }
        TransportType::TRANSPORT_RAIL => {
            let railtype = RailType::from_underlying(bridge.road_rail_type);
            let mut infra_cost = rail_build_cost(railtype);
            mul_i64(&mut infra_cost, length.cast_signed());
            infra_cost
        }
        _ => 0,
    }
}

/// The part of `ShowBuildBridgeWindow` that finds the bridges for the window: those that can be
/// built where `bridge` is, whose type is 0, and what each costs. If there are none this shows why.
///
/// `bridge_len` is the bridge length without ramps.
#[must_use]
pub fn list_buildable_bridges(
    bridge: CmdBuildBridge,
    bridge_len: u32,
) -> Option<GUIList<BuildBridgeData>> {
    let s = crate::command_post::command();
    let cmd_flags = CommandFlags::from_base((s.command_flags)(CmdBuildBridge::CMD.to_underlying()));
    let flags = command_flags_to_dc_flags(cmd_flags).set(DoCommandFlag::QueryCost);

    /* only query bridge building possibility once, result is the same for all bridges!
     * returns CMD_ERROR on failure, and price on success */
    bridge.run(flags, |ret, ()| {
        with_costs(s.cost, |[type_check]| {
            let mut bl = GUIList::new();
            let mut error = ret;
            if !ret.failed() {
                /* check which bridges can be built */
                let length = bridge_len.wrapping_add(2);
                let tot_bridgedata_len = calc_bridge_len_cost_factor(length.cast_signed());
                let infra_cost = infrastructure_cost(&bridge, length);

                /* loop for all bridgetypes */
                for index in 0..MAX_BRIDGES {
                    check_bridge_availability(type_check, index, bridge_len, DoCommandFlags::EMPTY);
                    if type_check.succeeded() {
                        /* bridge is accepted, add to list */
                        /* Add to terraforming & bulldozing costs the cost of the
                         * bridge itself (not computed with DoCommandFlag::QueryCost) */
                        let mut itself = price(Price::PR_BUILD_BRIDGE);
                        mul_i64(&mut itself, tot_bridgedata_len);
                        mul_i64(&mut itself, get_bridge_spec(index).price().into());
                        let mut cost = ret.get_cost();
                        add_i64(&mut cost, itself >> 8);
                        add_i64(&mut cost, infra_cost);
                        bl.push(BuildBridgeData { index, cost });
                    }
                }
                /* give error cause if no bridges available here*/
                error = type_check;
            }

            if !bl.is_empty() {
                return Some(bl);
            }
            let map = shared().map();
            let end = bridge.tile_end;
            show_command_error(
                &get_encoded_string(STR_ERROR_CAN_T_BUILD_BRIDGE_HERE, &[]),
                map.tile_x(end).wrapping_mul(TILE_SIZE).cast_signed(),
                map.tile_y(end).wrapping_mul(TILE_SIZE).cast_signed(),
                error,
            );
            None
        })
    })
}
