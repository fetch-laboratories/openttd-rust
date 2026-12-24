/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sequence's statements whose values no save the harness loads tells apart. Expectations
//! are the pinned `afterload.cpp`'s.

use std::cell::Cell;
use std::ffi::c_void;

use super::*;
use crate::map_func::fixture::TestMap;
use crate::saveload::test_codec::TestCodec;
use crate::town::record::fixture::TestTowns;

/// The settings the conversions read and write, in place of `_settings_game`'s.
#[derive(Default)]
struct Settings {
    allow_town_roads: Cell<bool>,
    industry_density: Cell<u8>,
    reverse_at_signals: Cell<bool>,
    snow_line_height: Cell<u8>,
    town_layout: Cell<u8>,
    /// `units_velocity`, `_velocity_nautical`, `_power`, `_weight`, `_volume`, `_force` and
    /// `_height`.
    units: [Cell<u8>; 7],
    /// `wait_oneway_signal`, `wait_twoway_signal` and `wait_for_pbs_path`.
    waits: [Cell<u8>; 3],
}
impl Settings {
    fn addresses(&self) -> SettingAddresses {
        let [velocity, nautical, power, weight, volume, force, height] = &self.units;
        let [oneway, twoway, pbs] = &self.waits;
        SettingAddresses {
            allow_town_roads: self.allow_town_roads.as_ptr(),
            industry_density: self.industry_density.as_ptr(),
            reverse_at_signals: self.reverse_at_signals.as_ptr(),
            snow_line_height: self.snow_line_height.as_ptr(),
            town_layout: self.town_layout.as_ptr(),
            units_force: force.as_ptr(),
            units_height: height.as_ptr(),
            units_power: power.as_ptr(),
            units_velocity: velocity.as_ptr(),
            units_velocity_nautical: nautical.as_ptr(),
            units_volume: volume.as_ptr(),
            units_weight: weight.as_ptr(),
            wait_for_pbs_path: pbs.as_ptr(),
            wait_oneway_signal: oneway.as_ptr(),
            wait_twoway_signal: twoway.as_ptr(),
            ..SettingAddresses::NULL
        }
    }
}

/// `SLV_58` and `SLV_160` leave a density of zero, and `SLV_113` turns `TL_NO_ROADS`, which was
/// 0, into better roads without town roads and moves every later layout down.
#[test]
fn industry_density_and_town_layout_keep_their_zeros_apart() {
    let settings = Settings::default();
    for (before, after) in [(0, 0), (1, 2), (3, 4)] {
        settings.industry_density.set(before);
        bump_industry_density(&settings.addresses());
        assert_eq!(settings.industry_density.get(), after);
    }
    for (before, layout, roads) in [(0, 1, false), (1, 0, true), (4, 3, true)] {
        settings.town_layout.set(before);
        settings.allow_town_roads.set(!roads);
        split_town_layout(&settings.addresses());
        assert_eq!(
            (settings.town_layout.get(), settings.allow_town_roads.get()),
            (layout, roads)
        );
    }
}

/// From `SLV_100` on, one wait of 255 disables all reversing; before it, 255 had no meaning.
#[test]
fn one_disabled_wait_disables_reversing_from_version_100_on() {
    let settings = Settings::default();
    for (version, disabled) in [
        (SaveLoadVersion::SLV_99, true),
        (SaveLoadVersion::SLV_100, false),
    ] {
        let _codec = TestCodec::new(version);
        for wait in 0..3 {
            for (index, cell) in settings.waits.iter().enumerate() {
                cell.set(if index == wait { 255 } else { 254 });
            }
            settings.reverse_at_signals.set(!disabled);
            convert_reverse_at_signals(&settings.addresses());
            assert_eq!(settings.reverse_at_signals.get(), disabled, "wait {wait}");
        }
        settings.waits.iter().for_each(|cell| cell.set(254));
        settings.reverse_at_signals.set(false);
        convert_reverse_at_signals(&settings.addresses());
        assert!(settings.reverse_at_signals.get());
    }
}

/// A snow line of `MIN_SNOWLINE_HEIGHT * TILE_HEIGHT`, 16, or more is in pixels before
/// `SLV_164`.
#[test]
fn a_snow_line_in_pixels_becomes_one_in_levels() {
    let settings = Settings::default();
    for (version, before, after) in [
        (SaveLoadVersion::SLV_161, 15, 15),
        (SaveLoadVersion::SLV_161, 16, 2),
        (SaveLoadVersion::SLV_161, 119, 14),
        (SaveLoadVersion::SLV_164, 119, 119),
    ] {
        let _codec = TestCodec::new(version);
        settings.snow_line_height.set(before);
        convert_snow_line_height(&settings.addresses());
        assert_eq!(settings.snow_line_height.get(), after);
    }
}

/// `SLV_184` splits the one unit setting: weight and volume have no imperial system, and force
/// is always SI. The nautical velocity follows the one of the land.
#[test]
fn the_old_unit_setting_is_split_within_each_new_range() {
    let settings = Settings::default();
    for (old, low, high) in [(0, 0, 1), (1, 1, 1), (2, 2, 2), (3, 2, 2)] {
        let _codec = TestCodec::new(SaveLoadVersion::SLV_182);
        convert_units(&settings.addresses(), old);
        assert_eq!(
            settings.units.each_ref().map(Cell::get),
            [low, low, low, high, high, 2, low],
            "_old_units {old}"
        );
    }
    let _codec = TestCodec::new(SaveLoadVersion::SLV_184);
    settings.units.iter().for_each(|cell| cell.set(9));
    settings.units[1].set(7);
    convert_units(&settings.addresses(), 0);
    assert_eq!(settings.units.each_ref().map(Cell::get), [9; 7]);
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The draws of the test's `Random()`.
    static DRAWS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn random(_: *mut c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    0x1234_565A
}

/// The raw bytes of a tile: type, `m1` to `m8`.
type Raw = (u8, u8, u16, u8, u8, u8, u8, u8, u16);

/// A town in the town index until it is dropped, which must be before its record is.
struct IndexedTown {
    shared: crate::services::Services,
    id: TownID,
}
impl IndexedTown {
    fn new(shared: &crate::services::Services, id: TownID) -> Self {
        crate::town::spatial::insert(shared, id);
        Self {
            shared: *shared,
            id,
        }
    }
}
impl Drop for IndexedTown {
    fn drop(&mut self) {
        crate::town::spatial::remove(&self.shared, self.id);
    }
}

/// `SLV_42` over one tile per arm: what an old bridge's middle part carried, the terrain under
/// it, with one draw for a canal and none elsewhere, and the four directions of a ramp.
#[test]
fn an_old_bridge_leaves_what_was_under_it() {
    const TOWN: u8 = Owner::OWNER_TOWN.base();
    const WATER: u8 = Owner::OWNER_WATER.base();

    let _towns_lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let freeform_edges: &'static bool = crate::test_kit::leak(true);
    let settings = crate::test_kit::leak(SettingAddresses {
        freeform_edges,
        ..SettingAddresses::NULL
    });
    let mut map = TestMap::new(6, 6).with_shared(|s| {
        s.random = random;
        s.settings = settings;
    });
    let tile = |index: u32| TileIndex::from_base(64 * 10 + 10 + 3 * index);
    let towns = TestTowns::new();
    towns.add_at(5, |t| t.xy = tile(1));
    let _indexed = IndexedTown::new(map.shared(), TownID::from_base(5));
    DRAWS.set(0);

    /* `m1`, `m5` and the tile that is left; every tile starts with 0x2C in `m3`, 0xFF in `m6` and
     * rail type 3 in `m8`. */
    let cases: [(u8, u8, Raw); 11] = [
        // A company's rail below a bridge along X, then a town's and a company's road along Y.
        (2, 0xE0, (0x14, 2, 0, 0, 0, 0x02, 0x03, 0, 3)),
        (TOWN, 0xE9, (0x28, 15, 5, 0xF0, 0, 0x0A, 0xC3, 0x40, 3)),
        (2, 0xE9, (0x28, 2, 0, 0xF0, 0, 0x0A, 0xC3, 0x40, 3)),
        // Clear land, shore, sea and a company's canal.
        (2, 0xC0, (0x04, 16, 0, 0, 0, 0x03, 0, 0, 0)),
        (WATER, 0xC8, (0x64, 17, 0, 0, 0, 0x10, 0x03, 0, 0)),
        (WATER, 0xC9, (0x68, 17, 0, 0, 0, 0, 0x03, 0, 0)),
        (2, 0xC8, (0x64, 0x22, 0, 0, 0x5A, 0, 0x03, 0, 0)),
        // Road ramps: `XYNSToDiagDir` reversed.
        (2, 0x82, (0x90, 2, 0, 0x2C, 0, 0x86, 0xFF, 0, 3)),
        (2, 0xA2, (0x90, 2, 0, 0x2C, 0, 0x84, 0xFF, 0, 3)),
        (2, 0x83, (0x90, 2, 0, 0x2C, 0, 0x85, 0xFF, 0, 3)),
        (2, 0xA3, (0x90, 2, 0, 0x2C, 0, 0x87, 0xFF, 0, 3)),
    ];
    for (index, &(m1, m5, _)) in (0..).zip(&cases) {
        let t = tile(index);
        map.set_tile_type(t, TileType::MP_TUNNELBRIDGE);
        map.with_world(|w| w.types.set_m1(t, m1)).unwrap();
        map.set_m3(t, 0x2C);
        map.set_m5(t, m5);
        map.set_m6(t, 0xFF);
        map.set_m8(t, 3);
    }
    map.set_height(tile(4), 1); // The shore's slope.

    convert_bridges(map.shared());

    for (index, (_, _, expected)) in (0..).zip(&cases) {
        let t = tile(index);
        let found: Raw = map.with_world(|w| {
            let m = &w.types;
            (
                World::byte(m.r#type(t)),
                World::byte(m.m1(t)),
                World::word(m.m2(t)),
                World::byte(m.m3(t)),
                World::byte(m.m4(t)),
                World::byte(m.m5(t)),
                World::byte(m.m6(t)),
                World::byte(m.m7(t)),
                World::word(m.m8(t)),
            )
        });
        assert_eq!(found, *expected, "tile {index}");
    }
    assert_eq!(DRAWS.get(), 1);
}

/// `SLV_AI_START_DATE` takes the interval of a new game, and a timeout without a period has
/// fired.
#[test]
fn an_older_save_deduces_the_competitor_timeout() {
    let (interval, newgame) = (Cell::new(1_u16), 7_u16);
    let shared = crate::services::Services {
        settings: &SettingAddresses {
            competitors_interval: interval.as_ptr(),
            ..SettingAddresses::NULL
        },
        ..crate::test_tables::SHARED
    };
    let session = session::Services {
        shared: &raw const shared,
        ..crate::test_tables::SESSION
    };
    for (period, has_fired) in [(0, true), (74, false)] {
        let (elapsed, fired, period) = (Cell::new(9), Cell::new(!has_fired), Cell::new(period));
        interval.set(1);
        deduce_competitor_timeout(&Services {
            date_addresses: &DateAddresses {
                competitor_elapsed: elapsed.as_ptr(),
                competitor_fired: fired.as_ptr(),
                competitor_period: period.as_ptr(),
                load_check_current_date: std::ptr::null_mut(),
                random: std::ptr::null_mut(),
                tick_counter: std::ptr::null_mut(),
            },
            newgame_competitors_interval: &raw const newgame,
            session: &raw const session,
            ..Services::TEST_TABLE
        });
        assert_eq!(
            (interval.get(), elapsed.get(), fired.get()),
            (7, 0, has_fired)
        );
    }
}
