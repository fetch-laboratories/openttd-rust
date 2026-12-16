/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native oracle for the private production movement context.
use crate::map_func::World;
use crate::road_map::{get_disallowed_road_directions, get_road_bits, has_tile_road_type};
use crate::road_type::RoadTramType;
use crate::tile_type::{TileIndex, TileType};

/// The native header accessors' results that the map-read fixture records.
#[repr(C)]
#[derive(Default)]
pub(crate) struct MapLeafOracle {
    pub slope: u32,
    pub z: i32,
    pub water_class: u32,
    pub coast: u32,
    pub non_flooding: u32,
    pub normal_road: u32,
    pub directions: u32,
    pub works: u32,
    pub road_bits: u32,
    pub tram_bits: u32,
    pub has_road: u32,
    pub has_tram: u32,
    pub tree_ground: u32,
    pub tree_density: u32,
    pub tree_type: u32,
    pub tree_count: u32,
    pub tree_growth: u32,
    pub clear_snow: u32,
    pub clear_density: u32,
    pub clear_counter: u32,
    pub fence_ne: u32,
    pub fence_se: u32,
    pub fence_sw: u32,
    pub fence_nw: u32,
    pub field_type: u32,
    pub field_industry: u32,
    pub tile_z: i32,
    pub tropic_zone: u32,
    pub clear_ground: u32,
    pub tile_type: u32,
    pub may_have_road: u32,
    pub station_type: u32,
    pub tile_flat: u32,
}

/// Compare the production movement context's map reads with the native header
/// accessors that `observe` runs, before and after one `mutate`.
/// `mutate` preserves the map allocation and dimensions.
pub(crate) fn map_read_probe(
    world: &World<'_>,
    tile: TileIndex,
    mutate: extern "C" fn(u32),
    observe: extern "C" fn(u32, *mut MapLeafOracle),
) -> bool {
    for pass in 0..2 {
        let mut expected = MapLeafOracle::default();
        observe(tile.base(), &raw mut expected);
        let (slope, z) = world.tile_slope_z(tile);
        if u32::from(slope.to_underlying()) != expected.slope || z != expected.z {
            return false;
        }
        let (x, y) = world.size();
        if crate::tile_map::get_tile_z(&world.types, tile, x, y) != Some(expected.tile_z)
            || crate::tile_map::get_tropic_zone(&world.types, tile)
                .map(|zone| u32::from(zone.to_underlying()))
                != Some(expected.tropic_zone)
        {
            return false;
        }
        if world.is_tile_type(tile, TileType::MP_CLEAR)
            && crate::clear_map::get_clear_ground(&world.types, tile)
                .map(|g| u32::from(g.to_underlying()))
                != Some(expected.clear_ground)
        {
            return false;
        }
        let kind = world.kind(tile);
        if kind == TileType::MP_WATER
            && (u32::from(world.get_water_class(tile).to_underlying()) != expected.water_class
                || u32::from(world.is_coast(tile)) != expected.coast
                || u32::from(
                    world.asserted(move |m| crate::water_map::is_non_flooding_water_tile(m, tile)),
                ) != expected.non_flooding)
        {
            return false;
        }
        if u32::from(world.is_normal_road_tile(tile)) != expected.normal_road {
            return false;
        }
        if expected.normal_road != 0
            && (u32::from(world.get_disallowed_road_directions(tile).to_underlying())
                != expected.directions
                || u32::from(world.has_road_works(tile)) != expected.works
                || u32::from(
                    world
                        .get_road_bits(tile, RoadTramType::RTT_ROAD)
                        .to_underlying(),
                ) != expected.road_bits
                || u32::from(
                    world
                        .get_road_bits(tile, RoadTramType::RTT_TRAM)
                        .to_underlying(),
                ) != expected.tram_bits)
        {
            return false;
        }
        if expected.may_have_road != 0
            && (u32::from(world.has_tile_road_type(tile, RoadTramType::RTT_ROAD))
                != expected.has_road
                || u32::from(world.has_tile_road_type(tile, RoadTramType::RTT_TRAM))
                    != expected.has_tram)
        {
            return false;
        }
        if u32::from(kind.to_underlying()) != expected.tile_type {
            return false;
        }
        if crate::road_map::may_have_road(&world.types, tile).map(u32::from)
            != Some(expected.may_have_road)
        {
            return false;
        }
        let station = crate::station_map::get_station_type(&world.types, tile);
        if kind == TileType::MP_STATION {
            if station.map(|t| u32::from(t.to_underlying())) != Some(expected.station_type) {
                return false;
            }
        } else if world.types.assertions() == station.is_some() {
            return false;
        }
        if !(kind == TileType::MP_ROAD && world.is_normal_road_tile(tile))
            && world.types.assertions()
            && (get_road_bits(&world.types, tile, RoadTramType::RTT_ROAD).is_some()
                || get_disallowed_road_directions(&world.types, tile).is_some())
        {
            return false;
        }
        if expected.may_have_road == 0
            && world.types.assertions()
            && has_tile_road_type(&world.types, tile, RoadTramType::RTT_ROAD).is_some()
        {
            return false;
        }
        if !world.types.assertions()
            && (get_road_bits(&world.types, tile, RoadTramType::RTT_TRAM).is_none()
                || has_tile_road_type(&world.types, tile, RoadTramType::RTT_TRAM).is_none())
        {
            return false;
        }
        if pass == 0 {
            mutate(tile.base());
        }
    }
    true
}
