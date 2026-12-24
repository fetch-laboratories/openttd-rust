/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The object that `TriggerAirportTileAnimation` resolves, seen through what its groups store in
//! the airport's persistent storage. The stored values are those that the reference game printed
//! as `airport-parent` for the retired part of the station console's airport case.
#![deny(unsafe_code)]
use super::fixture::Specs;
use super::*;
use crate::company_type::CompanyID;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::fixture::{
    adjust, callback_result, deterministic, store, use_airports,
};
use crate::newgrf_spritegroup::{
    DeterministicSpriteGroupAdjust, DeterministicSpriteGroupAdjustOperation as Operation,
    SpriteGroup,
};
use crate::newgrf_station::evidence_tests::{Tables, draws, seed};
use crate::newgrf_storage::evidence_tests::fixture as storage;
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

/// The adjusts that run the procedure `group`.
fn call(group: *const SpriteGroup) -> DeterministicSpriteGroupAdjust {
    DeterministicSpriteGroupAdjust {
        subroutine: group,
        ..adjust(Operation::DSGA_OP_RST, 0x7E, 0, u32::MAX)
    }
}

/// The adjusts that store the variable `variable` with `parameter` in the persistent register
/// `register`.
fn persist(variable: u8, parameter: u8, register: u32) -> [DeterministicSpriteGroupAdjust; 2] {
    [
        adjust(Operation::DSGA_OP_RST, variable, parameter, u32::MAX),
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
    const NAME: &str = "newgrf_airport::evidence_tests::the_built_trigger_reaches_the_airport_through_the_parent_scope";
    const GFX: StationGfx = StationGfx::from_base(35);
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("no assertion fails");
    }
    // The storages' stand-in pool is one for the process.
    if crate::services_assert::isolate_test_check(NAME, no_assertion) {
        return;
    }
    let id = StationID::from_base(3);
    let tile = TileIndex::from_base(650);
    let (station_pool, st) = TestStations::one(id, |st| {
        Airport::set_area(st, TileArea::new(tile, 1, 1));
        Airport::set_type(st, 1);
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
    let settings = leak(crate::settings_type::SettingAddresses {
        landscape: leak(0_u8),
        ..crate::settings_type::SettingAddresses::NULL
    });
    let (_tables, shared) = Tables::install(&crate::services::Services {
        settings,
        ..*map.shared()
    });
    let _specs = Specs::install();
    let services = leak(Services {
        storage: &raw const storage::STORAGE.0,
        ..Services::with_shared(shared)
    });
    use_airports(services);
    let _installed = Installed(exchange(services));

    let parent = VarSpriteGroupScope::VSG_SCOPE_PARENT;
    let mut airport_reads = persist(0x40, 0, 11).to_vec();
    airport_reads.extend(persist(0x7A, 0, 12));
    let copies = (0x11..=0x13)
        .zip(13..)
        .flat_map(|(register, position)| persist(0x7D, register, position))
        .collect();
    let mut adjusts = vec![call(deterministic(parent, airport_reads, None))];
    for (variable, register) in [(0x60, 0x11), (0x61, 0x12), (0x62, 0x13)] {
        adjusts.extend(store(variable, 0, register));
    }
    adjusts.push(call(deterministic(parent, copies, None)));
    let group = deterministic(
        VarSpriteGroupScope::VSG_SCOPE_SELF,
        adjusts,
        Some(callback_result(3)),
    );

    let badge = BadgeID::from_base;
    let file = leak(crate::newgrf::GRFFile {
        grfid: 0x4150_3418,
        grf_version: 8,
        badge_list: NativeVec::from_vec(vec![badge(0), badge(1)]),
        ..crate::newgrf::GRFFile::new()
    });
    // SAFETY: The installed specs, under the fixture's lock.
    unsafe {
        let spec = &mut *AirportSpec::get_without_override(1);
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
    let psa = storage::array_of(Airport::psa(st));
    // SAFETY: The storage that the first store created.
    let stored = (11..16)
        .map(|at| unsafe { crate::newgrf_storage::openttd_rust_storage256_get(psa, at) })
        .collect::<Vec<_>>();
    assert_eq!(stored, [1, 1, 0x0501_0100, 0, 0xFF23]);
    crate::animated_tile::delete_animated_tile(tile, true);
}
