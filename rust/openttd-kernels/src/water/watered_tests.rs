/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `IsWateredTile` of the tiles whose answer depends on the direction, worked out from
//! `water_cmd.cpp`.
use super::*;
use crate::company_type::CompanyID;
use crate::industry_type::{IndustryGfx, IndustryID};
use crate::map_func::fixture::TestMap;
use crate::rail_type::RailType;

/// Tile (5, 5) of a 64 by 64 map, and its neighbour in the direction `DIR_NE`.
const TILE: TileIndex = TileIndex::from_base(5 * 64 + 5);
const NEIGHBOUR: TileIndex = TileIndex::from_base(5 * 64 + 4);

/// The directions, by number, from which [`TILE`] is water.
fn watered(map: &TestMap) -> Vec<u8> {
    map.with_world(|w| {
        (0..8)
            .filter(|&from| is_watered_tile(w, TILE, Direction::from_underlying(from)))
            .collect()
    })
}

/// A coast and the water of a half tile are water towards the three directions that face away
/// from the raised corner, and only with one corner raised.
#[test]
fn a_half_tile_of_water_is_seen_from_its_low_side() {
    use Direction as D;
    for rail in [false, true] {
        for (corner, directions) in [
            (None, vec![]),
            (Some(1), vec![D::DIR_NE, D::DIR_E, D::DIR_SE]), // the west corner
            (Some(65), vec![D::DIR_N, D::DIR_NE, D::DIR_NW]), // the south corner
            (Some(64), vec![D::DIR_SW, D::DIR_W, D::DIR_NW]), // the east corner
            (Some(0), vec![D::DIR_SE, D::DIR_S, D::DIR_SW]), // the north corner
        ] {
            let mut map = TestMap::new(6, 6);
            if let Some(corner) = corner {
                map.set_height(TileIndex::from_base(TILE.base() + corner), 1);
            }
            map.with_world(|w| {
                if rail {
                    let (owner, track) = (CompanyID::from_base(0), TrackBits::TRACK_BIT_LEFT);
                    w.make_rail_normal(TILE, owner, track, RailType::RAILTYPE_RAIL);
                } else {
                    w.make_shore(TILE);
                }
            });
            if rail {
                assert_eq!(watered(&map), [0; 0], "rail without water");
                map.with_world(|w| w.set_rail_ground_type(TILE, RailGroundType::HalfTileWater));
            }
            let expected: Vec<_> = directions.iter().map(|d| d.to_underlying()).collect();
            assert_eq!(watered(&map), expected, "rail {rail}, corner {corner:?}");
        }
    }
}

/// An oil rig and an industry are water where they stand on water. On land they are water only
/// towards a neighbour of their own: for an oil rig any industry or oil rig, for an industry its
/// own tiles or an oil rig.
#[test]
fn an_industry_draws_no_edge_towards_itself() {
    const ALL: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    #[derive(Clone, Copy, Debug)]
    enum Kind {
        Clear,
        OilRig(WaterClass),
        Industry(u16, WaterClass),
    }
    use Kind::{Clear, Industry, OilRig};
    let (dry, sea) = (WaterClass::Invalid, WaterClass::Sea);
    for (kind, neighbour, expected) in [
        (OilRig(dry), Clear, &[][..]),
        (OilRig(dry), OilRig(dry), &[1]),
        (OilRig(dry), Industry(2, dry), &[1]),
        (OilRig(sea), Clear, &ALL),
        (Industry(1, dry), Clear, &[]),
        (Industry(1, dry), Industry(1, dry), &[1]),
        (Industry(1, dry), Industry(2, dry), &[]),
        (Industry(1, dry), OilRig(dry), &[1]),
        (Industry(1, sea), Clear, &ALL),
    ] {
        let map = TestMap::new(6, 6);
        map.with_world(|w| {
            for (tile, kind) in [(TILE, kind), (NEIGHBOUR, neighbour)] {
                match kind {
                    Clear => {}
                    OilRig(wc) => w.make_oilrig(tile, StationID::from_base(3), wc),
                    Industry(index, wc) => {
                        let gfx = IndustryGfx::from_base(0);
                        w.make_industry(tile, IndustryID::from_base(index), gfx, 0, wc);
                    }
                }
            }
        });
        assert_eq!(watered(&map), expected, "{kind:?} beside {neighbour:?}");
    }
}
