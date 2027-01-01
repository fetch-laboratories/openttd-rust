/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The game session of `openttd.cpp`: the globals `_game_mode`, `_switch_mode` and
//! `_pause_mode` that `openttd.h` declares, the switching between game modes, the game loop
//! and the state loop, and `CmdPause` of `misc_cmd.cpp`.
//!
//! Every entry runs under the game-state mutex on the game thread, or on the main thread at
//! startup; `request_newgrf_scan` also runs on the draw thread, where GUI code calls it while
//! the video driver holds that mutex. `_pause_mode` is also read by the game thread between two
//! loops outside the mutex, so [`pause_mode`] and [`set_pause_mode`] use relaxed atomic accesses
//! over the exported storage. `load_intro_game`, `safe_load`, `switch_to_mode`,
//! `state_game_loop` and `game_loop`, and `genworld::generate_world`, need their caller's live
//! native frame; `cmd_pause`, `make_newgame_settings_live` and `request_newgrf_scan` need none.
//! The tables, and the addresses in them, live for the process. Each field-sized load or store
//! through an address ends before the next call that can yield the mutex or reenter, and no
//! borrow of Rust state spans a frame service, a network call, a load or a generation.
use crate::backup_type::CompanyBackup;
use crate::base_media_base::Set;
use crate::base_media_sounds::SoundsSet;
use crate::command::PostedCommand;
use crate::command_type::DoCommandFlags;
use crate::company_type::{CompanyCtrlAction, CompanyID, CompanyRemoveReason, MAX_COMPANIES};
use crate::debug::debug;
use crate::endian_buffer::command_args;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::{
    AbstractFileType, DetailedFileType, FiosType, SaveLoadOperation, Subdirectory,
};
use crate::framerate_type::{
    PerformanceAccumulator, PerformanceElement, PerformanceMeasurer, PerformanceMeasurerStorage,
};
use crate::game_state::GameState;
use crate::genworld::{GWDoneProc, GenWorldMode};
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::gfx_type::Colours;
use crate::misc::steady_clock_nanoseconds;
use crate::network::{
    is_network_server, network_available, network_dedicated, network_server, networking,
    set_is_network_server,
};
use crate::network_client::MapReader;
use crate::network_command::CommandCallback;
use crate::openttd::autosave::change_autosave_frequency;
use crate::openttd::{DisplayOptions, GameMode, PauseMode, PauseModes, SwitchMode};
use crate::saveload::SaveOrLoadResult;
use crate::saveload::control::{self, Operation, file_to_saveload};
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
    STR_NEWGRF_UNPAUSE_WARNING, STR_NEWGRF_UNPAUSE_WARNING_TITLE, STR_NULL,
    STR_WARNING_FALLBACK_SOUNDSET,
};
use crate::textbuf_gui::{QueryCallback, QueryCallbackProc, show_query};
use crate::viewport_func::fix_title_game_zoom;
use crate::window::installed::setup_colours_and_initial_window;
use crate::window::opening::reset_window_system;
use crate::window_type::{WindowClass, WindowNumber};
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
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
/// Native world-generation frame capacity, which each phase uses in turn.
#[repr(C, align(16))]
pub struct WorldFrameStorage {
    /// The frame's bytes, which only C++ interprets.
    pub storage: [MaybeUninit<u8>; 8192],
}
/// The native `NewGRFScanCallback` a scan request passes on to the scan.
#[repr(C)]
pub struct NewGRFScanCallback {
    _private: [u8; 0],
}

/// What a scan request of Rust runs after the scan, on the game thread, whichever thread asked.
type ScanCallback = dyn FnOnce(&Session<'_>) -> Outcome + Send;

/// The callback of a scan request.
pub(crate) enum ScanRequest {
    /// A C++ callback.
    Native(NonNull<NewGRFScanCallback>),
    /// A callback of Rust, which runs once.
    Rust(Box<ScanCallback>),
}

/// The parameters of `SafeLoad` that say what to load.
#[derive(Debug)]
pub(crate) enum LoadInput {
    /// `lf`: the filter that reads the map of a server, as a savegame.
    Filter(MapReader),
    /// The file to be loaded.
    File {
        /// `filename`: the name of the file.
        filename: Vec<u8>,
        /// `fop`: mode of loading, always `SLO_LOAD`.
        fop: SaveLoadOperation,
        /// `dft`: the detailed file type.
        dft: DetailedFileType,
        /// `subdir`: default directory to look for filename.
        subdir: Subdirectory,
    },
}

impl LoadInput {
    /// The file of `_file_to_saveload`.
    fn file_to_saveload() -> Self {
        file_to_saveload(|file| Self::File {
            filename: file.name.to_vec(),
            fop: file.file_op,
            dft: file.ftype.detailed,
            subdir: Subdirectory::NO_DIRECTORY,
        })
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The session's native tables, addresses, leaves and frame services.
    "OpenTTDSessionServices" ["session"] => pub struct Services {
        /// The clocks' table.
        pub clock: *const crate::timer_game_common::ClockServices,
        /// The companies' table.
        pub company: *const crate::company::Services,
        /// The frame's exception slot, which the clocks' callbacks fill.
        pub console_exception: extern "C" fn(*mut OpenTTDSessionFrame) -> *mut crate::timer_game_common::OpenTTDConsoleException,
        /// The disasters' table of their timer.
        pub disaster: *const crate::disaster::Services,
        /// The engine loader's table, for `EngineOverrideManager::ResetToCurrentNewGRFConfig`.
        pub engines: *const crate::engine_loading::Services,
        /// Whether the frame holds an exception.
        pub failed: extern "C" fn(*mut OpenTTDSessionFrame) -> bool,
        /// The station links of `OnTick_Station`.
        pub links: *const crate::station_service::Links,
        /// `MusicLoop()`.
        pub music: extern "C" fn(),
        /// The network game loop's table.
        pub network: *const crate::network_frame::Services,
        /// `callback->OnNewGRFsScanned()` in the frame.
        pub newgrfs_scanned: extern "C" fn(*mut OpenTTDSessionFrame, *mut NewGRFScanCallback) -> bool,
        /// The road command context of `OnTick_Town`, built in the frame.
        pub road_begin: extern "C" fn(*mut OpenTTDSessionFrame) -> *const crate::road_cmd::CommandContext,
        /// Release the frame's road command context.
        pub road_end: extern "C" fn(*mut OpenTTDSessionFrame),
        /// The link graph schedule's table.
        pub schedule: *const crate::linkgraph_schedule::Services,
        /// The frame's exception slot, for the script cores' frames.
        pub script_unwind: extern "C" fn(*mut OpenTTDSessionFrame) -> *mut crate::script_instance::ScriptUnwind,
        /// Whether the build runs scripts: false under `DEBUG_DUMP_COMMANDS`.
        pub scripts_enabled: extern "C" fn() -> bool,
        /// The shared table.
        pub shared: *const crate::services::Services,
        /// Construct the state loop's nested frame in the storage.
        pub state_frame_begin: extern "C" fn(*mut FrameStorage) -> *mut OpenTTDSessionFrame,
        /// Move the nested frame's exception to its parent and destroy it. Without a parent the
        /// exception ends the game.
        pub state_frame_end: extern "C" fn(*mut OpenTTDSessionFrame, *mut OpenTTDSessionFrame) -> bool,
        /// The stations' table of `OnTick_Station`.
        pub station: *const crate::station_service::World,
        /// The subsidies' table of their timer.
        pub subsidy: *const crate::subsidy::Services,
        /// Turn an exception captured in the game thread's frame into `FatalError("Unhandled
        /// exception in {} thread: {}", name, e.what())` or `NOT_REACHED()`, matching
        /// `StartNewThread` (`thread.h`). Called before `state_frame_end`.
        pub thread_exception: extern "C" fn(*mut OpenTTDSessionFrame, crate::services::ByteSpan),
        /// The towns' table of `OnTick_Town`.
        pub town: *const crate::town::Leaves,
        /// The trees' table of `OnTick_Trees`.
        pub trees: *const crate::trees::TreeServices,
        /// `RustVehicleSchedulerTables()`: the tables of `RunVehicleCalendarDayProc`.
        pub vehicle_calendar_tables: extern "C" fn() -> crate::vehicle::scheduler::Tables,
        /// Release the frame's vehicle tick costs.
        pub vehicle_end: extern "C" fn(*mut OpenTTDSessionFrame),
        /// The tables of `CallVehicleTicks`, over costs built in the frame.
        pub vehicle_tick_begin: extern "C" fn(*mut OpenTTDSessionFrame) -> crate::vehicle::scheduler::Tables,
        /// The vehicle visits of `OnTick_Station`.
        pub visits: *const crate::vehicle::visits::Services,
        /// The world generation's table.
        pub world: extern "C" fn() -> *const crate::genworld::WorldServices,
        /// Construct the world generation frame in the storage.
        pub world_frame_begin: extern "C" fn(*mut WorldFrameStorage) -> *mut crate::genworld::OpenTTDWorldFrame,
        /// Move the world generation frame's exception to the session frame and destroy it.
        pub world_frame_end: extern "C" fn(*mut OpenTTDSessionFrame, *mut crate::genworld::OpenTTDWorldFrame, u8) -> bool,
    }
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
}

/// `_game_mode`.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_game_mode")]
static GAME_MODE: GameState<GameMode> = GameState::new(GameMode::GM_MENU);
/// `_switch_mode`: the next mainloop command.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_switch_mode")]
static SWITCH_MODE: GameState<SwitchMode> = GameState::new(SwitchMode::SM_NONE);
/// `_pause_mode`: the current pause mode.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_pause_mode")]
static PAUSE_MODE: GameState<PauseModes> = GameState::new(PauseModes::from_base(0));
/// `_request_newgrf_scan`.
static REQUEST_NEWGRF_SCAN: GameState<bool> = GameState::new(false);
/// `_request_newgrf_scan_callback`, until the scan takes it.
static REQUEST_NEWGRF_SCAN_CALLBACK: GameState<Option<ScanRequest>> = GameState::new(None);
/// `asked_once` of `SwitchToMode`'s `SM_MENU`.
static ASKED_ONCE: GameState<bool> = GameState::new(false);
/// `last_time` of `GameLoop`: when the real-time clock last elapsed, from its first step on.
static LAST_TIME: GameState<Option<Instant>> = GameState::new(None);
/// `GameSessionStats`, but for the savegame's size.
struct GameSessionStats {
    /// Time when the current game was started, by [`steady_clock_nanoseconds`].
    start_time: i64,
    /// Unique ID of the savegame.
    savegame_id: Vec<u8>,
}
/// `_game_session_stats`: statistics about the current session.
static GAME_SESSION_STATS: GameState<GameSessionStats> = GameState::new(GameSessionStats {
    start_time: 0,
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

/// `_file_to_saveload.ftype.abstract`.
fn file_to_saveload_abstract() -> AbstractFileType {
    file_to_saveload(|file| file.ftype.r#abstract)
}

/// Save the game for the comparison of a desync: once it is generated, and every 32 days.
pub(crate) fn save_desync_game() {
    let name = format!(
        "dmp_cmds_{:08x}_{:08x}.sav",
        settings_game().game_creation.generation_seed.get(),
        crate::timer_game_common::economy_date().base()
    );
    control::save_game(name.as_bytes(), Subdirectory::AUTOSAVE_DIR, false);
}

/// `_game_session_stats.start_time = std::chrono::steady_clock::now()`.
#[expect(unsafe_code, reason = "a store of the serialized statistics")]
pub(crate) fn start_session_clock() {
    // SAFETY: The module's contract; one store.
    unsafe { (&raw mut (*GAME_SESSION_STATS.get()).start_time).write(steady_clock_nanoseconds()) }
}

/// The whole seconds since `_game_session_stats.start_time`.
#[expect(unsafe_code, reason = "a load of the serialized statistics")]
pub(crate) fn session_seconds() -> i64 {
    // SAFETY: The module's contract; one load.
    let start_time = unsafe { (&raw const (*GAME_SESSION_STATS.get()).start_time).read() };
    steady_clock_nanoseconds().wrapping_sub(start_time) / 1_000_000_000
}

/// Start the statistics of a session: `_game_session_stats.start_time =
/// std::chrono::steady_clock::now()` and `_game_session_stats.savegame_size = std::nullopt`.
pub(crate) fn reset_session_stats() {
    start_session_clock();
    HAS_SAVEGAME_SIZE.store(false, Ordering::Release);
}

/// The address of `_game_session_stats.savegame_id`, which the `DATE` table addresses.
pub(crate) fn savegame_id() -> *mut Vec<u8> {
    GAME_SESSION_STATS
        .get()
        .wrapping_byte_add(std::mem::offset_of!(GameSessionStats, savegame_id))
        .cast()
}

/// `_game_session_stats.savegame_id = id`.
#[expect(unsafe_code, reason = "the serialized savegame ID")]
pub(crate) fn set_savegame_id(id: &[u8]) {
    // SAFETY: The module's contract serializes the static; the borrow ends here.
    let savegame_id = unsafe { &mut *savegame_id() };
    savegame_id.clear();
    savegame_id.extend_from_slice(id);
}

/// `_game_mode`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub fn game_mode() -> GameMode {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { GAME_MODE.get().read() }
}
/// `_game_mode = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub fn set_game_mode(value: GameMode) {
    // SAFETY: As for the load.
    unsafe { GAME_MODE.get().write(value) }
}
/// `_switch_mode`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn switch_mode() -> SwitchMode {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { SWITCH_MODE.get().read() }
}
/// `_switch_mode = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub fn set_switch_mode(value: SwitchMode) {
    // SAFETY: As for the load.
    unsafe { SWITCH_MODE.get().write(value) }
}
/// `_pause_mode`; relaxed atomic load so the game thread may read it between loops.
#[expect(unsafe_code, reason = "relaxed atomic load of the exported global")]
#[must_use]
pub fn pause_mode() -> PauseModes {
    const { assert!(size_of::<PauseModes>() == size_of::<u8>()) };
    // SAFETY: The module's contract: `PAUSE_MODE` lives for the process and is `repr(transparent)`
    // over `u8`.
    PauseModes::from_base(unsafe {
        AtomicU8::from_ptr(PAUSE_MODE.get().cast::<u8>()).load(Ordering::Relaxed)
    })
}
/// `_pause_mode = value`; relaxed atomic store pairing with [`pause_mode`]'s unlocked reads.
#[expect(unsafe_code, reason = "relaxed atomic store of the exported global")]
pub(crate) fn set_pause_mode(value: PauseModes) {
    const { assert!(size_of::<PauseModes>() == size_of::<u8>()) };
    // SAFETY: As for the load.
    unsafe {
        AtomicU8::from_ptr(PAUSE_MODE.get().cast::<u8>()).store(value.base(), Ordering::Relaxed);
    }
}
/// The address of `_pause_mode`, for the savegame.
pub(crate) fn pause_mode_storage() -> *mut PauseModes {
    PAUSE_MODE.get()
}

/// `RequestNewGRFScan`: request a new `NewGRF` scan. This will be executed on the next
/// game-tick. This is mostly needed to ensure `NewGRF` scans (which are blocking) are done in
/// the game-thread, and not in the draw-thread (which most often triggers this request).
/// `callback` is an optional callback to call when `NewGRF` scan is completed. Returns true
/// when the `NewGRF` scan was actually requested, false when the scan was already running.
#[expect(unsafe_code, reason = "the two serialized globals")]
pub(crate) fn request_newgrf_scan(callback: Option<ScanRequest>) -> bool {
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
/// `RequestNewGRFScan()` without a callback, for Rust windows.
pub fn request_newgrf_scan_default() {
    let _ = request_newgrf_scan(None);
}

/// `RequestNewGRFScan` with a Rust callback that runs on the game thread once the scan completes.
///
/// The callback is skipped if the game is exiting. Returns true when the `NewGRF` scan was
/// requested, false when a scan was already running.
pub fn request_newgrf_scan_with(on_scanned: impl FnOnce() + Send + 'static) -> bool {
    request_newgrf_scan(Some(ScanRequest::Rust(Box::new(move |_| {
        on_scanned();
        Ok(())
    }))))
}

/// [`request_newgrf_scan`] for `RequestNewGRFScan`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_session_scan_abi(callback: *mut NewGRFScanCallback) -> u8 {
    u8::from(request_newgrf_scan(
        NonNull::new(callback).map(ScanRequest::Native),
    ))
}

/// Arguments of `CmdPause`, in command order.
#[derive(Clone, Copy, Debug)]
pub struct CmdPause {
    /// The pause mode to change.
    pub mode: PauseMode,
    /// True pauses, false unpauses this mode.
    pub pause: bool,
}

command_args!(CMD_PAUSE: CmdPause { mode, pause });

impl PostedCommand for CmdPause {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_pause(flags, *self));
    }
}

/// `AskUnsafeUnpauseCallback`: in case of an unsafe unpause, we want the user to confirm that it
/// might crash. The second argument is whether the user confirmed their action.
static ASK_UNSAFE_UNPAUSE_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        CmdPause {
            mode: PauseMode::Error,
            pause: false,
        }
        .post(STR_NULL, CommandCallback::NONE);
    }
});

/// `CmdPause`: pause/unpause the game (server-only). Set or unset a bit in the pause mode. If
/// pause mode is zero the game is unpaused. A bitset is used instead of a boolean
/// value/counter to have more control over the game when saving/loading, etc. Returns true
/// where the original returns `CommandCost()` and false where it returns `CMD_ERROR`.
pub(crate) fn cmd_pause(flags: crate::command_type::DoCommandFlags, args: CmdPause) -> bool {
    let CmdPause { mode, pause } = args;
    match mode {
        PauseMode::SaveLoad
        | PauseMode::Error
        | PauseMode::Normal
        | PauseMode::GameScript
        | PauseMode::LinkGraph => {}

        PauseMode::Join | PauseMode::ActiveClients => {
            if !networking() {
                return false;
            }
        }

        _ => return false,
    }
    if flags.test(crate::command_type::DoCommandFlag::Execute) {
        if mode == PauseMode::Normal && pause_mode().test(PauseMode::Error) {
            let caption = get_encoded_string(STR_NEWGRF_UNPAUSE_WARNING_TITLE, &[]);
            let message = get_encoded_string(STR_NEWGRF_UNPAUSE_WARNING, &[]);
            let callback = QueryCallbackProc::Rust(&ASK_UNSAFE_UNPAUSE_CALLBACK);
            show_query(caption, message, None, Some(callback), false);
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

            crate::network_internal::network_handle_pause_change(prev_mode, mode);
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

/// `Err` means the native frame holds an exception: each `?` is a point where the original would
/// have unwound, and nothing that follows it there runs.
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
    fn warn_about_fallback_sound_set() {
        if !crate::base_media_sounds::ini_set_empty() {
            return;
        }
        let Some(used_set) = SoundsSet::media().used_base_set() else {
            return;
        };
        if used_set.fallback && crate::sound_driver::instance().has_output() {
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
    /// The frame's exception slot, for the script cores' frames.
    pub(crate) fn script_unwind(&self) -> *mut crate::script_instance::ScriptUnwind {
        (self.s.script_unwind)(self.frame)
    }
    /// Run `body` with a road command slot, built in the frame.
    pub(crate) fn with_road_slot(&self, body: impl FnOnce(*mut crate::road_cmd::CommandSlot)) {
        let tables = (self.s.vehicle_tick_begin)(self.frame);
        body(tables.road_slot);
        (self.s.vehicle_end)(self.frame);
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
        entry: impl FnOnce(*mut crate::script_instance::ScriptUnwind) -> crate::script_instance::Unwound,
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
    /// `ShowErrorMessage(GetSaveLoadErrorType(), GetSaveLoadErrorMessage(), wl)`.
    fn show_save_load_error(wl: WarningLevel) {
        show_error_message(
            &control::get_save_load_error_type(),
            &control::get_save_load_error_message(),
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
        reset_window_system();
        setup_colours_and_initial_window();

        /* Load the default opening screen savegame */
        let result = control::save_or_load(
            b"opntitle.dat",
            Operation::Load(self),
            DetailedFileType::DFT_GAME_FILE,
            Subdirectory::BASESET_DIR,
            true,
        );
        if result != SaveOrLoadResult::SL_OK {
            // if failed loading, make empty world.
            crate::genworld::generate_world(self, GenWorldMode::GWM_EMPTY, 64, 64, true)?;
            crate::company::set_local_company(s.company(), CompanyID::COMPANY_SPECTATOR);
        } else {
            crate::company::set_local_company(s.company(), CompanyID::Begin);
        }

        fix_title_game_zoom(0);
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

        crate::network_lifecycle::on_game_start(s.network());

        /* Execute the game-start script */
        self.exec_console(b"exec scripts/game_start.scr 0")
    }

    /// `IConsoleCmdExec(command_string)`, which leaves what a command throws in the frame.
    pub(crate) fn exec_console(&self, command_string: &[u8]) -> Outcome {
        let exception = (self.s.console_exception)(self.frame);
        crate::console_func::iconsole_cmd_exec(command_string, 0, exception)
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
        if !crate::video_driver::has_gui() {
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

        crate::window::installed::reset_rail_gui();
        crate::window::installed::reset_road_toolbar();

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

        crate::engine::check_engines(self.world().engines());
        crate::industry::check_industries(self.world().industry());
        mark_whole_screen_dirty();
        Ok(())
    }
    /// `MakeNewEditorWorldDone`.
    pub(crate) fn make_new_editor_world_done(&self) {
        crate::company::set_local_company(self.s.company(), CompanyID::OWNER_NONE);
    }

    /// `MakeNewGame`.
    pub(crate) fn make_new_game(&self, from_heightmap: bool, reset_settings: bool) -> Outcome {
        set_game_mode(GameMode::GM_NORMAL);
        if !from_heightmap {
            /* "reload" command needs to know what mode we were in. */
            file_to_saveload(|file| {
                file.set_mode(FiosType::FIOS_TYPE_INVALID, SaveLoadOperation::SLO_INVALID);
            });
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
        set_game_mode(GameMode::GM_EDITOR);
        /* "reload" command needs to know what mode we were in. */
        file_to_saveload(|file| {
            file.set_mode(FiosType::FIOS_TYPE_INVALID, SaveLoadOperation::SLO_INVALID);
        });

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
    /// the menu for example load the intro game again. `newgm` is the mode to switch to.
    /// `Ok(false)` where the original returns false.
    pub(crate) fn safe_load(&self, input: LoadInput, newgm: GameMode) -> Outcome<bool> {
        let s = self.s;
        if let LoadInput::File { fop, dft, .. } = &input {
            native_assert!(*fop == SaveLoadOperation::SLO_LOAD);
            native_assert!(
                *dft == DetailedFileType::DFT_GAME_FILE
                    || *dft == DetailedFileType::DFT_OLD_GAME_FILE
            );
        }
        let ogm = game_mode();

        set_game_mode(newgm);

        let result = match input {
            LoadInput::Filter(lf) => control::load_with_filter(self, Box::new(lf)),
            LoadInput::File {
                filename,
                dft,
                subdir,
                ..
            } => control::save_or_load(&filename, Operation::Load(self), dft, subdir, true),
        };
        if result == SaveOrLoadResult::SL_OK {
            return Ok(true);
        }

        if network_dedicated() && ogm == GameMode::GM_MENU {
            /*
             * If we are a dedicated server *and* we just were in the menu, then we
             * are loading the first savegame. If that fails, not starting the
             * server is a better reaction than starting the server with a newly
             * generated map as it is quite likely to be started from a script.
             */
            debug!(net, 0, "Loading requested map failed; closing server.");
            crate::openttd::set_exit_game(true);
            return Ok(false);
        }

        if result != SaveOrLoadResult::SL_REINIT {
            set_game_mode(ogm);
            return Ok(false);
        }

        if network_dedicated() {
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

        if network_server() {
            /* We can't load the intro game as server, so disconnect first. */
            crate::network_lifecycle::disconnect(s.network(), true);
        }

        if ogm == GameMode::GM_EDITOR {
            self.make_new_editor_world()?;
        } else {
            self.load_intro_game(true)?;
        }
        Ok(false)
    }

    /// `SwitchToMode`.
    #[expect(
        clippy::too_many_lines,
        reason = "one original body, SwitchToMode's switch"
    )]
    #[expect(unsafe_code, reason = "the serialized asked_once static")]
    #[expect(
        clippy::if_not_else,
        reason = "`if (new_mode != SM_MENU)`, `if (!SafeLoad(...))` and `!= SL_OK` (openttd.cpp SwitchToMode)"
    )]
    pub(crate) fn switch_to_mode(&self, new_mode: SwitchMode) -> Outcome {
        let s = self.s;
        /* If we are saving something, the network stays in its current state */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            /* If the network is active, make it not-active */
            if networking() {
                if network_server()
                    && (new_mode == SwitchMode::SM_LOAD_GAME
                        || new_mode == SwitchMode::SM_NEWGAME
                        || new_mode == SwitchMode::SM_RESTARTGAME)
                {
                    crate::network_lifecycle::reboot(s.network());
                } else {
                    crate::network_lifecycle::disconnect(s.network(), true);
                }
            }

            /* If we are a server, we restart the server */
            if is_network_server() {
                /* But not if we are going to the menu */
                if new_mode != SwitchMode::SM_MENU {
                    /* check if we should reload the config */
                    if settings_client().network.reload_cfg.get() {
                        crate::settings::config::load_from_config(false);
                        make_newgame_settings_live();
                        crate::newgrf_config::reset_grf_config(false);
                    }
                    crate::network_lifecycle::server_start(s.network(), s, self.frame)?;
                } else {
                    /* This client no longer wants to be a network-server */
                    set_is_network_server(false);
                }
            }
        }

        /* Make sure all AI controllers are gone at quitting game */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            crate::ai::kill_all();
        }

        /* When we change mode, reset the autosave. */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            change_autosave_frequency(true);
        }

        /* Transmit the survey if we were in normal-mode and not saving. It always means we leaving the current game. */
        if game_mode() == GameMode::GM_NORMAL && new_mode != SwitchMode::SM_SAVE_GAME {
            crate::network_survey::transmit(
                s.shared(),
                crate::network_survey::Reason::LEAVE,
                false,
            );
        }

        /* Keep track when we last switch mode. Used for survey, to know how long someone was in a game. */
        if new_mode != SwitchMode::SM_SAVE_GAME {
            reset_session_stats();
        }

        let settings = settings_client();
        match new_mode {
            SwitchMode::SM_EDITOR => {
                // Switch to scenario editor
                self.make_new_editor_world()?;
                crate::misc::generate_savegame_id();

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_RELOADGAME => {
                // Reload with what-ever started the game
                if file_to_saveload_abstract() == AbstractFileType::FT_SAVEGAME
                    || file_to_saveload_abstract() == AbstractFileType::FT_SCENARIO
                {
                    /* Reload current savegame/scenario */
                    set_switch_mode(if game_mode() == GameMode::GM_EDITOR {
                        SwitchMode::SM_LOAD_SCENARIO
                    } else {
                        SwitchMode::SM_LOAD_GAME
                    });
                    return self.switch_to_mode(switch_mode());
                } else if file_to_saveload_abstract() == AbstractFileType::FT_HEIGHTMAP {
                    /* Restart current heightmap */
                    set_switch_mode(if game_mode() == GameMode::GM_EDITOR {
                        SwitchMode::SM_LOAD_HEIGHTMAP
                    } else {
                        SwitchMode::SM_RESTART_HEIGHTMAP
                    });
                    return self.switch_to_mode(switch_mode());
                }

                self.make_new_game(false, new_mode == SwitchMode::SM_NEWGAME)?;
                crate::misc::generate_savegame_id();

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_RESTARTGAME | SwitchMode::SM_NEWGAME => {
                // Restart --> 'Random game' with current settings
                // New Game --> 'Random game'
                self.make_new_game(false, new_mode == SwitchMode::SM_NEWGAME)?;
                crate::misc::generate_savegame_id();

                self.update_social_integration(GameMode::GM_NORMAL);
            }

            SwitchMode::SM_LOAD_GAME => {
                // Load game, Play Scenario
                crate::newgrf_config::reset_grf_config(true);
                reset_window_system();

                let loaded = self.safe_load(LoadInput::file_to_saveload(), GameMode::GM_NORMAL)?;
                if !loaded {
                    Self::show_save_load_error(WarningLevel::WL_CRITICAL);
                } else {
                    if file_to_saveload_abstract() == AbstractFileType::FT_SCENARIO {
                        self.on_start_scenario();
                    }
                    self.on_start_game(network_dedicated())?;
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
                crate::misc::generate_savegame_id();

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
                crate::misc::generate_savegame_id();
                mark_whole_screen_dirty();

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_LOAD_SCENARIO => {
                // Load scenario from scenario editor
                let loaded = self.safe_load(LoadInput::file_to_saveload(), GameMode::GM_EDITOR)?;
                if loaded {
                    crate::company::set_local_company(s.company(), CompanyID::OWNER_NONE);
                    crate::misc::generate_savegame_id();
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
                    Self::show_save_load_error(WarningLevel::WL_CRITICAL);
                }

                self.update_social_integration(GameMode::GM_EDITOR);
            }

            SwitchMode::SM_JOIN_GAME => {
                // Join a multiplayer game
                self.load_intro_game(true)?;
                crate::network_lifecycle::join_game(s.network());

                crate::social_integration::event_joining_multiplayer();
            }

            SwitchMode::SM_MENU => {
                // Switch to game intro menu
                self.load_intro_game(true)?;
                Self::warn_about_fallback_sound_set();
                if settings.network.participate_survey.get() == ParticipateSurvey::PS_ASK {
                    /* No matter how often you go back to the main menu, only ask the first time. */
                    // SAFETY: The module's contract; one load and one store.
                    if !unsafe { *ASKED_ONCE.get() } {
                        // SAFETY: As above.
                        unsafe { *ASKED_ONCE.get() = true };
                        crate::window::installed::show_network_ask_survey();
                    }
                }

                self.update_social_integration(GameMode::GM_MENU);
            }

            SwitchMode::SM_SAVE_GAME => {
                // Save game.
                /* Make network saved games on pause compatible to singleplayer mode */
                let filename = file_to_saveload(|file| file.name.to_vec());
                let result = control::save_game(&filename, Subdirectory::NO_DIRECTORY, true);
                if result != SaveOrLoadResult::SL_OK {
                    Self::show_save_load_error(WarningLevel::WL_ERROR);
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
                let name = crate::saveload::control::file_to_saveload(|file| {
                    file.name.as_slice().to_vec()
                });
                crate::screenshot::make_heightmap_screenshot(&name);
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
    /// `UpdateSocialIntegration(game_mode)`.
    fn update_social_integration(&self, game_mode: GameMode) {
        crate::social_integration::update_social_integration(self.s.shared(), game_mode);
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
        if !networking() || network_server() {
            crate::linkgraph_schedule::state_game_loop_link_graph_pause_control();
        }

        /* Don't execute the state loop during pause or when modal windows are open. */
        if pause_mode().any() || crate::progress::has_modal_progress() {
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

            if !crate::progress::has_modal_progress() {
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

            crate::window_func::call_window_game_tick_event();
            crate::news_gui::news_loop();
        } else {
            if crate::debug::level(|l| l.desync) > 2
                && crate::timer_game_common::economy_date_fract() == 0
                && (crate::timer_game_common::economy_date().base() & 0x1F) == 0
            {
                /* Save the desync savegame if needed. */
                save_desync_game();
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

            crate::window_func::call_window_game_tick_event();
            crate::news_gui::news_loop();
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

    /// `GameLoop`.
    #[expect(unsafe_code, reason = "the serialized scan request globals")]
    pub(crate) fn game_loop(&self) -> Outcome {
        let s = self.s;
        if game_mode() == GameMode::GM_BOOTSTRAP {
            /* Check for UDP stuff */
            if network_available() {
                crate::network_lifecycle::network_background_loop(s, self.frame)?;
            }
            return Ok(());
        }

        // SAFETY: The module's contract; each access is one load or store, and none spans the
        // scan.
        if unsafe { *REQUEST_NEWGRF_SCAN.get() } {
            let callback = unsafe { (*REQUEST_NEWGRF_SCAN_CALLBACK.get()).take() };
            let on_scanned = callback.map(|callback| {
                move || match callback {
                    ScanRequest::Native(callback) => {
                        (s.newgrfs_scanned)(self.frame, callback.as_ptr())
                    }
                    ScanRequest::Rust(callback) => callback(self).is_ok(),
                }
            });
            complete(crate::newgrf_config::scan_newgrf_files(on_scanned))?;
            unsafe { *REQUEST_NEWGRF_SCAN.get() = false };
            /* In case someone closed the game during our scan, don't do anything else. */
            if crate::openttd::exit_game() {
                return Ok(());
            }
        }

        control::process_async_save_finish();

        if game_mode() == GameMode::GM_NORMAL {
            self.real_time_elapsed()?;
        }

        /* switch game mode? */
        if switch_mode() != SwitchMode::SM_NONE && !crate::progress::has_modal_progress() {
            self.switch_to_mode(switch_mode())?;
            set_switch_mode(SwitchMode::SM_NONE);
            if crate::openttd::exit_game() {
                return Ok(());
            }
        }

        crate::spritecache::increase_sprite_lru();

        /* Check for UDP stuff */
        if network_available() {
            crate::network_lifecycle::network_background_loop(s, self.frame)?;
        }

        crate::debug::debug_send_remote_messages();

        if networking() && !crate::progress::has_modal_progress() {
            /* Multiplayer */
            crate::network_frame::game_loop(s, s.network(), self.frame)?;
        } else {
            if crate::network_lifecycle::reconnect_due() {
                /* This means that we want to reconnect to the last host
                 * We do this here, because it means that the network is really closed */
                crate::network_lifecycle::reconnect(s.network());
            }
            /* Singleplayer */
            complete(state_game_loop(s, self.frame))?;
        }

        if pause_mode().none()
            && crate::transparency::is_displayed(DisplayOptions::DO_FULL_ANIMATION)
        {
            crate::palette::do_palette_animations();
        }

        crate::sound_driver::instance().main_loop();
        (s.music)();
        crate::social_integration::run_callbacks();
        Ok(())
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

/// `NetworkBackgroundLoop` for Rust callers without a live session frame.
pub(crate) fn run_network_background_loop() {
    let s = crate::command_post::session();
    let mut storage = MaybeUninit::<FrameStorage>::uninit();
    let frame = (s.state_frame_begin)(storage.as_mut_ptr());
    let _ = crate::network_lifecycle::network_background_loop(s, frame);
    (s.state_frame_end)(std::ptr::null_mut(), frame);
}

/// `AI::Rescan()` for Rust windows, running inside a session script frame.
pub fn rescan_ai() {
    let s = crate::command_post::session();
    let mut storage = MaybeUninit::<FrameStorage>::uninit();
    let frame = (s.state_frame_begin)(storage.as_mut_ptr());
    let _: Outcome = Session::new(s, frame).script(crate::ai::rescan);
    (s.state_frame_end)(std::ptr::null_mut(), frame);
}

/// `Game::Rescan()` for Rust windows, running inside a session script frame.
pub fn rescan_game() {
    let s = crate::command_post::session();
    let mut storage = MaybeUninit::<FrameStorage>::uninit();
    let frame = (s.state_frame_begin)(storage.as_mut_ptr());
    let _: Outcome = Session::new(s, frame).script(crate::game::rescan);
    (s.state_frame_end)(std::ptr::null_mut(), frame);
}

/// `SwitchToMode`, for a window: at once, and not with the next game loop as after
/// [`set_switch_mode`]. It frees all windows, the caller's too. An exception ends the game, as no
/// click lets one pass.
pub fn switch_to_mode(new_mode: SwitchMode) {
    crate::window::rust_window::assert_none_borrowed();
    let s = crate::command_post::session();
    let mut storage = MaybeUninit::<FrameStorage>::uninit();
    let frame = (s.state_frame_begin)(storage.as_mut_ptr());
    // The frame itself tells its end whether there is an exception.
    let _: Outcome = Session::new(s, frame).switch_to_mode(new_mode);
    (s.state_frame_end)(std::ptr::null_mut(), frame);
}

/// [`Session::switch_to_mode`] for `SwitchToMode` of a fixture (`session-console.cpp`).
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
}

/// A game that can be paused, for the tests of windows.
#[cfg(any(test, feature = "test-kit"))]
pub mod fixture {
    use crate::command_type::{CommandFlag, CommandFlags, CommandType};
    use crate::game_state::ServiceSlot;
    use crate::map::MapStorage;
    use crate::services::{CommandCost, CommandCostServices, CommandCostStorage, CommandServices};
    use crate::test_tables::{const_true1, noop1, noop2};

    static COMMANDS: ServiceSlot<CommandServices> = ServiceSlot::null();

    #[expect(unsafe_code, reason = "reads the slot of this module")]
    extern "C" fn command() -> &'static CommandServices {
        // SAFETY: `install_pausing` put a leaked table there before it bound this function.
        unsafe { COMMANDS.table() }
    }
    extern "C" fn session() -> &'static super::Services {
        const SESSION: super::Services = super::Services {
            company: &COMPANY,
            ..crate::test_tables::SESSION
        };
        &SESSION
    }
    const FINANCE: crate::company::FinanceServices = crate::test_tables::FINANCE;
    const COMPANY: crate::company::Services = crate::company::Services {
        finance: &FINANCE,
        ..crate::test_tables::COMPANY
    };
    extern "C" fn company() -> *const crate::company::Services {
        const TABLE: &crate::company::Services = &COMPANY;
        TABLE
    }

    /// `CMD_PAUSE` in `misc_cmd.h`.
    extern "C" fn command_flags(_: u8) -> u16 {
        CommandFlags::from_element(CommandFlag::Server)
            .with(CommandFlags::from_element(CommandFlag::NoEst))
            .base()
    }
    extern "C" fn command_type(_: u8) -> u8 {
        CommandType::ServerSetting.to_underlying()
    }

    /// The results stand for themselves: each succeeds and costs nothing.
    extern "C" fn construct(storage: *mut CommandCostStorage) -> *mut CommandCost {
        storage.cast()
    }
    extern "C" fn money(_: *const CommandCost) -> i64 {
        0
    }
    const COSTS: CommandCostServices = CommandCostServices {
        construct,
        destroy: noop1,
        money,
        move_cost: noop2,
        success: const_true1,
        zero: noop1,
        ..crate::test_tables::COMMAND_COSTS
    };

    /// Bind the tables through which a single-player game posts and runs `CmdPause`, for the rest
    /// of the process.
    pub fn install_pausing() {
        let shared = Box::leak(Box::new(crate::services::Services {
            map: Box::leak(Box::new(MapStorage::EMPTY)),
            ..crate::test_tables::SHARED
        }));
        COMMANDS.exchange(Box::leak(Box::new(CommandServices {
            command_flags,
            command_type,
            command_valid: const_true1,
            company,
            cost: &COSTS,
            finance: &FINANCE,
            shared,
            ..crate::test_tables::COMMANDS
        })));
        crate::command_post::bind(Box::leak(Box::new(crate::command_post::Services {
            command,
            session,
            ..crate::test_tables::COMMAND_POST
        })));
        crate::settings_table::openttd_rust_settings_bind(Box::leak(Box::new(
            crate::settings_table::Services {
                company: &COMPANY,
                ..crate::settings_table::Services::TEST_TABLE
            },
        )));
    }
}

#[cfg(test)]
mod evidence_tests;
