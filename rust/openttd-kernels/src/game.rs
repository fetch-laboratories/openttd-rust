/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of Game (`game/game_core.cpp`, `game/game.hpp`): the Game Script core.
//!
//! [`GameCore`] holds `Game`'s statics: the tick counter, the two scanners, and the running
//! Game Script's instance host and info. It is one process-wide static that native code
//! reads in place through `openttd_rust_game_core`.
//!
//! Every entry runs under the game-state mutex. The VM frames (`script_instance.rs`) reenter
//! Rust, so the core is read and written through raw places that no borrow spans across a
//! leaf; a body re-reads a field after a leaf where the original re-reads its static.

use std::mem::MaybeUninit;

use crate::backup_type::CompanyBackup;
use crate::company_type::CompanyID;
use crate::fileio_func::tar::tar_scanner_do_scan;
use crate::fileio_func::{TarScannerMode, TarScannerModes};
use crate::framerate_type::{PerformanceElement, PerformanceMeasurer};
use crate::game_state::GameState;
use crate::openttd::GameMode;
use crate::saveload::{OpenTTDSaveLoadServices, SL_STATUS_NATIVE, Status};
use crate::script_config::{ScriptConfigReset, ScriptSettingSource};
use crate::script_event::ScriptTextEvent;
use crate::script_event_types::ScriptEvent;
use crate::script_host::Host;
use crate::script_info::Info;
use crate::script_instance::{
    Raised, ScriptUnwind, Unwound, completed, info_shell, services, shell,
};
use crate::script_scanner::ScriptScanner;
use crate::window_func::{
    invalidate_window_classes_data, invalidate_window_data, set_window_classes_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::shared_records! {
    fn abi_record;
    /// `Game`'s statics.
    #[derive(Debug)]
    "OpenTTDGameCore" ["script_core"] => pub struct GameCore {
        /// Tick counter for the Game code.
        pub frame_counter: u32,
        /// Scanner for Game scripts.
        pub scanner_info: *mut ScriptScanner => class,
        /// Scanner for GS Libraries.
        pub scanner_library: *mut ScriptScanner => class,
        /// The host of the current active Game's instance, or null.
        pub instance: *mut Host,
        /// Current selected `GameInfo`.
        pub info: *mut Info,
    }
}

/// The Game Script core; the module's contract.
static CORE: GameState<GameCore> = GameState::new(GameCore {
    frame_counter: 0,
    scanner_info: std::ptr::null_mut(),
    scanner_library: std::ptr::null_mut(),
    instance: std::ptr::null_mut(),
    info: std::ptr::null_mut(),
});

/// The Game Script core, which native code reads in place.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_core() -> *mut GameCore {
    CORE.get()
}

/// `Game::GetInstance()`: the host of the current active instance, or null.
#[expect(unsafe_code, reason = "reads the process-wide core")]
pub(crate) fn instance() -> *mut Host {
    // SAFETY: The module's contract; one field-sized read.
    unsafe { (*CORE.get()).instance }
}

/// `Game::GetInfo()`: the current selected `GameInfo`, or null.
#[expect(unsafe_code, reason = "reads the process-wide core")]
pub(crate) fn get_info() -> *mut Info {
    // SAFETY: The module's contract; one field-sized read.
    unsafe { (*CORE.get()).info }
}

/// `_networking && !_network_server`: the game is a network client.
fn is_client(s: &crate::company::Services) -> bool {
    (s.finance.networking)() && !(s.network_server)()
}

/// `Game::GameLoop`: called every game-tick to let Game do something.
#[expect(unsafe_code, reason = "the process-wide core and the framerate guard")]
pub(crate) fn game_loop(unwind: *mut ScriptUnwind) -> Unwound {
    let l = services();
    let s = crate::command_post::company();
    if is_client(s) {
        // SAFETY: The game loop's thread, under the game-state mutex.
        unsafe { PerformanceMeasurer::set_inactive(PerformanceElement::PFE_GAMESCRIPT) };
        return Ok(());
    }
    if instance().is_null() {
        // SAFETY: As above.
        unsafe { PerformanceMeasurer::set_inactive(PerformanceElement::PFE_GAMESCRIPT) };
        return Ok(());
    }

    let mut storage = MaybeUninit::uninit();
    // SAFETY: As above; the guard drops at the end of this body or on a raise.
    let _framerate =
        unsafe { PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_GAMESCRIPT) };

    let core = CORE.get();
    // SAFETY: The module's contract; field-sized reads and writes.
    unsafe { (*core).frame_counter = (*core).frame_counter.wrapping_add(1) };

    let cur_company = CompanyBackup::new();
    cur_company.change(CompanyID::OWNER_DEITY);
    completed((l.game_loop)(unwind, shell(instance())))?;
    cur_company.restore();

    /* Occasionally collect garbage */
    // SAFETY: As above.
    // `(Game::frame_counter & 255) == 0`.
    if unsafe { (*core).frame_counter }.trailing_zeros() >= 8 {
        crate::script_instance::collect_garbage(l, unwind, instance())?;
    }
    Ok(())
}

/// `Game::Initialize`: initialize the Game system.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn initialize(unwind: *mut ScriptUnwind) -> Unwound {
    if !instance().is_null() {
        uninitialize(unwind, true)?;
    }

    let core = CORE.get();
    // SAFETY: The module's contract; field-sized reads and writes, each before its leaf.
    unsafe { (*core).frame_counter = 0 };

    // SAFETY: As above.
    if unsafe { (*core).scanner_info.is_null() } {
        let sc = services().scanner();
        tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::Game));
        // SAFETY: As above; the leaf stores the new shell in the slot before it scans.
        let scanner_info = unsafe { &raw mut (*core).scanner_info };
        completed((sc.game_scanner_info_new)(unwind, scanner_info) != 0)?;
        // SAFETY: As above.
        let scanner_library = unsafe { &raw mut (*core).scanner_library };
        completed((sc.game_scanner_library_new)(unwind, scanner_library) != 0)?;
    }
    Ok(())
}

/// [`initialize`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_initialize(unwind: *mut ScriptUnwind) {
    let _ = initialize(unwind);
}

/// `Game::StartNew`: start up a new Game Script.
#[expect(unsafe_code, reason = "the process-wide core and the configuration")]
pub(crate) fn start_new(unwind: *mut ScriptUnwind) -> Unwound {
    if !instance().is_null() {
        return Ok(());
    }

    /* Don't start GameScripts in intro */
    if crate::session::game_mode() == GameMode::GM_MENU {
        return Ok(());
    }

    let l = services();
    let s = crate::command_post::company();
    /* Clients shouldn't start GameScripts */
    if is_client(s) {
        return Ok(());
    }

    let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_GAME);
    // SAFETY: The current game's configuration is live for the entry; each access is a
    // field-sized read or a call that ends before the next leaf.
    let info = unsafe { (*config).info };
    if info.is_null() {
        return Ok(());
    }

    // SAFETY: As above.
    unsafe { (*config).anchor_unchangeable_settings() };

    let cur_company = CompanyBackup::new();
    cur_company.change(CompanyID::OWNER_DEITY);

    let core = CORE.get();
    // SAFETY: The module's contract; a field-sized write.
    unsafe { (*core).info = info };
    let host = (l.game_new)(unwind);
    if host.is_null() {
        return Err(Raised);
    }
    // SAFETY: As above.
    unsafe { (*core).instance = host };
    completed((l.game_initialize)(unwind, shell(host), info_shell(info)))?;
    // SAFETY: As above.
    let data = unsafe { (*config).to_load_data };
    /* The original reads `Game::instance` again after `Initialize`. */
    completed((l.load_on_stack)(unwind, shell(instance()), data))?;
    // SAFETY: As above.
    unsafe { (*config).clear_load_data() };

    cur_company.restore();

    invalidate_window_classes_data(WindowClass::WC_SCRIPT_DEBUG, -1, false);
    Ok(())
}

/// [`start_new`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_start_new(unwind: *mut ScriptUnwind) {
    let _ = start_new(unwind);
}

/// `Game::Uninitialize`: uninitialize the Game system; `keep_config` keeps the
/// configurations.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn uninitialize(unwind: *mut ScriptUnwind, keep_config: bool) -> Unwound {
    let cur_company = CompanyBackup::new();

    reset_instance();

    cur_company.restore();

    if keep_config {
        rescan(unwind)?;
    } else {
        let core = CORE.get();
        let sc = services().scanner();
        // SAFETY: The module's contract; each slot is emptied before its shell's destructor
        // reenters Rust to free the registry.
        unsafe {
            let info = std::mem::replace(&mut (*core).scanner_info, std::ptr::null_mut());
            if !info.is_null() {
                (sc.scanner_delete)(info);
            }
            let library = std::mem::replace(&mut (*core).scanner_library, std::ptr::null_mut());
            if !library.is_null() {
                (sc.scanner_delete)(library);
            }
        }

        crate::game_config::reset_all();
    }
    Ok(())
}

/// [`uninitialize`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_uninitialize(unwind: *mut ScriptUnwind, keep_config: bool) {
    let _ = uninitialize(unwind, keep_config);
}

/// `Game::Pause`: suspends the Game Script and then pause the execution of the script.
pub(crate) fn pause() {
    let host = instance();
    if !host.is_null() {
        crate::script_instance::pause(services(), host);
    }
}

/// [`pause`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_pause() {
    pause();
}

/// `Game::Unpause`: resume execution of the Game Script.
pub(crate) fn unpause() {
    let host = instance();
    if !host.is_null() {
        crate::script_instance::unpause(host);
    }
}

/// [`unpause`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_unpause() {
    unpause();
}

/// `Game::IsPaused`: checks if the Game Script is paused.
pub(crate) fn is_paused() -> bool {
    let host = instance();
    if host.is_null() {
        false
    } else {
        crate::script_instance::is_paused(host)
    }
}

/// [`is_paused`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_is_paused() -> u8 {
    u8::from(is_paused())
}

/// `Game::NewEvent(event)`: queue a new event for a Game Script. The caller holds a
/// reference to `event`, as the original's `ScriptObjectRef counter` does.
pub(crate) fn new_native_event(event: *mut crate::script_host::ScriptEvent) {
    let s = crate::command_post::company();
    /* Clients should ignore events */
    if is_client(s) {
        return;
    }

    /* Check if Game instance is alive */
    if instance().is_null() {
        return;
    }

    /* Queue the event */
    let cur_company = CompanyBackup::with(CompanyID::OWNER_DEITY);
    crate::script_event::insert_event(instance(), event);
    cur_company.restore();
}

/// [`new_native_event`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_new_event(event: *mut crate::script_host::ScriptEvent) {
    new_native_event(event);
}

/// `Game::NewEvent(new ScriptEvent...(...))`: queue a new event for a Game Script.
pub(crate) fn new_event(event: &ScriptEvent) {
    let event = crate::script_event::create(&event.without_text());
    new_native_event(event);
    crate::script_event::release(event);
}

/// `Game::NewEvent(new ScriptEvent...(..., name))` for an event that carries a name: the
/// native factory copies the bytes during the call.
pub(crate) fn new_text_event(event: &ScriptTextEvent<'_>) {
    let event = crate::script_event::create_text(event);
    new_native_event(event);
    crate::script_event::release(event);
}

/// `Game::ResetConfig`.
#[expect(unsafe_code, reason = "the process-wide core")]
fn reset_config() {
    /* Check for both newgame as current game if we can reload the GameInfo inside
     *  the GameConfig. If not, remove the Game from the list. */
    let (reset, found) = crate::game_config::reset_settings(ScriptSettingSource::SSS_FORCE_GAME);
    if reset == ScriptConfigReset::LOST {
        if !instance().is_null() {
            reset_instance();
        }
    } else if reset == ScriptConfigReset::FOUND && !instance().is_null() {
        // SAFETY: The module's contract; a field-sized write.
        unsafe { (*CORE.get()).info = found };
    }
    crate::game_config::reset_settings(ScriptSettingSource::SSS_FORCE_NEWGAME);
}

/// `Game::Rescan`.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn rescan(unwind: *mut ScriptUnwind) -> Unwound {
    let sc = services().scanner();
    tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::Game));

    let core = CORE.get();
    // SAFETY: The module's contract; each slot is read before its leaf.
    completed((sc.rescan_dir)(unwind, unsafe { (*core).scanner_info }) != 0)?;
    // SAFETY: As above.
    completed((sc.rescan_dir)(unwind, unsafe { (*core).scanner_library }) != 0)?;
    reset_config();

    invalidate_window_data(
        WindowClass::WC_SCRIPT_LIST,
        WindowNumber::from_base(0),
        1,
        false,
    );
    set_window_classes_dirty(WindowClass::WC_SCRIPT_DEBUG);
    invalidate_window_classes_data(WindowClass::WC_SCRIPT_SETTINGS, 0, false);
    invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 0, false);
    Ok(())
}

/// [`rescan`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_rescan(unwind: *mut ScriptUnwind) {
    let _ = rescan(unwind);
}

/// `Game::Save`: save data from a Game Script to a savegame. The script's `Save` frame
/// writes through the codec, which it reenters; what it raises is in the codec's exception
/// slot, and the codec's native status is returned.
pub(crate) fn save(sl: &OpenTTDSaveLoadServices) -> Status {
    let l = services();
    let s = crate::command_post::company();
    let host = instance();
    if !host.is_null() && (!(s.finance.networking)() || (s.network_server)()) {
        let cur_company = CompanyBackup::with(CompanyID::OWNER_DEITY);
        completed((l.save)(sl.native_exception, shell(host))).map_err(|Raised| SL_STATUS_NATIVE)?;
        cur_company.restore();
        Ok(())
    } else {
        crate::script_instance::save_empty(sl)
    }
}

/// `Game::ResetInstance`: reset the current active instance; the instance is gone from the
/// core before its deletion reenters.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn reset_instance() {
    let core = CORE.get();
    // SAFETY: The module's contract; the field is emptied before the deletion.
    let host = unsafe { std::mem::replace(&mut (*core).instance, std::ptr::null_mut()) };
    if !host.is_null() {
        (services().instance_delete)(shell(host));
    }
    // SAFETY: As above.
    unsafe { (*core).info = std::ptr::null_mut() };
}

/// [`reset_instance`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_reset_instance() {
    reset_instance();
}

#[cfg(test)]
pub(crate) mod tests;
