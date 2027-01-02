/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tile-kind ownership dispatch over immutable tables. Three distinct constructed native costs and
//! the road context belong to the outer C++ frame; AI startup stays in C++.
#![allow(unsafe_code, missing_docs, clippy::too_many_arguments)]
use crate::company_type::{CompanyID, Owner};
use crate::tile_type::{TileIndex, TileType};
use crate::{industry, objects, rail_cmd, road_cmd, services, station_cmd, water_cmd};

crate::abi::service_table! {
    fn abi_service_table;
    "OpenTTDTileOwnerServices" ["tile_owner"] => pub struct Services {
        pub industry: *const industry::TileServices,
        pub objects: *const objects::ObjectServices,
        pub rail: *const rail_cmd::RailCommandServices,
        pub shared: *const services::Services,
        pub station: *const station_cmd::CommandServicesTable,
        pub tunnel_bridge: *const crate::tunnelbridge_cmd::TunnelBridgeServices,
        pub water: *const water_cmd::WaterCommandServices,
    }
}
#[repr(C)]
pub struct Context {
    pub services: *const Services,
    pub cost: *mut crate::command_type::CommandCost,
    pub ret: *mut crate::command_type::CommandCost,
    pub error: *mut crate::command_type::CommandCost,
    pub road: *const road_cmd::CommandContext,
}
/// `RustTileOwnerContext`: runs `body` with the context a change of tile owners takes, its three
/// scratch results constructed in order and destroyed in reverse.
pub(crate) fn with_context<T>(body: impl FnOnce(&Context) -> T) -> T {
    crate::command::with_costs(|[cost, ret, error]| {
        let cost = std::ptr::from_mut(cost);
        let ret = std::ptr::from_mut(ret);
        let error = std::ptr::from_mut(error);
        let road = road_cmd::CommandContext {
            services: crate::command_post::roads(),
            cost,
            ret,
        };
        body(&Context {
            services: crate::command_post::tile_owners(),
            cost,
            ret,
            error,
            road: &raw const road,
        })
    })
}
/// `ChangeTileOwner`: change the owner of a tile from `old_owner` to `new_owner`, through
/// the tile type's `change_tile_owner_proc`, retaining each original named tile handler.
///
/// # Safety
/// Tables and exclusive native scratch outlive the synchronous serialized call.
/// Slots may be reused only after a nested owner has returned.
pub(crate) unsafe fn change_tile_owner(
    context: &Context,
    tile: TileIndex,
    old_owner: Owner,
    new_owner: Owner,
) {
    let (tile, old, new) = (tile.base(), old_owner.base(), new_owner.base());
    // SAFETY: The native outer frame supplies the canonical tables and live slots.
    // `context.cost`/`context.ret` intentionally alias `context.road->{cost, ret}`
    // (`tile_owner_services.h`), so each arm borrows only its selected pair.
    unsafe {
        let s = &*context.services;
        match crate::map_func::World::new(&*s.shared).kind(TileIndex::from_base(tile)) {
            // `ChangeTileOwner_Clear`, and `ChangeTileOwner_Town`, `_Trees` and `_Void`, which are
            // not used: none changes anything.
            TileType::MP_CLEAR | TileType::MP_HOUSE | TileType::MP_TREES | TileType::MP_VOID => {}
            TileType::MP_RAILWAY => {
                rail_cmd::change_tile_owner_track(
                    s.rail,
                    &mut *context.cost,
                    TileIndex::from_base(tile),
                    old_owner,
                    new_owner,
                );
            }
            TileType::MP_ROAD => {
                let road = &*context.road;
                road_cmd::change_tile_owner_road(
                    &*road.services,
                    &mut *road.cost,
                    TileIndex::from_base(tile),
                    old_owner,
                    new_owner,
                );
            }
            TileType::MP_STATION => {
                station_cmd::change_tile_owner_station(
                    s.station,
                    context,
                    TileIndex::from_base(tile),
                    old_owner,
                    new_owner,
                );
            }
            TileType::MP_WATER => {
                water_cmd::change_tile_owner_water(
                    &*s.water,
                    TileIndex::from_base(tile),
                    old_owner,
                    new_owner,
                );
            }
            TileType::MP_INDUSTRY => {
                let i = industry::get_by_tile(
                    &crate::map_func::World::new(&*(*s.industry).shared).types,
                    TileIndex::from_base(tile),
                );
                industry::change_tile_owner_industry(i, old_owner, new_owner);
            }
            TileType::MP_TUNNELBRIDGE => {
                crate::tunnelbridge_cmd::change_tile_owner_tunnel_bridge(
                    &*s.tunnel_bridge,
                    &mut *context.cost,
                    TileIndex::from_base(tile),
                    old_owner,
                    new_owner,
                );
            }
            TileType::MP_OBJECT => {
                objects::change_tile_owner_object(
                    &*s.objects,
                    context,
                    TileIndex::from_base(tile),
                    CompanyID::from_base(old),
                    CompanyID::from_base(new),
                );
            }
            // Like the native table, the map supplies only defined tile kinds.
            _ => std::hint::unreachable_unchecked(),
        }
    }
}
/// # Safety
/// As [`change_tile_owner`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_tile_change_owner(
    context: &Context,
    tile: u32,
    old: u8,
    new: u8,
) {
    unsafe {
        change_tile_owner(
            context,
            TileIndex::from_base(tile),
            CompanyID::from_base(old),
            CompanyID::from_base(new),
        );
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTileOwnerContext" ["landscape"] => Context {
        services,
        cost,
        ret,
        error,
        road,
    };
}
