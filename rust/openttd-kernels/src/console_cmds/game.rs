/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The console commands that start, end, pause and show a game (`console_cmds.cpp`).
//!
//! A command that changes the game only stores `_switch_mode`, which the main loop reads.

use super::{files, help};
use crate::command::PostedCommand;
use crate::command_post::{company, networking, shared, world};
use crate::company::{CompanyRef, calculate_company_value, num_vehicle};
use crate::console::{Threw, services};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO};
use crate::debug::Bytes;
use crate::fileio_type::{AbstractFileType, Subdirectory};
use crate::integer::parse_integer;
use crate::local_time::DateTime;
use crate::map_func::World;
use crate::network_command::CommandCallback;
use crate::openttd::{GameMode, PauseMode, SwitchMode};
use crate::raw_field::read_field;
use crate::saveload::control::file_to_saveload;
use crate::screenshot::ScreenshotType;
use crate::services::ByteSpan;
use crate::session::{self, CmdPause, game_mode, pause_mode, set_switch_mode};
use crate::settings_type::{settings_client, settings_game};
use crate::strings_func::get_string;
use crate::strings_type::{StringID, StringParameterData::Integer};
use crate::table::strings::{STR_COLOUR_DARK_BLUE, STR_COMPANY_NAME};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::convert_date_to_ymd;
use crate::timer_game_common::ConsoleException;
use crate::vehicle_type::VehicleType;
use crate::viewport::movement::scroll_main_window_to_tile;
use crate::viewport_func::do_zoom_in_out_window;
use crate::viewport_type::ZoomStateChange;
use crate::window_func::get_main_window;
use crate::zoom_type::ZoomLevel;

/// `ParseInteger(arg, base)`, of a `uint32_t`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the parser returns the 32 bits of a uint32_t"
)]
pub(super) fn parse_uint(arg: &[u8], base: u8) -> Option<u32> {
    parse_integer(arg, base, 32, false).map(|value| value as u32)
}

/// The session table.
fn session_services() -> &'static session::Services {
    (crate::command_post::services().session)()
}

/// `ConResetEngines`: reset status of all engines. Will always succeed.
pub(super) fn con_reset_engines(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Reset status data of all engines. This might solve some issues with 'lost' engines. Usage: 'resetengines'.",
        ]);
    }

    crate::engine::startup_engines(crate::command_post::engines());
    true
}

/// `ConResetEnginePool`: reset status of the engine pool. Will always return true. Resetting the
/// pool only succeeds when there are no vehicles ingame.
pub(super) fn con_reset_engine_pool(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Reset NewGRF allocations of engine slots. This will remove invalid engine definitions, and might make default engines available again.",
        ]);
    }

    if game_mode() == GameMode::GM_MENU {
        iconsole_print(
            CC_ERROR,
            b"This command is only available in-game and in the editor.",
        );
        return true;
    }

    if !crate::engine_loading::reset_to_current_newgrf_config(session_services().engines()) {
        iconsole_print(
            CC_ERROR,
            b"This can only be done when there are no vehicles in the game.",
        );
        return true;
    }

    true
}

/// `ConResetTile`: reset a tile to bare land in debug mode, by its number. Returns true when the
/// tile is reset or the help on usage was printed (0 or two parameters).
#[cfg(feature = "native-debug")]
pub(super) fn con_reset_tile(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Reset a tile to bare land. Usage: 'resettile <tile>'.",
            "Tile can be either decimal (34161) or hexadecimal (0x4a5B).",
        ]);
    }

    if let &[_, tile] = argv
        && let Some(tile) = parse_uint(tile, 0).map(TileIndex::from_base)
        && crate::map_func::World::new(shared()).is_valid_tile(tile)
    {
        crate::ground::do_clear_square(tile, shared());
        return true;
    }

    false
}

/// `ConZoomToLevel`: zoom map to given level, as defined by `ZoomLevel` and as limited by
/// `zoom_min`/`zoom_max` from `GUISettings`. Returns true when either console help was shown or a
/// proper amount of parameters given.
pub(super) fn con_zoom_to_level(argv: &[&[u8]]) -> bool {
    let gui = &settings_client().gui;
    match argv {
        [] => {
            help(&[
                "Set the current zoom level of the main viewport.",
                "Usage: 'zoomto <level>'.",
            ]);

            let zoom_min = gui.zoom_min.get();
            iconsole_print!(
                CC_HELP,
                "The lowest {} is {}.",
                if ZoomLevel::Min < zoom_min {
                    "zoom-in level allowed by current client settings"
                } else {
                    "supported zoom-in level"
                },
                zoom_min.max(ZoomLevel::Min).to_underlying()
            );

            let zoom_max = gui.zoom_max.get();
            iconsole_print!(
                CC_HELP,
                "The highest {} is {}.",
                if zoom_max < ZoomLevel::Max {
                    "zoom-out level allowed by current client settings"
                } else {
                    "supported zoom-out level"
                },
                zoom_max.min(ZoomLevel::Max).to_underlying()
            );
            true
        }

        [_, level] => {
            let Some(level) = parse_integer(level, 10, 8, true) else {
                return false;
            };
            let zoom_lvl = ZoomLevel::from_underlying(level.to_le_bytes()[0].cast_signed());
            let (zoom_min, zoom_max) = (gui.zoom_min.get(), gui.zoom_max.get());
            if !(ZoomLevel::Begin..ZoomLevel::End).contains(&zoom_lvl) {
                iconsole_print!(
                    CC_ERROR,
                    "Invalid zoom level. Valid range is {} to {}.",
                    ZoomLevel::Min.to_underlying(),
                    ZoomLevel::Max.to_underlying()
                );
            } else if !(zoom_min..=zoom_max).contains(&zoom_lvl) {
                iconsole_print!(
                    CC_ERROR,
                    "Current client settings limit zoom levels to range {} to {}.",
                    zoom_min.to_underlying(),
                    zoom_max.to_underlying()
                );
            } else {
                let w = get_main_window();
                let vp = w.viewport().expect("the main window has a viewport");
                while vp.zoom() > zoom_lvl {
                    do_zoom_in_out_window(ZoomStateChange::ZOOM_IN, w);
                }
                while vp.zoom() < zoom_lvl {
                    do_zoom_in_out_window(ZoomStateChange::ZOOM_OUT, w);
                }
            }
            true
        }

        _ => false,
    }
}

/// `ConScrollToTile`: scroll to a tile on the map: a tile number, or a tile x coordinate and a y
/// coordinate. When only one argument is given it is interpreted as the tile number. When two
/// arguments are given, they are interpreted as the tile's x and y coordinates. Returns true when
/// either console help was shown or a proper amount of parameters given.
pub(super) fn con_scroll_to_tile(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Center the screen on a given tile.",
            "Usage: 'scrollto [instant] <tile>' or 'scrollto [instant] <x> <y>'.",
            "Numbers can be either decimal (34161) or hexadecimal (0x4a5B).",
            "'instant' will immediately move and redraw viewport without smooth scrolling.",
        ]);
    }

    let (instant, arguments) = match argv {
        [_, b"instant", arguments @ ..] => (true, arguments),
        [_, arguments @ ..] => (false, arguments),
        [] => return false,
    };

    let tile = match arguments {
        [tile] => {
            let Some(tile) = parse_uint(tile, 0) else {
                return false;
            };
            (tile < shared().map_size()).then(|| TileIndex::from_base(tile))
        }

        [x, y] => {
            let (Some(x), Some(y)) = (parse_uint(x, 0), parse_uint(y, 0)) else {
                return false;
            };
            let map = shared().map();
            (x < map.size_x() && y < World::new(shared()).size_y()).then(|| map.tile_xy(x, y))
        }

        _ => return false,
    };
    match tile {
        Some(tile) => {
            scroll_main_window_to_tile(tile, instant);
        }
        None => iconsole_print(CC_ERROR, b"Tile does not exist."),
    }
    true
}

/// The message of `pause` and `unpause` in the menu; whether the game is there.
fn in_menu() -> bool {
    if game_mode() != GameMode::GM_MENU {
        return false;
    }
    iconsole_print(
        CC_ERROR,
        b"This command is only available in-game and in the editor.",
    );
    true
}

/// `Command<CMD_PAUSE>::Post(PauseMode::Normal, pause)`.
fn post_pause(pause: bool) {
    CmdPause {
        mode: PauseMode::Normal,
        pause,
    }
    .post(StringID::from_base(0), CommandCallback::NONE);
}

/// `ConPauseGame`.
pub(super) fn con_pause_game(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Pause a network game. Usage: 'pause'."]);
    }

    if in_menu() {
        return true;
    }

    if pause_mode().test(PauseMode::Normal) {
        iconsole_print(CC_DEFAULT, b"Game is already paused.");
    } else {
        post_pause(true);
        if !networking() {
            iconsole_print(CC_DEFAULT, b"Game paused.");
        }
    }

    true
}

/// `ConUnpauseGame`.
pub(super) fn con_unpause_game(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Unpause a network game. Usage: 'unpause'."]);
    }

    if in_menu() {
        return true;
    }

    if pause_mode().test(PauseMode::Normal) {
        post_pause(false);
        if !networking() {
            iconsole_print(CC_DEFAULT, b"Game unpaused.");
        }
    } else if pause_mode().test(PauseMode::Error) {
        iconsole_print(
            CC_DEFAULT,
            b"Game is in error state and cannot be unpaused via console.",
        );
    } else if pause_mode().any() {
        iconsole_print(
            CC_DEFAULT,
            b"Game cannot be unpaused manually; disable pause_on_join/min_active_clients.",
        );
    } else {
        iconsole_print(CC_DEFAULT, b"Game is already unpaused.");
    }

    true
}

/// `ConNewGame`.
pub(super) fn con_new_game(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Start a new game. Usage: 'newgame [seed]'.",
            "The server can force a new game using 'newgame'; any client joined will rejoin after the server is done generating the new game.",
        ]);
    }

    let mut seed = crate::genworld::GENERATE_NEW_SEED;
    if let Some(arg) = argv.get(1) {
        let Some(param) = parse_uint(arg, 10) else {
            iconsole_print(CC_ERROR, b"The given seed must be a valid number.");
            return true;
        };
        seed = param;
    }

    (services().start_new_game_without_gui)(seed);
    true
}

/// `_settings_game.game_creation.map_x = Map::LogX()`, and the same of `map_y`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the uint in a uint8_t"
)]
fn keep_map_size() {
    let game_creation = &settings_game().game_creation;
    game_creation.map_x.set(shared().map().log_x as u8);
    game_creation.map_y.set(shared().map_log_y() as u8);
}

/// `ConRestart`.
pub(super) fn con_restart(argv: &[&[u8]]) -> bool {
    if argv.is_empty() || argv.len() > 2 {
        return help(&[
            "Restart game. Usage: 'restart [current|newgame]'.",
            "Restarts a game, using either the current or newgame (default) settings.",
            " * if you started from a new game, and your current/newgame settings haven't changed, the game will be identical to when you started it.",
            " * if you started from a savegame / scenario / heightmap, the game might be different, because the current/newgame settings might differ.",
        ]);
    }

    if argv.len() == 1 || argv[1] == b"newgame" {
        (services().start_new_game_without_gui)(
            settings_game().game_creation.generation_seed.get(),
        );
    } else {
        keep_map_size();
        set_switch_mode(SwitchMode::SM_RESTARTGAME);
    }

    true
}

/// `ConReload`.
pub(super) fn con_reload(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Reload game. Usage: 'reload'.",
            "Reloads a game if loaded via savegame / scenario / heightmap.",
        ]);
    }

    if matches!(
        file_to_saveload(|file| file.ftype.r#abstract),
        AbstractFileType::FT_NONE | AbstractFileType::FT_INVALID
    ) {
        iconsole_print(CC_ERROR, b"No game loaded to reload.");
        return true;
    }

    /* Use a switch-mode to prevent copying over newgame settings to active settings. */
    keep_map_size();
    set_switch_mode(SwitchMode::SM_RELOADGAME);
    true
}

/// `ConRescanNewGRF`.
pub(super) fn con_rescan_newgrf(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Rescan the data dir for NewGRFs. Usage: 'rescan_newgrf'."]);
    }

    if !session::request_newgrf_scan(std::ptr::null_mut()) {
        iconsole_print(
            CC_ERROR,
            b"NewGRF scanning is already running. Please wait until completed to run again.",
        );
    }

    true
}

/// `ConNewGRFReload`.
#[expect(unsafe_code, reason = "the process-lifetime after-load table")]
pub(super) fn con_newgrf_reload(
    argv: &[&[u8]],
    exception: *mut ConsoleException,
) -> Result<bool, Threw> {
    if argv.is_empty() {
        return Ok(help(&[
            "Reloads all active NewGRFs from disk. Equivalent to reapplying NewGRFs via the settings, but without asking for confirmation. This might crash OpenTTD!",
        ]));
    }

    // SAFETY: The engine loader's table names the process-lifetime after-load table.
    let after_load = unsafe { &*(session_services().engines().after_load)() };
    match crate::afterload::sequence::reload_newgrf_data(after_load) {
        Ok(()) => Ok(true),
        Err(message) => Err(raise_corrupt(message, exception)),
    }
}

/// `SlErrorCorrupt(message)`, whose exception the slot takes.
pub(super) fn raise_corrupt(message: &std::ffi::CStr, exception: *mut ConsoleException) -> Threw {
    (services().raise_corrupt)(ByteSpan::of(message.to_bytes()), exception.cast());
    Threw
}

/// `ConGetSeed`.
pub(super) fn con_get_seed(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Returns the seed used to create this game. Usage: 'getseed'.",
            "The seed can be used to reproduce the exact same map as the game started with.",
        ]);
    }

    iconsole_print!(
        CC_DEFAULT,
        "Generation Seed: {}",
        settings_game().game_creation.generation_seed.get()
    );
    true
}

/// `ConGetDate`.
pub(super) fn con_get_date(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Returns the current date (year-month-day) of the game. Usage: 'getdate'."]);
    }

    let ymd = convert_date_to_ymd(crate::timer_game_common::calendar_date());
    iconsole_print!(
        CC_DEFAULT,
        "Date: {:04}-{:02}-{:02}",
        ymd.year.base(),
        ymd.month + 1,
        ymd.day
    );
    true
}

/// `ConGetSysDate`.
pub(super) fn con_get_sys_date(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Returns the current date (year-month-day) of your system. Usage: 'getsysdate'.",
        ]);
    }

    iconsole_print!(
        CC_DEFAULT,
        "System Date: {}",
        DateTime::local().date_and_time()
    );
    true
}

/// `ConScreenShot`.
pub(super) fn con_screen_shot(argv: &[&[u8]]) -> bool {
    let Some((_, mut arguments)) = argv.split_first() else {
        return help(&[
            "Create a screenshot of the game. Usage: 'screenshot [viewport | normal | big | giant | heightmap | minimap] [no_con] [size <width> <height>] [<filename>]'.",
            "  'viewport' (default) makes a screenshot of the current viewport (including menus, windows).",
            "  'normal' makes a screenshot of the visible area.",
            "  'big' makes a zoomed-in screenshot of the visible area.",
            "  'giant' makes a screenshot of the whole map.",
            "  'heightmap' makes a heightmap screenshot of the map that can be loaded in as heightmap.",
            "  'minimap' makes a top-viewed minimap screenshot of the whole world which represents one tile by one pixel.",
            "  'no_con' hides the console to create the screenshot (only useful in combination with 'viewport').",
            "  'size' sets the width and height of the viewport to make a screenshot of (only useful in combination with 'normal' or 'big').",
            "  A filename ending in # will prevent overwriting existing files and will number files counting upwards.",
        ]);
    };

    if argv.len() > 7 {
        return false;
    }

    let mut r#type = ScreenshotType::SC_VIEWPORT;
    let mut width = 0;
    let mut height = 0;
    let mut name: &[u8] = b"";

    if let Some((&argument, rest)) = arguments.split_first() {
        let named = match argument {
            b"viewport" => Some(ScreenshotType::SC_VIEWPORT),
            b"normal" => Some(ScreenshotType::SC_DEFAULTZOOM),
            b"big" => Some(ScreenshotType::SC_ZOOMEDIN),
            b"giant" => Some(ScreenshotType::SC_WORLD),
            b"heightmap" => Some(ScreenshotType::SC_HEIGHTMAP),
            b"minimap" => Some(ScreenshotType::SC_MINIMAP),
            _ => None,
        };
        if let Some(named) = named {
            r#type = named;
            arguments = rest;
        }
    }

    if let [b"no_con", rest @ ..] = arguments {
        if r#type != ScreenshotType::SC_VIEWPORT {
            iconsole_print(
                CC_ERROR,
                b"'no_con' can only be used in combination with 'viewport'.",
            );
            return true;
        }
        (services().close)();
        arguments = rest;
    }

    if let &[b"size", width_argument, height_argument, ref rest @ ..] = arguments {
        /* size <width> <height> */
        if r#type != ScreenshotType::SC_DEFAULTZOOM && r#type != ScreenshotType::SC_ZOOMEDIN {
            iconsole_print(
                CC_ERROR,
                b"'size' can only be used in combination with 'normal' or 'big'.",
            );
            return true;
        }
        let Some(t) = parse_uint(width_argument, 10) else {
            iconsole_print!(CC_ERROR, "Invalid width '{}'", Bytes(width_argument));
            return true;
        };
        width = t;

        let Some(t) = parse_uint(height_argument, 10) else {
            iconsole_print!(CC_ERROR, "Invalid height '{}'", Bytes(height_argument));
            return true;
        };
        height = t;
        arguments = rest;
    }

    if let Some((&argument, rest)) = arguments.split_first() {
        /* Last parameter that was not one of the keywords must be the filename. */
        name = argument;
        arguments = rest;
    }

    if !arguments.is_empty() {
        /* We have parameters we did not process; means we misunderstood any of the above. */
        return false;
    }

    (services().make_screenshot)(r#type.to_underlying(), ByteSpan::of(name), width, height);
    true
}

/// `ConExit`.
pub(super) fn con_exit(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Exit the game. Usage: 'exit'."]);
    }

    if game_mode() == GameMode::GM_NORMAL && settings_client().gui.autosave_on_exit.get() {
        /* `DoExitSave`. */
        files::save_game_file(b"exit.sav", Subdirectory::AUTOSAVE_DIR);
    }

    (world().set_exit)();
    true
}

/// `ConPart`.
pub(super) fn con_part(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Leave the currently joined/running game (only ingame). Usage: 'part'."]);
    }

    if game_mode() != GameMode::GM_NORMAL {
        return false;
    }

    if services().network_dedicated() {
        iconsole_print(CC_ERROR, b"A dedicated server can not leave the game.");
        return false;
    }

    set_switch_mode(SwitchMode::SM_MENU);
    true
}

/// `ConCompanies`.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the live company's finances"
)]
pub(super) fn con_companies(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List the details of all companies in the game. Usage 'companies'."]);
    }

    let s = company();
    for c in CompanyRef::iterate(s) {
        /* Grab the company name */
        let index = c.index();
        let company_name = get_string(STR_COMPANY_NAME, [Integer(u64::from(index.base()))]);

        let colour = crate::company_identity::company_colour(index);
        let colour = STR_COLOUR_DARK_BLUE.base() + u32::from(colour.to_underlying());
        let colour = get_string(StringID::from_base(colour), []);
        let money = read_field!(c.finances(), money);
        let current_loan = read_field!(c.finances(), current_loan);
        let vehicles = |r#type| num_vehicle(c, r#type);
        iconsole_print!(
            CC_INFO,
            "#:{}({}) Company Name: '{}'  Year Founded: {}  Money: {}  Loan: {}  Value: {}  (T:{}, R:{}, P:{}, S:{}) {}",
            i32::from(index.base()) + 1,
            Bytes(&colour),
            Bytes(&company_name),
            c.inaugurated_year().base(),
            money,
            current_loan,
            calculate_company_value(s, c, true),
            vehicles(VehicleType::VEH_TRAIN),
            vehicles(VehicleType::VEH_ROAD),
            vehicles(VehicleType::VEH_AIRCRAFT),
            vehicles(VehicleType::VEH_SHIP),
            if c.is_ai() { "AI" } else { "" }
        );
    }

    true
}
