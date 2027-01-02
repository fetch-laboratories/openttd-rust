/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `MakeWaterKeepingClass`, `MakeRiverAndModifyDesertZoneAround` and the water tiles' clear,
//! terraform and build-above procedures, with the results of the original `water_cmd.cpp`.
use super::{
    check_build_above_water, clear_tile_water, make_river_and_modify_desert_zone_around,
    terraform_tile_water,
};
use crate::clear_map::ClearGround;
use crate::command_type::{CommandCost, DoCommandFlag, DoCommandFlags};
use crate::company::testing::set_price;
use crate::company_type::{CompanyID, Owner};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::Price;
use crate::landscape_cmd::fixture::Commands;
use crate::object_type::ObjectID;
use crate::station_type::StationID;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK, STR_ERROR_BUILDING_MUST_BE_DEMOLISHED,
    STR_ERROR_CAN_T_BUILD_ON_WATER, STR_ERROR_MUST_DEMOLISH_CANAL_FIRST, STR_ERROR_OWNED_BY,
    STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP,
};
use crate::test_kit::TestStations;
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::tilearea::TileArea;
use crate::water_map::DepotPart;
use crate::water_map::{WaterClass, WaterTileType};

const OWN: Owner = CompanyID::from_base(0);
const OTHER: Owner = CompanyID::from_base(1);
const NONE: Owner = Owner::OWNER_NONE;
const EXECUTE: DoCommandFlags = DoCommandFlags::from_element(DoCommandFlag::Execute);

/// The tile at `x`, `y` of the 64 by 64 test map.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}
fn commands(stations: &TestStations) -> Commands {
    let c = Commands::new((6, 6), stations, |_| {});
    for (price, value) in [
        (Price::PR_CLEAR_CANAL, 700),
        (Price::PR_CLEAR_WATER, 300),
        (Price::PR_CLEAR_ROUGH, 20),
        (Price::PR_CLEAR_LOCK, 4000),
        (Price::PR_CLEAR_DEPOT_SHIP, 5000),
    ] {
        set_price(price, value);
    }
    c
}
/// Give `tile` the four corner heights, north, west, east and south.
fn corners(c: &Commands, tile: TileIndex, [north, west, east, south]: [u32; 4]) {
    c.map.with_world(|world| {
        for (offset, height) in [(0, north), (1, west), (64, east), (65, south)] {
            let corner = TileIndex::from_base(tile.base() + offset);
            crate::tile_map::set_tile_height(world, corner, height);
        }
    });
}
/// `f` with a fresh result: what it wrote.
fn cost(f: impl FnOnce(&mut CommandCost)) -> CommandCost {
    let mut result = CommandCost::new();
    f(&mut result);
    result
}
fn amount(c: &CommandCost) -> Result<i64, StringID> {
    if c.succeeded() {
        Ok(c.get_cost())
    } else {
        Err(c.get_error_message())
    }
}

/// The water under a removed object: a sea above sea level becomes the owner's canal, and a
/// slope keeps only a river that runs along it. A canal or river draws its random bits; a new
/// or a lost canal changes the owner's water count, if the owner is a company.
#[test]
fn water_under_an_object_keeps_its_class_where_the_ground_allows() {
    const FLAT_0: [u32; 4] = [0; 4];
    const FLAT_3: [u32; 4] = [3; 4];
    /// The north-east side is raised: an inclined slope.
    const INCLINED: [u32; 4] = [4, 3, 4, 3];
    const CORNER: [u32; 4] = [4, 3, 3, 3];
    let (sea, canal, river) = (WaterClass::Sea, WaterClass::Canal, WaterClass::River);
    let water = Owner::OWNER_WATER;
    let stations = TestStations::new();
    let c = commands(&stations);
    let tile = at(20, 20);
    for (class, heights, owner, expected, pieces, draws) in [
        (sea, FLAT_0, OWN, Some((sea, water)), 0, 0),
        (sea, FLAT_3, OWN, Some((canal, OWN)), 1, 1),
        (sea, FLAT_3, OTHER, Some((canal, OTHER)), 1, 1),
        (sea, FLAT_3, NONE, Some((canal, NONE)), 0, 1),
        (sea, INCLINED, OWN, None, 0, 0),
        (canal, FLAT_0, OWN, Some((canal, OWN)), 0, 1),
        (canal, FLAT_3, OTHER, Some((canal, OTHER)), 0, 1),
        (canal, INCLINED, OTHER, None, -1, 0),
        (canal, CORNER, NONE, None, 0, 0),
        (river, FLAT_3, OWN, Some((river, water)), 0, 1),
        (river, INCLINED, OWN, Some((river, water)), 0, 1),
        (river, CORNER, OWN, None, 0, 0),
        (WaterClass::Invalid, FLAT_0, OWN, None, 0, 0),
    ] {
        corners(&c, tile, heights);
        c.map
            .with_world(|w| w.make_object(tile, owner, ObjectID::from_base(0), class, 0));
        let before = [0, 1].map(|id| c.water_pieces(id));
        Commands::draws();
        Commands::dirty();
        crate::water::make_water_keeping_class(c.shared, c.ground, tile, owner);
        let case = format!("{class:?} {heights:?} {owner:?}");
        assert_eq!(Commands::draws(), draws, "{case}");
        // `DoClearSquare` marks the tile first, and the restored tile is marked last.
        assert_eq!(Commands::dirty(), [tile, tile], "{case}");
        for id in [0, 1] {
            let change = if owner.base() == id { pieces } else { 0 };
            let expected = before[usize::from(id)].wrapping_add_signed(change);
            assert_eq!(c.water_pieces(id), expected, "{case}");
        }
        c.map.with_world(|w| {
            let restored = w
                .is_water_tile(tile)
                .then(|| (w.get_water_class(tile), w.owner(tile)));
            assert_eq!(restored, expected, "{case}");
            if expected.is_none() {
                assert!(w.is_tile_type(tile, TileType::MP_CLEAR), "{case}");
                assert_eq!(w.owner(tile), NONE, "{case}");
            }
        });
    }
}

/// A restored canal beside a dock's water part is a docking tile again, in the map and in the
/// station's docking area.
#[test]
#[expect(unsafe_code, reason = "a read of the test's own station")]
fn restored_water_beside_a_dock_is_a_docking_tile_again() {
    let mut stations = TestStations::new();
    let sid = StationID::from_base(3);
    let (dock, tile) = (at(20, 20), at(18, 20));
    let st = stations.add(sid, |st| {
        // SAFETY: The fixture's own fresh record.
        unsafe { *crate::base_station_base::ship_station(st) = TileArea::new(at(19, 20), 2, 1) };
    });
    let c = commands(&stations);
    for docked in [true, false] {
        c.map.with_world(|w| {
            w.make_dock(dock, OWN, sid, DiagDirection::DIAGDIR_NE, WaterClass::Canal);
            if !docked {
                w.make_clear(dock, ClearGround::CLEAR_GRASS, 3);
                w.make_clear(at(19, 20), ClearGround::CLEAR_GRASS, 3);
            }
            w.make_canal(tile, OWN, 0, || true);
            w.set_docking_tile(tile, true);
        });
        crate::water::make_water_keeping_class(c.shared, c.ground, tile, OWN);
        assert!(c.map.with_world(|w| w.is_water_tile(tile)));
        assert_eq!(c.map.with_world(|w| w.is_docking_tile(tile)), docked);
        if docked {
            // SAFETY: As above.
            let area = unsafe { *crate::base_station_base::docking_station(st) };
            assert!(area.tiles(c.shared.map()).any(|t| t == tile));
        }
    }
}

/// A river made in the desert turns the 5 by 5 tiles around it to normal land, and no more.
#[test]
fn a_river_removes_the_desert_around_it() {
    let stations = TestStations::new();
    let c = commands(&stations);
    let around = |radius: u32| {
        (30 - radius..=30 + radius)
            .flat_map(move |y| (30 - radius..=30 + radius).map(move |x| at(x, y)))
    };
    c.map.with_world(|w| {
        for t in around(4) {
            w.set_tropic_zone(t, TropicZone::TROPICZONE_DESERT);
        }
        w.set_tropic_zone(at(31, 31), TropicZone::TROPICZONE_RAINFOREST);
    });
    Commands::draws();
    make_river_and_modify_desert_zone_around(c.water, at(30, 30));
    assert_eq!(
        (Commands::draws(), Commands::dirty()),
        (1, vec![at(30, 30)])
    );
    let near: Vec<_> = around(2).collect();
    c.map.with_world(|w| {
        assert_eq!(w.get_water_class(at(30, 30)), WaterClass::River);
        for t in around(4) {
            let expected = if t == at(31, 31) {
                TropicZone::TROPICZONE_RAINFOREST
            } else if near.contains(&t) {
                TropicZone::TROPICZONE_NORMAL
            } else {
                TropicZone::TROPICZONE_DESERT
            };
            assert_eq!(
                w.asserted(move |m| crate::tile_map::get_tropic_zone(m, t)),
                expected,
                "{t:?}"
            );
        }
    });
}

/// `ClearTile_Water`: `NoWater` refuses open water but not a coast; the outermost water needs
/// freeform edges; a canal is its owner's to clear, also for `OWNER_WATER`. `Auto` keeps locks
/// and depots, and `OWNER_WATER` may not clear a lock.
#[test]
fn clearing_water_follows_the_flags_the_owner_and_the_map_edge() {
    let stations = TestStations::new();
    let c = commands(&stations);
    let tile = at(20, 20);
    let clear = |tile, flags| cost(|out| clear_tile_water(c.water, out, tile, flags));
    let none = DoCommandFlags::EMPTY;
    let no_water = DoCommandFlags::from_element(DoCommandFlag::NoWater);
    let auto = DoCommandFlags::from_element(DoCommandFlag::Auto);
    let freeform = || true;

    c.map.with_world(|w| w.make_sea(tile, freeform));
    assert_eq!(
        amount(&clear(tile, no_water)),
        Err(STR_ERROR_CAN_T_BUILD_ON_WATER)
    );
    assert_eq!(amount(&clear(tile, none)), Ok(300));
    assert!(c.map.with_world(|w| w.is_water_tile(tile)));

    c.map.with_world(|w| {
        for x in [61, 62] {
            w.make_sea(at(x, 20), freeform);
        }
    });
    let edge = || [61, 62].map(|x| amount(&clear(at(x, 20), none)));
    assert_eq!(edge(), [Ok(300), Ok(300)]);
    Commands::set_freeform_edges(false);
    assert_eq!(edge(), [Ok(300), Err(STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP)]);
    Commands::set_freeform_edges(true);

    // Another company's canal, seen by the local company and by another client.
    c.map.with_world(|w| w.make_canal(tile, OTHER, 0, freeform));
    let refused = clear(tile, EXECUTE);
    assert_eq!(amount(&refused), Err(STR_ERROR_OWNED_BY));
    let name = crate::table::strings::STR_COMPANY_NAME.base().into();
    let owner = [name, OTHER.base().into()].map(crate::strings_type::StringParameterData::Integer);
    let message = crate::strings_func::get_encoded_string(STR_ERROR_OWNED_BY, &owner);
    assert_eq!(
        (refused.get_error_owner(), refused.encoded_message()),
        (OTHER, message.as_bytes())
    );
    Commands::watch_as(OTHER);
    let refused = clear(tile, EXECUTE);
    assert_eq!(amount(&refused), Err(STR_ERROR_OWNED_BY));
    assert_eq!(
        (refused.get_error_owner(), refused.encoded_message()),
        (CompanyID::Invalid, &[][..])
    );
    Commands::watch_as(OWN);
    Commands::act_as(Owner::OWNER_WATER);
    assert_eq!(amount(&clear(tile, none)), Err(STR_ERROR_OWNED_BY));
    Commands::act_as(OTHER);
    let before = c.water_pieces(1);
    assert_eq!(amount(&clear(tile, EXECUTE)), Ok(700));
    assert_eq!(c.water_pieces(1), before.wrapping_sub(1));
    assert!(
        c.map
            .with_world(|w| w.is_tile_type(tile, TileType::MP_CLEAR))
    );
    Commands::act_as(OWN);

    // A coast with one raised corner costs water, any other rough land.
    for (heights, price) in [([1, 0, 0, 0], 300), ([1, 1, 0, 0], 20), ([0; 4], 20)] {
        corners(&c, tile, heights);
        c.map.with_world(|w| w.make_shore(tile));
        assert_eq!(amount(&clear(tile, no_water)), Ok(price), "{heights:?}");
        assert_eq!(amount(&clear(tile, EXECUTE)), Ok(price), "{heights:?}");
        assert!(
            c.map
                .with_world(|w| w.is_tile_type(tile, TileType::MP_CLEAR))
        );
    }

    let river = WaterClass::River;
    c.map.with_world(|w| {
        w.make_lock(tile, OWN, DiagDirection::DIAGDIR_NE, river, river, river);
    });
    for part in [tile, at(19, 20), at(21, 20)] {
        assert_eq!(
            amount(&clear(part, auto)),
            Err(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED)
        );
        assert_eq!(amount(&clear(part, none)), Ok(4000));
        Commands::act_as(Owner::OWNER_WATER);
        assert_eq!(amount(&clear(part, none)), Err(StringID::INVALID_STRING_ID));
        Commands::act_as(OWN);
    }
    c.map.with_world(|w| {
        for (t, part) in [(tile, DepotPart::North), (at(21, 20), DepotPart::South)] {
            let depot = crate::depot_type::DepotID::from_base(0);
            w.make_ship_depot(t, OTHER, depot, part, Axis::AXIS_X, WaterClass::Canal);
        }
    });
    assert_eq!(
        amount(&clear(tile, auto)),
        Err(STR_ERROR_BUILDING_MUST_BE_DEMOLISHED)
    );
    assert_eq!(amount(&clear(tile, none)), Err(STR_ERROR_OWNED_BY));
    Commands::act_as(OTHER);
    assert_eq!(amount(&clear(tile, none)), Ok(5000));
}

/// `TerraformTile_Water` clears any water but a canal. `CheckBuildAbove_Water` lets anything
/// over open water and coasts; over a lock it asks for two free levels, or three over the
/// lower part, above the part's highest corner, and else names the missing height.
#[test]
fn terraforming_and_building_above_water() {
    let stations = TestStations::new();
    let c = commands(&stations);
    let tile = at(20, 20);
    let query = DoCommandFlags::from_element(DoCommandFlag::QueryCost);
    let terraform = || amount(&cost(|out| terraform_tile_water(c.water, out, tile, query)));
    let above = |tile, height| {
        let result = cost(|out| check_build_above_water(c.water, out, tile, query, height));
        amount(&result).map_err(|error| (error, result.encoded_message().to_vec()))
    };
    let freeform = || true;
    for (class, expected) in [
        (WaterClass::Sea, Ok(300)),
        (WaterClass::Canal, Err(STR_ERROR_MUST_DEMOLISH_CANAL_FIRST)),
        (WaterClass::River, Ok(300)),
    ] {
        let owner = if class == WaterClass::Canal {
            OWN
        } else {
            Owner::OWNER_WATER
        };
        c.map
            .with_world(|w| w.make_water(tile, owner, class, 0, freeform));
        assert_eq!(terraform(), expected, "{class:?}");
        assert_eq!(above(tile, 0), Ok(0), "{class:?}");
    }
    c.map.with_world(|w| w.make_shore(tile));
    assert_eq!((terraform(), above(tile, 0)), (Ok(20), Ok(0)));

    // A lock up to the north-east: the middle part's highest corner is 4, as the upper's.
    let canal = WaterClass::Canal;
    c.map.with_world(|w| {
        for y in 18..=23 {
            for x in 17..=23 {
                crate::tile_map::set_tile_height(w, at(x, y), if x <= 20 { 4 } else { 3 });
            }
        }
        w.make_lock(tile, OWN, DiagDirection::DIAGDIR_NE, canal, canal, canal);
        assert_eq!(w.get_water_tile_type(tile), WaterTileType::Lock);
    });
    for (part, top, free) in [(tile, 4, 2), (at(21, 20), 3, 3), (at(19, 20), 4, 2)] {
        assert_eq!(above(part, top + free), Ok(0));
        for missing in [1, 2, free] {
            let encoded = crate::strings_func::get_encoded_string(
                STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
                &[crate::strings_type::StringParameterData::Integer(
                    50 * u64::try_from(missing).expect("a positive height"),
                )],
            );
            assert_eq!(
                above(part, top + free - missing),
                Err((
                    STR_ERROR_BRIDGE_TOO_LOW_FOR_LOCK,
                    encoded.as_bytes().to_vec()
                )),
                "{part:?} {missing}"
            );
        }
        assert_eq!(terraform(), Ok(4000));
    }
}
