/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of AI (`ai/ai_core.cpp`, `ai/ai.hpp`): the AI core.
//!
//! [`AiCore`] holds `AI`'s statics and, for each company, the running AI that the original
//! keeps in `Company::ai_instance` and `Company::ai_info`: the host of the native instance
//! and the info record. It is one process-wide static that native code reads in place
//! through `openttd_rust_ai_core`. A slot is filled only while its company is live:
//! [`start_new`] fills it for a valid company, and [`stop`] or the company's destruction
//! ([`openttd_rust_ai_release`]) empties it.
//!
//! Every entry runs under the game-state mutex. The VM frames (`script_instance.rs`) reenter
//! Rust, so the core is read and written through raw places that no borrow spans across a
//! leaf; a body re-reads a slot after a leaf where the original re-reads its member.

use crate::settings_type::settings_game;
use std::mem::MaybeUninit;

use crate::backup_type::CompanyBackup;
use crate::bitmath_func::gb;
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::fileio_func::tar::tar_scanner_do_scan;
use crate::fileio_func::{TarScannerMode, TarScannerModes};
use crate::framerate_type::{PerformanceElement, PerformanceMeasurer};
use crate::game_state::GameState;
use crate::saveload::{OpenTTDSaveLoadServices, SL_STATUS_NATIVE, Status};
use crate::script_event::ScriptTextEvent;
use crate::script_event_types::ScriptEvent;
use crate::script_host::Host;
use crate::script_info::{Info, ScriptInfoKind};
use crate::script_instance::{
    Raised, ScriptUnwind, Unwound, completed, info_shell, services, shell,
};
use crate::script_scanner::ScriptScanner;
use crate::services_assert::native_assert;
use crate::window_func::{
    invalidate_window_classes_data, invalidate_window_data, set_window_classes_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::shared_records! {
    fn abi_record;
    /// One company's running AI: the original's `Company::ai_instance` and `Company::ai_info`.
    #[derive(Debug)]
    "OpenTTDAICompany" ["script_core"] => pub struct AiCompany {
        /// The host of the AI's instance, or null.
        pub instance: *mut Host,
        /// The AI's info, or null.
        pub info: *mut Info,
    }
    /// `AI`'s statics, and each company's running AI by company index.
    #[derive(Debug)]
    "OpenTTDAICore" ["script_core"] => pub struct AiCore {
        /// Tick counter for the AI code.
        pub frame_counter: u32,
        /// `ScriptScanner` instance that is used to find AIs.
        pub scanner_info: *mut ScriptScanner => class,
        /// `ScriptScanner` instance that is used to find AI Libraries.
        pub scanner_library: *mut ScriptScanner => class,
        /// Each company's running AI.
        pub companies: [AiCompany; MAX_COMPANIES as usize] => "OpenTTDAICompany[MAX_COMPANIES]",
    }
}

impl AiCompany {
    /// An empty slot.
    const EMPTY: Self = Self {
        instance: std::ptr::null_mut(),
        info: std::ptr::null_mut(),
    };
}

/// The AI core; the module's contract.
static CORE: GameState<AiCore> = GameState::new(AiCore {
    frame_counter: 0,
    scanner_info: std::ptr::null_mut(),
    scanner_library: std::ptr::null_mut(),
    companies: [AiCompany::EMPTY; MAX_COMPANIES as usize],
});

/// The AI core, which native code reads in place.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_core() -> *mut AiCore {
    CORE.get()
}

/// The slot of `company`; the index is below `MAX_COMPANIES` for every company the
/// original names here.
#[expect(unsafe_code, reason = "a place projection of the process-wide core")]
fn slot(company: CompanyID) -> *mut AiCompany {
    // SAFETY: The module's contract; the projection forms no reference.
    unsafe { &raw mut (*CORE.get()).companies }
        .cast::<AiCompany>()
        .wrapping_add(usize::from(company.base()))
}

/// The host of `company`'s running AI, or null.
#[expect(unsafe_code, reason = "reads the process-wide core")]
pub(crate) fn instance(company: CompanyID) -> *mut Host {
    // SAFETY: The module's contract; one field-sized read.
    unsafe { (*slot(company)).instance }
}

/// `AI::GetInfo`: the info of `company`'s running AI, or null.
#[expect(unsafe_code, reason = "reads the process-wide core")]
pub(crate) fn get_info(company: CompanyID) -> *mut Info {
    // SAFETY: The module's contract; one field-sized read.
    unsafe { (*slot(company)).info }
}

/// `Company::Get(company)`'s assertion: `index < first_unused`.
fn assert_company_get(company: CompanyID) {
    native_assert!(
        usize::from(company.base())
            < crate::company_base::get_pool_size(crate::command_post::company())
    );
}

/// `_networking && !_network_server`: the game is a network client.
pub(crate) fn is_client(s: &crate::company::Services) -> bool {
    (s.finance.networking)() && !(s.network_server)()
}

/// `AI::CanStartNew`: is it possible to start a new AI company?
pub(crate) fn can_start_new(s: &crate::company::Services) -> bool {
    /* Only allow new AIs on the server and only when that is allowed in multiplayer */
    !(s.finance.networking)()
        || ((s.network_server)() && settings_game().ai.ai_in_multiplayer.get())
}

/// `AI::CanStartNew` for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_can_start_new() -> u8 {
    u8::from(can_start_new(crate::command_post::company()))
}

/// `AI::StartNew`: start a new AI company at the slot of `company`.
#[expect(
    unsafe_code,
    reason = "the process-wide core and the running configuration"
)]
pub(crate) fn start_new(unwind: *mut ScriptUnwind, company: CompanyID) -> Unwound {
    let l = services();
    let s = crate::command_post::company();
    native_assert!(crate::company_base::is_valid_id(s.shared, company));

    /* Clients shouldn't start AIs */
    if is_client(s) {
        return Ok(());
    }

    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);

    let config = crate::ai_config::start(company);

    // SAFETY: The running configuration is live until `stop` releases it; each access is a
    // field-sized read or a call that ends before the next leaf.
    let mut info = unsafe { (*config).info };
    if info.is_null() {
        let registry = crate::script_scanner::registry(ScriptInfoKind::AI_INFO);
        // SAFETY: `AI::scanner_info`'s live registry; the borrow ends with the pick.
        info = crate::ai_scanner::select_random_ai(unsafe { &*registry });
        native_assert!(!info.is_null());
        /* Load default data and store the name in the settings */
        // SAFETY: As above; `info` is a live record of the scanner.
        unsafe { (*config).change(Some((*info).name.to_vec()), -1, false) };
    }
    // SAFETY: As above.
    unsafe { (*config).anchor_unchangeable_settings() };

    // SAFETY: The module's contract; a field-sized write.
    unsafe { (*slot(company)).info = info };
    native_assert!(instance(company).is_null());
    let host = (l.ai_new)(unwind);
    if host.is_null() {
        return Err(Raised);
    }
    // SAFETY: The module's contract.
    unsafe { (*slot(company)).instance = host };
    completed((l.ai_initialize)(unwind, shell(host), info_shell(info)))?;
    // SAFETY: As above.
    let data = unsafe { (*config).to_load_data };
    /* The original reads `Company::Get(company)->ai_instance` again after `Initialize`. */
    completed((l.load_on_stack)(unwind, shell(instance(company)), data))?;
    // SAFETY: As above.
    unsafe { (*config).clear_load_data() };

    cur_company.restore();

    invalidate_window_classes_data(WindowClass::WC_SCRIPT_DEBUG, -1, false);
    Ok(())
}

/// [`start_new`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_start_new(unwind: *mut ScriptUnwind, company: CompanyID) {
    let _ = start_new(unwind, company);
}

/// `AI::GameLoop`: called every game-tick to let AIs do something.
#[expect(unsafe_code, reason = "the process-wide core and the framerate guard")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`(CompanyID)GB(AI::frame_counter, 8, 4)` is four bits"
)]
pub(crate) fn game_loop(unwind: *mut ScriptUnwind) -> Unwound {
    let l = services();
    let s = crate::command_post::company();
    let settings = settings_game();
    /* If we are in networking, only servers run this function, and that only if it is allowed */
    if (s.finance.networking)() && (!(s.network_server)() || !settings.ai.ai_in_multiplayer.get()) {
        return Ok(());
    }

    /* The speed with which AIs go, is limited by the 'competitor_speed' */
    let core = CORE.get();
    // SAFETY: The module's contract; field-sized reads and writes.
    let frame_counter = unsafe {
        (*core).frame_counter = (*core).frame_counter.wrapping_add(1);
        (*core).frame_counter
    };
    let competitor_speed = settings.difficulty.competitor_speed.get();
    native_assert!(competitor_speed <= 4);
    if (frame_counter & ((1_u32 << (4 - competitor_speed)) - 1)) != 0 {
        return Ok(());
    }

    let cur_company = CompanyBackup::new();
    let mut result = Ok(());
    crate::company_identity::companies(s.identity, |c| {
        let index = c.index();
        if c.is_ai() {
            let mut storage = MaybeUninit::uninit();
            // SAFETY: The game loop's thread, under the game-state mutex, which also drops
            // the guard at the end of this iteration or on a raise.
            let _framerate =
                unsafe { PerformanceMeasurer::new(&mut storage, PerformanceElement::ai(index)) };
            cur_company.change(index);
            result = completed((l.game_loop)(unwind, shell(instance(index))));
            if result.is_err() {
                return false;
            }
            /* Occasionally collect garbage; every 255 ticks do one company.
             * Effectively collecting garbage once every two months per AI. */
            // SAFETY: The module's contract; one field-sized read.
            let frame_counter = unsafe { (*core).frame_counter };
            let collected = CompanyID::from_base(gb(frame_counter, 8, 4) as u8);
            // `(AI::frame_counter & 255) == 0`.
            if frame_counter.trailing_zeros() >= 8 && collected == index {
                result = crate::script_instance::collect_garbage(l, unwind, instance(index));
                if result.is_err() {
                    return false;
                }
            }
        } else {
            // SAFETY: As above.
            unsafe { PerformanceMeasurer::set_inactive(PerformanceElement::ai(index)) };
        }
        true
    });
    result?;
    cur_company.restore();
    Ok(())
}

/// `AI::Stop`: stop a company to be controlled by an AI.
#[expect(unsafe_code, reason = "the framerate call's contract")]
pub(crate) fn stop(company: CompanyID) {
    let l = services();
    let s = crate::command_post::company();
    if is_client(s) {
        return;
    }
    // SAFETY: Under the game-state mutex, on the thread that runs the original's statement.
    unsafe { PerformanceMeasurer::set_inactive(PerformanceElement::ai(company)) };

    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);

    release_instance(l, company);
    set_info(company, std::ptr::null_mut());
    crate::ai_config::release(company);

    cur_company.restore();

    invalidate_window_classes_data(WindowClass::WC_SCRIPT_DEBUG, -1, false);
}

/// Store `info` in the slot of `company`.
#[expect(unsafe_code, reason = "writes the process-wide core")]
fn set_info(company: CompanyID, info: *mut Info) {
    // SAFETY: The module's contract; one field-sized write.
    unsafe { (*slot(company)).info = info };
}

/// `c->ai_instance.reset()`: empty the slot of `company`, then delete its instance.
#[expect(unsafe_code, reason = "writes the process-wide core")]
fn release_instance(l: &crate::script_instance::Services, company: CompanyID) {
    // SAFETY: The module's contract; the slot is emptied before the deletion reenters.
    let host = unsafe { std::mem::replace(&mut (*slot(company)).instance, std::ptr::null_mut()) };
    if !host.is_null() {
        (l.instance_delete)(shell(host));
    }
}

/// `AI::Pause`: suspend the AI and then pause execution of the script.
pub(crate) fn pause(company: CompanyID) {
    let l = services();
    /* The reason why dedicated servers are forbidden to execute this
     * command is not because it is unsafe, but because there is no way
     * for the server owner to unpause the script again. */
    if (crate::command_post::world().dedicated)() {
        return;
    }

    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);
    crate::script_instance::pause(l, instance(company));

    cur_company.restore();
}

/// [`pause`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_pause(company: CompanyID) {
    pause(company);
}

/// `AI::Unpause`: resume execution of the AI.
pub(crate) fn unpause(company: CompanyID) {
    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);
    crate::script_instance::unpause(instance(company));

    cur_company.restore();
}

/// [`unpause`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_unpause(company: CompanyID) {
    unpause(company);
}

/// `AI::IsPaused`: checks if the AI is paused.
pub(crate) fn is_paused(company: CompanyID) -> bool {
    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);
    let paused = crate::script_instance::is_paused(instance(company));

    cur_company.restore();

    paused
}

/// [`is_paused`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_is_paused(company: CompanyID) -> u8 {
    u8::from(is_paused(company))
}

/// `AI::KillAll`: kill any and all AIs we manage.
pub(crate) fn kill_all() {
    let s = crate::command_post::company();
    /* It might happen there are no companies .. than we have nothing to loop */
    if crate::company_base::get_pool_size(s) == 0 {
        return;
    }

    crate::company_identity::companies(s.identity, |c| {
        if c.is_ai() {
            stop(c.index());
        }
        true
    });
}

/// `AI::Initialize`: initialize the AI system.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn initialize(unwind: *mut ScriptUnwind) -> Unwound {
    let core = CORE.get();
    // SAFETY: The module's contract; field-sized reads and writes, each before its leaf.
    if unsafe { !(*core).scanner_info.is_null() } {
        uninitialize(unwind, true)?;
    }

    // SAFETY: As above.
    unsafe { (*core).frame_counter = 0 };
    // SAFETY: As above.
    if unsafe { (*core).scanner_info.is_null() } {
        let sc = services().scanner();
        tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::AI));
        // SAFETY: As above; the leaf stores the new shell in the slot before it scans.
        let scanner_info = unsafe { &raw mut (*core).scanner_info };
        completed((sc.ai_scanner_info_new)(unwind, scanner_info) != 0)?;
        // SAFETY: As above.
        let scanner_library = unsafe { &raw mut (*core).scanner_library };
        completed((sc.ai_scanner_library_new)(unwind, scanner_library) != 0)?;
    }
    Ok(())
}

/// [`initialize`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_initialize(unwind: *mut ScriptUnwind) {
    let _ = initialize(unwind);
}

/// `AI::Uninitialize`: uninitialize the AI system; `keep_config` keeps the configurations.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn uninitialize(unwind: *mut ScriptUnwind, keep_config: bool) -> Unwound {
    kill_all();

    if keep_config {
        /* Run a rescan, which indexes all AIInfos again, and check if we can
         *  still load all the AIS, while keeping the configs in place */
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

        crate::ai_config::reset_all();
    }
    Ok(())
}

/// [`uninitialize`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_uninitialize(unwind: *mut ScriptUnwind, keep_config: bool) {
    let _ = uninitialize(unwind, keep_config);
}

/// `AI::ResetConfig`: reset all `AIConfig`s, and make them reload their `AIInfo`.
#[expect(unsafe_code, reason = "the running configuration")]
pub(crate) fn reset_config(unwind: *mut ScriptUnwind) -> Unwound {
    let s = crate::command_post::company();
    /* Check for both newgame as current game if we can reload the AIInfo inside
     *  the AIConfig. If not, remove the AI from the list (which will assign
     *  a random new AI on reload). */
    let mut c = CompanyID::Begin;
    while c < MAX_COMPANIES {
        crate::ai_config::reset_settings(c);

        let config = if crate::company_base::is_valid_ai_id(s, c) {
            crate::ai_config::running(c)
        } else {
            std::ptr::null_mut()
        };
        if !config.is_null() {
            // SAFETY: A live running configuration; the call ends before the next leaf.
            if unsafe { (*config).reset_info(true) } {
                /* Update the reference in the Company struct. */
                // SAFETY: As above.
                set_info(c, unsafe { (*config).info });
            } else {
                /* The code belonging to an already running AI was deleted. We can only do
                 * one thing here to keep everything sane and that is kill the AI. After
                 * killing the offending AI we start a random other one in it's place, just
                 * like what would happen if the AI was missing during loading. */
                stop(c);
                start_new(unwind, c)?;
            }
        }
        c.increment();
    }
    Ok(())
}

/// `AI::Rescan`: rescans all searchpaths for available AIs. If a used AI is no longer
/// found it is removed from the config.
#[expect(unsafe_code, reason = "the process-wide core")]
pub(crate) fn rescan(unwind: *mut ScriptUnwind) -> Unwound {
    let sc = services().scanner();
    tar_scanner_do_scan(TarScannerModes::from_element(TarScannerMode::AI));

    let core = CORE.get();
    // SAFETY: The module's contract; each slot is read before its leaf.
    completed((sc.rescan_dir)(unwind, unsafe { (*core).scanner_info }) != 0)?;
    // SAFETY: As above.
    completed((sc.rescan_dir)(unwind, unsafe { (*core).scanner_library }) != 0)?;
    reset_config(unwind)?;

    invalidate_window_data(
        WindowClass::WC_SCRIPT_LIST,
        WindowNumber::from_base(0),
        1,
        false,
    );
    set_window_classes_dirty(WindowClass::WC_SCRIPT_DEBUG);
    invalidate_window_classes_data(WindowClass::WC_SCRIPT_SETTINGS, 0, false);
    Ok(())
}

/// [`rescan`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_rescan(unwind: *mut ScriptUnwind) {
    let _ = rescan(unwind);
}

/// `AI::NewEvent(company, event)`: queue a new event for an AI. The caller holds a
/// reference to `event`, as the original's `ScriptObjectRef counter` does.
pub(crate) fn new_native_event(company: CompanyID, event: *mut crate::script_host::ScriptEvent) {
    let s = crate::command_post::company();
    /* Clients should ignore events */
    if is_client(s) {
        return;
    }

    /* Only AIs can have an event-queue */
    if !crate::company_base::is_valid_ai_id(s, company) {
        return;
    }

    /* Queue the event */
    let cur_company = CompanyBackup::with(company);
    assert_company_get(company);
    crate::script_event::insert_event(instance(company), event);
    cur_company.restore();
}

/// [`new_native_event`] for its native callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_new_event(
    company: CompanyID,
    event: *mut crate::script_host::ScriptEvent,
) {
    new_native_event(company, event);
}

/// `AI::BroadcastNewEvent(event, skip_company)` of the native `event`: broadcast a new event
/// to all active AIs.
fn broadcast_native_event(event: *mut crate::script_host::ScriptEvent, skip_company: CompanyID) {
    let s = crate::command_post::company();
    /* Clients should ignore events */
    if is_client(s) {
        return;
    }

    /* Try to send the event to all AIs */
    let mut c = CompanyID::Begin;
    while c < MAX_COMPANIES {
        if c != skip_company {
            new_native_event(c, event);
        }
        c.increment();
    }
}

/// `AI::NewEvent(company, new ScriptEvent...(...))`: queue a new event for an AI.
pub(crate) fn new_event(company: CompanyID, event: &ScriptEvent) {
    let event = crate::script_event::create(&event.without_text());
    new_native_event(company, event);
    crate::script_event::release(event);
}

/// `AI::BroadcastNewEvent(new ScriptEvent...(...), skip_company)`: broadcast a new event to
/// all active AIs; pass `CompanyID::Invalid` for the original's default `skip_company`.
pub(crate) fn broadcast_new_event(event: &ScriptEvent, skip_company: CompanyID) {
    let event = crate::script_event::create(&event.without_text());
    broadcast_native_event(event, skip_company);
    crate::script_event::release(event);
}

/// `AI::BroadcastNewEvent(new ScriptEvent...(..., name), skip_company)` for an event that
/// carries a name: the native factory copies the bytes during the call.
pub(crate) fn broadcast_new_text_event(event: &ScriptTextEvent<'_>, skip_company: CompanyID) {
    let event = crate::script_event::create_text(event);
    broadcast_native_event(event, skip_company);
    crate::script_event::release(event);
}

/// `AI::Save`: save data from an AI to a savegame. The script's `Save` frame writes through
/// the codec, which it reenters; what it raises is in the codec's exception slot, and the
/// codec's native status is returned.
pub(crate) fn save(sl: &OpenTTDSaveLoadServices, company: CompanyID) -> Status {
    let l = services();
    let s = crate::command_post::company();
    if !(s.finance.networking)() || (s.network_server)() {
        native_assert!(crate::company_base::is_valid_id(s, company));

        /* When doing emergency saving, an AI can be not fully initialised. */
        let host = instance(company);
        if !host.is_null() {
            let cur_company = CompanyBackup::with(company);
            completed((l.save)(sl.native_exception, shell(host)))
                .map_err(|Raised| SL_STATUS_NATIVE)?;
            cur_company.restore();
            return Ok(());
        }
    }

    crate::script_instance::save_empty(sl)
}

/// The script members of `Company::~Company`, in the order they were destroyed: the
/// configuration, the info, then the instance. The company's destructor had no backup.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_release(company: CompanyID) {
    crate::ai_config::release(company);
    set_info(company, std::ptr::null_mut());
    release_instance(services(), company);
}

/// `c->ai_instance.reset()` of the script list's change of a company's AI in the editor: the
/// instance only.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_instance_release(company: CompanyID) {
    release_instance(services(), company);
}

#[cfg(test)]
pub(crate) mod tests;
