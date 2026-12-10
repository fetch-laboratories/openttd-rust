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
    pub struct State(pub u8);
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
    pub struct States(pub u8);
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
    (s.get_station)(index.0)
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
    if tile == TileIndex::INVALID {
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
    airport_get_spec(TileIndex((c.airport_tile)(st)), || (c.airport_type)(st), s)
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
        return StationID::INVALID;
    }
    // SAFETY: The caller's live flows.
    let Some(flow) = unsafe { &*flows }.find(source) else {
        return StationID::INVALID;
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
