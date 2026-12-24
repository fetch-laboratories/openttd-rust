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
use std::ptr;

const ORACLE: &str = include_str!("tunnel-oracle.txt");
const TOWN: u32 = 17;
const START: u32 = 512 * 1024 + 512;

/// One fixture tile; absent tiles read as the default.
#[derive(Clone, Copy)]
struct Tile {
    kind: TileType,
    slope: u32,
    z: u32,
    roads: u32,
    stop: u32,
    facing: u32,
    transport: TransportType,
    valid: bool,
}
const DEFAULT_TILE: Tile = Tile {
    kind: TileType::MP_CLEAR,
    slope: 0,
    z: 4,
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
fn at(tile: u32) -> Tile {
    if tile >= 1024 * 1024 || tile % 1024 == 1023 || tile / 1024 == 1023 {
        return Tile {
            valid: false,
            ..DEFAULT_TILE
        };
    }
    with(|w| w.tiles.get(&tile).copied().unwrap_or(DEFAULT_TILE))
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

extern "C" fn map_log_x() -> u32 {
    10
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
    static OWNER: RefCell<State> = RefCell::new(State::default());
}
extern "C" fn town_owner_by_id(id: u32) -> *mut State {
    assert_eq!(id, TOWN);
    OWNER.with(RefCell::as_ptr)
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
extern "C" fn town_by_id(id: u32) -> *mut crate::town_type::TownHandle {
    assert_eq!(id, TOWN);
    ptr::NonNull::dangling().as_ptr()
}
extern "C" fn tile_valid(id: u32) -> bool {
    at(id).valid
}
extern "C" fn tile_slope(id: u32) -> u8 {
    at(id).slope as u8
}
extern "C" fn tile_z(id: u32) -> i32 {
    at(id).z as i32
}
extern "C" fn road_bits(id: u32, road_tram: u8, straight: bool) -> u8 {
    assert!(road_tram == 0 && straight);
    at(id).roads as u8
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
/// `GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET` for a drive-through stop. Every other field and tile
/// stays zero.
fn install_map(tiles: &HashMap<u32, Tile>) {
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
                height: 0,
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
            extended[index as usize].m6 = 0;
        }
        for (&index, tile) in tiles {
            let Some(fields) = base.get_mut(index as usize) else {
                continue;
            };
            fields.r#type = tile.kind.to_underlying() << 4;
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
    install_map(&world.tiles);
    WORLD.with(|slot| *slot.borrow_mut() = Some(world));
    OWNER.with(|owner| {
        *owner.borrow_mut() = State::default();
        owner.borrow_mut().simulation.population = population;
    });
    let mut leaves = TOWN_LEAVES;
    leaves.map_log_x = map_log_x;
    leaves.road_info = road_info;
    leaves.build_tunnel = build_tunnel;
    let mut services = SHARED;
    services.town_owner_by_id = town_owner_by_id;
    services.map = crate::map_func::fixture::statics();
    services.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        allow_town_level_crossings: Box::leak(Box::new(with(|w| w.allow_crossings))),
        ..crate::settings_type::SettingAddresses::NULL
    }));
    services.random = random;
    services.town_by_id = town_by_id;
    services.tile_valid = tile_valid;
    services.tile_slope = tile_slope;
    services.tile_z = tile_z;
    services.road_bits = road_bits;
    let mut engine = engine(&raw const leaves, &raw const services);
    engine.build_road = build_road;
    let t = TownID::from_base(TOWN as u16);
    let result = engine.bind(t).grow_town_with_tunnel(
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
        failure: None,
        allow_crossings: true,
        trace: Vec::new(),
        effects: 0,
        draws: 0,
    };
    tile(&mut w, -1).roads = 1 << (3 - direction);
    for i in 0..=length {
        let t = tile(&mut w, i as i32);
        t.z = if i == 0 || i == length { 4 } else { 5 };
        t.slope = [12, 6, 3, 9][direction as usize];
    }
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
            tile(&mut w, place).slope = slope;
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
    let actual: Vec<_> = cases()
        .into_iter()
        .map(|(inputs, world)| (inputs, run(world)))
        .collect();
    crate::type_registry::exchange_roadtypes_road(saved_mask);
    crate::timer_game_common::set_calendar_date(saved_date);
    crate::timer_game_common::set_calendar_year(saved_year);
    assert_eq!(oracle::check(&oracle, "tunnel", actual), 1508);
}
