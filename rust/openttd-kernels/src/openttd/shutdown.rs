/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! How `openttd.cpp` ends the game: `ShutdownGame`, `PostMainLoop` and `HandleExitGameRequest`.

use super::{save_config, set_exit_game, startup_services};
use crate::network_action::Resume;
use crate::openttd::GameMode;
use crate::pool::PoolTypes;
use crate::saveload::control::{do_exit_save, wait_till_saved};
use crate::session::{Outcome, Session, game_mode};
use crate::settings_type::settings_client;

/// `ShutdownGame`: uninitializes drivers, frees allocated memory, cleans pools, ... Generally,
/// prepares the game for shutting down.
///
/// `Err` where a map save interrupts the disconnect, behind which the frame's owner goes on with
/// [`shutdown_game_offline`].
pub(crate) fn shutdown_game(session: &Session<'_>) -> Outcome {
    crate::console_func::iconsole_free();

    if crate::network_lifecycle::network_available() {
        let network = session.services().network();
        let work = session.actions();
        crate::network_lifecycle::shut_down(network.lifecycle, network, work); // Shut down the network and close any open connections
        if work.pending() {
            work.push(Resume::ShutDownGame);
            return Err(());
        }
    }
    shutdown_game_offline(session)
}

/// `ShutdownGame` from its `SocialIntegration::Shutdown()`.
pub(crate) fn shutdown_game_offline(session: &Session<'_>) -> Outcome {
    crate::social_integration::shutdown();
    crate::driver::shutdown_drivers();

    crate::window::opening::uninit_window_system();

    /* stop the scripts */
    session.script(|unwind| crate::ai::uninitialize(unwind, false))?;
    session.script(|unwind| crate::game::uninitialize(unwind, false))?;

    /* Uninitialize variables that are allocated dynamically */
    crate::gamelog::reset();

    crate::linkgraph_schedule::clear();
    super::clean_pools(PoolTypes::ALL);

    /* No NewGRFs were loaded when it was still bootstrapping. */
    if game_mode() != GameMode::GM_BOOTSTRAP {
        crate::newgrf_loading::reset_new_grf_data(crate::gfxinit::grf_services());
    }

    crate::fontcache::uninitialize_font_caches();
    Ok(())
}

/// `PostMainLoop`.
pub(super) fn post_main_loop(session: &Session<'_>) -> Outcome {
    // This is the main thread, never the save thread.
    let _ = wait_till_saved();

    /* only save config if we have to */
    if save_config() {
        crate::settings::config::save_to_config();
        crate::hotkeys::save_hotkeys_to_config();
        crate::window::desc::save_to_config();
        crate::highscore::save_to_high_score();
    }

    /* Reset windowing system, stop drivers, free used memory, ... */
    shutdown_game(session)
}

/// `HandleExitGameRequest`.
pub fn handle_exit_game_request() {
    if game_mode() == GameMode::GM_MENU || game_mode() == GameMode::GM_BOOTSTRAP {
        // do not ask to quit on the main screen
        set_exit_game(true);
    } else if settings_client().gui.autosave_on_exit.get() {
        do_exit_save();
        (startup_services().transmit_survey)();
        set_exit_game(true);
    } else {
        (startup_services().ask_exit_game)();
    }
}
/// [`handle_exit_game_request`] for `HandleExitGameRequest`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_handle_exit_game_request() {
    handle_exit_game_request();
}
