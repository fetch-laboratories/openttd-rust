/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The game session of `openttd.cpp`: the globals `_game_mode`, `_switch_mode` and
//! `_pause_mode` that `openttd.h` declares, the switching between game modes, the game loop
//! and the state loop, and `CmdPause` of `misc_cmd.cpp`.
//!
//! Every entry runs under the game-state mutex on the game thread, or on the main thread at
//! startup; `request_newgrf_scan` also runs on the draw thread, where GUI code calls it while
//! the video driver holds that mutex. `load_intro_game`, `safe_load`, `switch_to_mode`,
//! `state_game_loop` and `game_loop`, and `genworld::generate_world`, need their caller's live
//! native frame; `cmd_pause`, `make_newgame_settings_live` and `request_newgrf_scan` need none.
//! The tables, and the addresses in them, live for the process. Each field-sized load or store
//! through an address ends before the next call that can yield the mutex or reenter, and no
//! borrow of Rust state spans a frame service, a network call, a load or a generation.
//!
//! A map save can unwind out of a network call, so where the original runs one in the middle
//! of a body, the body here is split at the statement `network_action.rs` resumes it at.
use crate::backup_type::CompanyBackup;
use crate::base_media_base::Set;
use crate::base_media_sounds::SoundsSet;
use crate::command::PostedCommand;
use crate::command_type::DoCommandFlags;
use crate::company_type::{CompanyCtrlAction, CompanyID, CompanyRemoveReason, MAX_COMPANIES};
use crate::debug::debug;
use crate::endian_buffer::command_args;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::{AbstractFileType, DetailedFileType, SaveLoadOperation};
use crate::framerate_type::{
    PerformanceAccumulator, PerformanceElement, PerformanceMeasurer, PerformanceMeasurerStorage,
};
use crate::game_state::GameState;
use crate::genworld::{GWDoneProc, GenWorldMode};
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::gfx_type::Colours;
use crate::network_action::{Actions, Resume};
use crate::network_command::CommandCallback;
use crate::openttd::{DisplayOptions, GameMode, PauseMode, PauseModes, SwitchMode};
use crate::raw_field::{read_field, write_field};
use crate::saveload::SaveOrLoadResult;
use crate::services::ByteSpan;
use crate::services::Cost;
use crate::services_assert::native_assert;
use crate::settings_type::{
    ParticipateSurvey, old_vds, publish_newgame_settings, settings_client, settings_game,
    settings_newgame,
};
use crate::strings::check_for_missing_glyphs;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_NEWGRF_UNPAUSE_WARNING, STR_NEWGRF_UNPAUSE_WARNING_TITLE, STR_WARNING_FALLBACK_SOUNDSET,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

/// The native exception and resource frame of one session entry. It lives on its native
/// caller's stack; Rust only passes its address back to the services.
#[repr(C)]
pub struct OpenTTDSessionFrame {
    _private: [u8; 0],
}
/// The module's name for it.
pub type Frame = OpenTTDSessionFrame;
/// Uninterpreted native stack capacity for the state loop's nested frame; C++ checks that the
/// frame fits its size and alignment.
#[repr(C, align(16))]
pub struct FrameStorage {
    /// The frame's bytes, which only C++ interprets.
    pub storage: [MaybeUninit<u8>; 4096],
}
/// Native world-generation frame capacity, including inline heightmap codec scratch.
#[repr(C, align(16))]
pub struct WorldFrameStorage {
    /// The frame's bytes, which only C++ interprets.
    pub storage: [MaybeUninit<u8>; 8192],
}
/// The native arguments of one `SafeLoad` (`OpenTTDSessionLoad`): file name, operation, file
/// type, directory and load filter.
#[repr(C)]
pub struct Load {
    _opaque: [u8; 0],
}
/// The native `NewGRFScanCallback` a scan request passes on to the scan.
#[repr(C)]
pub struct ScanCallback {
    _opaque: [u8; 0],
}

/// The parameters of `SafeLoad` its assertions read: `fop`, `dft` and whether `lf` is set.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LoadArguments {
    /// `fop`: the operation of loading.
    pub fop: SaveLoadOperation,
    /// `dft`: the detailed file type.
    pub dft: DetailedFileType,
    /// `lf != nullptr`: a load filter is used in place of the file name.
    pub filter: bool,
}

/// The session's native tables, addresses, leaves and frame services
/// (`OpenTTDSessionServices`).
#[repr(C)]
pub struct Services {
    /// The clocks' table.
    pub clock: *const crate::timer_game_common::ClockServices,
    /// The companies' table.
    pub company: *const crate::company::Services,
    /// The engine loader's table, for `EngineOverrideManager::ResetToCurrentNewGRFConfig`.
    pub engines: *const crate::engine_loading::Services,
    /// The station links of `OnTick_Station`.
    pub links: *const crate::station_service::Links,
    /// The network game loop's table.
    pub network: *const crate::network_frame::Services,
    /// The link graph schedule's table.
    pub schedule: *const crate::linkgraph_schedule::Services,
    /// The shared table.
    pub shared: *const crate::services::Services,
    /// The stations' table of `OnTick_Station`.
    pub station: *const crate::station_service::World,
    /// The towns' table of `OnTick_Town`.
    pub town: *const crate::town::Leaves,
    /// The trees' table of `OnTick_Trees`.
    pub trees: *const crate::trees::TreeServices,
    /// The vehicle visits of `OnTick_Station`.
    pub visits: *const crate::vehicle::visits::Services,
    /// The world generation's table.
    pub world: extern "C" fn() -> *const crate::genworld::WorldServices,

    /// `&_file_to_saveload.ftype.abstract`.
    pub file_to_saveload_abstract: *const AbstractFileType,
    /// `&_is_network_server`.
    pub is_network_server: *mut bool,

    /// `ShowNetworkAskSurvey()`.
    pub ask_survey: extern "C" fn(),
    /// `ChangeAutosaveFrequency(reset)`.
    pub autosave_frequency: extern "C" fn(bool),
    /// `FixTitleGameZoom()`.
    pub fix_title_zoom: extern "C" fn(),
    /// `GenerateSavegameId()`.
    pub generate_id: extern "C" fn(),
    /// `GetSaveLoadErrorMessage()`, its encoded bytes sunk into the target.
    pub get_save_load_error_message: extern "C" fn(crate::news_func::Sink, *mut c_void),
    /// `GetSaveLoadErrorType()`, its encoded bytes sunk into the target.
    pub get_save_load_error_type: extern "C" fn(crate::news_func::Sink, *mut c_void),
    /// `VideoDriver::GetInstance()->HasGUI()`.
    pub has_gui: extern "C" fn() -> bool,
    /// `_survey.Transmit(NetworkSurveyHandler::Reason::LEAVE)`.
    pub leave_survey: extern "C" fn(),
    /// The arguments of a `SafeLoad`: those of the native argument object, or of
    /// `_file_to_saveload` for null.
    pub load_arguments: extern "C" fn(*mut Load) -> LoadArguments,
    /// `MusicLoop()`.
    pub music: extern "C" fn(),
    /// `_network_available`.
    pub network_available: extern "C" fn() -> bool,
    /// `NetworkBackgroundLoop()`.
    pub network_background: extern "C" fn(),
    /// `NewsLoop()`.
    pub news: extern "C" fn(),
    /// `NetworkHandlePauseChange(prev_mode, changed_mode)`.
    pub pause_change: extern "C" fn(u8, PauseMode),
    /// `ShowQuery(caption, message, nullptr, AskUnsafeUnpauseCallback)`.
    pub pause_query: extern "C" fn(ByteSpan, ByteSpan),
    /// `ProcessAsyncSaveFinish()`.
    pub process_async_save: extern "C" fn(),
    /// `InitializeRailGUI()`.
    pub rail_gui: extern "C" fn(),
    /// `ReinitGuiAfterToggleElrail(disable)`.
    pub reinit_gui_after_toggle_elrail: extern "C" fn(bool),
    /// `_file_to_saveload.SetMode(FIOS_TYPE_INVALID, SLO_INVALID)`.
    pub reset_file_mode: extern "C" fn(),
    /// `_game_session_stats.start_time = std::chrono::steady_clock::now()`.
    pub reset_session_stats: extern "C" fn(),
    /// `InitializeRoadGUI()`.
    pub road_gui: extern "C" fn(),
    /// Whether the build runs scripts: false under `DEBUG_DUMP_COMMANDS`.
    pub scripts_enabled: extern "C" fn() -> bool,
    /// `SoundDriver::GetInstance()->MainLoop()`.
    pub sound: extern "C" fn(),
    /// `SoundDriver::GetInstance()->HasOutput()`.
    pub sound_has_output: extern "C" fn() -> bool,
    /// `RustVehicleSchedulerTables()`: the tables of `RunVehicleCalendarDayProc`.
    pub vehicle_calendar_tables: extern "C" fn() -> crate::vehicle::scheduler::Tables,
    /// `CallWindowGameTickEvent()`.
    pub window_tick: extern "C" fn(),

    /// The frame's exception slot, which the clocks' callbacks fill.
    pub console_exception:
        extern "C" fn(*mut Frame) -> *mut crate::timer_game_common::ConsoleException,
    /// The desync savegame's `SaveOrLoad` in the frame.
    pub desync_save: extern "C" fn(*mut Frame) -> bool,
    /// Whether the frame holds an exception.
    pub failed: extern "C" fn(*mut Frame) -> bool,
    /// `MakeHeightmapScreenshot(_file_to_saveload.name)` in the frame.
    pub heightmap_screenshot: extern "C" fn(*mut Frame) -> bool,
    /// `SaveOrLoad("opntitle.dat", SLO_LOAD, DFT_GAME_FILE, BASESET_DIR)` in the frame.
    pub intro_load: extern "C" fn(*mut Frame) -> SaveOrLoadResult,
    /// `SafeLoad`'s `SaveOrLoad` or `LoadWithFilter` in the frame.
    pub load: extern "C" fn(*mut Frame, *mut Load) -> SaveOrLoadResult,
    /// The frame's network continuation storage.
    pub network_actions: extern "C" fn(*mut Frame) -> *mut crate::network_action::Storage,
    /// `callback->OnNewGRFsScanned()` in the frame.
    pub newgrfs_scanned: extern "C" fn(*mut Frame, *mut ScanCallback) -> bool,
    /// The road command context of `OnTick_Town`, built in the frame.
    pub road_begin: extern "C" fn(*mut Frame) -> *const crate::road_cmd::CommandContext,
    /// Release the frame's road command context.
    pub road_end: extern "C" fn(*mut Frame),
    /// `SaveOrLoad(_file_to_saveload.name, SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY)` in the frame.
    pub save: extern "C" fn(*mut Frame) -> SaveOrLoadResult,
    /// The frame's exception slot, for the script cores' frames.
    pub script_unwind: extern "C" fn(*mut Frame) -> *mut crate::script_instance::ScriptUnwind,
    /// Construct the state loop's nested frame in the storage.
    pub state_frame_begin: extern "C" fn(*mut FrameStorage) -> *mut Frame,
    /// Move the nested frame's exception to its parent and destroy it.
    pub state_frame_end: extern "C" fn(*mut Frame, *mut Frame) -> bool,
    /// Release the frame's vehicle tick costs.
    pub vehicle_end: extern "C" fn(*mut Frame),
    /// The tables of `CallVehicleTicks`, over costs built in the frame.
    pub vehicle_tick_begin: extern "C" fn(*mut Frame) -> crate::vehicle::scheduler::Tables,
    /// Construct the world generation frame in the storage.
    pub world_frame_begin: extern "C" fn(*mut WorldFrameStorage) -> *mut crate::genworld::Frame,
    /// Move the world generation frame's exception to the session frame and destroy it.
    pub world_frame_end: extern "C" fn(*mut Frame, *mut crate::genworld::Frame, u8) -> bool,
    /// Construct the world setup frame in the session frame.
    pub world_setup_begin: extern "C" fn(*mut Frame) -> *mut crate::genworld::SetupFrame,
    /// Move the world setup frame's cancellation to the session frame and destroy it.
    pub world_setup_end: extern "C" fn(*mut Frame) -> bool,
}
impl Services {
    /// The companies' table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn company(&self) -> &crate::company::Services {
        // SAFETY: The module's contract: C++ binds the process-lifetime table.
        unsafe { &*self.company }
    }
    /// The shared table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: As `company`.
        unsafe { &*self.shared }
    }
    /// The network game loop's table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn network(&self) -> &crate::network_frame::Services {
        // SAFETY: As `company`.
        unsafe { &*self.network }
    }
    /// The link graph schedule's table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn schedule(&self) -> &crate::linkgraph_schedule::Services {
        // SAFETY: As `company`.
        unsafe { &*self.schedule }
    }
    /// The clocks' table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn clock(&self) -> &crate::timer_game_common::ClockServices {
        // SAFETY: As `company`.
        unsafe { &*self.clock }
    }
    /// The engine loader's table.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn engines(&self) -> &crate::engine_loading::Services {
        // SAFETY: As `company`.
        unsafe { &*self.engines }
    }
    /// `_file_to_saveload.ftype.abstract`; one field-sized load.
    #[expect(unsafe_code, reason = "a load through the address C++ binds")]
    pub(crate) fn file_to_saveload_abstract(&self) -> AbstractFileType {
        // SAFETY: The module's contract: the process-lifetime global, serialized.
        unsafe { self.file_to_saveload_abstract.read() }
    }
    /// `_is_network_server`; one field-sized load.
    #[expect(unsafe_code, reason = "a load through the address C++ binds")]
    fn is_network_server(&self) -> bool {
        // SAFETY: As `file_to_saveload_abstract`.
        unsafe { self.is_network_server.read() }
    }
    /// `_is_network_server = value`; one field-sized store.
    #[expect(unsafe_code, reason = "a store through the address C++ binds")]
    fn set_is_network_server(&self, value: bool) {
        // SAFETY: As `file_to_saveload_abstract`.
        unsafe { self.is_network_server.write(value) }
    }
}

/// The three globals of `openttd.h`, which C++ aliases in place (`OpenTTDSessionState`).
#[expect(
    clippy::struct_field_names,
    reason = "`_game_mode`, `_switch_mode` and `_pause_mode` (openttd.h)"
)]
#[repr(C)]
pub struct State {
    /// `_game_mode`.
    pub game_mode: GameMode,
    /// `_switch_mode`: the next mainloop command.
    pub switch_mode: SwitchMode,
    /// `_pause_mode`: the current pause mode.
    pub pause_mode: PauseModes,
}
/// `_game_mode`, `_switch_mode` and `_pause_mode`.
static STATE: GameState<State> = GameState::new(State {
    game_mode: GameMode::GM_MENU,
    switch_mode: SwitchMode::SM_NONE,
    pause_mode: PauseModes::from_base(0),
});
/// `_request_newgrf_scan`.
static REQUEST_NEWGRF_SCAN: GameState<bool> = GameState::new(false);
/// `_request_newgrf_scan_callback`.
static REQUEST_NEWGRF_SCAN_CALLBACK: GameState<*mut ScanCallback> =
    GameState::new(std::ptr::null_mut());
/// `asked_once` of `SwitchToMode`'s `SM_MENU`.
static ASKED_ONCE: GameState<bool> = GameState::new(false);
/// `last_time` of `GameLoop`: when the real-time clock last elapsed, from its first step on.
static LAST_TIME: GameState<Option<Instant>> = GameState::new(None);
/// The members of `GameSessionStats` that Rust stores.
struct GameSessionStats {
    /// Unique ID of the savegame.
    savegame_id: Vec<u8>,
}
/// `_game_session_stats`: statistics about the current session.
static GAME_SESSION_STATS: GameState<GameSessionStats> = GameState::new(GameSessionStats {
    savegame_id: Vec::new(),
});

/// `_game_session_stats.savegame_size`: the size of the last saved savegame in bytes. The thread
/// `ottd:savegame` writes it too.
static SAVEGAME_SIZE: AtomicUsize = AtomicUsize::new(0);
/// Whether [`SAVEGAME_SIZE`] has a value: every `usize` can be one.
static HAS_SAVEGAME_SIZE: AtomicBool = AtomicBool::new(false);

/// `_game_session_stats.savegame_size = size`.
pub(crate) fn set_savegame_size(size: usize) {
    SAVEGAME_SIZE.store(size, Ordering::Relaxed);
    HAS_SAVEGAME_SIZE.store(true, Ordering::Release);
}

/// `_game_session_stats.savegame_size`, or `None` if not saved yet.
pub(crate) fn savegame_size() -> Option<usize> {
    HAS_SAVEGAME_SIZE
        .load(Ordering::Acquire)
        .then(|| SAVEGAME_SIZE.load(Ordering::Relaxed))
}

/// `_game_session_stats.savegame_size`, written to `size`: 0 if not saved yet, which writes
/// nothing.
///
/// # Safety
/// `size` is writable.
#[expect(unsafe_code, reason = "the caller's output")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_savegame_size(size: *mut usize) -> u8 {
    let Some(value) = savegame_size() else {
        return 0;
    };
    // SAFETY: This function's contract.
    unsafe { *size = value };
    1
}

/// Start the statistics of a session: `_game_session_stats.start_time =
/// std::chrono::steady_clock::now()` and `_game_session_stats.savegame_size = std::nullopt`.
pub(crate) fn reset_session_stats(s: &Services) {
    (s.reset_session_stats)();
    HAS_SAVEGAME_SIZE.store(false, Ordering::Release);
}

/// The address of `_game_session_stats.savegame_id`, which the `DATE` table addresses.
pub(crate) fn savegame_id() -> *mut Vec<u8> {
    GAME_SESSION_STATS
        .get()
        .wrapping_byte_add(std::mem::offset_of!(GameSessionStats, savegame_id))
        .cast()
}

/// `_game_session_stats.savegame_id`: its bytes and their count, live until the ID is next
/// written.
///
/// # Safety
/// `length` is writable.
#[expect(
    unsafe_code,
    reason = "the serialized savegame ID and the caller's length output"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_savegame_id(length: *mut usize) -> *const u8 {
    // SAFETY: The module's contract serializes the static; the caller's output is writable.
    unsafe {
        let id = &*savegame_id();
        *length = id.len();
        id.as_ptr()
    }
}

/// `_game_session_stats.savegame_id = id`, the `length` bytes at `data`.
///
/// # Safety
/// `data` holds `length` readable bytes, or is null when `length` is 0.
#[expect(
    unsafe_code,
    reason = "the serialized savegame ID and the caller's bytes"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_savegame_id(data: *const u8, length: usize) {
    // SAFETY: The module's contract serializes the static; the caller's bytes are readable.
    unsafe {
        let id = &mut *savegame_id();
        id.clear();
        id.extend_from_slice(crate::game_state::ffi_slice(data, length));
    }
}

/// The storage C++ aliases as `_game_mode`, `_switch_mode` and `_pause_mode`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_storage() -> *mut State {
    STATE.get()
}
/// `_game_mode`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn game_mode() -> GameMode {
    read_field!(STATE.get(), game_mode)
}
/// `_game_mode = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_game_mode(value: GameMode) {
    write_field!(STATE.get(), game_mode, value);
}
/// `_switch_mode`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn switch_mode() -> SwitchMode {
    read_field!(STATE.get(), switch_mode)
}
/// `_switch_mode = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_switch_mode(value: SwitchMode) {
    write_field!(STATE.get(), switch_mode, value);
}
/// `_pause_mode`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn pause_mode() -> PauseModes {
    read_field!(STATE.get(), pause_mode)
}
/// The address of `_pause_mode`, for the savegame.
pub(crate) fn pause_mode_storage() -> *mut PauseModes {
    STATE
        .get()
        .wrapping_byte_add(std::mem::offset_of!(State, pause_mode))
        .cast()
}
/// `_pause_mode = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_pause_mode(value: PauseModes) {
    write_field!(STATE.get(), pause_mode, value);
}

/// `RequestNewGRFScan`: request a new `NewGRF` scan. This will be executed on the next
/// game-tick. This is mostly needed to ensure `NewGRF` scans (which are blocking) are done in
/// the game-thread, and not in the draw-thread (which most often triggers this request).
/// `callback` is an optional callback to call when `NewGRF` scan is completed. Returns true
/// when the `NewGRF` scan was actually requested, false when the scan was already running.
#[expect(unsafe_code, reason = "the two serialized globals")]
pub(crate) fn request_newgrf_scan(callback: *mut ScanCallback) -> bool {
    // SAFETY: The module's contract; each access is one load or store.
    unsafe {
        if *REQUEST_NEWGRF_SCAN.get() {
            return false;
        }

        *REQUEST_NEWGRF_SCAN.get() = true;
        *REQUEST_NEWGRF_SCAN_CALLBACK.get() = callback;
    }
    true
}
/// [`request_newgrf_scan`] for `RequestNewGRFScan`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_scan_abi(callback: *mut ScanCallback) -> u8 {
    u8::from(request_newgrf_scan(callback))
}

/// Arguments of `CmdPause`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdPause {
    /// The pause mode to change.
    pub(crate) mode: PauseMode,
    /// True pauses, false unpauses this mode.
    pub(crate) pause: bool,
}

command_args!(CMD_PAUSE: CmdPause { mode, pause });

impl PostedCommand for CmdPause {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_pause(
            (crate::command_post::services().session)(),
            flags,
            *self,
        ));
    }
}

/// `CmdPause`: pause/unpause the game (server-only). Set or unset a bit in the pause mode. If
/// pause mode is zero the game is unpaused. A bitset is used instead of a boolean
/// value/counter to have more control over the game when saving/loading, etc. Returns true
/// where the original returns `CommandCost()` and false where it returns `CMD_ERROR`.
pub(crate) fn cmd_pause(
    s: &Services,
    flags: crate::command_type::DoCommandFlags,
    args: CmdPause,
) -> bool {
    let CmdPause { mode, pause } = args;
    match mode {
        PauseMode::SaveLoad
        | PauseMode::Error
        | PauseMode::Normal
        | PauseMode::GameScript
        | PauseMode::LinkGraph => {}

        PauseMode::Join | PauseMode::ActiveClients => {
            if !(s.company().finance.networking)() {
                return false;
            }
        }

        _ => return false,
    }
    if flags.test(crate::command_type::DoCommandFlag::Execute) {
        if mode == PauseMode::Normal && pause_mode().test(PauseMode::Error) {
            let caption = get_encoded_string(STR_NEWGRF_UNPAUSE_WARNING_TITLE, &[]);
            let message = get_encoded_string(STR_NEWGRF_UNPAUSE_WARNING, &[]);
            (s.pause_query)(caption.span(), message.span());
        } else {
            let prev_mode = pause_mode();

            if pause {
                let mut modes = pause_mode();
                modes.set(mode);
                set_pause_mode(modes);
            } else {
                let mut modes = pause_mode();
                modes.reset(mode);
                set_pause_mode(modes);

                /* If the only remaining reason to be paused is that we saw a command during pause, unpause. */
                if pause_mode() == PauseModes::from_element(PauseMode::CommandDuringPause) {
                    set_pause_mode(PauseModes::default());
                }
            }

            (s.pause_change)(prev_mode.base(), mode);
        }

        crate::window_func::set_window_dirty(
            WindowClass::WC_STATUS_BAR,
            WindowNumber::from_base(0),
        );
        crate::window_func::set_window_dirty(
            WindowClass::WC_MAIN_TOOLBAR,
            WindowNumber::from_base(0),
        );
    }
    true
}

/// `Command<CMD_SET_COMPANY_COLOUR>::Post(LS_DEFAULT, primary, colour)`.
fn post_company_colour(primary: bool, colour: Colours) {
    crate::company_identity::CmdSetCompanyColour {
        scheme: crate::livery::LiveryScheme::LS_DEFAULT,
        primary,
        colour,
    }
    .post(StringID::from_base(0), CommandCallback::NONE);
}

/// `MakeNewgameSettingsLive`.
pub(crate) fn make_newgame_settings_live() {
    let mut c = CompanyID::Begin;
    while c < MAX_COMPANIES {
        crate::ai_config::reset_game(c);
        c.increment();
    }
    crate::game_config::reset_game();

    /* Copy newgame settings to active settings.
     * Also initialise old settings needed for savegame conversion. */
    publish_newgame_settings();
    crate::ai_config::publish_newgame();
    crate::game_config::publish_newgame();
    old_vds().set(settings_client().company.get().vehicle);
}
/// [`make_newgame_settings_live`] for `MakeNewgameSettingsLive`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_settings() {
    make_newgame_settings_live();
}

/// `Err` means the native frame holds an exception or a network continuation is queued: each
/// `?` is a point where the original would have unwound.
pub(crate) type Outcome<T = ()> = Result<T, ()>;
/// A frame service's success as an [`Outcome`].
pub(crate) fn complete(success: bool) -> Outcome {
    if success { Ok(()) } else { Err(()) }
}

/// The context of one session entry: the table and the native frame of its caller.
pub(crate) struct Session<'a> {
    /// The session's table.
    s: &'a Services,
    /// The caller's live native frame.
    frame: *mut Frame,
    /// The world generation table's identity, fetched once.
    world: std::cell::OnceCell<*const crate::genworld::WorldServices>,
}
impl<'a> Session<'a> {
    /// The session entry of `s` in the native `frame`.
    pub(crate) fn new(s: &'a Services, frame: *mut Frame) -> Self {
        Self {
            s,
            frame,
            world: std::cell::OnceCell::new(),
        }
    }
    /// The session's table.
    pub(crate) fn services(&self) -> &'a Services {
        self.s
    }
    /// The caller's native frame.
    pub(crate) fn frame(&self) -> *mut Frame {
        self.frame
    }
    /// The world generation table. Only the table's identity is cached; its operations observe
    /// live native state.
    #[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
    pub(crate) fn world(&self) -> &crate::genworld::WorldServices {
        // SAFETY: The module's contract: C++ binds the process-lifetime table.
        unsafe { &**self.world.get_or_init(|| (self.s.world)()) }
    }
    /// The warning of `SM_MENU` where no sound set is configured and the one in use is a fallback
    /// that can be heard, which then becomes the configured one.
    fn warn_about_fallback_sound_set(&self) {
        let s = self.s;
        if !crate::base_media_sounds::ini_set_empty() {
            return;
        }
        let Some(used_set) = SoundsSet::media().used_base_set() else {
            return;
        };
        if used_set.fallback && (s.sound_has_output)() {
            show_error_message(
                &get_encoded_string(STR_WARNING_FALLBACK_SOUNDSET, &[]),
                &EncodedString::default(),
                WarningLevel::WL_CRITICAL,
                0,
                0,
                &EncodedString::default(),
                CompanyID::Invalid,
            );
            crate::base_media_sounds::set_ini_set(&used_set.name);
        }
    }
    /// The frame's network continuations, bound to this entry.
    #[expect(unsafe_code, reason = "the frame's continuation storage")]
    fn actions(&self) -> Actions {
        // SAFETY: The frame is live for this entry, and its storage with it.
        let work = unsafe { Actions::from_storage((self.s.network_actions)(self.frame)) };
        work.bind(self.s.network(), self.s, self.frame);
        work
    }
    /// Whether the frame holds no exception.
    fn checked(&self) -> Outcome {
        complete(!(self.s.failed)(self.frame))
    }
    /// The road command context of `OnTick_Town`, built in the frame.
    pub(crate) fn road_begin(&self) -> *const crate::road_cmd::CommandContext {
        (self.s.road_begin)(self.frame)
    }
    /// Release the frame's road command context.
    pub(crate) fn road_end(&self) {
        (self.s.road_end)(self.frame);
    }
    /// A script core's entry with the frame's exception slot, which its VM frames fill.
    pub(crate) fn script(
        &self,
        entry: fn(*mut crate::script_instance::ScriptUnwind) -> crate::script_instance::Unwound,
    ) -> Outcome {
        entry((self.s.script_unwind)(self.frame)).map_err(|crate::script_instance::Raised| ())
    }
    /// `Command<CMD_COMPANY_CTRL>::Post(CCA_NEW_AI, CompanyID::Invalid(), CRR_NONE,
    /// INVALID_CLIENT_ID)` of `OnTick_Companies`, which can unwind.
    pub(crate) fn post_ai(&self) -> Outcome {
        crate::company::CmdCompanyCtrl {
            cca: CompanyCtrlAction::CCA_NEW_AI,
            company_id: CompanyID::Invalid,
            reason: CompanyRemoveReason::CRR_NONE,
            client_id: crate::network_type::ClientID::INVALID_CLIENT_ID,
        }
        .post_unwinding(
            crate::strings_type::StringID::from_base(0),
            crate::network_command::CommandCallback::NONE,
            (self.s.script_unwind)(self.frame),
        )
        .map(|_| ())
        .map_err(|crate::script_instance::Raised| ())
    }
    /// `GetSaveLoadErrorType()`: the error type of the last save or load.
    fn get_save_load_error_type(&self) -> EncodedString {
        let mut bytes = Vec::new();
        let (sink, target) = crate::strings_func::sink_into(&mut bytes);
        (self.s.get_save_load_error_type)(sink, target);
        EncodedString::from_encoded(bytes)
    }
    /// `GetSaveLoadErrorMessage()`: the description of the error.
    fn get_save_load_error_message(&self) -> EncodedString {
        let mut bytes = Vec::new();
        let (sink, target) = crate::strings_func::sink_into(&mut bytes);
        (self.s.get_save_load_error_message)(sink, target);
        EncodedString::from_encoded(bytes)
    }
    /// `ShowErrorMessage(GetSaveLoadErrorType(), GetSaveLoadErrorMessage(), wl)`.
    fn show_save_load_error(&self, wl: WarningLevel) {
        show_error_message(
            &self.get_save_load_error_type(),
            &self.get_save_load_error_message(),
            wl,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    /// `LoadIntroGame`: load the introduction game. `load_newgrfs` is whether to load the
    /// `NewGRF`s or not.
    #[expect(
        clippy::if_not_else,
        reason = "`if (SaveOrLoad(...) != SL_OK)` (openttd.cpp LoadIntroGame)"
    )]
    pub(crate) fn load_intro_game(&self, load_newgrfs: bool) -> Outcome {
        let s = self.s;
        set_game_mode(GameMode::GM_MENU);

        if load_newgrfs {
            crate::newgrf_config::reset_grf_config(false);
        }

        /* Setup main window */
        (self.world().reset_windows)();
        (self.world().setup_windows)();

        /* Load the default opening screen savegame */
        let result = (s.intro_load)(self.frame);
        self.checked()?;
        if result != SaveOrLoadResult::SL_OK {
            // if failed loading, make empty world.
            crate::genworld::generate_world(self, GenWorldMode::GWM_EMPTY, 64, 64, true)?;
            crate::company::set_local_company(s.company(), CompanyID::COMPANY_SPECTATOR);
        } else {
            crate::company::set_local_company(s.company(), CompanyID::Begin);
        }

        (s.fix_title_zoom)();
        set_pause_mode(PauseModes::default());
        cursor().fix_at.set(false);

        check_for_missing_glyphs(None);

        (s.music)(); // ensure music is correct
        Ok(())
    }

    /// `OnStartScenario`: triggers everything required to set up a saved scenario for a new
    /// game.
    fn on_start_scenario(&self) {
        /* Reset engine pool to simplify changing engine NewGRFs in scenario editor. */
        crate::engine_loading::reset_to_current_newgrf_config(self.s.engines());

        /* Make sure all industries were built "this year", to avoid too early closures. (#9918) */
        for i in crate::industry::INDUSTRY_POOL.iter() {
            crate::industry::set_last_prod_year(i, crate::timer_game_common::economy_year());
        }
    }

    /// `OnStartGame`: triggers everything that should be triggered when starting a game.
    /// `dedicated_server` is whether this is a dedicated server or not.
    fn on_start_game(&self, dedicated_server: bool) -> Outcome {
        let s = self.s;
        /* Update the local company for a loaded game. It is either the first available company
         * or in the case of a dedicated server, a spectator */
        crate::company::set_local_company(
            s.company(),
            if dedicated_server {
                CompanyID::COMPANY_SPECTATOR
            } else {
                crate::company::get_first_playable_company_id(s.company())
            },
        );

        crate::network_lifecycle::on_game_start(s.network().lifecycle, s.network(), s);

        /* Execute the game-start script */
        let exception = (s.console_exception)(self.frame);
        crate::console_func::iconsole_cmd_exec(b"exec scripts/game_start.scr 0", 0, exception)
            .map_err(|crate::console::Threw| ())
    }

    /// `MakeNewGameDone`.
    pub(crate) fn make_new_game_done(&self) -> Outcome {
        let s = self.s;
        let settings = settings_client();
        crate::elrail::settings_disable_elrail(
            s,
            i32::from(settings_game().vehicle.disable_elrails.get()),
        );

        /* In a dedicated server, the server does not play */
        if !(s.has_gui)() {
            self.on_start_game(true)?;
            if settings.gui.pause_on_newgame.get() {
                crate::session::CmdPause {
                    mode: PauseMode::Normal,
                    pause: true,
                }
                .post(
                    crate::strings_type::StringID::from_base(0),
                    crate::network_command::CommandCallback::NONE,
                );
            }
            return Ok(());
        }

        /* Create a single company */
        crate::company::do_startup_new_company(
            s.company(),
            (s.script_unwind)(self.frame),
            false,
            CompanyID::Invalid,
        )
        .map_err(|crate::script_instance::Raised| ())?;

        crate::company::CompanyRef::get(s.company(), CompanyID::Begin)
            .set_settings(settings_client().company.get());

        /* Overwrite colour from settings if needed
         * COLOUR_END corresponds to Random colour */

        if settings.gui.starting_colour.get() != Colours::COLOUR_END {
            post_company_colour(true, settings.gui.starting_colour.get());
        }

        if settings.gui.starting_colour_secondary.get() != Colours::COLOUR_END
            && crate::bitmath_func::has_bit64(
                crate::newgrf::used_liveries(),
                crate::livery::LiveryScheme::LS_DEFAULT.to_underlying(),
            )
        {
            post_company_colour(false, settings.gui.starting_colour_secondary.get());
        }

        self.on_start_game(false)?;

        (s.rail_gui)();
        (s.road_gui)();

        if settings.gui.pause_on_newgame.get() {
            crate::session::CmdPause {
                mode: PauseMode::Normal,
                pause: true,
            }
            .post(
                crate::strings_type::StringID::from_base(0),
                crate::network_command::CommandCallback::NONE,
            );
        }

        self.check_engines_and_industries();
        mark_whole_screen_dirty();
        Ok(())
    }
    /// `CheckEngines()` then `CheckIndustries()` of `MakeNewGameDone`.
    #[expect(unsafe_code, reason = "the process-lifetime tables C++ binds")]
    fn check_engines_and_industries(&self) {
        let world = self.world();
        // SAFETY: The module's contract: the process-lifetime tables C++ binds.
        crate::engine::check_engines(unsafe { &*world.engines });
        // SAFETY: As above.
        crate::industry::check_industries(unsafe { &*world.industry });
    }

    /// `MakeNewEditorWorldDone`.
    pub(crate) fn make_new_editor_world_done(&self) {
        crate::company::set_local_company(self.s.company(), CompanyID::OWNER_NONE);
    }

    /// `MakeNewGame`.
    pub(crate) fn make_new_game(&self, from_heightmap: bool, reset_settings: bool) -> Outcome {
        let s = self.s;
        set_game_mode(GameMode::GM_NORMAL);
        if !from_heightmap {
            /* "reload" command needs to know what mode we were in. */
            (s.reset_file_mode)();
        }

        crate::newgrf_config::reset_grf_config(true);

        crate::genworld::generate_world_set_callback(Some(GWDoneProc::Session(|session| {
            session.make_new_game_done()
        })));
        let settings = settings_game();
        crate::genworld::generate_world(
            self,
            if from_heightmap {
                GenWorldMode::GWM_HEIGHTMAP
            } else {
                GenWorldMode::GWM_NEWGAME
            },
            1 << settings.game_creation.map_x.get(),
            1 << settings.game_creation.map_y.get(),
            reset_settings,
        )
    }

    /// `MakeNewEditorWorld`.
    fn make_new_editor_world(&self) -> Outcome {
        let s = self.s;
        set_game_mode(GameMode::GM_EDITOR);
        /* "reload" command needs to know what mode we were in. */
        (s.reset_file_mode)();

        crate::newgrf_config::reset_grf_config(true);

        crate::genworld::generate_world_set_callback(Some(GWDoneProc::Session(|session| {
            session.make_new_editor_world_done();
            Ok(())
        })));
        let settings = settings_game();
        crate::genworld::generate_world(
            self,
            GenWorldMode::GWM_EMPTY,
            1 << settings.game_creation.map_x.get(),
            1 << settings.game_creation.map_y.get(),
            true,
        )
    }

    /// `SafeLoad`: load the specified savegame but on error do different things. If loading
    /// fails due to corrupt savegame, bad version, etc. go back to a previous correct state. In
    /// the menu for example load the intro game again. `input` holds the file to be loaded, the
    /// mode of loading (always `SLO_LOAD`), the file type, the default directory and the load
    /// filter, or is null for `_file_to_saveload`'s; `newgm` is the mode to switch to.
    /// `Ok(false)` where the original returns false; `Err` where the frame holds an exception or
    /// a network disconnect queued the restoration, which `safe_load_restore` resumes.
    pub(crate) fn safe_load(&self, input: *mut Load, newgm: GameMode) -> Outcome<bool> {
        let s = self.s;
        native_assert!((s.load_arguments)(input).fop == SaveLoadOperation::SLO_LOAD);
        native_assert!({
            let arguments = (s.load_arguments)(input);
            arguments.dft == DetailedFileType::DFT_GAME_FILE
                || (!arguments.filter && arguments.dft == DetailedFileType::DFT_OLD_GAME_FILE)
        });
        let ogm = game_mode();

        set_game_mode(newgm);

        let result = (s.load)(self.frame, input);
        self.checked()?;
        if result == SaveOrLoadResult::SL_OK {
            return Ok(true);
        }

        if (self.world().dedicated)() && ogm == GameMode::GM_MENU {
            /*
             * If we are a dedicated server *and* we just were in the menu, then we
             * are loading the first savegame. If that fails, not starting the
             * server is a better reaction than starting the server with a newly
             * generated map as it is quite likely to be started from a script.
             */
            debug!(net, 0, "Loading requested map failed; closing server.");
            (self.world().set_exit)();
            return Ok(false);
        }

        if result != SaveOrLoadResult::SL_REINIT {
            set_game_mode(ogm);
            return Ok(false);
        }

        if (self.world().dedicated)() {
            /*
             * If we are a dedicated server, have already loaded/started a game,
             * and then loading the savegame fails in a manner that we need to
             * reinitialize everything. We must not fall back into the menu mode
             * with the intro game, as that is unjoinable by clients. So there is
             * nothing else to do than start a new game, as it might have failed
             * trying to reload the originally loaded savegame/scenario.
             */
            debug!(
                net,
                0, "Loading game failed, so a new (random) game will be started"
            );
            self.make_new_game(false, true)?;
            return Ok(false);
        }

        if (s.company().network_server)() {
            /* We can't load the intro game as server, so disconnect first. */
            let work = self.actions();
            crate::network_lifecycle::disconnect(s.network().lifecycle, s.network(), true, work);
            if work.pending() {
                work.push(Resume::LoadRestore(ogm));
                return Err(());
            }
        }

        self.safe_load_restore(ogm)?;
        Ok(false)
    }
    /// `SafeLoad` from its `switch (ogm)`, where a network disconnect resumes it.
    pub(crate) fn safe_load_restore(&self, ogm: GameMode) -> Outcome {
        if ogm == GameMode::GM_EDITOR {
            self.make_new_editor_world()
        } else {
            self.load_intro_game(true)
        }
    }

    /// `SwitchToMode` to its `if (_is_network_server)`.
    pub(crate) fn switch_to_mode(&self, new_mode: SwitchMode) -> Outcome {
        let s = self.s;
        let work = self.actions();
        /* If we are saving something, the network stays in its current state */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            /* If the network is active, make it not-active */
            if (s.company().finance.networking)() {
                if (s.company().network_server)()
                    && (new_mode == SwitchMode::SM_LOAD_GAME
                        || new_mode == SwitchMode::SM_NEWGAME
                        || new_mode == SwitchMode::SM_RESTARTGAME)
                {
                    crate::network_lifecycle::reboot(s.network().lifecycle, s.network(), s, work);
                } else {
                    crate::network_lifecycle::disconnect(
                        s.network().lifecycle,
                        s.network(),
                        true,
                        work,
                    );
                }
                if work.pending() {
                    work.push(Resume::SwitchNetwork(new_mode));
                    return Err(());
                }
            }
        }
        self.switch_to_mode_server(new_mode, work)
    }
    /// `SwitchToMode` from its `if (_is_network_server)`, where a network reboot or
    /// disconnect resumes it, to its `AI::KillAll()`.
    #[expect(
        clippy::if_not_else,
        reason = "`if (new_mode != SM_MENU)` (openttd.cpp SwitchToMode)"
    )]
    pub(crate) fn switch_to_mode_server(&self, new_mode: SwitchMode, work: Actions) -> Outcome {
        let s = self.s;
        if new_mode != SwitchMode::SM_SAVE_GAME {
            /* If we are a server, we restart the server */
            if s.is_network_server() {
                /* But not if we are going to the menu */
                if new_mode != SwitchMode::SM_MENU {
                    /* check if we should reload the config */
                    if settings_client().network.reload_cfg.get() {
                        crate::settings::config::load_from_config(false);
                        make_newgame_settings_live();
                        crate::newgrf_config::reset_grf_config(false);
                    }
                    if crate::network_lifecycle::server_start(
                        s.network().lifecycle,
                        s.network(),
                        s,
                        self.frame,
                        work,
                    )
                    .is_err()
                    {
                        work.push(Resume::SwitchStartup(new_mode));
                        return Err(());
                    }
                } else {
                    /* This client no longer wants to be a network-server */
                    s.set_is_network_server(false);
                }
            }
        }
        self.switch_to_mode_game(new_mode)
    }
    /// `SwitchToMode` from its `AI::KillAll()`, where a network server start resumes it.
    #[expect(
        clippy::too_many_lines,
        reason = "one original body, SwitchToMode's switch"
    )]
    #[expect(unsafe_code, reason = "the serialized asked_once static")]
    #[expect(
        clippy::if_not_else,
        reason = "`if (!SafeLoad(...))` and `!= SL_OK` (openttd.cpp SwitchToMode)"
    )]
    pub(crate) fn switch_to_mode_game(&self, new_mode: SwitchMode) -> Outcome {
        let s = self.s;
        /* Make sure all AI controllers are gone at quitting game */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            crate::ai::kill_all();
        }

        /* When we change mode, reset the autosave. */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            (s.autosave_frequency)(true);
        }

        /* Transmit the survey if we were in normal-mode and not saving. It always means we leaving the current game. */
        if game_mode() == GameMode::GM_NORMAL && new_mode != SwitchMode::SM_SAVE_GAME {
            (s.leave_survey)();
        }

        /* Keep track when we last switch mode. Used for survey, to know how long someone was in a game. */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            reset_session_stats(s);
        }

        let settings = settings_client();
        match new_mode {
            SwitchMode::SM_EDITOR => {
                // Switch to scenario editor
                self.make_new_editor_world()?;
                (s.generate_id)();

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_RELOADGAME => {
                // Reload with what-ever started the game
                if s.file_to_saveload_abstract() == AbstractFileType::FT_SAVEGAME
                    || s.file_to_saveload_abstract() == AbstractFileType::FT_SCENARIO
                {
                    /* Reload current savegame/scenario */
                    set_switch_mode(if game_mode() == GameMode::GM_EDITOR {
                        SwitchMode::SM_LOAD_SCENARIO
                    } else {
                        SwitchMode::SM_LOAD_GAME
                    });
                    return self.switch_to_mode(switch_mode());
                } else if s.file_to_saveload_abstract() == AbstractFileType::FT_HEIGHTMAP {
                    /* Restart current heightmap */
                    set_switch_mode(if game_mode() == GameMode::GM_EDITOR {
                        SwitchMode::SM_LOAD_HEIGHTMAP
                    } else {
                        SwitchMode::SM_RESTART_HEIGHTMAP
                    });
                    return self.switch_to_mode(switch_mode());
                }

                self.make_new_game(false, new_mode == SwitchMode::SM_NEWGAME)?;
                (s.generate_id)();

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_RESTARTGAME | SwitchMode::SM_NEWGAME => {
                // Restart --> 'Random game' with current settings
                // New Game --> 'Random game'
                self.make_new_game(false, new_mode == SwitchMode::SM_NEWGAME)?;
                (s.generate_id)();

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_LOAD_GAME => {
                // Load game, Play Scenario
                crate::newgrf_config::reset_grf_config(true);
                (self.world().reset_windows)();

                let Ok(loaded) = self.safe_load(std::ptr::null_mut(), GameMode::GM_NORMAL) else {
                    self.actions().push(Resume::SwitchLoad(GameMode::GM_NORMAL));
                    return Err(());
                };
                if !loaded {
                    self.show_save_load_error(WarningLevel::WL_CRITICAL);
                } else {
                    if s.file_to_saveload_abstract() == AbstractFileType::FT_SCENARIO {
                        self.on_start_scenario();
                    }
                    self.on_start_game((self.world().dedicated)())?;
                    /* Decrease pause counter (was increased from opening load dialog) */
                    crate::session::CmdPause {
                        mode: PauseMode::SaveLoad,
                        pause: false,
                    }
                    .post(
                        crate::strings_type::StringID::from_base(0),
                        crate::network_command::CommandCallback::NONE,
                    );
                }

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_RESTART_HEIGHTMAP | SwitchMode::SM_START_HEIGHTMAP => {
                // Load a heightmap and start a new game from it with current settings
                // Load a heightmap and start a new game from it
                self.make_new_game(true, new_mode == SwitchMode::SM_START_HEIGHTMAP)?;
                (s.generate_id)();

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_LOAD_HEIGHTMAP => {
                // Load heightmap from scenario editor
                crate::company::set_local_company(s.company(), CompanyID::OWNER_NONE);

                set_game_mode(GameMode::GM_EDITOR);

                crate::genworld::generate_world(
                    self,
                    GenWorldMode::GWM_HEIGHTMAP,
                    1 << settings_game().game_creation.map_x.get(),
                    1 << settings_game().game_creation.map_y.get(),
                    true,
                )?;
                (s.generate_id)();
                mark_whole_screen_dirty();

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_LOAD_SCENARIO => {
                // Load scenario from scenario editor
                let Ok(loaded) = self.safe_load(std::ptr::null_mut(), GameMode::GM_EDITOR) else {
                    self.actions().push(Resume::SwitchLoad(GameMode::GM_EDITOR));
                    return Err(());
                };
                if loaded {
                    crate::company::set_local_company(s.company(), CompanyID::OWNER_NONE);
                    (s.generate_id)();
                    settings_newgame()
                        .game_creation
                        .starting_year
                        .set(crate::timer_game_common::calendar_year());
                    /* Cancel the saveload pausing */
                    crate::session::CmdPause {
                        mode: PauseMode::SaveLoad,
                        pause: false,
                    }
                    .post(
                        crate::strings_type::StringID::from_base(0),
                        crate::network_command::CommandCallback::NONE,
                    );
                } else {
                    self.show_save_load_error(WarningLevel::WL_CRITICAL);
                }

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_JOIN_GAME => {
                // Join a multiplayer game
                self.load_intro_game(true)?;
                let work = self.actions();
                crate::network_lifecycle::join_game(s.network().lifecycle, s.network(), work);
                if work.pending() {
                    work.push(Resume::JoiningSocial);
                    return Err(());
                }

                crate::social_integration::event_joining_multiplayer();
            }

            SwitchMode::SM_MENU => {
                // Switch to game intro menu
                self.load_intro_game(true)?;
                self.warn_about_fallback_sound_set();
                if settings.network.participate_survey.get() == ParticipateSurvey::PS_ASK {
                    /* No matter how often you go back to the main menu, only ask the first time. */
                    // SAFETY: The module's contract; one load and one store.
                    if !unsafe { *ASKED_ONCE.get() } {
                        unsafe { *ASKED_ONCE.get() = true };
                        (s.ask_survey)();
                    }
                }

                self.update_social_integration(GameMode::GM_MENU);
            }

            SwitchMode::SM_SAVE_GAME => {
                // Save game.
                /* Make network saved games on pause compatible to singleplayer mode */
                let result = (s.save)(self.frame);
                self.checked()?;
                if result != SaveOrLoadResult::SL_OK {
                    self.show_save_load_error(WarningLevel::WL_ERROR);
                } else {
                    crate::window_func::close_window_by_id(
                        WindowClass::WC_SAVELOAD,
                        WindowNumber::from_base(0),
                        true,
                        0,
                    );
                }
            }

            SwitchMode::SM_SAVE_HEIGHTMAP => {
                // Save heightmap.
                complete((s.heightmap_screenshot)(self.frame))?;
                crate::window_func::close_window_by_id(
                    WindowClass::WC_SAVELOAD,
                    WindowNumber::from_base(0),
                    true,
                    0,
                );
            }

            SwitchMode::SM_GENRANDLAND => {
                // Generate random land within scenario editor
                crate::company::set_local_company(s.company(), CompanyID::OWNER_NONE);
                crate::genworld::generate_world(
                    self,
                    GenWorldMode::GWM_RANDOM,
                    1 << settings_game().game_creation.map_x.get(),
                    1 << settings_game().game_creation.map_y.get(),
                    true,
                )?;
                /* XXX: set date */
                mark_whole_screen_dirty();
            }

            _ => crate::services_assert::not_reached(),
        }
        Ok(())
    }
    /// `SwitchToMode`'s load branches from the `ShowErrorMessage` of a failed `SafeLoad`,
    /// where a network continuation of that load resumes them, to the end.
    pub(crate) fn switch_to_mode_load_failed(&self, game_mode: GameMode) {
        self.show_save_load_error(WarningLevel::WL_CRITICAL);

        self.update_social_integration(game_mode);
    }

    /// `UpdateSocialIntegration(game_mode)`.
    fn update_social_integration(&self, game_mode: GameMode) {
        let networking = self.s.company().finance.networking;
        crate::social_integration::update_social_integration(
            self.s.shared(),
            networking,
            game_mode,
        );
    }

    /// `RunVehicleCalendarDayProc`.
    #[expect(unsafe_code, reason = "the scheduler over the native tables")]
    fn run_vehicle_calendar_day_proc(&self) {
        let tables = (self.s.vehicle_calendar_tables)();
        // SAFETY: The tables are live for the call, which runs serialized.
        unsafe {
            crate::vehicle::scheduler::calendar_day(&raw const tables);
        }
    }
    /// `CallVehicleTicks` over the frame's costs.
    #[expect(unsafe_code, reason = "the scheduler over the frame's tables")]
    fn call_vehicle_ticks(&self) {
        let tables = (self.s.vehicle_tick_begin)(self.frame);
        // SAFETY: The frame holds the costs until `vehicle_end`; the call runs serialized.
        unsafe {
            crate::vehicle::scheduler::ticks(&raw const tables);
        }
        (self.s.vehicle_end)(self.frame);
    }

    /// `StateGameLoop`: state controlling game loop. The state must not be changed from
    /// anywhere but here. That check is enforced in `DoCommand`. `framerate` is the
    /// `PFE_GAMELOOP` measurer, which the caller keeps beyond the native frame: see
    /// [`state_game_loop`].
    #[expect(
        clippy::verbose_bit_mask,
        reason = "`(TimerGameEconomy::date.base() & 0x1F) == 0` (openttd.cpp)"
    )]
    #[expect(unsafe_code, reason = "the game loop's framerate statements")]
    fn state_game_loop<'f>(
        &self,
        storage: &'f mut MaybeUninit<PerformanceMeasurerStorage>,
        framerate: &mut Option<PerformanceMeasurer<'f>>,
    ) -> Outcome {
        let s = self.s;
        if !(s.company().finance.networking)() || (s.company().network_server)() {
            crate::linkgraph_schedule::state_game_loop_link_graph_pause_control();
        }

        /* Don't execute the state loop during pause or when modal windows are open. */
        if pause_mode().any() || (self.world().modal)() {
            // SAFETY: `StateGameLoop` runs serialized by the game-state mutex on the game
            // loop's thread, as do the measurements below.
            unsafe {
                PerformanceMeasurer::paused(PerformanceElement::PFE_GAMELOOP);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_ECONOMY);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_TRAINS);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_ROADVEHS);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_SHIPS);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_AIRCRAFT);
                PerformanceMeasurer::paused(PerformanceElement::PFE_GL_LANDSCAPE);
            }

            if !(self.world().modal)() {
                crate::company::update_landscaping_limits(s.company());
            }
            if (s.scripts_enabled)() && game_mode() == GameMode::GM_NORMAL {
                self.script(crate::game::game_loop)?;
            }
            return Ok(());
        }

        // SAFETY: As above; the state loop's entry drops the guard on this thread.
        unsafe {
            *framerate = Some(PerformanceMeasurer::new(
                storage,
                PerformanceElement::PFE_GAMELOOP,
            ));
            PerformanceAccumulator::reset(PerformanceElement::PFE_GL_LANDSCAPE);
        }

        if game_mode() == GameMode::GM_EDITOR {
            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_ENTER_GAMELOOP,
                false,
            );
            crate::landscape_generation::run_tile_loop(self.world().landscape());
            self.call_vehicle_ticks();
            crate::landscape::call_landscape_tick(self)?;
            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
                false,
            );
            crate::company::update_landscaping_limits(s.company());

            (s.window_tick)();
            (s.news)();
        } else {
            if crate::debug::level(|l| l.desync) > 2
                && crate::timer_game_common::economy_date_fract() == 0
                && (crate::timer_game_common::economy_date().base() & 0x1F) == 0
            {
                /* Save the desync savegame if needed. */
                complete((s.desync_save)(self.frame))?;
            }

            crate::cachecheck::check_caches(self);

            /* All these actions has to be done from OWNER_NONE
             *  for multiplayer compatibility */
            let cur_company = CompanyBackup::with(CompanyID::OWNER_NONE);

            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_ENTER_GAMELOOP,
                false,
            );
            crate::animated_tile::animate_animated_tiles();
            let exception = (s.console_exception)(self.frame);
            let elapsed = crate::timer_game_calendar::elapsed(1, exception);
            self.checked()?;
            if elapsed {
                self.run_vehicle_calendar_day_proc();
            }
            crate::timer_game_economy::elapsed(s.clock(), 1, exception);
            self.checked()?;
            crate::timer_game_tick::elapsed(self, 1, exception)?;
            crate::landscape_generation::run_tile_loop(self.world().landscape());
            self.call_vehicle_ticks();
            crate::landscape::call_landscape_tick(self)?;
            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
                false,
            );

            if (s.scripts_enabled)() {
                let mut storage = MaybeUninit::uninit();
                // SAFETY: As above; the guard drops at the end of this block.
                let _script_framerate = unsafe {
                    PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_ALLSCRIPTS)
                };
                self.script(crate::ai::game_loop)?;
                self.script(crate::game::game_loop)?;
            }
            crate::company::update_landscaping_limits(s.company());

            (s.window_tick)();
            (s.news)();
            cur_company.restore();
        }

        native_assert!(crate::company::is_local_company(s.shared()));
        Ok(())
    }

    /// The real-time clock step of `GameLoop`.
    #[expect(unsafe_code, reason = "the serialized time of the last step")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`duration_cast<milliseconds>`'s int64_t count (openttd.cpp GameLoop)"
    )]
    fn real_time_elapsed(&self) -> Outcome {
        let now = Instant::now();
        // SAFETY: The module's contract; the borrow ends with the copy.
        let last_time = *unsafe { &mut *LAST_TIME.get() }.get_or_insert(now);
        let delta = now.duration_since(last_time).as_millis() as i64;
        if delta != 0 {
            let exception = (self.s.console_exception)(self.frame);
            complete(crate::timer_game_realtime::elapsed(delta, exception))?;
            // SAFETY: The module's contract; one store.
            unsafe { *LAST_TIME.get() = Some(now) };
        }
        Ok(())
    }

    /// `GameLoop` to its `_switch_mode = SM_NONE`.
    #[expect(unsafe_code, reason = "the serialized scan request globals")]
    pub(crate) fn game_loop(&self) -> Outcome {
        let s = self.s;
        if game_mode() == GameMode::GM_BOOTSTRAP {
            /* Check for UDP stuff */
            if (s.network_available)() {
                (s.network_background)();
            }
            return Ok(());
        }

        // SAFETY: The module's contract; each access is one load or store, and none spans the
        // scan.
        if unsafe { *REQUEST_NEWGRF_SCAN.get() } {
            let callback = unsafe { *REQUEST_NEWGRF_SCAN_CALLBACK.get() };
            let on_scanned =
                (!callback.is_null()).then_some(|| (s.newgrfs_scanned)(self.frame, callback));
            complete(crate::newgrf_config::scan_newgrf_files(
                self.world(),
                on_scanned,
            ))?;
            unsafe {
                *REQUEST_NEWGRF_SCAN.get() = false;
                *REQUEST_NEWGRF_SCAN_CALLBACK.get() = std::ptr::null_mut();
            }
            /* In case someone closed the game during our scan, don't do anything else. */
            if (self.world().exit_game)() {
                return Ok(());
            }
        }

        (s.process_async_save)();

        if game_mode() == GameMode::GM_NORMAL {
            self.real_time_elapsed()?;
        }

        /* switch game mode? */
        if switch_mode() != SwitchMode::SM_NONE && !(self.world().modal)() {
            if self.switch_to_mode(switch_mode()).is_err() {
                self.actions().push(Resume::LoopSwitch);
                return Err(());
            }
            return self.game_loop_switched();
        }

        self.game_loop_network()
    }
    /// `GameLoop` from its `_switch_mode = SM_NONE`, where a network continuation of
    /// `SwitchToMode` resumes it.
    pub(crate) fn game_loop_switched(&self) -> Outcome {
        set_switch_mode(SwitchMode::SM_NONE);
        if (self.world().exit_game)() {
            return Ok(());
        }
        self.game_loop_network()
    }
    /// `GameLoop` from its `IncreaseSpriteLRU()`.
    fn game_loop_network(&self) -> Outcome {
        let s = self.s;
        let work = self.actions();
        crate::spritecache::increase_sprite_lru();

        /* Check for UDP stuff */
        if (s.network_available)() {
            (s.network_background)();
        }

        crate::debug::debug_send_remote_messages();

        if (s.company().finance.networking)() && !(self.world().modal)() {
            /* Multiplayer */
            if crate::network_frame::game_loop(s, s.network(), self.frame, work).is_err() {
                work.push(Resume::LoopEnd);
                return Err(());
            }
        } else {
            if crate::network_lifecycle::reconnect_due(s.network()) {
                /* This means that we want to reconnect to the last host
                 * We do this here, because it means that the network is really closed */
                crate::network_lifecycle::reconnect(
                    s.network().lifecycle,
                    s.network(),
                    s,
                    self.frame,
                    work,
                );
                if work.pending() {
                    work.push(Resume::LoopState);
                    return Err(());
                }
            }
            return self.game_loop_state();
        }

        self.game_loop_end();
        Ok(())
    }
    /// `GameLoop` from its singleplayer `StateGameLoop()`, where a network reconnect resumes
    /// it.
    pub(crate) fn game_loop_state(&self) -> Outcome {
        /* Singleplayer */
        complete(state_game_loop(self.s, self.frame))?;
        self.game_loop_end();
        Ok(())
    }
    /// `GameLoop` from its palette test, where the network game loop resumes it.
    pub(crate) fn game_loop_end(&self) {
        let s = self.s;
        if pause_mode().none()
            && crate::transparency::is_displayed(DisplayOptions::DO_FULL_ANIMATION)
        {
            crate::palette::do_palette_animations();
        }

        (s.sound)();
        (s.music)();
        crate::social_integration::run_callbacks();
    }
}

/// `StateGameLoop` in a nested native frame, whose exception moves to `parent`. The original
/// declares `framerate` before `cur_company`, the nested frame's `company`, so it destroys
/// `cur_company` first, on every exit path: the measurer and its storage therefore outlive the
/// nested frame.
#[inline(never)]
pub(crate) fn state_game_loop(s: &Services, parent: *mut Frame) -> bool {
    let mut framerate_storage = MaybeUninit::uninit();
    let mut framerate = None;
    let mut storage = MaybeUninit::<FrameStorage>::uninit();
    let frame = (s.state_frame_begin)(storage.as_mut_ptr());
    let result = Session::new(s, frame)
        .state_game_loop(&mut framerate_storage, &mut framerate)
        .is_ok();
    let completed = (s.state_frame_end)(parent, frame) && result;
    drop(framerate);
    completed
}

/// [`Session::load_intro_game`] for `LoadIntroGame`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_intro_abi(
    s: &Services,
    frame: *mut Frame,
    load_newgrfs: bool,
) -> u8 {
    u8::from(Session::new(s, frame).load_intro_game(load_newgrfs).is_ok())
}
/// [`Session::safe_load`] for `SafeLoad`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_safe_load_abi(
    s: &Services,
    frame: *mut Frame,
    input: *mut Load,
    newgm: GameMode,
) -> u8 {
    u8::from(
        Session::new(s, frame)
            .safe_load(input, newgm)
            .unwrap_or(false),
    )
}
/// [`Session::switch_to_mode`] for `SwitchToMode`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_switch_abi(
    s: &Services,
    frame: *mut Frame,
    new_mode: SwitchMode,
) -> u8 {
    u8::from(Session::new(s, frame).switch_to_mode(new_mode).is_ok())
}
/// [`state_game_loop`] for `StateGameLoop`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_state_loop_abi(s: &Services, parent: *mut Frame) -> u8 {
    u8::from(state_game_loop(s, parent))
}
/// [`Session::game_loop`] for `GameLoop`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_game_loop_abi(s: &Services, frame: *mut Frame) -> u8 {
    u8::from(Session::new(s, frame).game_loop().is_ok())
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSessionFrameStorage" ["session"] => FrameStorage { storage, };
    "OpenTTDWorldFrameStorage" ["session"] => WorldFrameStorage { storage, };
    "OpenTTDSessionState" ["session"] => State { game_mode, switch_mode, pause_mode, };
    "OpenTTDSessionLoadArguments" ["session"] => LoadArguments { fop, dft, filter, };
    "OpenTTDSessionServices" ["session"] => Services {
        clock,
        company,
        engines,
        links,
        network,
        schedule,
        shared,
        station,
        town,
        trees,
        visits,
        world,

        file_to_saveload_abstract,
        is_network_server,

        ask_survey,
        autosave_frequency,
        fix_title_zoom,
        generate_id,
        get_save_load_error_message,
        get_save_load_error_type,
        has_gui,
        leave_survey,
        load_arguments,
        music,
        network_available,
        network_background,
        news,
        pause_change,
        pause_query,
        process_async_save,
        rail_gui,
        reinit_gui_after_toggle_elrail,
        reset_file_mode,
        reset_session_stats,
        road_gui,
        scripts_enabled,
        sound,
        sound_has_output,
        vehicle_calendar_tables,
        window_tick,

        console_exception,
        desync_save,
        failed,
        heightmap_screenshot,
        intro_load,
        load,
        network_actions,
        newgrfs_scanned,
        road_begin,
        road_end,
        save,
        script_unwind,
        state_frame_begin,
        state_frame_end,
        vehicle_end,
        vehicle_tick_begin,
        world_frame_begin,
        world_frame_end,
        world_setup_begin,
        world_setup_end,
    };
}

#[cfg(test)]
mod evidence_tests;
