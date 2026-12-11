/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Frozen observations from the unchanged original, replacing `MovementGap` in
//! `tools/simulation/landscape-loop-reference.cpp`. The existing `landscape.py`
//! extractor supplied `slope_func.h`, track helpers/tables, `GetRailFoundation`,
//! `GetRoadFoundation`, `GetPartialPixelZ`, `GetTileSlopeGivenHeight`,
//! `GetTilePixelSlopeOutsideMap`, `GetSlopePixelZ_Void` and `GetSlopePixelZOutsideMap`.
//! The original-only runner used `MovementGap`'s identical inputs and height shim;
//! no candidate function or output contributed an expected value. Native ABI
//! round trips remain in `ground_protocol.hpp` and `landscape_protocol.hpp`.

use super::{MovementServices, MovementVehicle, VehicleRef};
use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, fixture};
use crate::road_type::RoadBits;
use crate::road_type::RoadTramType;
use crate::road_type::RoadType;
use crate::services::Services;
use crate::slope_type::Slope;
use crate::track_type::TrackBits;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;

// Raw slope input bytes used by the retiring native corpus, including the
// original's nonnumeric order of the four steep corners.
const SLOPES: [u8; 19] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 12, 14, 11, 27, 23, 30, 29,
];
const X_COORDS: [i32; 13] = [
    i32::MIN,
    -65537,
    -16,
    -1,
    0,
    1,
    15,
    16,
    1023,
    1024,
    65535,
    65536,
    i32::MAX,
];
const Y_COORDS: [i32; 10] = [i32::MIN, -16, -1, 0, 15, 1023, 1024, 65535, 65536, i32::MAX];

fn rows(text: &str) -> impl Iterator<Item = Vec<i32>> + '_ {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split_whitespace()
                .map(|value| value.parse().unwrap())
                .collect()
        })
}

#[test]
fn foundations_match_original() {
    let mut oracle = rows(include_str!("foundation-oracle.txt"));
    let mut cases = 0;
    for slope in SLOPES {
        let expected = oracle.next().unwrap();
        assert_eq!(expected.len(), 513);
        assert_eq!(expected[0], i32::from(slope));
        for bits in u8::MIN..=u8::MAX {
            let index = 1 + usize::from(bits) * 2;
            assert_eq!(
                i32::from(
                    super::get_rail_foundation(
                        Slope::from_underlying(slope),
                        TrackBits::from_underlying(bits),
                        |ok| assert!(ok)
                    )
                    .to_underlying()
                ),
                expected[index],
                "rail slope {slope}, mask {bits}"
            );
            assert_eq!(
                i32::from(
                    super::get_road_foundation(
                        Slope::from_underlying(slope),
                        RoadBits::from_underlying(bits),
                        |ok| assert!(ok)
                    )
                    .to_underlying()
                ),
                expected[index + 1],
                "road slope {slope}, mask {bits}"
            );
            cases += 2;
        }
    }
    assert!(oracle.next().is_none());
    assert_eq!(cases, 9728);
}

#[cfg(test)]
thread_local! {
    static DIMENSIONS: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}
extern "C" fn max_x() -> u32 {
    DIMENSIONS.get().0 - 1
}
extern "C" fn max_y() -> u32 {
    DIMENSIONS.get().1 - 1
}
extern "C" fn random(_: *mut c_void) -> u32 {
    unreachable!()
}
extern "C" fn compatible(_: VehicleRef) -> u64 {
    unreachable!()
}
extern "C" fn speed(_: RoadType) -> u16 {
    unreachable!()
}
#[cfg(test)]
extern "C" fn kind(_: VehicleRef) -> RoadTramType {
    unreachable!()
}
extern "C" fn resolve(_: VehicleRef) -> MovementVehicle {
    unreachable!()
}
extern "C" fn check(ok: bool) {
    assert!(ok);
}

fn services(shared: &Services) -> MovementServices {
    MovementServices {
        shared,
        orders: ptr::null(),
        train: ptr::null(),
        vehicle: ptr::null(),
        tunnel_bridge: ptr::null(),
        road_compatible: compatible,
        road_type_speed: speed,
        road_kind: kind,
        resolve,
        native_assert: check,
        objects: ptr::null(),
        town: ptr::null(),
        industry_tiles: ptr::null(),
    }
}

fn allocation(log_x: u32, log_y: u32) -> (Vec<BaseTileLayout>, Vec<ExtendedTileLayout>) {
    let mut tiles: Vec<_> = (0..1_u32 << (log_x + log_y))
        .map(|_| BaseTileLayout {
            kind: 0,
            height: 3,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let extended: Vec<_> = (0..tiles.len())
        .map(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    DIMENSIONS.set((1 << log_x, 1 << log_y));
    fixture::set(
        TileTypeAllocation {
            base: tiles.as_mut_ptr(),
            extended: extended.as_ptr(),
            count: 1 << (log_x + log_y),
            assertions: true,
        },
        log_x,
    );
    (tiles, extended)
}

#[test]
fn extreme_coordinates_match_original() {
    let mut shared = crate::services::fixture(ptr::null_mut(), random);
    shared.map_max_x = max_x;
    shared.map_max_y = max_y;
    let movement = services(&shared);
    let mut oracle = rows(include_str!("coordinate-oracle.txt"));
    let mut cases = 0;
    for log_x in [6, 12] {
        for log_y in [6, 12] {
            let (mut tiles, _extended) = allocation(log_x, log_y);
            for slope in SLOPES {
                let expected = oracle.next().unwrap();
                assert_eq!(expected.len(), 133);
                assert_eq!(
                    expected[..3],
                    [
                        i32::try_from(log_x).unwrap(),
                        i32::try_from(log_y).unwrap(),
                        i32::from(slope)
                    ]
                );
                let corner = |raised: Slope| {
                    3 + u8::from(Slope::from_underlying(slope) & raised != Slope::SLOPE_FLAT)
                };
                tiles[0].height = corner(Slope::SLOPE_N);
                tiles[1].height = corner(Slope::SLOPE_W);
                tiles[1 << log_x].height = corner(Slope::SLOPE_E);
                tiles[(1 << log_x) + 1].height = corner(Slope::SLOPE_S);
                for (index, (x, y)) in X_COORDS
                    .into_iter()
                    .flat_map(|x| Y_COORDS.map(|y| (x, y)))
                    .enumerate()
                {
                    // Initialized tables and allocation remain live for this
                    // entry; callbacks neither reset nor yield the map.
                    let actual = movement.get_slope_pixel_z_outside_map(x, y);
                    assert_eq!(
                        actual,
                        expected[3 + index],
                        "map {log_x}/{log_y}, slope {slope}, ({x}, {y})"
                    );
                    cases += 1;
                }
            }
        }
    }
    fixture::set(
        TileTypeAllocation {
            base: ptr::null(),
            extended: ptr::null(),
            count: 0,
            assertions: true,
        },
        0,
    );
    assert!(oracle.next().is_none());
    assert_eq!(cases, 9880);
}

#[cfg(test)]
thread_local! {
    static FAILED: Cell<usize> = const { Cell::new(0) };
}
/// `ApplyFoundationToSlope` stand-in that adds the foundation's code in height levels and
/// keeps the slope, so each foundation `GetRoadFoundation` returns gives its own height.
extern "C" fn foundation_as_height(
    f: crate::slope_type::Foundation,
    slope: Slope,
) -> crate::services::FoundationSlope {
    crate::services::FoundationSlope {
        z: i32::from(f.to_underlying()),
        slope,
    }
}
extern "C" fn record(ok: bool) {
    if !ok {
        FAILED.set(FAILED.get() + 1);
    }
}

/// `GetSlopePixelZ` on a normal road, which the road arm reads under its proof inside the
/// map and through the asserting readers past it. A 16x16 map with two tiles of real padding
/// past its count of 256: tile (1, 1) is a normal `ROAD_X` road with its north corner raised
/// (`SLOPE_N`), and tile (2, 1) the same road on flat ground; tile (5, 1) is the same slope
/// with `ROAD_X` in the tram bits of `m3` only, and tile (9, 1) the same slope with no bits,
/// so `GetAllRoadBits`' tram half changes the foundation; the padded tile 256, which
/// `TileVirtXY` gives for (0, 256), is the same sloped road, with its west corner on the
/// padded tile 257. Inside the map no assertion fails; on the padded tile the failed
/// assertions are those the readers make there. The heights and the failed-assertion counts
/// are those of the asserting readers alone, recorded before the proof was added. The
/// foundation stand-in adds each foundation's code in height levels, so the road and tram
/// bits that choose it show in the heights.
#[test]
fn road_slope_pixel_z_reads_under_its_proof_inside_the_map_and_asserts_past_it() {
    // Both tables are finished through their owning raw pointers before the first
    // reference to either is formed, so no write follows a reborrow.
    let shared = Box::into_raw(Box::new(crate::services::fixture(ptr::null_mut(), random)));
    // SAFETY: `shared` is the sole pointer to a live leaked table.
    unsafe {
        (*shared).map_max_x = max_x;
        (*shared).map_max_y = max_y;
        (*shared).apply_foundation = foundation_as_height;
    }
    // SAFETY: The temporary reference ends here; `shared` is reset below to the owning pointer.
    let movement = Box::into_raw(Box::new(MovementServices {
        native_assert: record,
        ..services(unsafe { &*shared })
    }));
    // SAFETY: Both pointers own live leaked tables; no reference to either exists yet.
    let movement = unsafe {
        (*movement).shared = shared;
        (*shared).movement = movement;
        &*movement
    };
    let road = |height: u8, m5: u8, m3: u8| BaseTileLayout {
        kind: crate::tile_type::TileType::MP_ROAD.to_underlying() << 4,
        height,
        m2: 0,
        m1: 0,
        m3,
        m4: 0,
        m5,
    };
    let road_x = RoadBits::ROAD_X.to_underlying();
    let mut tiles: Vec<_> = (0..258)
        .map(|_| BaseTileLayout {
            kind: 0,
            height: 3,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    tiles[17] = road(4, road_x, 0);
    tiles[18] = road(3, road_x, 0);
    tiles[21] = road(4, 0, RoadBits::ROAD_NW.to_underlying());
    tiles[25] = road(4, 0, 0);
    tiles[256] = road(4, road_x, 0);
    let extended: Vec<_> = (0..tiles.len())
        .map(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    DIMENSIONS.set((16, 16));
    fixture::set(
        TileTypeAllocation {
            base: tiles.as_mut_ptr(),
            extended: extended.as_ptr(),
            count: 256,
            assertions: true,
        },
        4,
    );
    let mut observed = Vec::new();
    for (x, y) in [
        (16, 16),
        (24, 24),
        (31, 19),
        (40, 20),
        (80, 16),
        (88, 24),
        (95, 19),
        (144, 16),
        (152, 24),
        (159, 19),
        (0, 256),
        (8, 260),
    ] {
        FAILED.set(0);
        // Initialized tables and allocation remain live for this entry; the handler
        // returns and neither resets nor yields the map.
        let z = movement.get_slope_pixel_z(x, y, true);
        observed.push((x, y, z, FAILED.get()));
    }
    fixture::set(
        TileTypeAllocation {
            base: ptr::null(),
            extended: ptr::null(),
            count: 0,
            assertions: true,
        },
        0,
    );
    assert_eq!(
        observed,
        [
            (16, 16, 48, 0),
            (24, 24, 40, 0),
            (31, 19, 40, 0),
            (40, 20, 24, 0),
            (80, 16, 40, 0),
            (88, 24, 32, 0),
            (95, 19, 32, 0),
            (144, 16, 32, 0),
            (152, 24, 24, 0),
            (159, 19, 24, 0),
            (0, 256, 48, 6),
            (8, 260, 42, 6),
        ]
    );
}
