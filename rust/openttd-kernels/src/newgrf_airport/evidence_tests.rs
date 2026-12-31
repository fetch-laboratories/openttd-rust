/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The object that `TriggerAirportTileAnimation` resolves, seen through what its groups store in
//! the airport's persistent storage. The stored values are those that the reference game printed
//! as `airport-parent` for the retired part of the station console's airport case.
#![deny(unsafe_code)]
use super::fixture::Specs;
use super::*;
use crate::company_type::CompanyID;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::fixture::use_airports;
use crate::newgrf_spritegroup::test_groups::{
    adjust, calculated, call, callback, number, read, resolved, result, store,
};
use crate::newgrf_spritegroup::{
    DeterministicSpriteGroupAdjust, DeterministicSpriteGroupAdjustOperation as Operation,
};
use crate::newgrf_station::evidence_tests::{Tables, draws, seed};
use crate::newgrf_storage::evidence_tests::fixture::TestStorages;
use crate::station_type::AirportAnimationTriggers;
use crate::test_kit::{TestStations, leak};
use crate::tilearea::TileArea;
use crate::water_map::WaterClass;

/// The previous airport table, installed again when dropped.
struct Installed(*const Services);
impl Drop for Installed {
    fn drop(&mut self) {
        exchange(self.0);
    }
}

/// The adjusts that store the variable `variable` with `parameter` in the persistent register
/// `register`.
fn persist(variable: u8, parameter: u8, register: u32) -> [DeterministicSpriteGroupAdjust; 2] {
    [
        read(variable, parameter),
        adjust(Operation::DSGA_OP_STOP, 0x1A, 0, register),
    ]
}

/// `Built` resolves the tile's group over the tile, whose parent scope is the airport: the parent
/// reads the airport's layout in 0x40 and its spec's badges in 0x7A, and the tile the land, the
/// frame and the ID of a near tile in 0x60 to 0x62. A parent scope stores each in the airport's
/// storage. The trigger draws once, and the callback's result becomes the frame.
#[test]
#[expect(
    unsafe_code,
    reason = "edits the installed specs and reads the storage"
)]
fn the_built_trigger_reaches_the_airport_through_the_parent_scope() {
    const GFX: StationGfx = StationGfx::from_base(35);
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("no assertion fails");
    }
    crate::services_assert::isolate_test!(isolate_test_check, no_assertion);
    let _storages = TestStorages::new();
    let id = StationID::from_base(3);
    let tile = TileIndex::from_base(650);
    let (station_pool, st) = TestStations::one(id, |st| {
        Airport::set_area(st, TileArea::new(tile, 1, 1));
        Airport::set_type(st, AirportTypes::AT_LARGE.to_underlying());
        Airport::set_layout(st, 1);
    });
    let mut map = TestMap::new(6, 6).with_shared(|s| s.station_pool = station_pool);
    for corner in [0, 1, 64, 65] {
        map.set_height(TileIndex::from_base(tile.base() + corner), 1);
    }
    map.with_world(|world| {
        let owner = CompanyID::from_base(0);
        world.make_airport(tile, owner, id, GFX.base(), WaterClass::Invalid);
    });
    settings_game()
        .game_creation
        .landscape
        .set(crate::landscape_type::LandscapeType::from_underlying(0_u8));
    let (_tables, shared) = Tables::install(&crate::services::Services { ..*map.shared() });
    let _specs = Specs::install();
    let services = leak(Services::with_shared(shared));
    use_airports(services);
    let _installed = Installed(exchange(services));

    let parent = VarSpriteGroupScope::VSG_SCOPE_PARENT;
    let mut airport_reads = persist(0x40, 0, 11).to_vec();
    airport_reads.extend(persist(0x7A, 0, 12));
    let copies = (0x11..=0x13)
        .zip(13..)
        .flat_map(|(register, position)| persist(0x7D, register, position))
        .collect();
    let mut adjusts = vec![call(calculated(parent, airport_reads, ptr::null()))];
    for (variable, register) in [(0x60, 0x11), (0x61, 0x12), (0x62, 0x13)] {
        adjusts.extend([read(variable, 0), store(register)]);
    }
    adjusts.push(call(calculated(parent, copies, ptr::null())));
    let group = resolved(VarSpriteGroupScope::VSG_SCOPE_SELF, adjusts, callback(3));

    let badge = BadgeID::from_base;
    let file = leak(crate::newgrf::GRFFile {
        grfid: 0x4150_3418,
        grf_version: 8,
        badge_list: NativeVec::from_vec(vec![badge(0), badge(1)]),
        ..crate::newgrf::GRFFile::new()
    });
    // SAFETY: The installed specs, in a process with one test.
    unsafe {
        let spec = &mut *AirportSpec::get_without_override(AirportTypes::AT_LARGE.to_underlying());
        spec.enabled = true;
        spec.badges = NativeVec::from_vec(vec![badge(0)]);
        spec.grf_prop.override_id = u16::from(AirportTypes::AT_INVALID.to_underlying());
        spec.grf_prop.props.grffile = (&raw const *file).cast();
        let ats = &mut *AirportTileSpec::get(GFX);
        ats.badges = NativeVec::from_vec(vec![badge(1)]);
        ats.animation.triggers =
            AirportAnimationTriggers::from_element(AirportAnimationTrigger::Built);
        ats.grf_prop.override_id = INVALID_AIRPORTTILE;
        ats.grf_prop.props.grffile = (&raw const *file).cast();
        ats.grf_prop
            .set_sprite_group(crate::newgrf_commons::StandardSpriteGroup::Default, group);
    }
    seed([0x602, 0x48]);
    assert!(trigger_airport_tile_animation(
        st,
        tile,
        AirportAnimationTrigger::Built
    ));
    assert_eq!(draws(), 1);
    assert_eq!(map.with_world(|world| world.get_animation_frame(tile)), 3);
    // SAFETY: The storage that the first store created.
    let psa = unsafe { PersistentStorageRef::of(Airport::psa(st)) }.expect("the storage");
    let stored = (11..16).map(|at| psa.get_value(at)).collect::<Vec<_>>();
    assert_eq!(stored, [1, 1, 0x0501_0100, 0, 0xFF23]);
    crate::animated_tile::delete_animated_tile(tile, true);
}

/// The airport table over the evaluator's, installed until dropped.
fn installed(map: &TestMap) -> (Tables, Installed) {
    let (tables, shared) = Tables::install(map.shared());
    let services = leak(Services::with_shared(shared));
    use_airports(services);
    (tables, Installed(exchange(services)))
}

/// A large airport's spec whose default group is `group`.
#[expect(unsafe_code, reason = "edits the installed specs")]
fn spec_with(group: *const crate::newgrf_spritegroup::SpriteGroup) -> AirportSpecRef {
    let spec = AirportSpec::get_without_override(AirportTypes::AT_LARGE.to_underlying());
    // SAFETY: The installed specs, in a process with one test.
    unsafe {
        (*spec).grf_prop.props.grfid = 0x602;
        (*spec).grf_prop.props.grffile = crate::newgrf_station::evidence_tests::file(8).cast();
        (*spec).preview_sprite = 50;
        (*spec)
            .grf_prop
            .set_sprite_group(crate::newgrf_commons::StandardSpriteGroup::Default, group);
    }
    AirportSpecRef::from_ptr(spec).unwrap()
}

/// `GetAirportTextCallback`: a failed callback and 0x400 have no text, 0x40F takes the string in
/// register 0x100, a result above 0x400 is reported, and any other names a text of the file.
/// `GetCustomAirportSprite` falls back to the spec's own sprite where the group has none.
#[test]
fn an_airport_s_text_and_preview_come_from_its_group() {
    let map = TestMap::new(6, 6);
    let _installed = installed(&map);
    let _specs = Specs::install();
    let add = |stringid| {
        crate::newgrf_text::add_grf_string(&crate::newgrf_text::AddGRFString {
            grfid: 0x602,
            stringid,
            langid_to_add: 1,
            new_scheme: true,
            allow_newlines: false,
            text_to_add: b"text",
            def_string: STR_UNDEFINED,
        })
    };
    let misc = add(GRFStringID::GRFSTR_MISC_GRF_TEXT + 5);
    let named = add(GRFStringID::from_base(0xD123));
    assert_ne!(misc, named);
    let named_group = resolved(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        vec![number(0xD123), store(0x100)],
        callback(0x40F),
    );
    let lookup = |group| {
        let id = CallbackID::CBID_AIRPORT_LAYOUT_NAME;
        spec_with(group).get_airport_text_callback(0, id)
    };
    for (group, text) in [
        (ptr::null(), STR_UNDEFINED),
        (result(700, 1), STR_UNDEFINED),
        (callback(0x400), STR_UNDEFINED),
        (callback(5), misc),
        (named_group, named),
    ] {
        assert_eq!(lookup(group), text);
    }
    crate::newgrf_commons::callback_tests::with_config(
        0x602,
        crate::newgrf_config::GRFBugs::EMPTY,
        || {
            assert_eq!(lookup(callback(0x401)), STR_UNDEFINED);
            // The file's name, and the callback and its result.
            assert_eq!(crate::debug::tests::take().len(), 2);
            assert_eq!(lookup(callback(0x400)), STR_UNDEFINED);
            assert_eq!(crate::debug::tests::take(), []);
        },
    );

    assert_eq!(spec_with(result(700, 1)).get_custom_airport_sprite(0), 700);
    assert_eq!(spec_with(result(700, 0)).get_custom_airport_sprite(0), 50);
    assert_eq!(spec_with(ptr::null()).get_custom_airport_sprite(0), 50);
}

/// `AirportResolverObject::GetTown` of an object built in Rust: the parent scope is the station's
/// town, whose index is variable 0x41, and without a station or a tile there is none.
#[test]
fn a_rust_airport_object_reaches_its_town() {
    let towns = crate::town::record::fixture::TestTowns::new();
    let town = towns.add_at(9, |_| {});
    let (station_pool, st) = TestStations::one(StationID::from_base(3), |st| {
        base_station_base::set_town(st, town);
    });
    let map = TestMap::new(6, 6).with_shared(|s| s.station_pool = station_pool);
    let _installed = installed(&map);
    let _specs = Specs::install();
    let parent = VarSpriteGroupScope::VSG_SCOPE_PARENT;
    let spec = spec_with(calculated(parent, vec![read(0x41, 0)], callback(77)));
    for (st, answer) in [(st, 9), (ptr::null_mut(), 77)] {
        let id = CallbackID::CBID_AIRPORT_LAYOUT_NAME;
        let mut object =
            AirportResolverObject::new(TileIndex::INVALID_TILE, st, spec.as_ptr(), 0, id, 0, 0);
        assert_eq!(
            object.resolve_callback(RegisterSpan::from(&mut [0; 1][..])),
            answer
        );
    }
}
