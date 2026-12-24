/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The generic callback registry, the variables of an AI purchase, and the ambient sound of
//! each tile loop, over sprite groups that record what they are asked. The registry and the
//! specs are process-wide, so each test runs in a process of its own.
use super::{
    AIConstructionEvent, AiPurchaseCallback, GenericScopeResolver, IT_AI_TOWN, IT_AI_UNKNOWN,
    Services, add_generic_callback, get_ai_purchase_callback_result, reset_generic_callbacks,
};
use crate::cargo_type::CargoType;
use crate::clear_map::ClearGround;
use crate::company_type::Owner;
use crate::industry_type::IndustryType;
use crate::landscape_type::LandscapeType;
use crate::map_func::fixture::TestMap;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_spritegroup::{
    ResolverObject, ResolverResult, ResultValue, SpriteGroup, native_table,
};
use crate::test_kit::leak;
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::tree_map::{TreeGround, TreeGrowthStage, TreeType};
use crate::trees::LoopSettings;
use std::cell::{Cell, RefCell};

const CARGO: CargoType = CargoType::from_base(2);
const VARIABLES: [u8; 11] = [
    0x40, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
];

/// What a group was asked: the callback, both parameters, the feature and [`VARIABLES`], each
/// `None` where it is unavailable.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    callback: CallbackID,
    params: (u32, u32),
    feature: GrfSpecFeature,
    variables: [Option<u32>; VARIABLES.len()],
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// Each group asked since the last take, by its `nfo_line`.
    static ASKED: RefCell<Vec<(u32, Asked)>> = const { RefCell::new(Vec::new()) };
    static GROUPS: Cell<*const crate::newgrf_spritegroup::Services> =
        const { Cell::new(std::ptr::null()) };
    /// The tree the next callback changes.
    static MUTATE: Cell<Option<&'static TestMap>> = const { Cell::new(None) };
    static DRAW: Cell<u32> = const { Cell::new(0) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    static SOUNDS: RefCell<Vec<(u32, u16, u32)>> = const { RefCell::new(Vec::new()) };
}
const TILE: TileIndex = TileIndex::from_base(4 * 64 + 4);

/// A group whose `nfo_line` is its answer.
fn group(answer: u16) -> *const SpriteGroup {
    leak(SpriteGroup {
        nfo_line: u32::from(answer),
        ..native_header()
    })
}
#[expect(unsafe_code, reason = "a copy of the test's process-lifetime group")]
fn native_header() -> SpriteGroup {
    // SAFETY: `native_group` returns a live static.
    unsafe { *crate::newgrf_spritegroup::native_group() }
}
/// Record the question and answer with the group's `nfo_line`.
#[expect(unsafe_code, reason = "reads the evaluator's live record and scope")]
unsafe extern "C" fn answer(group: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live group and record, whose self scope is generic.
    let (line, asked) = unsafe {
        let scope = (*ro).scopes.self_scope.data.generic;
        let variables = VARIABLES.map(|variable| {
            let mut available = true;
            let value = GenericScopeResolver::get_variable(scope, ro, variable, &mut available);
            available.then_some(value)
        });
        (
            (*group).nfo_line,
            Asked {
                callback: (*ro).callback,
                params: ((*ro).callback_param1, (*ro).callback_param2),
                feature: (*scope).feature(),
                variables,
            },
        )
    };
    ASKED.with_borrow_mut(|all| all.push((line, asked)));
    if let Some(map) = MUTATE.take() {
        map.with_world(|w| {
            w.set_tree_growth(TILE, TreeGrowthStage::Dead);
            w.set_tree_ground_density(TILE, TreeGround::TREE_GROUND_GRASS, 1);
        });
    }
    ResolverResult::CallbackResult(u16::try_from(line).expect("an answer")).into()
}
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    GROUPS.get()
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    DRAW.get()
}
extern "C" fn play_tile_sound(file: *const GRFFile, sound: u16, tile: u32) {
    #[expect(unsafe_code, reason = "reads the answering file")]
    // SAFETY: The answering file is one of the test's leaked records.
    let grfid = unsafe { (*file).grfid };
    SOUNDS.with_borrow_mut(|sounds| sounds.push((grfid, sound, tile)));
}

/// A file of `version`, whose local ID for [`CARGO`] is `cargo`.
fn file(grfid: u32, version: u8, cargo: u8) -> &'static GRFFile {
    let mut file = GRFFile::new();
    file.grfid = grfid;
    file.grf_version = version;
    file.cargo_map[usize::from(CARGO.base())] = cargo;
    leak(file)
}
/// `ResetGenericCallbacks` over `map`'s shared table.
#[expect(
    unsafe_code,
    reason = "installs a leaked table outside every evaluation"
)]
fn reset(map: &TestMap) {
    GROUPS.set(leak(native_table(answer)));
    let services = leak(Services {
        shared: leak(*map.shared()),
    });
    // SAFETY: The table is leaked, and this process's one test evaluates nothing now.
    unsafe { reset_generic_callbacks(services) };
}
/// The answering file's ID and the result of an AI purchase for a station.
fn purchase(source: IndustryType, destination: IndustryType) -> (Option<u32>, u16) {
    let args = AiPurchaseCallback {
        feature: GrfSpecFeature::GSF_STATIONS,
        cargo_type: CARGO,
        default_selection: 13,
        src_industry: source,
        dst_industry: destination,
        distance: 55,
        event: AIConstructionEvent::AICE_STATION_GET_STATION_ID,
        count: 17,
        station_size: 19,
    };
    #[expect(unsafe_code, reason = "the test's files are leaked")]
    // SAFETY: The registered files live for the process.
    let (file, result) = unsafe { get_ai_purchase_callback_result(&args) };
    (file.map(GRFFileRef::grfid), result)
}
/// The groups asked since the last call, each by its answer.
fn asked() -> Vec<(u32, Asked)> {
    ASKED.take()
}
fn lines() -> Vec<u32> {
    asked().into_iter().map(|(line, _)| line).collect()
}

/// `AddGenericCallback` and `GetAiPurchaseCallbackResult`: the callback added last answers
/// first, a failed one passes to the one before, and one added twice runs twice. A file below
/// version 8 keeps the low byte of its answer. An unsupported feature adds nothing, another
/// feature's callback is not asked, and a reset forgets every callback.
#[test]
fn the_callback_added_last_answers_first() {
    const STATIONS: GrfSpecFeature = GrfSpecFeature::GSF_STATIONS;
    const NOTHING: (Option<u32>, u16) = (None, CALLBACK_FAILED);
    if crate::services_assert::isolate_test_record(
        "newgrf_generic::tests::the_callback_added_last_answers_first",
    ) {
        return;
    }
    crate::cargotype::cargo_spec_get(CARGO).set_bitnum(29);
    let map = TestMap::new(6, 6).with_shared(|s| s.sprite_groups = sprite_groups);
    let (old, new) = (file(1, 7, 11), file(2, 8, 22));
    let (yes, no) = (group(0x1234), group(CALLBACK_FAILED));
    let ask = || purchase(IT_AI_UNKNOWN, IT_AI_TOWN);

    reset(&map);
    assert_eq!(ask(), NOTHING);
    add_generic_callback(GrfSpecFeature::GSF_INVALID, old, yes);
    add_generic_callback(GrfSpecFeature::GSF_TRAINS, old, yes);
    assert_eq!((ask(), lines()), (NOTHING, vec![]));

    add_generic_callback(STATIONS, old, yes);
    add_generic_callback(STATIONS, new, no);
    add_generic_callback(STATIONS, new, no);
    assert_eq!(ask(), (Some(1), 0x34));
    let failed = u32::from(CALLBACK_FAILED);
    let questions = asked();
    let order: Vec<_> = questions.iter().map(|&(line, _)| line).collect();
    assert_eq!(order, [failed, failed, 0x1234]);
    let expected = |cargo| Asked {
        callback: CallbackID::CBID_GENERIC_AI_PURCHASE_SELECTION,
        params: (0, 0),
        feature: STATIONS,
        variables: [
            Some(cargo),
            Some(2),
            Some(29),
            Some(13),
            Some(0xFE),
            Some(0xFF),
            Some(55),
            Some(0),
            Some(17),
            Some(19),
            None,
        ],
    };
    assert_eq!(questions[0].1, expected(22));
    assert_eq!(questions[2].1, expected(11));

    add_generic_callback(STATIONS, new, yes);
    assert_eq!((ask(), lines()), ((Some(2), 0x1234), vec![0x1234]));

    reset(&map);
    assert_eq!(ask(), NOTHING);
    add_generic_callback(STATIONS, old, no);
    add_generic_callback(STATIONS, new, no);
    assert_eq!((ask(), lines()), (NOTHING, vec![failed; 2]));
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// `GetAiPurchaseCallbackResult` names an industry by its spec's substitute type, cut to eight
/// bits, or by its own type where it has none; the town and unknown types are passed as they
/// are.
#[test]
#[expect(unsafe_code, reason = "writes a spec of this process's one test")]
fn an_industry_is_named_by_its_substitute() {
    if crate::services_assert::isolate_test_record(
        "newgrf_generic::tests::an_industry_is_named_by_its_substitute",
    ) {
        return;
    }
    let map = TestMap::new(6, 6).with_shared(|s| s.sprite_groups = sprite_groups);
    reset(&map);
    add_generic_callback(GrfSpecFeature::GSF_STATIONS, file(2, 8, 0), group(1));
    let coal = IndustryType::from_base(0);
    let invalid = u16::from(IndustryType::IT_INVALID.base());
    for (substitute, source, destination, named) in [
        (0x123, coal, IT_AI_UNKNOWN, (0x23, 0xFE)),
        (0x123, coal, coal, (0x23, 0x23)),
        (invalid, IT_AI_TOWN, coal, (0xFF, 0)),
    ] {
        // SAFETY: The spec is a slot of the static table, which nothing borrows.
        unsafe { (*super::get_industry_spec(coal)).grf_prop.subst_id = substitute };
        assert_eq!(purchase(source, destination), (Some(2), 1));
        let variables = asked()[0].1.variables;
        assert_eq!((variables[4], variables[5]), (Some(named.0), Some(named.1)));
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

const NO_GROUND: crate::tile_loop::GroundServices = crate::tile_loop::GroundServices {
    road: std::ptr::null(),
    road_command: std::ptr::null(),
    water: std::ptr::null(),
    climate: LandscapeType::Temperate,
    editor: false,
    rebuild: false,
};
/// One visit of [`TILE`] by the tile loop of its type, in the temperate climate, whose loops
/// make no draw of their own here; `callback` is the batch's `AmbientSoundCallback` flag.
fn visit(map: &TestMap, callback: bool, tick: u64) {
    let settings = LoopSettings {
        size_x: 64,
        climate: LandscapeType::Temperate,
        extra: crate::trees::ExtraTreePlacement::ETP_NO_SPREAD,
        ambient: true,
        ambient_callback: callback,
    };
    map.with_world(|w| match w.kind(TILE) {
        TileType::MP_CLEAR => {
            let c = crate::ground::TileLoop::new(w, 64, &NO_GROUND, settings);
            if callback {
                crate::ground::tile_loop_clear::<true>(&c, TILE);
            } else {
                crate::ground::tile_loop_clear::<false>(&c, TILE);
            }
        }
        TileType::MP_TREES => {
            let trees = crate::trees::tests::trees_over(w.shared);
            crate::trees::tile_loop_trees(&trees, &w.types, TILE, &settings, tick);
        }
        kind => {
            let water = crate::water::fixture();
            let c = crate::water::Flood::new(w, &water);
            crate::water::tile_loop_water(&c, TILE, kind, callback);
        }
    });
}
/// A map at height 19 whose tiles are desert, in the tropic climate, with ambient sounds on
/// while `ambient` is.
fn ambient_map(ambient: &'static Cell<bool>) -> TestMap {
    let settings = leak(crate::settings_type::SettingAddresses {
        ambient: ambient.as_ptr(),
        landscape: leak(2),
        freeform_edges: leak(false),
        ..crate::settings_type::SettingAddresses::NULL
    });
    let map = TestMap::new(6, 6)
        .with_shared(|s| {
            s.settings = settings;
            s.sprite_groups = sprite_groups;
            s.random = random;
            s.play_tile_sound = play_tile_sound;
            s.mark_dirty = crate::test_tables::noop1;
        })
        .with_movement();
    map.with_world(|w| {
        for tile in (0..64 * 64).map(TileIndex::from_base) {
            crate::tile_map::set_tile_height(w, tile, 19);
        }
        w.set_tropic_zone(TILE, TropicZone::TROPICZONE_DESERT);
    });
    map
}

/// The clear, tree and water tile loops ask the ambient sound callback for one visit in 200:
/// nothing is drawn while the feature flag is off; one draw is made with the setting off or a
/// draw that fails; and one that passes plays the answer at the tile. The first parameter
/// packs the tile for the file's version: the type, the height (at most 15 below version 8),
/// bits 16 to 23 of the draw, the water class from version 8 on, and the terrain type.
#[test]
fn tile_loops_ask_for_an_ambient_sound() {
    // `Chance16I(1, 200, r)` passes up to 327.
    const PASSES: u32 = 0x00AB_0147;
    const FAILS: u32 = 0x00AB_0148;
    if crate::services_assert::isolate_test_record(
        "newgrf_generic::tests::tile_loops_ask_for_an_ambient_sound",
    ) {
        return;
    }
    let ambient: &'static Cell<bool> = leak(Cell::new(true));
    let map = ambient_map(ambient);
    let failed = u32::from(CALLBACK_FAILED);
    for (kind, version, packed) in [
        (TileType::MP_CLEAR, 7, 0x0FAB_0001),
        (TileType::MP_CLEAR, 8, 0x0013_AB01),
        (TileType::MP_TREES, 7, 0x4FAB_0001),
        // A tree on land has the invalid water class, 3.
        (TileType::MP_TREES, 8, 0x0413_AB19),
        (TileType::MP_WATER, 7, 0x6FAB_0001),
        (TileType::MP_WATER, 8, 0x0613_AB09),
    ] {
        reset(&map);
        add_generic_callback(GrfSpecFeature::GSF_SOUNDFX, file(1, version, 0), group(4));
        // Version 8 of another file fails first, asked with its own parameter.
        add_generic_callback(
            GrfSpecFeature::GSF_SOUNDFX,
            file(2, 8, 0),
            group(CALLBACK_FAILED),
        );
        map.with_world(|w| match kind {
            TileType::MP_CLEAR => w.make_clear(TILE, ClearGround::CLEAR_GRASS, 3),
            TileType::MP_TREES => w.make_tree(
                TILE,
                TreeType::from_underlying(0),
                1,
                TreeGrowthStage::Grown,
                TreeGround::TREE_GROUND_GRASS,
                3,
            ),
            _ => {
                w.make_canal(TILE, Owner::OWNER_NONE, 0, || false);
                w.set_non_flooding_water_tile(TILE, true);
            }
        });
        for (callback, setting, draw, draws) in [
            (false, true, PASSES, 0),
            (true, false, PASSES, 1),
            (true, true, FAILS, 1),
        ] {
            ambient.set(setting);
            DRAW.set(draw);
            DRAWS.set(0);
            visit(&map, callback, 0);
            assert_eq!((DRAWS.get(), lines()), (draws, vec![]), "{kind:?}");
        }
        ambient.set(true);
        DRAW.set(PASSES);
        DRAWS.set(0);
        visit(&map, true, 0);
        assert_eq!(DRAWS.get(), 1, "{kind:?}");
        let questions = asked();
        assert_eq!(questions.len(), 2);
        assert_eq!((questions[0].0, questions[1].0), (failed, 4));
        let wanted = Asked {
            callback: CallbackID::CBID_SOUNDS_AMBIENT_EFFECT,
            params: (packed, 0),
            feature: GrfSpecFeature::GSF_SOUNDFX,
            // An ambient sound has none of the purchase's variables.
            variables: [None; VARIABLES.len()],
        };
        assert_eq!(questions[1].1, wanted, "{kind:?} {version}");
        assert_eq!(SOUNDS.take(), [(1, 4, TILE.base())], "{kind:?} {version}");
    }
    // Every callback fails: no sound.
    reset(&map);
    add_generic_callback(
        GrfSpecFeature::GSF_SOUNDFX,
        file(2, 8, 0),
        group(CALLBACK_FAILED),
    );
    visit(&map, true, 0);
    assert_eq!((lines(), SOUNDS.take()), (vec![failed], vec![]));
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// `TileLoop_Trees` reads the tree again after the ambient sound callback. Here the callback
/// turns two grown trees on rough ground into dead ones on grass of density 1: the same visit
/// grows the grass to density 2 and, as the trees may not spread, plants them anew.
#[test]
fn the_tree_loop_reads_the_tree_after_its_ambient_sound() {
    if crate::services_assert::isolate_test_record(
        "newgrf_generic::tests::the_tree_loop_reads_the_tree_after_its_ambient_sound",
    ) {
        return;
    }
    let map: &'static TestMap = leak(ambient_map(leak(Cell::new(true))));
    reset(map);
    add_generic_callback(GrfSpecFeature::GSF_SOUNDFX, file(1, 8, 0), group(4));
    map.with_world(|w| {
        w.make_tree(
            TILE,
            TreeType::from_underlying(0),
            1,
            TreeGrowthStage::Grown,
            TreeGround::TREE_GROUND_ROUGH,
            3,
        );
    });
    MUTATE.set(Some(map));
    // 11 * 4 + 9 * 4 + 15 is 95: this visit grows both the grass and the trees.
    visit(map, true, 15 << 8);
    assert_eq!((DRAWS.get(), lines(), SOUNDS.take().len()), (1, vec![4], 1));
    let tree = map.with_world(|w| {
        w.asserted(|m| {
            Some((
                crate::tree_map::get_tree_growth(m, TILE)?,
                crate::tree_map::get_tree_count(m, TILE)?,
                crate::tree_map::get_tree_ground(m, TILE)?,
                crate::tree_map::get_tree_density(m, TILE)?,
            ))
        })
    });
    let wanted = (
        TreeGrowthStage::Growing1,
        2,
        TreeGround::TREE_GROUND_GRASS,
        2,
    );
    assert_eq!(tree, wanted);
    assert_eq!(crate::services_assert::failure_count(), 0);
}
