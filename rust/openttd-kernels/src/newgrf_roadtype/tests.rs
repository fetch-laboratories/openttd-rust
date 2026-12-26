/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the `draw-newgrf-lookups` scenario does not tell apart: the profiler's names, variables
//! that do not exist, the inspect window's scope without a type and the GUI sprites of a type
//! without groups.
use super::*;
use crate::company_type::CompanyID;
use crate::depot_type::DepotID;
use crate::direction_type::DiagDirection;
use crate::map_func::fixture::TestMap;
use crate::road::get_road_type_info;
use crate::timer_game_calendar::CalendarDate;

const TILE: TileIndex = TileIndex::from_base(9);

/// `GetFeature` and `GetDebugID` of a road and of a tram type: the feature of its kind and its
/// label.
#[test]
#[expect(unsafe_code, reason = "asks a live object's record")]
fn the_profiler_gets_the_road_or_tram_type_s_label() {
    crate::type_registry::reset_types();
    for (rt, feature, label) in [
        (
            RoadType::ROADTYPE_ROAD,
            GrfSpecFeature::GSF_ROADTYPES,
            *b"ROAD",
        ),
        (
            RoadType::ROADTYPE_TRAM,
            GrfSpecFeature::GSF_TRAMTYPES,
            *b"ELRL",
        ),
    ] {
        let mut object = RoadTypeResolverObject::new(
            get_road_type_info(rt),
            TileIndex::INVALID_TILE,
            TileContext::TCX_NORMAL,
            RoadTypeSpriteGroup::ROTSG_CURSORS,
            0,
            0,
        );
        let s = &crate::newgrf_spritegroup::TEST_TABLE;
        let ro = object.bind();
        // SAFETY: The object's own record, bound where the object is.
        let answers = unsafe {
            (
                ResolverObject::get_feature(s, ro),
                ResolverObject::get_debug_id(s, ro),
            )
        };
        assert_eq!(answers, (feature, u32::from_be_bytes(label)));
    }
}

/// Without a tile the first `switch` answers 0x40 to 0x45 alone, 0x45 with the type itself in the
/// byte of its kind; any other variable reaches the second one, as on a tile, is logged and is
/// unavailable.
#[test]
fn an_unknown_road_type_variable_is_unavailable() {
    crate::type_registry::reset_types();
    let map = TestMap::new(3, 3);
    crate::services_assert::bind_test_services(map.shared(), true);
    crate::debug::tests::take();
    for (rt, tracks) in [
        (RoadType::ROADTYPE_ROAD, 0xFF_FF00),
        (RoadType::ROADTYPE_TRAM, 0xFF_01FF),
    ] {
        for tile in [TileIndex::INVALID_TILE, TILE] {
            let scope = RoadTypeScopeResolver {
                tile,
                context: TileContext::TCX_NORMAL,
                rti: Some(get_road_type_info(rt)),
            };
            let mut available = true;
            if tile == TileIndex::INVALID_TILE {
                assert_eq!(scope.get_variable(None, 0x45, &mut available), tracks);
                assert!(available);
            }
            assert_eq!(scope.get_variable(None, 0x46, &mut available), u32::MAX);
            assert!(!available);
            let line = b"Unhandled road type tile variable 0x46".to_vec();
            let lines = crate::debug::tests::take();
            assert_eq!(lines, [("grf".to_owned(), 1, line)]);
        }
    }
}

/// The inspect window asks about a tile without a road type or a file: a depot's build date and
/// the untranslated track types.
#[test]
#[expect(unsafe_code, reason = "calls the export with the test's own flag")]
fn the_inspect_window_reads_a_tile_without_a_road_type() {
    crate::type_registry::reset_types();
    let depots = crate::depot_base::fixture::TestDepots::new();
    depots.add_at(4, |d| d.build_date = CalendarDate::from_base(1234));
    let map = TestMap::new(3, 3);
    map.with_world(|w| {
        let (owner, depot) = (CompanyID::from_base(0), DepotID::from_base(4));
        w.make_road_depot(
            TILE,
            owner,
            depot,
            DiagDirection::DIAGDIR_NE,
            RoadType::ROADTYPE_TRAM,
        );
    });
    crate::services_assert::bind_test_services(map.shared(), true);
    for (variable, value, exists) in [
        (0x41, 0, true),
        (0x42, 0, true),
        (0x43, 1234, true),
        (0x45, 0xFF_01FF, true),
        (0x46, u32::MAX, false),
    ] {
        let mut available = true;
        // SAFETY: The test's own flag.
        let answer = unsafe {
            openttd_rust_inspect_road_type(TILE.base(), variable, NonNull::from(&mut available))
        };
        assert_eq!((answer, available), (value, exists), "{variable:#x}");
    }
}

/// `ResolveRoadTypeGUISprites` of a type without groups changes nothing.
#[test]
fn a_road_type_without_groups_keeps_its_gui_sprites() {
    crate::type_registry::reset_types();
    for rt in [RoadType::ROADTYPE_ROAD, RoadType::ROADTYPE_TRAM] {
        let rti = get_road_type_info(rt);
        let before = rti.load();
        crate::road::resolve_road_type_gui_sprites(rti);
        assert_eq!(rti.load(), before);
    }
}
