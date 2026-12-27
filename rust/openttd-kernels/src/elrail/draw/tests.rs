/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What an image of a scene does not say on its own: which wires a junction hides, which edges
//! have a pylon, and the height at an edge.
use super::*;
use crate::gfx_type::SpriteType;
use crate::map_func::fixture::TestMap;
use crate::rail::{RailTypeFlag, RailTypeFlags};
use crate::spritecache::testing::set_sprite;
use crate::viewport::testing::begin_empty_view;

const NE: DiagDirection = DiagDirection::DIAGDIR_NE;
const SE: DiagDirection = DiagDirection::DIAGDIR_SE;
const SW: DiagDirection = DiagDirection::DIAGDIR_SW;
const NW: DiagDirection = DiagDirection::DIAGDIR_NW;

/// The tile at a position of a map of 64 by 64.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}

/// A flat map of 64 by 64 tiles, on which electric rail alone has wires.
fn electric_map() -> TestMap {
    let map = TestMap::new(6, 6).with_movement();
    crate::services_assert::bind_test_services(map.shared(), true);
    get_rail_type_info(RailType::RAILTYPE_ELECTRIC)
        .set_flags(RailTypeFlags::from_element(RailTypeFlag::Catenary));
    map
}

/// Lay tracks of a rail type.
fn lay(map: &mut TestMap, tile: TileIndex, tracks: TrackBits, rail_type: RailType) {
    map.set_tile_type(tile, TileType::MP_RAILWAY);
    map.set_m5(tile, tracks.to_underlying());
    map.set_m8(tile, rail_type.to_underlying().into());
}

/// The wires that `MaskWireBits` leaves at a junction, for each set of neighbours without a wire,
/// whose bit is the `DiagDirection`. The masks are what the statements of the original's body
/// give, compiled on their own.
#[test]
fn a_junction_hides_the_wires_to_unelectrified_neighbours() {
    let junctions: [(u8, [u8; 16]); 5] = [
        (
            0x03,
            [
                0x03, 0x03, 0x03, 0x03, 0x03, 0x02, 0x03, 0x02, 0x03, 0x03, 0x01, 0x01, 0x03, 0x02,
                0x01, 0x03,
            ],
        ),
        (
            0x0c,
            [
                0x0c, 0x08, 0x04, 0x0c, 0x04, 0x0c, 0x04, 0x04, 0x08, 0x08, 0x0c, 0x08, 0x0c, 0x08,
                0x04, 0x0c,
            ],
        ),
        (
            0x30,
            [
                0x30, 0x10, 0x10, 0x10, 0x20, 0x30, 0x30, 0x10, 0x20, 0x30, 0x30, 0x10, 0x20, 0x20,
                0x20, 0x30,
            ],
        ),
        (
            0x25,
            [
                0x25, 0x01, 0x05, 0x01, 0x24, 0x24, 0x04, 0x04, 0x21, 0x01, 0x01, 0x01, 0x20, 0x20,
                0x01, 0x25,
            ],
        ),
        (
            0x3f,
            [
                0x3f, 0x1a, 0x15, 0x10, 0x26, 0x02, 0x04, 0x02, 0x29, 0x08, 0x01, 0x01, 0x20, 0x02,
                0x01, 0x3f,
            ],
        ),
    ];
    let mut map = electric_map();
    for (tracks, expected) in junctions {
        let tracks = TrackBits::from_underlying(tracks);
        lay(&mut map, at(5, 5), tracks, RailType::RAILTYPE_ELECTRIC);
        for (unelectrified, wires) in (0_u8..).zip(expected) {
            let neighbours = [(NE, 4, 5), (SE, 5, 6), (SW, 6, 5), (NW, 5, 4)];
            for (d, x, y) in neighbours {
                let rail_type = if has_bit(unelectrified, d.to_underlying()) {
                    RailType::RAILTYPE_RAIL
                } else {
                    RailType::RAILTYPE_ELECTRIC
                };
                lay(&mut map, at(x, y), TrackBits::TRACK_BIT_ALL, rail_type);
            }
            let left = map.with_world(|world| mask_wire_bits(world, at(5, 5), tracks));
            assert_eq!(
                left.to_underlying(),
                wires,
                "{tracks:?} without {unelectrified:#06b}"
            );
        }
    }
}

/// A straight and level line has a pylon at every second edge, in each of the six directions: of
/// its two edges a tile has a pylon at one, and the two tiles at an edge agree about it.
#[test]
fn a_straight_line_has_a_pylon_at_every_second_edge() {
    use TrackBits as B;
    for pylon in 0..8 {
        set_sprite(SPR_PYLON_BASE + pylon, SpriteType::Normal, 1, &[0; 8]);
    }
    // The tracks of a line on its even and its odd tiles, and the step from an even tile to the
    // odd one and from there to the next even one.
    let lines = [
        ([B::TRACK_BIT_X, B::TRACK_BIT_X], [SW, SW]),
        ([B::TRACK_BIT_Y, B::TRACK_BIT_Y], [SE, SE]),
        ([B::TRACK_BIT_LOWER, B::TRACK_BIT_UPPER], [SE, NE]),
        ([B::TRACK_BIT_LEFT, B::TRACK_BIT_RIGHT], [SW, SE]),
    ];
    for (tracks, steps) in lines {
        for (x, y) in [(20, 20), (20, 21), (21, 20), (21, 21)] {
            let mut map = electric_map();
            let mut line = vec![at(x, y)];
            for i in 0..8 {
                let next =
                    map.with_world(|w| line[i] + w.dimensions.tile_offs_by_diag_dir(steps[i % 2]));
                line.push(next);
            }
            for (i, &tile) in line.iter().enumerate() {
                lay(&mut map, tile, tracks[i % 2], RailType::RAILTYPE_ELECTRIC);
            }
            let pylons = |i: usize| {
                begin_empty_view();
                map.with_world(|world| {
                    let tile = line[i];
                    let home = TrackTile::new(tracks[i % 2], tracks[i % 2], Slope::SLOPE_FLAT);
                    let ti = TileInfo {
                        x: (world.dimensions.tile_x(tile) * TILE_SIZE).cast_signed(),
                        y: (world.dimensions.tile_y(tile) * TILE_SIZE).cast_signed(),
                        z: 0,
                        tileh: Slope::SLOPE_FLAT,
                        tile,
                    };
                    draw_pylons(
                        world,
                        &ti,
                        &home,
                        Corner::CORNER_INVALID,
                        DiagDirections::EMPTY,
                    )
                })
            };
            // The ends of a line always have a pylon, so look at the tiles between.
            for i in 1..7 {
                let back = reverse_diag_dir(steps[(i - 1) % 2]);
                let [behind, ahead] = [back, steps[i % 2]].map(|edge| pylons(i).test(edge));
                assert_ne!(behind, ahead, "{:?} from {x}, {y}: tile {i}", tracks[0]);
                let next = pylons(i + 1).test(reverse_diag_dir(steps[i % 2]));
                assert_eq!(ahead, next, "{:?} from {x}, {y}: edge {i}", tracks[0]);
            }
        }
    }
}

/// The height at an edge is that of the track: on top of a foundation, so that it differs from the
/// neighbour's below, and along the ramp of a bridge head, which begins at the ground on a level
/// tile and is level on a slope.
#[test]
fn the_height_at_an_edge_is_that_of_the_track() {
    let mut map = electric_map();
    // Raise the south-west edge of the tile at 5, 5, whose track along the slope gets a leveled
    // foundation.
    let along_y = TrackBits::TRACK_BIT_Y;
    map.set_height(at(6, 5), 1);
    map.set_height(at(6, 6), 1);
    lay(&mut map, at(5, 5), along_y, RailType::RAILTYPE_ELECTRIC);
    lay(&mut map, at(4, 5), along_y, RailType::RAILTYPE_ELECTRIC);
    // Bridge heads for rail that lead to the north-east: on a level tile, and on one whose
    // south-west edge is raised.
    for x in [20, 30] {
        map.set_tile_type(at(x, 20), TileType::MP_TUNNELBRIDGE);
        map.set_m5(at(x, 20), 1 << 7 | NE.to_underlying());
    }
    map.set_height(at(31, 20), 1);
    map.set_height(at(31, 21), 1);

    map.with_world(|world| {
        let edges = |x, y| [NE, SE, SW, NW].map(|edge| get_pcp_elevation(world, at(x, y), edge));
        assert_eq!(edges(5, 5), [8, 8, 8, 8], "on the foundation");
        assert_eq!(edges(4, 5), [0, 0, 0, 0], "beside the foundation");
        assert_eq!(edges(20, 20), [8, 4, 0, 4], "the ramp of a level tile");
        assert_eq!(edges(30, 20), [8, 8, 8, 8], "the ramp of a slope");
    });
}
