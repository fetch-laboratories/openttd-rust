/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the setting callbacks' refusals.

use crate::news_func::testing::{Effect, encoded, take};
use crate::openttd::GameMode;

/// `STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN` of the original's `table/strings.h`.
const TOO_HIGH_MOUNTAIN: u32 = 0x43D;
/// `WL_ERROR` of the original's `error.h`.
const WL_ERROR: u8 = 2;

extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    unreachable!("the height check draws no random number")
}

/// A 4x4 map of clear tiles at height 2 with one tile at height 5.
fn install_map() {
    crate::map_func::fixture::install(2, 16, 16, true, |base, _| {
        for tile in base.iter_mut() {
            tile.height = 2;
        }
        base[9].height = 5;
    });
}

/// In the editor, `CheckMaxHeightLevel` refuses a limit below the highest tile with one error
/// message, `STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN` at `WL_ERROR` with the original's defaults,
/// and accepts the highest tile's own height silently; in a game it refuses silently.
#[test]
fn check_max_height_level_refuses_below_the_highest_tile() {
    let saved_mode = crate::session::game_mode();
    install_map();
    let mut shared = crate::services::fixture(std::ptr::null_mut(), random);
    shared.map = crate::map_func::fixture::statics();
    let s = super::Services {
        shared: Box::leak(Box::new(shared)),
        ..crate::test_tables::SETTINGS
    };
    take();

    crate::session::set_game_mode(GameMode::GM_EDITOR);
    assert!(!super::check_max_height_level(&s, 4));
    assert_eq!(
        take(),
        [Effect::ShowErrorMessage {
            summary_msg: encoded(TOO_HIGH_MOUNTAIN, &[]),
            detailed_msg: Vec::new(),
            wl: WL_ERROR,
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: crate::company_type::CompanyID::Invalid.base(),
        }]
    );
    assert!(super::check_max_height_level(&s, 5));
    assert_eq!(take(), []);

    crate::session::set_game_mode(GameMode::GM_NORMAL);
    assert!(!super::check_max_height_level(&s, 30));
    assert_eq!(take(), []);

    crate::session::set_game_mode(saved_mode);
}
