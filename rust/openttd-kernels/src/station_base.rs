/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Constants shared from `station_base.h`.
#![allow(unsafe_code)]
use crate::station_type::StationID;
use crate::tile_type::TileIndex;

/// `INITIAL_STATION_RATING`: the initial rating of a cargo at a station.
pub const INITIAL_STATION_RATING: u8 = 175;
/// `MAX_STATION_RATING`: the maximum rating of a cargo at a station.
pub const MAX_STATION_RATING: u8 = 255;

/// Original nested `GoodsEntry` status vocabulary.
pub mod goods_entry {
    /// `GoodsEntry::State` bit positions.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct State(u8);
    #[allow(non_upper_case_globals)]
    impl State {
        /// Currently accepts final deliveries; refreshed from surrounding-tile
        /// acceptance >= 8/8 every `STATION_ACCEPTANCE_TICKS`.
        pub const Acceptance: Self = Self(0);
        /// Has a rating because cargo has waited here, supplied by surrounding
        /// tiles or unloaded/transferred without final delivery. Cleared after
        /// 255 * `STATION_RATING_TICKS` without a pickup.
        pub const Rating: Self = Self(1);
        /// A vehicle has made a final delivery here. Never cleared.
        pub const EverAccepted: Self = Self(2);
        /// Final delivery last month; copied from `CurrentMonth` at month start.
        pub const LastMonth: Self = Self(3);
        /// Final delivery this month; reset at the beginning of each month.
        pub const CurrentMonth: Self = Self(4);
        /// Final delivery in the current `STATION_ACCEPTANCE_TICKS` interval;
        /// reset every `STATION_ACCEPTANCE_TICKS` ticks.
        pub const AcceptedBigtick: Self = Self(5);
    }

    /// `GoodsEntry::States`, retaining all bits in the saved status byte.
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct States(u8);
    crate::strong_typedef_type::impl_base!(States, u8);
    impl States {
        /// Native `EnumBitSet::Test`.
        #[must_use]
        pub const fn test(self, element: State) -> bool {
            self.0 & (1 << element.0) != 0
        }
        /// Native `EnumBitSet::Any`.
        #[must_use]
        pub const fn any(self) -> bool {
            self.0 != 0
        }
        /// Native `EnumBitSet::Set(element)`.
        pub const fn set(&mut self, element: State) {
            self.0 |= 1 << element.0;
        }
        /// Native `EnumBitSet::Set(element, value)`.
        pub const fn set_to(&mut self, element: State, value: bool) {
            if value {
                self.set(element);
            } else {
                self.reset(element);
            }
        }
        /// Native `EnumBitSet::Reset(element)`.
        pub const fn reset(&mut self, element: State) {
            self.0 &= !(1 << element.0);
        }
    }

    /// `GoodsEntry::ConvertState`: convert the `GoodsEntry` status to the
    /// format used by `NewGRF` variable 0x69.
    #[must_use]
    pub fn convert_state(status: States) -> u8 {
        let mut res = 0_u8;
        if status.test(State::EverAccepted) {
            crate::bitmath_func::set_bit8(&mut res, 0);
        }
        if status.test(State::LastMonth) {
            crate::bitmath_func::set_bit8(&mut res, 1);
        }
        if status.test(State::CurrentMonth) {
            crate::bitmath_func::set_bit8(&mut res, 2);
        }
        if status.test(State::AcceptedBigtick) {
            crate::bitmath_func::set_bit8(&mut res, 3);
        }
        res
    }

    /// `GoodsEntry::HasRating`: does this cargo have a rating at this station?
    /// True if the cargo has a rating, i.e. cargo has been moved to the station.
    #[must_use]
    pub const fn has_rating(status: States) -> bool {
        status.test(State::Rating)
    }
}

/// `GoodsEntry::HasVehicleEverTriedLoading`: reports whether a vehicle has
/// ever tried to load the cargo at this station.
pub(crate) fn has_vehicle_ever_tried_loading(last_speed: u8) -> bool {
    last_speed != 0
}

/// `Station::Get`: the station with index `index`.
pub(crate) fn station_get(
    index: StationID,
    s: &crate::newgrf_airport::Services,
) -> *mut crate::station::Station {
    (s.get_station)(index.base())
}

/// `Airport::GetSpec`: get the `AirportSpec` from the airport type of this
/// airport. If there is no airport (`tile == INVALID_TILE`) then return the
/// dummy `AirportSpec`. `kind` reads the airport's type, which the original reads only
/// for an airport.
pub(crate) fn airport_get_spec(
    tile: TileIndex,
    kind: impl FnOnce() -> u8,
    s: &crate::newgrf_airport::Services,
) -> *const crate::station_cmd::AirportSpec {
    if tile == TileIndex::INVALID_TILE {
        return s.dummy_spec;
    }
    crate::newgrf_airport::airport_spec_get(kind(), s)
}

/// `st->airport.GetSpec()`: [`airport_get_spec`] of the airport of the station `st`.
pub(crate) fn station_airport_get_spec(
    st: *const crate::station::BaseStation,
    s: &crate::newgrf_airport::Services,
) -> *const crate::station_cmd::AirportSpec {
    let c = s.commands();
    airport_get_spec(
        TileIndex::from_base((c.airport_tile)(st)),
        || (c.airport_type)(st),
        s,
    )
}

/// `st->airport.GetFTA()`: get the finite-state machine for this airport or the finite-state
/// machine for the dummy airport in case this isn't an airport.
pub(crate) fn station_airport_get_fta(
    st: *const crate::station::BaseStation,
    s: &crate::newgrf_airport::Services,
) -> *const std::ffi::c_void {
    (s.fta)(station_airport_get_spec(st, s))
}

/// `Airport::HasHangar`, after its canonical spec selection.
pub(crate) fn airport_has_hangar(
    st: *const crate::station::BaseStation,
    s: &crate::newgrf_airport::Services,
) -> bool {
    (s.has_hangar)(st, station_airport_get_spec(st, s))
}

/// Native `GoodsEntry`; storage remains in the station shell.
#[repr(C)]
pub struct GoodsEntry {
    _private: [u8; 0],
}
/// `GoodsEntry::GetVia(source, excluded, excluded2)`: get the best next hop
/// for a cargo packet from station `source`, optionally excluding one or two
/// stations. Returns the chosen next hop or `StationID::Invalid()` if none was
/// found. `flows` is `&GetData().flows`, null where the entry has no data;
/// `random_range` is `RandomRange`.
/// # Safety
/// A non-null `flows` is live and serialized; `random_range` changes only the
/// random state.
pub(crate) unsafe fn goods_get_via(
    flows: *mut crate::cargo_flow::FlowStatMap,
    source: StationID,
    excluded: StationID,
    excluded2: StationID,
    random_range: impl FnMut(u32) -> u32,
) -> StationID {
    if flows.is_null() {
        return StationID::Invalid;
    }
    // SAFETY: The caller's live flows.
    let Some(flow) = unsafe { &*flows }.find(source) else {
        return StationID::Invalid;
    };
    flow.get_via_excluded(excluded, excluded2, random_range)
}
/// `Station::TileBelongsToRailStation` and its `Waypoint` override: whether
/// `tile` is a rail station (or rail waypoint) tile of station `index`.
pub(crate) fn tile_belongs_to_rail_station(
    s: &crate::services::Services,
    waypoint: bool,
    index: StationID,
    tile: TileIndex,
) -> bool {
    tile_belongs_to_rail_station_in(&crate::map_func::World::new(s), waypoint, index, tile)
}
/// [`tile_belongs_to_rail_station`] within an enclosing entry's map descriptor `world`.
pub(crate) fn tile_belongs_to_rail_station_in(
    world: &crate::map_func::World<'_>,
    waypoint: bool,
    index: StationID,
    tile: TileIndex,
) -> bool {
    (if waypoint {
        world.is_rail_waypoint_tile(tile)
    } else {
        world.is_rail_station_tile(tile)
    }) && world.get_station_index(tile) == index
}
/// `Station::TileBelongsToAirport`: whether `tile` is an airport tile of
/// station `index`.
pub(crate) fn tile_belongs_to_airport(
    world: &crate::map_func::World<'_>,
    index: StationID,
    tile: TileIndex,
) -> bool {
    airport_tile_of(world, index, tile).is_some()
}
/// `Station::TileBelongsToAirport`, with the tile's airport-tile proof for the
/// reads that follow it: `IsAirportTile(tile) && GetStationIndex(tile) == index`,
/// the index read through the proof.
#[inline]
pub(crate) fn airport_tile_of<'w>(
    world: &'w crate::map_func::World<'w>,
    index: StationID,
    tile: TileIndex,
) -> Option<crate::station_map::AirportTile<'w>> {
    world
        .airport_tile(tile)
        .filter(|airport_tile| airport_tile.station_index() == index)
}

#[cfg(test)]
mod tests {
    use super::{StationID, TileIndex, airport_tile_of, tile_belongs_to_airport};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::services::Services;
    use crate::station_map::StationGfx;
    use crate::station_type::StationType;
    use crate::tile_type::TileType;

    /// Shared services over this thread's map whose native assertion records failures; every
    /// other leaf aborts.
    fn shared() -> &'static Services {
        let shared: &'static mut Services = Box::leak(Box::new(Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        }));
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            shared: std::ptr::from_ref(shared),
            ..crate::test_tables::MOVEMENT
        }));
        shared.movement = std::ptr::from_ref(movement);
        shared
    }

    /// `Station::TileBelongsToAirport` and `GetAirportGfx`'s map reads (`station_base.h`,
    /// `station_map.h`) on a 4x4 map whose arrays hold one more row, every tile of it an
    /// airport tile of station 9 with gfx 23. A tile inside the map takes the proof's single
    /// read and fails no assertion. The tile at `Map::Size()` is still stored as that airport
    /// tile, so the original reads it after each failed range assertion of `GetTileType`
    /// (`tile_map.h`): it belongs, after three (`IsTileType`'s, under `GetStationType`'s
    /// assertion, under `GetStationIndex`'s), and its gfx read adds two more (under
    /// `GetAirportGfx`'s `IsAirport`, under `GetStationGfx`'s).
    #[test]
    fn a_tile_outside_the_map_takes_every_assertion() {
        const COUNT: u32 = 16;
        if crate::services_assert::isolate_test_record(
            "station_base::tests::a_tile_outside_the_map_takes_every_assertion",
        ) {
            return;
        }
        let mut tiles: Vec<_> = (0..COUNT + 4)
            .map(|_| BaseTileLayout {
                kind: TileType::MP_STATION.to_underlying() << 4,
                height: 0,
                m1: 0,
                m2: 9,
                m3: 0,
                m4: 0,
                m5: 23,
            })
            .collect();
        let extended: Vec<_> = (0..COUNT + 4)
            .map(|_| ExtendedTileLayout {
                m6: StationType::Airport.to_underlying() << 3,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: tiles.as_mut_ptr(),
                extended: extended.as_ptr(),
                count: COUNT,
                assertions: true,
            },
            2,
        );
        let world = World::new(shared());

        let inside = TileIndex::from_base(5);
        assert!(tile_belongs_to_airport(
            &world,
            StationID::from_base(9),
            inside
        ));
        assert!(!tile_belongs_to_airport(
            &world,
            StationID::from_base(8),
            inside
        ));
        let gfx = airport_tile_of(&world, StationID::from_base(9), inside)
            .map(crate::station_map::AirportTile::station_gfx);
        assert_eq!(
            (gfx, crate::services_assert::failure_count()),
            (Some(StationGfx::from_base(23)), 0)
        );

        let outside = TileIndex::from_base(COUNT);
        assert!(tile_belongs_to_airport(
            &world,
            StationID::from_base(9),
            outside
        ));
        assert_eq!(crate::services_assert::failure_count(), 3);
        crate::services_assert::clear_failures();
        let airport_tile =
            airport_tile_of(&world, StationID::from_base(9), outside).expect("belongs");
        assert_eq!(crate::services_assert::failure_count(), 3);
        assert_eq!(airport_tile.station_gfx(), StationGfx::from_base(23));
        assert_eq!(crate::services_assert::failure_count(), 5);
        drop((tiles, extended));
    }
}
