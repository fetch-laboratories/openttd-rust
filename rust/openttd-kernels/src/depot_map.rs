/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Map related accessors for depots (`depot_map.h`), as `World` methods over the shared map
//! descriptor. `GetDepotIndex` stays the typed `depot_index` map service (#565).
use crate::map_func::World;
use crate::tile_type::{TileIndex, TileType};
use crate::transport_type::TransportType;
use crate::vehicle_type::VehicleType;

impl World<'_> {
    /// `IsDepotTypeTile`: check if a tile is a depot and it is a depot of the given type.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn is_depot_type_tile(&self, tile: TileIndex, r#type: TransportType) -> bool {
        match r#type {
            TransportType::TRANSPORT_RAIL => self.is_rail_depot_tile(tile),

            TransportType::TRANSPORT_ROAD => self.is_road_depot_tile(tile),

            _ => self.is_depot_type_tile_water_air(tile, r#type),
        }
    }

    /// `IsDepotTypeTile`'s water and air arms and its `NOT_REACHED` default, which the rail and
    /// road followers never take. They stay out of line so that the followers' inlined
    /// `IsDepotTypeTile` is no larger than its rail and road arms: inlined, the four arms cost
    /// `play-grok-159-001-manual` about a billion instructions in the road follower.
    #[cold]
    #[inline(never)]
    fn is_depot_type_tile_water_air(&self, tile: TileIndex, r#type: TransportType) -> bool {
        match r#type {
            TransportType::TRANSPORT_WATER => self.is_ship_depot_tile(tile),

            TransportType::TRANSPORT_AIR => {
                crate::station_map::is_hangar_tile_in(self, tile, crate::newgrf_airport::runtime())
            }
            _ => crate::services_assert::not_reached(),
        }
    }

    /// `IsDepotTile`: is the given tile a tile with a depot on it?
    #[inline]
    pub(crate) fn is_depot_tile(&self, tile: TileIndex) -> bool {
        self.is_rail_depot_tile(tile)
            || self.is_road_depot_tile(tile)
            || self.is_ship_depot_tile(tile)
            || crate::station_map::is_hangar_tile_in(self, tile, crate::newgrf_airport::runtime())
    }

    /// `GetDepotVehicleType`: get the type of vehicles that can use a depot. Requires
    /// `IsDepotTile(t)`.
    #[inline]
    pub(crate) fn get_depot_vehicle_type(&self, t: TileIndex) -> VehicleType {
        match self.kind(t) {
            TileType::MP_RAILWAY => VehicleType::VEH_TRAIN,
            TileType::MP_ROAD => VehicleType::VEH_ROAD,
            TileType::MP_WATER => VehicleType::VEH_SHIP,
            TileType::MP_STATION => VehicleType::VEH_AIRCRAFT,
            _ => crate::services_assert::not_reached(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::{TileIndex, TileType};
    use crate::transport_type::TransportType;
    use crate::vehicle_type::VehicleType;

    extern "C" fn assert_holds(condition: bool) {
        assert!(condition, "a depot reader's precondition failed");
    }

    /// A map of four tiles: a rail depot (`RailTileType::Depot` in m5 bits 6..7), a road depot
    /// (`RoadTileType::Depot`), a ship depot (`WaterTileType::Depot` in m5 bits 4..7) and a
    /// clear tile.
    fn map() -> World<'static> {
        let tiles = [
            (TileType::MP_RAILWAY, 0xC0),
            (TileType::MP_ROAD, 0x80),
            (TileType::MP_WATER, 0x30),
            (TileType::MP_CLEAR, 0),
        ];
        let base: Box<[BaseTileLayout]> = tiles
            .iter()
            .map(|&(kind, m5)| BaseTileLayout {
                kind: kind.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5,
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        World::new(Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                native_assert: assert_holds,
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        })))
    }

    /// `IsDepotTypeTile` answers each ground transport's depot by its own arm, and no other
    /// arm's depot or a clear tile; no caller passes `TRANSPORT_WATER` yet.
    #[test]
    fn is_depot_type_tile_takes_each_transport_to_its_own_depot() {
        let w = map();
        let arms = [
            TransportType::TRANSPORT_RAIL,
            TransportType::TRANSPORT_ROAD,
            TransportType::TRANSPORT_WATER,
        ];
        for (depot, &arm) in arms.iter().enumerate() {
            for tile in 0..4 {
                assert_eq!(
                    w.is_depot_type_tile(TileIndex::from_base(tile), arm),
                    tile as usize == depot,
                    "tile {tile}, transport {arm:?}"
                );
            }
        }
    }

    /// `GetDepotVehicleType` gives the vehicle type by the depot tile's type.
    #[test]
    fn get_depot_vehicle_type_follows_the_tile_type() {
        let w = map();
        assert_eq!(
            w.get_depot_vehicle_type(TileIndex::from_base(0)),
            VehicleType::VEH_TRAIN
        );
        assert_eq!(
            w.get_depot_vehicle_type(TileIndex::from_base(1)),
            VehicleType::VEH_ROAD
        );
        assert_eq!(
            w.get_depot_vehicle_type(TileIndex::from_base(2)),
            VehicleType::VEH_SHIP
        );
        let kind = w.types.kind(TileIndex::from_base(3)).expect("fixture tile");
        let _ = w.types.set_kind(
            TileIndex::from_base(3),
            (TileType::MP_STATION.to_underlying() << 4) | (kind & 0xF),
        );
        assert_eq!(
            w.get_depot_vehicle_type(TileIndex::from_base(3)),
            VehicleType::VEH_AIRCRAFT
        );
    }
}
