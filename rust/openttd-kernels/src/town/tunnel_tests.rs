/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `GrowTownWithTunnel` and `CanRoadContinueIntoNextTile` over the retired
//! `town-reference-gaps.cpp` fixture's controlled map (#736 W), frozen from the unchanged
//! original only (`tunnel-oracle.txt`).
#![deny(unsafe_code)]

use super::*;
use crate::oracle;
use crate::road_type::RoadTypes;
use crate::test_tables::{SHARED, TOWN_LEAVES};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;

const ORACLE: &str = include_str!("tunnel-oracle.txt");
const TOWN: u32 = 17;
const START: u32 = 512 * 1024 + 512;

/// One fixture tile; absent tiles read as the default. An `MP_CLEAR` tile with `roads` is the
/// approach road; a tile that is not `valid` is `MP_VOID` in place.
#[derive(Clone, Copy)]
struct Tile {
    kind: TileType,
    roads: u32,
    stop: u32,
    facing: u32,
    transport: TransportType,
    valid: bool,
}
const DEFAULT_TILE: Tile = Tile {
    kind: TileType::MP_CLEAR,
    roads: 0,
    stop: 0,
    facing: 0,
    transport: TransportType::TRANSPORT_ROAD,
    valid: true,
};

/// The fixture's world: map, command outcomes, setting and the observed trace.
#[derive(Clone)]
struct World {
    direction: u32,
    population: u32,
    tiles: HashMap<u32, Tile>,
    /// The distance of the first tile past the start at the start's height.
    length: u32,
    /// The slope of the start tile, where it is not the inclined one.
    entrance: Option<u8>,
    /// The slope of the tile at distance 2, where it is not the inclined one.
    mountain: Option<u8>,
    /// The fixture's failing command: 0 road test, 1 tunnel test, 2 tunnel execute.
    failure: Option<u32>,
    allow_crossings: bool,
    trace: Vec<[u32; 7]>,
    effects: u32,
    draws: u32,
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static WORLD: RefCell<Option<World>> = const { RefCell::new(None) };
}
fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    WORLD.with(|world| f(world.borrow_mut().as_mut().expect("fixture world")))
}
fn offset(direction: u32) -> i32 {
    [-1, 1024, 1, -1024][direction as usize]
}
fn along(w: &World, distance: i32) -> u32 {
    START.wrapping_add_signed(distance * offset(w.direction))
}
fn tile(w: &mut World, distance: i32) -> &mut Tile {
    let index = along(w, distance);
    w.tiles.entry(index).or_insert(DEFAULT_TILE)
}
fn trace(entry: [u32; 7]) {
    with(|w| w.trace.push(entry));
}

extern "C" fn road_info(id: u8) -> RoadChoice {
    trace([24, u32::from(id), 0, 0, 0, 0, 0]);
    RoadChoice {
        introduction_date: crate::timer_game_calendar::CalendarDate::from_base(0),
        max_speed: 50,
        town_build: true,
    }
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static OWNER: RefCell<Town> = RefCell::new(Town::default());
}
extern "C" fn build_tunnel(tile: u32, road_type: u32, execute: u32) -> bool {
    trace([5, 0, tile, road_type, execute, 0, 0]);
    with(|w| {
        /* A failing execute can leave effects; the original ignores its return. */
        if execute != 0 {
            w.effects += 1;
        }
        w.failure != Some(if execute != 0 { 2 } else { 1 })
    })
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    with(|w| w.draws += 1);
    0
}
fn build_road(
    _: *const crate::road_cmd::CommandContext,
    flags: DoCommandFlags,
    tile: TileIndex,
    rcmd: RoadBits,
    rt: RoadType,
    town: TownID,
) -> bool {
    assert_eq!(flags.base(), 10);
    trace([
        1,
        u32::from(town.base()),
        tile.base(),
        u32::from(rcmd.to_underlying()),
        u32::from(rt.to_underlying()),
        0,
        0,
    ]);
    with(|w| w.failure != Some(0))
}

/// The height of the start tile.
const START_HEIGHT: u8 = 4;

/// The two corners of the line of corners between the tiles at distance `line - 1` and `line`
/// from the start, on the row of tiles the tunnel follows: the lower tile index first.
fn line_corners(direction: u32, line: i32) -> [u32; 2] {
    // The near line of a tile is on its northern side when the tunnel runs south.
    let step = if offset(direction) > 0 {
        line
    } else {
        1 - line
    };
    let along = offset(direction).abs();
    let first = START.wrapping_add_signed(step * along);
    [first, first + if along == 1 { 1024 } else { 1 }]
}

/// The corners of a tile of `slope` over `minimum`, as `[near, far]` lines in the tunnel's
/// `direction`: a raised corner is one higher, or two in a steep slope.
fn slope_lines(direction: u32, slope: u8, minimum: u8) -> [[u8; 2]; 2] {
    let raised = if slope & Slope::SLOPE_STEEP.to_underlying() == 0 {
        1
    } else {
        2
    };
    let corner = |bit: Slope| {
        minimum
            + if slope & bit.to_underlying() == 0 {
                0
            } else {
                raised
            }
    };
    let (n, w) = (corner(Slope::SLOPE_N), corner(Slope::SLOPE_W));
    let (e, s) = (corner(Slope::SLOPE_E), corner(Slope::SLOPE_S));
    match direction {
        0 => [[w, s], [n, e]],
        1 => [[n, w], [e, s]],
        2 => [[n, e], [w, s]],
        _ => [[e, s], [n, w]],
    }
}

/// The heights of the lines of corners from the start's near line on: the start line at the
/// start's height and each of the next four one higher, so that every tile up to the fourth
/// is inclined in the tunnel's direction and no tile before `length` has the start's height;
/// then level; then the start's height past the near line of the tile at `length`.
fn profile(w: &World) -> Vec<[u8; 2]> {
    let mut lines: Vec<[u8; 2]> = (0..=w.length + 2)
        .map(|line| [START_HEIGHT + u8::try_from(line.min(4)).unwrap(); 2])
        .collect();
    if let Some(slope) = w.entrance {
        [lines[0], lines[1]] = slope_lines(w.direction, slope, START_HEIGHT);
    }
    if let Some(slope) = w.mountain {
        let [near, far] = slope_lines(w.direction, slope, START_HEIGHT + 4);
        // The tile past it is inclined after an even line, and steep after an uneven one.
        let next = if far[0] == far[1] {
            far[0] + 1
        } else {
            far[0].min(far[1]) + 2
        };
        (lines[2], lines[3], lines[4]) = (near, far, [next; 2]);
    }
    for line in &mut lines[w.length as usize + 1..] {
        *line = [START_HEIGHT; 2];
    }
    lines
}

/// The fixture's map arrays, 1024 by 1024 tiles, and the tiles the last case wrote.
type MapArrays = (
    Vec<crate::map_func::BaseTileLayout>,
    Vec<crate::map_func::ExtendedTileLayout>,
    Vec<u32>,
);
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static MAP: RefCell<MapArrays> = const {
        RefCell::new((Vec::new(), Vec::new(), Vec::new()))
    };
}

/// Install the map arrays the in-place road readers see: each fixture tile's type and, for
/// an `MP_ROAD` tile, its `RoadTileType` (`RoadTileType::Depot` where `stop` is 3) and its
/// depot facing in m5. An `MP_STATION` tile whose `stop` is 1 (drive-through) or 2 (bay) is a
/// bus stop: `StationType::Bus` in m6, and its facing as the graphics in m5, offset by
/// `GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET` for a drive-through stop. The approach road is a normal
/// `MP_ROAD` tile whose bits are in m5. The heights are the case's [`profile`]. Every other
/// field and tile stays zero, at the start's height.
fn install_map(w: &World) {
    let tiles = &w.tiles;
    MAP.with(|map| {
        let (base, extended, written) = &mut *map.borrow_mut();
        if base.is_empty() {
            // Every tile starts `Deleted`, so an animation start leaves the
            // process-wide animated-tile list as it is.
            extended.resize_with(1 << 20, || crate::map_func::ExtendedTileLayout {
                m6: crate::animated_tile_map::AnimatedTileState::Deleted.to_underlying(),
                m7: 0,
                m8: 0,
            });
            base.resize_with(1 << 20, || crate::map_func::BaseTileLayout {
                r#type: TileType::MP_CLEAR.to_underlying() << 4,
                height: START_HEIGHT,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            });
        }
        for index in written.drain(..) {
            base[index as usize].r#type = TileType::MP_CLEAR.to_underlying() << 4;
            base[index as usize].m5 = 0;
            base[index as usize].height = START_HEIGHT;
            extended[index as usize].m6 = 0;
        }
        for (&index, tile) in tiles {
            let Some(fields) = base.get_mut(index as usize) else {
                continue;
            };
            fields.r#type = tile.kind.to_underlying() << 4;
            if !tile.valid {
                fields.r#type = TileType::MP_VOID.to_underlying() << 4;
            }
            if tile.roads != 0 {
                fields.r#type = TileType::MP_ROAD.to_underlying() << 4;
                fields.m5 =
                    crate::road_map::RoadTileType::Normal.to_underlying() << 6 | tile.roads as u8;
            }
            if tile.kind == TileType::MP_ROAD {
                let road_tile_type = if tile.stop == 3 {
                    crate::road_map::RoadTileType::Depot
                } else {
                    crate::road_map::RoadTileType::Normal
                };
                fields.m5 = road_tile_type.to_underlying() << 6 | tile.facing as u8;
            }
            if tile.kind == TileType::MP_TUNNELBRIDGE {
                // A tunnel portal, as `MakeRoadTunnel` writes its m5.
                fields.m5 = tile.transport.to_underlying() << 2 | tile.facing as u8;
            }
            if tile.kind == TileType::MP_STATION && matches!(tile.stop, 1 | 2) {
                let offset = if tile.stop == 1 {
                    crate::station_map::GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET
                } else {
                    0
                };
                fields.m5 = offset + tile.facing as u8;
                extended[index as usize].m6 =
                    crate::station_type::StationType::Bus.to_underlying() << 3;
            }
            written.push(index);
        }
        for (line, heights) in profile(w).into_iter().enumerate() {
            let corners = line_corners(w.direction, i32::try_from(line).unwrap());
            for (corner, height) in corners.into_iter().zip(heights) {
                base[corner as usize].height = height;
                written.push(corner);
            }
        }
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 1 << 20,
                assertions: false,
            },
            10,
        );
    });
}

/// Run `GrowTownWithTunnel` on one fixture; output `result effects draws | trace...`.
fn run(world: World) -> String {
    let population = world.population;
    let direction = world.direction;
    install_map(&world);
    WORLD.with(|slot| *slot.borrow_mut() = Some(world));
    OWNER.with(|owner| {
        *owner.borrow_mut() = Town::default();
        owner.borrow_mut().cache.population = population;
    });
    let mut leaves = TOWN_LEAVES;
    leaves.road_info = road_info;
    leaves.build_tunnel = build_tunnel;
    let mut services = SHARED;
    services.map = crate::map_func::fixture::statics();
    services.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        allow_town_level_crossings: Box::leak(Box::new(with(|w| w.allow_crossings))),
        ..crate::settings_type::SettingAddresses::NULL
    }));
    services.random = random;
    // The heights give the slopes the case asks for.
    let map = crate::map_func::World::new(&services);
    for (distance, slope) in with(|w| [(0, w.entrance), (2, w.mountain)]) {
        if let Some(slope) = slope {
            let tile = with(|w| along(w, distance));
            assert_eq!(
                map.tile_slope(TileIndex::from_base(tile)).to_underlying(),
                slope
            );
        }
    }
    let mut engine = engine(&raw const leaves, &raw const services);
    engine.build_road = build_road;
    let t = TownID::from_base(TOWN as u16);
    let result = engine
        .bind(OWNER.with(RefCell::as_ptr))
        .grow_town_with_tunnel(
            t,
            TileIndex::from_base(START),
            DiagDirection::from_underlying(direction as u8),
        );
    let world = WORLD.with(|slot| slot.borrow_mut().take().expect("fixture world"));
    let mut text = format!("{} {} {}", u8::from(result), world.effects, world.draws);
    for entry in &world.trace {
        text += " |";
        for value in entry {
            let _ = write!(text, " {value}");
        }
    }
    text
}

/// The fixture's `Fixture(dir, length, mountain)`.
fn fixture(direction: u32, length: u32, mountain: bool) -> World {
    let mut w = World {
        direction,
        population: 0,
        tiles: HashMap::new(),
        length,
        entrance: None,
        mountain: None,
        failure: None,
        allow_crossings: true,
        trace: Vec::new(),
        effects: 0,
        draws: 0,
    };
    tile(&mut w, -1).roads = 1 << (3 - direction);
    if !mountain {
        tile(&mut w, 1).kind = TileType::MP_STATION;
    }
    w
}

type Case = (String, World);

/// The obstruction and mountain length matrix.
fn length_cases(dir: u32) -> Vec<Case> {
    let lengths = [1, 2, 4, 5, 6, 7, 8, 9, 255, 256, 257];
    let populations = [0, 999, 1000, 249_000, 250_000];
    let mut cases = Vec::new();
    for (mountain, length) in [false, true]
        .into_iter()
        .flat_map(|m| lengths.into_iter().map(move |l| (m, l)))
    {
        for population in populations {
            let mut w = fixture(dir, length, mountain);
            w.population = population;
            let label = format!("length={length} population={population} mountain={mountain}");
            cases.push((label, w));
        }
    }
    cases
}

/// Entrance and mountain slopes, interleaved per slope.
fn slope_cases(dir: u32) -> Vec<Case> {
    let mut cases = Vec::new();
    for slope in 0..32 {
        for (place, kind) in [(0, "entrance"), (2, "mountain")] {
            let mut w = fixture(dir, 4, true);
            *(if place == 0 {
                &mut w.entrance
            } else {
                &mut w.mountain
            }) = Some(slope);
            cases.push((format!("{kind}-slope={slope}"), w));
        }
    }
    cases
}

/// Continuation tiles at one end: every type, stop and facing, rail tunnels, then invalid.
fn continuation_cases(dir: u32, place: i32) -> Vec<Case> {
    let kinds = [
        TileType::MP_CLEAR,
        TileType::MP_ROAD,
        TileType::MP_RAILWAY,
        TileType::MP_STATION,
        TileType::MP_TUNNELBRIDGE,
    ];
    let mut cases = Vec::new();
    for (kind, stop, facing) in kinds.into_iter().flat_map(|kind| {
        (0..4).flat_map(move |stop| (0..4).map(move |facing| (kind, stop, facing)))
    }) {
        let mut w = fixture(dir, 4, true);
        let t = tile(&mut w, place);
        t.kind = kind;
        t.stop = stop;
        t.facing = facing;
        let label = format!(
            "continuation place={place} type={} stop={stop} facing={facing}",
            kind.to_underlying()
        );
        cases.push((label.clone(), w.clone()));
        if kind == TileType::MP_TUNNELBRIDGE {
            tile(&mut w, place).transport = TransportType::TRANSPORT_RAIL;
            cases.push((format!("rail-tunnel {label}"), w));
        }
    }
    let mut w = fixture(dir, 4, true);
    tile(&mut w, place).valid = false;
    cases.push((format!("invalid-continuation place={place}"), w));
    cases
}

/// One direction of the fixture's `Run()`, in order.
fn direction_cases(dir: u32) -> Vec<Case> {
    let mut cases = length_cases(dir);
    cases.extend(slope_cases(dir));
    let mut w = fixture(dir, 4, false);
    tile(&mut w, -1).roads = 0;
    cases.push(("disconnected".to_owned(), w));
    cases.extend(continuation_cases(dir, 1));
    cases.extend(continuation_cases(dir, 5));
    for place in 1..=4 {
        let mut w = fixture(dir, 4, true);
        tile(&mut w, place).valid = false;
        cases.push((format!("invalid-mountain-end place={place}"), w));
    }
    let mut w = fixture(dir, 4, true);
    tile(&mut w, 5).kind = TileType::MP_RAILWAY;
    w.allow_crossings = false;
    cases.push(("crossing-disabled".to_owned(), w));
    for failure in 0..3 {
        let mut w = fixture(dir, 4, true);
        w.failure = Some(failure);
        cases.push((format!("command-failure={failure}"), w));
    }
    cases
}

/// Whether no map gives the slope of a case: a tile always has a corner at its lowest height,
/// so not all four are raised, and a steep slope has a raised corner. The fixture's stub
/// returned these slopes too.
fn is_impossible(w: &World) -> bool {
    [w.entrance, w.mountain]
        .into_iter()
        .flatten()
        .any(|slope| matches!(slope, 15 | 16 | 31))
}

/// Every case of the fixture's `Run()`, in order, with its inputs.
fn cases() -> Vec<Case> {
    (0..4)
        .flat_map(|dir| {
            direction_cases(dir)
                .into_iter()
                .map(move |(label, w)| (format!("{label} dir={dir}"), w))
        })
        .collect()
}

#[test]
fn tunnel_growth_matches_original_fixture_matrix() {
    let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
    // The fixture's road-type registry and clock: one road type, 1950-01-01 at date 0.
    // The registry mask is a process-wide scalar serialized by the lock.
    let saved_mask = crate::type_registry::exchange_roadtypes_road(RoadTypes::from_element(
        RoadType::ROADTYPE_ROAD,
    ));
    let saved_date = crate::timer_game_common::calendar_date();
    let saved_year = crate::timer_game_common::calendar_year();
    crate::timer_game_common::set_calendar_date(
        crate::timer_game_calendar::CalendarDate::from_base(0),
    );
    crate::timer_game_common::set_calendar_year(
        crate::timer_game_calendar::CalendarYear::from_base(1950),
    );
    let oracle = oracle::parse(ORACLE);
    let original = &oracle["tunnel"];
    let (mut compared, mut skipped) = (0, Vec::new());
    for (case, (inputs, world)) in cases().into_iter().enumerate() {
        if is_impossible(&world) {
            skipped.push(inputs);
            continue;
        }
        assert_eq!(Some(run(world).as_str()), original.case(case), "{inputs}");
        compared += 1;
    }
    crate::type_registry::exchange_roadtypes_road(saved_mask);
    crate::timer_game_common::set_calendar_date(saved_date);
    crate::timer_game_common::set_calendar_year(saved_year);
    // The rows without an input a map can give: three slopes, two places, four directions.
    let impossible: Vec<String> = (0..4)
        .flat_map(|dir| {
            [15, 16, 31].into_iter().flat_map(move |slope| {
                ["entrance", "mountain"].map(|kind| format!("{kind}-slope={slope} dir={dir}"))
            })
        })
        .collect();
    assert_eq!(skipped, impossible);
    assert_eq!((compared, original.len()), (1484, 1508));
}
