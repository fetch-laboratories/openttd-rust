/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What an image of a scene does not say on its own: which ground a junction has, which sprite of a
//! small custom set a fence is, and the side of the signals for each pair of settings.
use super::*;
use crate::gfx_type::SpriteType;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::{ResultSpriteGroup, Services, SpriteGroup, SpriteGroupID};
use crate::spritecache::testing::set_sprite;
use crate::test_kit::leak;
use crate::tile_type::TileType;
use crate::viewport::testing::{begin_wide_view, shown_images};

const TILE: TileIndex = TileIndex::from_base(5 * 64 + 5);

/// Load `count` sprites of no size from `first`.
fn load(first: SpriteID, count: SpriteID) {
    for sprite in first..first + count {
        set_sprite(sprite, SpriteType::Normal, 1, &[0; 8]);
    }
}

/// The table of the lookups.
extern "C" fn sprite_groups() -> *const Services {
    leak(Services::TEST_TABLE)
}

/// The tile at the height 0 with this slope.
const fn tile_with(tileh: Slope) -> TileInfo {
    TileInfo {
        x: 80,
        y: 80,
        z: 0,
        tileh,
        tile: TILE,
    }
}

/// Of the five ground sprites, each junction has the one that leaves free the side of the tile that
/// no track reaches: SW, NE, SE or NW, in the order of the sprites, or the one for all sides. The
/// overlay sets have theirs from sprite 11.
#[test]
fn a_junction_has_the_ground_of_the_sides_it_reaches() {
    const X: u8 = TrackBits::TRACK_BIT_X.to_underlying();
    const Y: u8 = TrackBits::TRACK_BIT_Y.to_underlying();
    const N: u8 = TrackBits::TRACK_BIT_UPPER.to_underlying();
    const S: u8 = TrackBits::TRACK_BIT_LOWER.to_underlying();
    const W: u8 = TrackBits::TRACK_BIT_LEFT.to_underlying();
    const E: u8 = TrackBits::TRACK_BIT_RIGHT.to_underlying();
    // One track, a crossing and two parallel tracks have sprites of their own.
    let whole = [0, X, Y, N, S, W, E, X | Y, N | S, W | E];
    let sides = [
        vec![Y | S, Y | W, S | W, Y | S | W],
        vec![Y | N, Y | E, N | E, Y | N | E],
        vec![X | S, X | E, S | E, X | S | E],
        vec![X | N, X | W, N | W, X | N | W],
    ];

    crate::type_registry::reset_types();
    let map = TestMap::new(6, 6);
    crate::services_assert::bind_test_services(map.shared(), true);
    let rti = get_rail_type_info(RailType::RAILTYPE_RAIL);
    load(rti.single_x(), 60);
    load(100, 40);
    let ti = tile_with(Slope::SLOPE_FLAT);
    for tracks in (0..TrackBits::TRACK_BIT_ALL.to_underlying() + 1).filter(|t| !whole.contains(t)) {
        let offset = (0..)
            .zip(&sides)
            .find_map(|(offset, junctions)| junctions.contains(&tracks).then_some(offset))
            .unwrap_or(4);
        let tracks = TrackBits::from_underlying(tracks);

        begin_wide_view();
        draw_combined_track(&ti, tracks, RailGroundType::Grass, rti);
        let (ground, _) = shown_images();
        assert_eq!(ground[0], rti.ground() + offset, "{tracks:?}");

        begin_wide_view();
        draw_junction_overlay(100, 120, tracks, TrackBits::TRACK_BIT_NONE);
        let (ground, _) = shown_images();
        assert_eq!(ground[0], 100 + 11 + offset, "{tracks:?}");
    }
}

/// A fence is the sprite of its `RailFenceOffset`, counted round a custom set of fewer sprites. The
/// set of a rail type without one is the original's eight.
#[test]
fn a_fence_counts_round_the_sprites_of_its_set() {
    const FENCES: SpriteID = 100;
    let mut map = TestMap::new(6, 6);
    crate::type_registry::reset_types();
    let shared = crate::services::Services {
        sprite_groups,
        ..*map.shared()
    };
    crate::services_assert::bind_test_services(&shared, true);
    map.set_tile_type(TILE, TileType::MP_RAILWAY);
    let rti = get_rail_type_info(RailType::RAILTYPE_RAIL);
    load(FENCES, 5);
    load(SPR_TRACK_FENCE_FLAT_X, 8);
    let group = leak(ResultSpriteGroup {
        base: SpriteGroup::of::<ResultSpriteGroup>(SpriteGroupID::Invalid),
        num_sprites: 5,
        sprite: FENCES,
    });

    // The slopes and grounds that show each fence, in the order of `RailFenceOffset`.
    let fences = [
        (Slope::SLOPE_FLAT, RailGroundType::FenceNW),
        (Slope::SLOPE_FLAT, RailGroundType::FenceNE),
        (Slope::SLOPE_FLAT, RailGroundType::FenceVert1),
        (Slope::SLOPE_FLAT, RailGroundType::FenceHoriz1),
        (Slope::SLOPE_SW, RailGroundType::FenceNW),
        (Slope::SLOPE_SE, RailGroundType::FenceNE),
        (Slope::SLOPE_NE, RailGroundType::FenceNW),
        (Slope::SLOPE_NW, RailGroundType::FenceNE),
        (Slope::SLOPE_FLAT, RailGroundType::FenceSE),
        (Slope::SLOPE_FLAT, RailGroundType::FenceSW),
        (Slope::SLOPE_FLAT, RailGroundType::FenceVert2),
        (Slope::SLOPE_FLAT, RailGroundType::FenceHoriz2),
        (Slope::SLOPE_SW, RailGroundType::FenceSE),
        (Slope::SLOPE_SE, RailGroundType::FenceSW),
        (Slope::SLOPE_NE, RailGroundType::FenceSE),
        (Slope::SLOPE_NW, RailGroundType::FenceSW),
    ];
    let custom: *const SpriteGroup = &raw const group.base;
    for (group, first, count) in [
        (std::ptr::null(), SPR_TRACK_FENCE_FLAT_X, 8),
        (custom, FENCES, 5),
    ] {
        rti.set_group(RailTypeSpriteGroup::RTSG_FENCES, group);
        for (rfo, (tileh, rgt)) in (0..).zip(fences) {
            begin_wide_view();
            map.with_world(|world| {
                world.set_rail_ground_type(TILE, rgt);
                draw_track_details(world, &tile_with(tileh), rti, PAL_NONE);
            });
            let (_, parents) = shown_images();
            assert_eq!(parents, [first + rfo % count], "{tileh:?}, {rgt:?}");
        }
    }
}

/// Signals stand on the left, on the driving side or on the right. The driving side is the default.
#[test]
fn signals_stand_on_the_side_of_the_settings() {
    let settings = settings_game();
    for (signal_side, road_side, right) in [
        (0, 0, false),
        (0, 1, false),
        (1, 0, false),
        (1, 1, true),
        (2, 0, true),
        (2, 1, true),
    ] {
        settings.construction.train_signal_side.set(signal_side);
        settings.vehicle.road_side.set(road_side);
        assert_eq!(is_signal_side_right(), right, "{signal_side}, {road_side}");
    }
}
