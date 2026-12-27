/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the `draw-newgrf-lookups` scenario does not tell apart: the profiler's names, a variable
//! that does not exist and a feature without a group.
use super::*;
use crate::newgrf::GrfSpecFeature;

/// `GetFeature` and `GetDebugID` of a canal: `GSF_CANALS` and the water feature.
#[test]
#[expect(unsafe_code, reason = "asks a live object's record")]
fn the_profiler_gets_the_canal_feature() {
    let feature = CanalFeature::from_underlying(4);
    let callback = CallbackID::CBID_CANALS_SPRITE_OFFSET;
    let map = crate::map_func::fixture::TestMap::new(3, 3);
    let world = World::new(map.shared());
    let mut object =
        CanalResolverObject::new(&world, feature, TileIndex::from_base(9), callback, 1, 2);
    let s = &crate::newgrf_spritegroup::TEST_TABLE;
    let ro = object.bind();
    // SAFETY: The object's own record, bound where the object is.
    let answers = unsafe {
        (
            ResolverObject::get_feature(s, ro),
            ResolverObject::get_debug_id(s, ro),
        )
    };
    assert_eq!(answers, (GrfSpecFeature::GSF_CANALS, 4));
}

/// A variable that does not exist is logged, and answers `UINT_MAX` as unavailable.
#[test]
fn an_unknown_canal_variable_is_unavailable() {
    let map = crate::map_func::fixture::TestMap::new(3, 3);
    crate::services_assert::bind_test_services(map.shared(), true);
    crate::debug::tests::take();
    let mut available = true;
    let scope = CanalScopeResolver {
        tile: TileIndex::from_base(9),
        world: &World::new(map.shared()),
    };
    assert_eq!(scope.get_variable(0x84, &mut available), u32::MAX);
    assert!(!available);
    let lines = crate::debug::tests::take();
    let line = b"Unhandled canal variable 0x84".to_vec();
    assert_eq!(lines, [("grf".to_owned(), 1, line)]);
}

/// A feature without a group has no sprite, and without the callback keeps its offset.
#[test]
fn a_feature_without_a_group_keeps_the_original_sprites() {
    let shared = crate::test_kit::leak(Shared {
        sprite_groups: crate::newgrf_spritegroup::fixture::sprite_groups,
        ..*crate::map_func::fixture::TestMap::new(3, 3).shared()
    });
    crate::services_assert::bind_test_services(shared, true);
    let world = World::new(shared);
    let feature = CanalFeature::from_underlying(0);
    assert_eq!(
        get_canal_sprite(&world, feature, TileIndex::from_base(9)),
        0
    );
    let group = crate::newgrf_spritegroup::test_groups::result;
    water_feature(feature).set_group(group(700, 0));
    assert_eq!(
        get_canal_sprite(&world, feature, TileIndex::from_base(9)),
        0
    );
    water_feature(feature).set_group(group(700, 1));
    assert_eq!(
        get_canal_sprite(&world, feature, TileIndex::from_base(9)),
        700
    );
    assert_eq!(
        get_canal_sprite_offset(&world, feature, TileIndex::from_base(9), 5),
        5
    );
}
