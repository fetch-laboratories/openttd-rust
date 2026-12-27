/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the drawn scenes do not tell apart: which tile a foundation changes, and the heights at
//! an edge on their own.
use super::*;
use crate::gfx_type::SpriteType;
use crate::landscape::get_slope_pixel_z_in_corner;
use crate::map_func::fixture::TestMap;
use crate::slope_func::{halftile_slope, steep_slope};
use crate::spritecache::testing::set_sprite;
use crate::viewport::testing::{begin_empty_view, current_tile, place_current_tile};

const TILE: TileIndex = TileIndex::from_base(5 * 64 + 5);

/// Draw a leveled foundation, whose sprite the view clips, on a tile with its west corner raised
/// that starts at a height.
#[expect(unsafe_code, reason = "calls the export for a tile of the test")]
fn level(ti: *mut TileInfo) {
    begin_empty_view();
    // SAFETY: The caller's tile is live.
    unsafe { openttd_rust_draw_foundation(ti, Foundation::FOUNDATION_LEVELED) };
}

/// `DrawFoundation` changes the tile C++ gives it. That is `_cur_ti` while a tile is drawn, from
/// which the ground sprites on a clipped foundation take their place, and any other tile leaves
/// `_cur_ti` alone. A tile procedure in Rust has a copy, and the foundation changes both.
#[test]
fn a_clipped_foundation_changes_the_tile_that_is_drawn() {
    let map = TestMap::new(6, 6).with_movement();
    crate::services_assert::bind_test_services(map.shared(), true);
    // The leveled foundation for a raised west corner without walls to the north, of no size.
    let sprite = SPR_SLOPES_VIRTUAL_BASE + 3 * SpriteID::from(TRKFOUND_BLOCK_SIZE) + 1;
    set_sprite(sprite, SpriteType::Normal, 1, &[0; 8]);

    let sloped = |z| TileInfo {
        x: 80,
        y: 80,
        z,
        tileh: Slope::SLOPE_W,
        tile: TILE,
    };
    let leveled = |z| TileInfo {
        tileh: Slope::SLOPE_FLAT,
        ..sloped(z)
    };

    level(place_current_tile(sloped(16)));
    assert_eq!(current_tile(), leveled(24));

    let mut own = sloped(40);
    level(&raw mut own);
    assert_eq!((own, current_tile()), (leveled(48), leveled(24)));

    let mut copy = sloped(64);
    place_current_tile(copy);
    begin_empty_view();
    map.with_world(|w| draw_foundation(w, &mut copy, Foundation::FOUNDATION_LEVELED));
    assert_eq!((copy, current_tile()), (leveled(72), leveled(72)));
}

/// Each edge has the heights of its two corners, the one that is nearer to the viewer first. An
/// edge at the corner of a halftile has the height of that corner at both ends.
#[test]
fn an_edge_has_the_heights_of_its_corners() {
    const W: Corner = Corner::CORNER_W;
    const S: Corner = Corner::CORNER_S;
    const E: Corner = Corner::CORNER_E;
    const N: Corner = Corner::CORNER_N;
    let edges = [
        (DiagDirection::DIAGDIR_NE, [E, N]),
        (DiagDirection::DIAGDIR_SE, [S, E]),
        (DiagDirection::DIAGDIR_SW, [S, W]),
        (DiagDirection::DIAGDIR_NW, [W, N]),
    ];
    let steep = [W, S, E, N].map(steep_slope);
    for slope in (0..15).map(Slope::from_underlying).chain(steep) {
        for (edge, corners) in edges {
            let expected = corners.map(|corner| get_slope_pixel_z_in_corner(slope, corner));
            let (z1, z2) = get_slope_pixel_z_on_edge(slope, edge);
            assert_eq!([z1, z2], expected, "{slope:?}, {edge:?}");
        }
    }
    for (corner, opposite) in [(W, E), (S, N), (E, W), (N, S)] {
        let raised = slope_with_one_corner_raised(corner);
        let both = raised | slope_with_one_corner_raised(opposite);
        for slope in [raised, both, steep_slope(corner)] {
            for (edge, corners) in edges {
                let at = |end| {
                    if corners.contains(&corner) {
                        corner
                    } else {
                        end
                    }
                };
                let expected = corners.map(|end| get_slope_pixel_z_in_corner(slope, at(end)));
                let (z1, z2) = get_slope_pixel_z_on_edge(halftile_slope(slope, corner), edge);
                assert_eq!([z1, z2], expected, "{slope:?} at {corner:?}, {edge:?}");
            }
        }
    }
}
