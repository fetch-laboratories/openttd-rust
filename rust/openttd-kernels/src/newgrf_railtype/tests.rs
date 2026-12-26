/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the `draw-newgrf-lookups` scenario does not tell apart: the profiler's names, variables
//! that do not exist, the inspect window's scope without a type and the GUI sprites of a type
//! without groups.
use super::*;
use crate::company_type::CompanyID;
use crate::depot_type::DepotID;
use crate::direction_type::DiagDirection;
use crate::map_func::fixture::TestMap;
use crate::newgrf::GrfSpecFeature;
use crate::rail::get_rail_type_info;
use crate::rail_type::RailType;
use crate::timer_game_calendar::CalendarDate;

const TILE: TileIndex = TileIndex::from_base(9);

/// `GetFeature` and `GetDebugID` of a rail type: `GSF_RAILTYPES` and its label.
#[test]
#[expect(unsafe_code, reason = "asks a live object's record")]
fn the_profiler_gets_the_rail_type_s_label() {
    crate::type_registry::reset_types();
    let mut object = RailTypeResolverObject::new(
        get_rail_type_info(RailType::RAILTYPE_MONO),
        TileIndex::INVALID_TILE,
        TileContext::TCX_NORMAL,
        RailTypeSpriteGroup::RTSG_CURSORS,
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
    let label = u32::from_be_bytes(*b"MONO");
    assert_eq!(answers, (GrfSpecFeature::GSF_RAILTYPES, label));
}

/// Without a tile the first `switch` answers 0x40 to 0x45 alone; any other variable reaches the
/// second one, as on a tile, is logged and is unavailable.
#[test]
fn an_unknown_rail_type_variable_is_unavailable() {
    crate::type_registry::reset_types();
    let map = TestMap::new(3, 3);
    crate::services_assert::bind_test_services(map.shared(), true);
    crate::debug::tests::take();
    for tile in [TileIndex::INVALID_TILE, TILE] {
        let scope = RailTypeScopeResolver {
            tile,
            context: TileContext::TCX_NORMAL,
            rti: Some(get_rail_type_info(RailType::RAILTYPE_MONO)),
        };
        let mut available = true;
        assert_eq!(scope.get_variable(None, 0x46, &mut available), u32::MAX);
        assert!(!available);
        let line = b"Unhandled rail type tile variable 0x46".to_vec();
        let lines = crate::debug::tests::take();
        assert_eq!(lines, [("grf".to_owned(), 1, line)]);
    }
}

/// The inspect window asks about a tile without a rail type or a file: a depot's build date and
/// the untranslated track types.
#[test]
#[expect(unsafe_code, reason = "calls the export with the test's own flag")]
fn the_inspect_window_reads_a_tile_without_a_rail_type() {
    let depots = crate::depot_base::fixture::TestDepots::new();
    depots.add_at(4, |d| d.build_date = CalendarDate::from_base(1234));
    let map = TestMap::new(3, 3);
    map.with_world(|w| {
        let (owner, depot) = (CompanyID::from_base(0), DepotID::from_base(4));
        w.make_rail_depot(
            TILE,
            owner,
            depot,
            DiagDirection::DIAGDIR_NE,
            RailType::RAILTYPE_MONO,
        );
    });
    crate::services_assert::bind_test_services(map.shared(), true);
    for (variable, value, exists) in [
        (0x41, 0, true),
        (0x42, 0, true),
        (0x43, 1234, true),
        (0x45, 0x02_FFFF, true),
        (0x46, u32::MAX, false),
    ] {
        let mut available = true;
        // SAFETY: The test's own flag.
        let answer = unsafe {
            openttd_rust_inspect_rail_type(TILE.base(), variable, NonNull::from(&mut available))
        };
        assert_eq!((answer, available), (value, exists), "{variable:#x}");
    }
}

/// `ResolveRailTypeGUISprites` of a type without groups: every sprite but the signals keeps its
/// value, and the signals take the numbers of the original's `_signal_lookup`
/// (`table/sprites.h`), a green signal one above its red one.
#[test]
fn a_rail_type_without_groups_gets_the_original_signals() {
    crate::type_registry::reset_types();
    let rti = get_rail_type_info(RailType::RAILTYPE_MAGLEV);
    let mut expected = rti.load();
    for (r#type, [electric, semaphore]) in [
        [1287, 5148],
        [5100, 5164],
        [5116, 5180],
        [5132, 5196],
        [5212, 5276],
        [5228, 5292],
    ]
    .into_iter()
    .enumerate()
    {
        expected.gui_sprites.signals[r#type] =
            [[electric, electric + 1], [semaphore, semaphore + 1]];
    }
    let mut cleared = rti.load();
    cleared.gui_sprites.signals = Default::default();
    rti.assign(cleared);
    crate::rail::resolve_rail_type_gui_sprites(rti);
    assert_eq!(rti.load(), expected);
}
