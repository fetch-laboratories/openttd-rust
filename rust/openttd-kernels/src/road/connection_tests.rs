/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `CleanUpRoadBits` against a table of what each neighbour connects to, and the track status
//! of barred crossings, half roads and the water at the edge of the map. The table agrees with
//! the original's body, which the road console ran beside this one over the same tiles.
use super::clean_up_road_bits;
use crate::company_type::Owner;
use crate::depot_type::DepotID;
use crate::direction_func::diag_dir_to_axis;
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::World;
use crate::map_func::fixture::TestMap;
use crate::rail_type::RailType;
use crate::road_func::diag_dir_to_road_bits;
use crate::road_map::{MakeRoadCrossing, MakeRoadNormal};
use crate::road_type::{RoadBits, RoadTramType, RoadType};
use crate::slope_type::{Corner, Foundation, Slope};
use crate::station_map::{MakeDriveThroughRoadStop, MakeRoadStop};
use crate::station_type::{RoadStopType, StationID, StationType};
use crate::test_kit::leak;
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::axis_to_track_bits;
use crate::track_type::{TrackBits, TrackdirBits};
use crate::transport_type::TransportType;

const NONE: Owner = Owner::OWNER_NONE;
const ROAD: RoadType = RoadType::ROADTYPE_ROAD;
const TRAM: RoadType = RoadType::ROADTYPE_TRAM;
const NO_ROAD: RoadType = RoadType::INVALID_ROADTYPE;
const RAIL: RailType = RailType::RAILTYPE_RAIL;
const NO_TOWN: crate::town_type::TownID = crate::town_type::TownID::Invalid;
const STATION: StationID = StationID::from_base(0);

/// The tile at `x`, `y` of the 64 by 64 test map.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}
/// The map and, under the lock, the road type masks.
struct Roads {
    map: TestMap,
    _masks: crate::test_kit::RoadTypeMasks,
    _lock: std::sync::MutexGuard<'static, ()>,
}
impl std::ops::Deref for Roads {
    type Target = TestMap;
    fn deref(&self) -> &TestMap {
        &self.map
    }
}
/// `ApplyFoundationToSlope` for the foundations of single tracks: none, a level one, one that
/// slopes with the track, and the lower half of a steep slope.
extern "C" fn apply_foundation(f: Foundation, slope: Slope) -> crate::services::FoundationSlope {
    use crate::slope_func::{get_highest_slope_corner, is_steep_slope};
    let steep = i32::from(is_steep_slope(slope));
    let highest = || get_highest_slope_corner(slope, || unreachable!());
    let (z, slope) = match f {
        Foundation::FOUNDATION_NONE => (0, slope),
        Foundation::FOUNDATION_LEVELED => (1 + steep, Slope::SLOPE_FLAT),
        Foundation::FOUNDATION_INCLINED_X => match highest() {
            Corner::CORNER_W | Corner::CORNER_S => (steep, Slope::SLOPE_SW),
            _ => (steep, Slope::SLOPE_NE),
        },
        Foundation::FOUNDATION_INCLINED_Y => match highest() {
            Corner::CORNER_S | Corner::CORNER_E => (steep, Slope::SLOPE_SE),
            _ => (steep, Slope::SLOPE_NW),
        },
        _ => unreachable!("{f:?}"),
    };
    crate::services::FoundationSlope { z, slope }
}
fn map() -> Roads {
    static FREEFORM: bool = true;
    let lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = TestMap::new(6, 6)
        .with_shared(|s| {
            s.apply_foundation = apply_foundation;
            s.settings = leak(crate::settings_type::SettingAddresses {
                freeform_edges: &raw const FREEFORM,
                ..crate::settings_type::SettingAddresses::NULL
            });
        })
        .with_movement();
    // The movement table's train leaves, which a barred crossing asks for its trains.
    let shared = leak(*map.shared());
    let map = map.with_shared(|s| {
        s.movement = leak(crate::movement::MovementServices {
            shared,
            train: &crate::test_tables::TRAIN_LEAVES,
            ..crate::test_tables::MOVEMENT
        });
    });
    Roads {
        map,
        _masks: crate::test_kit::RoadTypeMasks::install(),
        _lock: lock,
    }
}

/// Makes the neighbour, oriented to the direction.
type Make = fn(&World<'_>, TileIndex, DiagDirection);
/// For a neighbour oriented NE, SE, SW and NW: the sides of the planned tile, one bit for
/// each direction in that order, on which the neighbour keeps the road bit towards it.
type Sides = [u8; 4];
const ALL: Sides = [0b1111; 4];
const NEVER: Sides = [0; 4];
/// The sides along the neighbour's axis, and across it.
const ALONG: Sides = [0b0101, 0b1010, 0b0101, 0b1010];
const ACROSS: Sides = [0b1010, 0b0101, 0b1010, 0b0101];
/// The side that the neighbour's one open edge faces, for an edge in its direction and for
/// one against it.
const FACING: Sides = [0b0100, 0b1000, 0b0001, 0b0010];
const ENTERING: Sides = [0b0001, 0b0010, 0b0100, 0b1000];

fn normal(w: &World<'_>, t: TileIndex, bits: RoadBits, road_rt: RoadType, tram_rt: RoadType) {
    w.make_road_normal(
        t,
        MakeRoadNormal {
            bits,
            road_rt,
            tram_rt,
            town: NO_TOWN,
            road: NONE,
            tram: NONE,
        },
    );
}
fn stop(w: &World<'_>, t: TileIndex, d: DiagDirection, road_rt: RoadType, tram_rt: RoadType) {
    w.make_road_stop(
        t,
        MakeRoadStop {
            o: NONE,
            sid: STATION,
            rst: RoadStopType::Bus,
            road_rt,
            tram_rt,
            d,
        },
    );
}
fn track(w: &World<'_>, t: TileIndex, d: DiagDirection) {
    w.make_rail_normal(t, NONE, axis_to_track_bits(diag_dir_to_axis(d)), RAIL);
}
/// Track on a tile whose N, W, E and S corners rise by the given heights.
fn sloped(w: &World<'_>, t: TileIndex, d: DiagDirection, rise: [u32; 4]) {
    track(w, t, d);
    for (offset, rise) in [0, 1, 64, 65].into_iter().zip(rise) {
        let corner = TileIndex::from_base(t.base() + offset);
        crate::tile_map::set_tile_height(w, corner, 2 + rise);
    }
}
const NEIGHBOURS: [(&str, Make, Sides); 34] = [
    ("clear", |_, _, _| {}, ALL),
    (
        "trees",
        |w, t, _| w.set_tile_type(t, TileType::MP_TREES),
        ALL,
    ),
    (
        "diagonal track",
        |w, t, _| w.make_rail_normal(t, NONE, TrackBits::TRACK_BIT_UPPER, RAIL),
        NEVER,
    ),
    ("sea", |w, t, _| w.make_sea(t, || true), NEVER),
    ("coast", |w, t, _| w.make_shore(t), ALL),
    ("river", |w, t, _| w.make_river(t, 0), NEVER),
    ("canal", |w, t, _| w.make_canal(t, NONE, 0, || true), NEVER),
    (
        "lock",
        |w, t, d| {
            w.make_canal(t, NONE, 0, || true);
            w.set_water_tile_type(t, crate::water_map::WaterTileType::Lock);
            let _ = w
                .types
                .set_m5(t, World::byte(w.types.m5(t)) | d.to_underlying());
        },
        ALL,
    ),
    (
        "road",
        |w, t, d| normal(w, t, diag_dir_to_road_bits(d), ROAD, NO_ROAD),
        ALL,
    ),
    (
        "road without bits",
        |w, t, _| normal(w, t, RoadBits::ROAD_NONE, NO_ROAD, TRAM),
        ALL,
    ),
    (
        "road depot",
        |w, t, d| w.make_road_depot(t, NONE, DepotID::from_base(0), d, ROAD),
        FACING,
    ),
    (
        "tram depot",
        |w, t, d| w.make_road_depot(t, NONE, DepotID::from_base(0), d, TRAM),
        FACING,
    ),
    (
        "crossing",
        |w, t, d| {
            w.make_road_crossing(
                t,
                MakeRoadCrossing {
                    road: NONE,
                    tram: NONE,
                    rail: NONE,
                    roaddir: diag_dir_to_axis(d),
                    rat: RAIL,
                    road_rt: ROAD,
                    tram_rt: TRAM,
                    town: NO_TOWN,
                },
            );
        },
        ALONG,
    ),
    ("road bay", |w, t, d| stop(w, t, d, ROAD, NO_ROAD), FACING),
    ("tram bay", |w, t, d| stop(w, t, d, NO_ROAD, TRAM), FACING),
    (
        "drive-through stop",
        |w, t, d| {
            w.make_drive_through_road_stop(
                t,
                MakeDriveThroughRoadStop {
                    station: NONE,
                    road: NONE,
                    tram: NONE,
                    sid: STATION,
                    rst: StationType::Bus,
                    road_rt: ROAD,
                    tram_rt: TRAM,
                    a: diag_dir_to_axis(d),
                },
            );
        },
        ALONG,
    ),
    (
        "rail station",
        |w, t, d| w.make_rail_station(t, NONE, STATION, diag_dir_to_axis(d), 0, RAIL),
        NEVER,
    ),
    (
        "road tunnel",
        |w, t, d| w.make_road_tunnel(t, NONE, d, ROAD, TRAM),
        ENTERING,
    ),
    (
        "tram bridge",
        |w, t, d| {
            w.make_road_bridge_ramp(
                t,
                crate::bridge_map::MakeRoadBridgeRamp {
                    o: NONE,
                    owner_road: NONE,
                    owner_tram: NONE,
                    bridgetype: 0,
                    d,
                    road_rt: NO_ROAD,
                    tram_rt: TRAM,
                },
            );
        },
        ENTERING,
    ),
    (
        "rail tunnel",
        |w, t, d| w.make_rail_tunnel(t, NONE, d, RAIL),
        NEVER,
    ),
    ("track", track, ACROSS),
    (
        "crossed tracks",
        |w, t, _| w.make_rail_normal(t, NONE, TrackBits::TRACK_BIT_CROSS, RAIL),
        NEVER,
    ),
    (
        "signals",
        |w, t, d| {
            track(w, t, d);
            w.set_has_signals(t, true);
        },
        NEVER,
    ),
    (
        "rail depot",
        |w, t, d| w.make_rail_depot(t, NONE, DepotID::from_base(0), d, RAIL),
        NEVER,
    ),
    // A foundation under the track levels the tile, or slopes with the track.
    (
        "track on a corner",
        |w, t, d| sloped(w, t, d, [1, 0, 0, 0]),
        NEVER,
    ),
    (
        "track on an incline",
        |w, t, d| sloped(w, t, d, [1, 0, 1, 0]),
        [0, 0b0101, 0, 0b0101],
    ),
    (
        "track on three corners",
        |w, t, d| sloped(w, t, d, [1, 1, 0, 1]),
        ACROSS,
    ),
    (
        "track on a steep slope",
        |w, t, d| sloped(w, t, d, [2, 1, 1, 0]),
        NEVER,
    ),
    (
        "house",
        |w, t, _| w.set_tile_type(t, TileType::MP_HOUSE),
        NEVER,
    ),
    (
        "industry",
        |w, t, _| w.set_tile_type(t, TileType::MP_INDUSTRY),
        NEVER,
    ),
    (
        "object",
        |w, t, _| w.set_tile_type(t, TileType::MP_OBJECT),
        NEVER,
    ),
    (
        "depot without a type",
        |w, t, d| {
            w.make_road_depot(t, NONE, DepotID::from_base(0), d, ROAD);
            w.set_road_type(t, RoadTramType::RTT_ROAD, NO_ROAD);
        },
        NEVER,
    ),
    (
        "bay without a type",
        |w, t, d| stop(w, t, d, NO_ROAD, NO_ROAD),
        NEVER,
    ),
    (
        "tunnel without a type",
        |w, t, d| w.make_road_tunnel(t, NONE, d, NO_ROAD, NO_ROAD),
        NEVER,
    ),
];
const DIRECTIONS: [DiagDirection; 4] = [
    DiagDirection::DIAGDIR_NE,
    DiagDirection::DIAGDIR_SE,
    DiagDirection::DIAGDIR_SW,
    DiagDirection::DIAGDIR_NW,
];

/// Each kind of neighbour, in each orientation and on each side: a planned bit towards it
/// stays or goes, and every other bit of the 256 plans is kept.
#[test]
fn a_neighbour_keeps_the_road_bit_it_can_connect_to() {
    let map = map();
    let centre = at(20, 20);
    for (name, make, sides) in NEIGHBOURS {
        for (side, dir) in DIRECTIONS.into_iter().enumerate() {
            let neighbour = map.shared().map().tile_add_by_diag_dir(centre, dir);
            for (orientation, d) in DIRECTIONS.into_iter().enumerate() {
                map.with_world(|w| {
                    for y in 18..=23 {
                        for x in 18..=23 {
                            w.make_clear(at(x, y), crate::clear_map::ClearGround::CLEAR_GRASS, 3);
                            crate::tile_map::set_tile_height(w, at(x, y), 2);
                        }
                    }
                    make(w, neighbour, d);
                });
                let bit = diag_dir_to_road_bits(dir).to_underlying();
                let removed = if sides[orientation] & 1 << side == 0 {
                    bit
                } else {
                    0
                };
                for plan in 0..=u8::MAX {
                    let bits =
                        clean_up_road_bits(map.shared(), centre, RoadBits::from_underlying(plan));
                    assert_eq!(
                        bits.to_underlying(),
                        plan & !removed,
                        "{name} {d:?} on {dir:?}: {plan:#x}"
                    );
                }
            }
        }
    }
}

/// No road leads off the map or onto its void edge, and no plan is left on a tile there.
#[test]
fn no_road_bit_leads_to_the_edge_of_the_map() {
    let map = map();
    map.with_world(|w| {
        for i in 0..64 {
            for t in [at(i, 0), at(0, i), at(i, 63), at(63, i)] {
                w.set_tile_type(t, TileType::MP_VOID);
            }
        }
    });
    let [ne, se, sw, nw] = DIRECTIONS.map(|d| diag_dir_to_road_bits(d).to_underlying());
    for (tile, removed) in [
        (TileIndex::INVALID_TILE, u8::MAX),
        (TileIndex::from_base(64 * 64), u8::MAX),
        (at(63, 2), u8::MAX),
        (at(2, 63), u8::MAX),
        (at(1, 1), ne | nw),
        (at(62, 62), se | sw),
    ] {
        for plan in 0..=u8::MAX {
            let bits = clean_up_road_bits(map.shared(), tile, RoadBits::from_underlying(plan));
            assert_eq!(bits.to_underlying(), plan & !removed, "{tile:?} {plan:#x}");
        }
    }
}

/// `GetTileTrackStatus`: the trackdirs and, above them, those with a red signal.
fn status(map: &TestMap, tile: TileIndex, mode: TransportType, rtt: RoadTramType) -> (u16, u16) {
    let status = crate::movement::get_tile_track_status(
        map.shared(),
        tile,
        mode,
        u32::from(rtt.to_underlying()),
        DiagDirection::INVALID_DIAGDIR,
    );
    let half = |bits: u32| u16::try_from(bits).expect("half of the status");
    (half(status & 0xFFFF), half(status >> 16))
}

/// A barred crossing stops both ways of the road. Of two barred crossings side by side each
/// stops only the way towards the other: a vehicle between them may leave.
#[test]
fn adjacent_barred_crossings_let_vehicles_leave() {
    let (x_ne, y_se) = (
        TrackdirBits::TRACKDIR_BIT_X_NE.to_underlying(),
        TrackdirBits::TRACKDIR_BIT_Y_SE.to_underlying(),
    );
    let (x_sw, y_nw) = (
        TrackdirBits::TRACKDIR_BIT_X_SW.to_underlying(),
        TrackdirBits::TRACKDIR_BIT_Y_NW.to_underlying(),
    );
    let road = |map: &TestMap, t| {
        status(
            map,
            t,
            TransportType::TRANSPORT_ROAD,
            RoadTramType::RTT_ROAD,
        )
    };
    for (axis, south, both, towards) in [
        // (20, 20) is north of its neighbour, whose side of it is south.
        (Axis::AXIS_X, at(21, 20), x_ne | x_sw, [x_sw, x_ne]),
        (Axis::AXIS_Y, at(20, 21), y_se | y_nw, [y_se, y_nw]),
    ] {
        let map = map();
        let north = at(20, 20);
        map.with_world(|w| {
            for t in [north, south] {
                w.make_road_crossing(
                    t,
                    MakeRoadCrossing {
                        road: NONE,
                        tram: NONE,
                        rail: NONE,
                        roaddir: axis,
                        rat: RAIL,
                        road_rt: ROAD,
                        tram_rt: NO_ROAD,
                        town: NO_TOWN,
                    },
                );
            }
        });
        assert_eq!([road(&map, north), road(&map, south)], [(both, 0); 2]);
        map.with_world(|w| w.set_crossing_barred(north, true));
        assert_eq!(
            [road(&map, north), road(&map, south)],
            [(both, both), (both, 0)]
        );
        map.with_world(|w| w.set_crossing_barred(south, true));
        assert_eq!(
            [road(&map, north), road(&map, south)],
            towards.map(|red| (both, red))
        );
    }
}

/// A single tram bit has no track through the tile, yet the path finders see both trackdirs of
/// its axis, so that a tram may turn round there. A road bit alone is not road for them.
#[test]
fn half_a_tram_road_counts_as_a_straight_one() {
    let map = map();
    let x = TrackdirBits::TRACKDIR_BIT_X_NE | TrackdirBits::TRACKDIR_BIT_X_SW;
    let y = TrackdirBits::TRACKDIR_BIT_Y_NW | TrackdirBits::TRACKDIR_BIT_Y_SE;
    let follow = |rtt| {
        crate::pathfinder_func::get_trackdir_bits_for_road(
            crate::movement::table(map.shared()),
            at(20, 20),
            rtt,
        )
    };
    let (none, road) = (
        TrackdirBits::TRACKDIR_BIT_NONE,
        TransportType::TRANSPORT_ROAD,
    );
    for (bits, trackdirs) in [
        (RoadBits::ROAD_NW, y),
        (RoadBits::ROAD_SW, x),
        (RoadBits::ROAD_SE, y),
        (RoadBits::ROAD_NE, x),
    ] {
        map.with_world(|w| normal(w, at(20, 20), bits, NO_ROAD, TRAM));
        assert_eq!(
            status(&map, at(20, 20), road, RoadTramType::RTT_TRAM),
            (0, 0)
        );
        assert_eq!(follow(RoadTramType::RTT_TRAM), trackdirs);
        map.with_world(|w| normal(w, at(20, 20), bits, ROAD, NO_ROAD));
        assert_eq!(follow(RoadTramType::RTT_ROAD), none);
    }
}

/// Water on the first column has no track that leaves the map to the north-east, on the first
/// row none to the north-west, and in the north corner neither.
#[test]
fn water_on_the_edge_has_no_track_off_the_map() {
    let map = map();
    let tracks = |bits: TrackBits| {
        let bits = u16::from(bits.to_underlying());
        bits | bits << 8
    };
    let all = TrackBits::TRACK_BIT_ALL;
    let (ne, nw) = (TrackBits::TRACK_BIT_3WAY_NE, TrackBits::TRACK_BIT_3WAY_NW);
    for (tile, expected) in [
        (at(20, 20), all),
        (at(0, 10), all & !ne),
        (at(10, 0), all & !nw),
        (at(0, 0), all & !ne & !nw),
    ] {
        map.with_world(|w| w.make_sea(tile, || false));
        let water = status(
            &map,
            tile,
            TransportType::TRANSPORT_WATER,
            RoadTramType::RTT_ROAD,
        );
        assert_eq!(water, (tracks(expected), 0), "{tile:?}");
    }
}
