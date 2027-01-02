/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functions to generate a map (`genworld.cpp`), the constants of `genworld.h`,
//! generation progress state (`genworld_gui.cpp`), and `GenerateClearTile` (`clear_cmd.cpp`).
//!
//! Entry contract: the game-state mutex is held, except inside a progress call or a callback,
//! which may yield it; the tables a [`WorldServices`] names are live for the process; `frame`
//! is the native frame of the generation in progress. Native map storage, windows and scripts
//! stay behind the table's leaves and frame services; every frame service that can throw
//! catches into the frame and returns false. `GenWorldInfo`, `GenWorldStatus`,
//! `LAST_DEDICATED_PERCENT` and `_generating_world` are process-wide cells: each access is one
//! load or store and ends before a progress call or callback.
use crate::backup_type::CompanyBackup;
use crate::bitmath_func::gb;
use crate::clear_map::{ClearGround, ClearTile};
use crate::company_func::set_current_company;
use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::direction_type::DiagDirection;
use crate::game_state::GameState;
use crate::gfx_func::cursor::set_mouse_cursor_busy;
use crate::gfx_func::load_string_width_table;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::gfx_type::FontSizes;
use crate::landscape_generation;
use crate::network::network_dedicated;
use crate::openttd::{GameMode, SwitchMode};
use crate::random_func;
use crate::script_instance::ScriptUnwind;
use crate::services_assert::native_assert;
use crate::session::OpenTTDSessionFrame;
use crate::settings_type::{settings_game, settings_newgame};
use crate::sprites::{PAL_NONE, SPR_CURSOR_ZZZ};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_GENERATION_CLEARING_TILES, STR_GENERATION_LAND_INDUSTRY_GENERATION,
    STR_GENERATION_LANDSCAPE_GENERATION, STR_GENERATION_OBJECT_GENERATION,
    STR_GENERATION_PREPARING_GAME, STR_GENERATION_PREPARING_SCRIPT,
    STR_GENERATION_PREPARING_TILELOOP, STR_GENERATION_RIVER_GENERATION,
    STR_GENERATION_SETTINGUP_GAME, STR_GENERATION_TOWN_GENERATION, STR_GENERATION_TREE_GENERATION,
    STR_GENERATION_WATER_INDUSTRY_GENERATION, STR_GENERATION_WORLD_GENERATION, STR_NULL,
};
use crate::tile_type::{DEF_SNOWLINE_HEIGHT, MAX_MAP_HEIGHT_LIMIT, TileType};
use crate::tilehighlight_type::HighLightStyle;
use crate::timer_game_tick::{set_tick_counter, tick_counter};
use crate::viewport::mark_tile_dirty_by_tile;
use crate::viewport::movement::scroll_main_window_to_tile;
use crate::viewport::placing::{reset_object_to_place, set_object_to_place};
use crate::window::installed::{
    clear_error_messages, setup_colours_and_initial_window, show_first_error,
    show_generate_world_progress, show_vital_windows, unshow_critical_error,
};
use crate::window::opening::{close_all_non_vital_windows, reset_window_system};
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::Cell;

/// Constants related to world generation (`LandscapeGenerator : uint8_t`). Order of these
/// enums has to be the same as in `lang/english.txt`. Otherwise you will get inconsistent
/// behaviour.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LandscapeGenerator(u8);
crate::enum_type::impl_underlying!(LandscapeGenerator, u8; from_underlying);
impl LandscapeGenerator {
    /// The original landscape generator
    pub const LG_ORIGINAL: Self = Self(0);
    /// `TerraGenesis` Perlin landscape generator
    pub const LG_TERRAGENESIS: Self = Self(1);
}

/// Create a new random seed
pub const GENERATE_NEW_SEED: u32 = u32::MAX;

/// Modes for `GenerateWorld` (`GenWorldMode : uint8_t`).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GenWorldMode(u8);
crate::enum_type::impl_underlying!(GenWorldMode, u8; #[cfg(feature = "native-test-support")] from_underlying);
impl GenWorldMode {
    /// Generate a map for a new game
    pub const GWM_NEWGAME: Self = Self(0);
    /// Generate an empty map (sea-level)
    pub const GWM_EMPTY: Self = Self(1);
    /// Generate a random map for SE
    pub const GWM_RANDOM: Self = Self(2);
    /// Generate a newgame from a heightmap
    pub const GWM_HEIGHTMAP: Self = Self(3);
}

/// Value for custom terrain type in difficulty settings.
pub const CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY: u32 = 5;

/// Value for custom sea level in difficulty settings.
pub const CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY: u32 = 4;

/// Minimum percentage a user can specify for custom sea level.
pub const CUSTOM_SEA_LEVEL_MIN_PERCENTAGE: u32 = 1;
/// Maximum percentage a user can specify for custom sea level.
pub const CUSTOM_SEA_LEVEL_MAX_PERCENTAGE: u32 = 90;

/// `TgenSmoothness`: smoothness presets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TgenSmoothness(u8);
crate::enum_type::impl_underlying!(TgenSmoothness, u8; to_underlying);
impl TgenSmoothness {
    /// First smoothness value.
    pub const TGEN_SMOOTHNESS_BEGIN: Self = Self(0);
    /// Used to iterate.
    pub const TGEN_SMOOTHNESS_END: Self = Self(4);
}

/// Original map height limit.
pub const MAP_HEIGHT_LIMIT_ORIGINAL: u32 = 15;

/// When map height limit is auto, make this the lowest possible map height limit.
pub const MAP_HEIGHT_LIMIT_AUTO_MINIMUM: u32 = 30;
/// When map height limit is auto, the map height limit will be the highest peak plus this
/// value.
pub const MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM: u32 = 15;

/// Procedure called when the genworld process finishes: a native `GWDoneProc`, or a Rust
/// one that runs in its own session frame.
#[derive(Clone, Copy)]
pub(crate) enum GWDoneProc {
    /// A native procedure, which may throw and is called through the frame.
    Native(extern "C-unwind" fn()),
    /// A Rust procedure of the session, such as `MakeNewGameDone`.
    Session(fn(&crate::session::Session<'_>) -> crate::session::Outcome),
}
/// Called when genworld is aborted.
pub type GWAbortProc = extern "C" fn();

/// Enum for the modes we can generate in (`genworld_gui.cpp::GenerateLandscapeWindowMode : uint8_t`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerateLandscapeWindowMode(u8);
crate::enum_type::impl_underlying!(GenerateLandscapeWindowMode, u8);
impl GenerateLandscapeWindowMode {
    /// Generate new game.
    pub const GLWM_GENERATE: Self = Self(0);
    /// Load from heightmap.
    pub const GLWM_HEIGHTMAP: Self = Self(1);
    /// Generate flat land.
    pub const GLWM_SCENARIO: Self = Self(2);
}

/// Current stage of world generation process (`GenWorldProgress : uint8_t`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenWorldProgress(u8);
crate::enum_type::impl_underlying!(GenWorldProgress, u8);
impl GenWorldProgress {
    /// Initialize/allocate the map, start economy
    pub const GWP_MAP_INIT: Self = Self(0);
    /// Create the landscape
    pub const GWP_LANDSCAPE: Self = Self(1);
    /// Create the rivers
    pub const GWP_RIVER: Self = Self(2);
    /// Make rough and rocky areas
    pub const GWP_ROUGH_ROCKY: Self = Self(3);
    /// Generate towns
    pub const GWP_TOWN: Self = Self(4);
    /// Generate industries
    pub const GWP_LAND_INDUSTRY: Self = Self(5);
    /// Generate industries
    pub const GWP_WATER_INDUSTRY: Self = Self(6);
    /// Generate objects (radio tower, light houses)
    pub const GWP_OBJECT: Self = Self(7);
    /// Generate trees
    pub const GWP_TREE: Self = Self(8);
    /// Initialize the game
    pub const GWP_GAME_INIT: Self = Self(9);
    /// Runs the tile loop 1280 times to make snow etc
    pub const GWP_RUNTILELOOP: Self = Self(10);
    /// Runs the game script at most 2500 times, or when ever the script sleeps
    pub const GWP_RUNSCRIPT: Self = Self(11);
    /// Really prepare to start the game
    pub const GWP_GAME_START: Self = Self(12);
    /// Number of stages
    pub const GWP_CLASS_COUNT: Self = Self(13);
}

/// `_generation_class_table`: display string of each world generation stage.
pub const GENERATION_CLASS_TABLE: [StringID;
    GenWorldProgress::GWP_CLASS_COUNT.to_underlying() as usize] = [
    STR_GENERATION_WORLD_GENERATION,
    STR_GENERATION_LANDSCAPE_GENERATION,
    STR_GENERATION_RIVER_GENERATION,
    STR_GENERATION_CLEARING_TILES,
    STR_GENERATION_TOWN_GENERATION,
    STR_GENERATION_LAND_INDUSTRY_GENERATION,
    STR_GENERATION_WATER_INDUSTRY_GENERATION,
    STR_GENERATION_OBJECT_GENERATION,
    STR_GENERATION_TREE_GENERATION,
    STR_GENERATION_SETTINGUP_GAME,
    STR_GENERATION_PREPARING_TILELOOP,
    STR_GENERATION_PREPARING_SCRIPT,
    STR_GENERATION_PREPARING_GAME,
];

/// `GenWorldStatus`: current progress counters of world generation.
struct GenWorldStatus {
    percent: Cell<u32>,
    cls: Cell<StringID>,
    current: Cell<u32>,
    total: Cell<u32>,
}

static GEN_WORLD_STATUS: GameState<GenWorldStatus> = GameState::new(GenWorldStatus {
    percent: Cell::new(0),
    cls: Cell::new(STR_NULL),
    current: Cell::new(0),
    total: Cell::new(0),
});

/// `last_percent` of `_SetGeneratingWorldProgress` when `_network_dedicated` is set.
static LAST_DEDICATED_PERCENT: GameState<Cell<u32>> = GameState::new(Cell::new(0));

impl GenWorldStatus {
    #[expect(
        unsafe_code,
        reason = "the module's contract: serialized access to a static of cells"
    )]
    fn get() -> &'static Self {
        // SAFETY: The module's contract: the game-state mutex serializes every access, and
        // each cell is read or written by value.
        unsafe { &*GEN_WORLD_STATUS.get() }
    }
}

/// The process-wide `last_percent` cell for dedicated-server progress logging.
#[expect(
    unsafe_code,
    reason = "the module's contract: serialized access to a static cell"
)]
fn last_dedicated_percent() -> &'static Cell<u32> {
    // SAFETY: The module's contract.
    unsafe { &*LAST_DEDICATED_PERCENT.get() }
}

/// Snapshot `(percent, cls, current, total)` of `GenWorldStatus` for `GenerateProgressWindow`.
#[must_use]
pub fn gen_world_status() -> (u32, StringID, u32, u32) {
    let status = GenWorldStatus::get();
    (
        status.percent.get(),
        status.cls.get(),
        status.current.get(),
        status.total.get(),
    )
}

/// Test/fixture progress observer: `(is_set, cls, total) -> abort (0/1)`.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) type ProgressObserver = extern "C" fn(u8, u8, u32) -> u8;

#[cfg(any(test, feature = "native-test-support"))]
static PROGRESS_OBSERVER: GameState<Cell<Option<ProgressObserver>>> =
    GameState::new(Cell::new(None));

/// Install or clear the test/fixture generation progress observer.
#[cfg(any(test, feature = "native-test-support"))]
#[expect(
    unsafe_code,
    reason = "the module's contract: serialized access to a static cell"
)]
pub(crate) fn set_progress_observer(observer: Option<ProgressObserver>) {
    // SAFETY: The module's contract; access is by value through `Cell`.
    unsafe { (*PROGRESS_OBSERVER.get()).set(observer) };
}

/// Run the installed test/fixture progress observer, if any. Returns `true` to abort.
#[cfg(any(test, feature = "native-test-support"))]
#[expect(
    unsafe_code,
    reason = "the module's contract: serialized access to a static cell"
)]
fn observe_progress(is_set: bool, cls: GenWorldProgress, total: u32) -> bool {
    // SAFETY: The module's contract; the function pointer is copied out before calling.
    let observer = unsafe { (*PROGRESS_OBSERVER.get()).get() };
    observer.is_some_and(|f| f(u8::from(is_set), cls.to_underlying(), total) != 0)
}

/// `PrepareGenerateWorldProgress`: initializes the progress counters to the starting point.
pub(crate) fn prepare_generate_world_progress() {
    let status = GenWorldStatus::get();
    status.cls.set(STR_GENERATION_WORLD_GENERATION);
    status.current.set(0);
    status.total.set(0);
    status.percent.set(0);
}

/// `_SetGeneratingWorldProgress`: update progress counters, log on dedicated servers, or mark the
/// modal progress window dirty and yield the game loop.
fn set_generating_world_progress_step(
    cls: GenWorldProgress,
    progress: u32,
    total: u32,
) -> Result<(), Failure> {
    const PERCENT_TABLE: [u32; GenWorldProgress::GWP_CLASS_COUNT.to_underlying() as usize + 1] =
        [0, 5, 14, 17, 20, 40, 55, 60, 65, 80, 85, 95, 99, 100];
    let cls_idx = usize::from(cls.to_underlying());
    native_assert!(cls_idx < usize::from(GenWorldProgress::GWP_CLASS_COUNT.to_underlying()));

    /* Check if we really are generating the world.
     * For example, placing trees via the SE also calls this function, but
     * shouldn't try to update the progress.
     */
    if !crate::progress::has_modal_progress() {
        return Ok(());
    }

    if is_generating_world_aborted() {
        return Err(handle_generating_world_abortion());
    }

    let status = GenWorldStatus::get();
    if total == 0 {
        native_assert!(status.cls.get() == GENERATION_CLASS_TABLE[cls_idx]);
        status
            .current
            .set(status.current.get().wrapping_add(progress));
        native_assert!(status.current.get() <= status.total.get());
    } else {
        status.cls.set(GENERATION_CLASS_TABLE[cls_idx]);
        status.current.set(progress);
        status.total.set(total);
        status.percent.set(PERCENT_TABLE[cls_idx]);
    }

    /* Percentage is about the number of completed tasks, so 'current - 1' */
    let current = status.current.get();
    let percent = PERCENT_TABLE[cls_idx].wrapping_add(
        (PERCENT_TABLE[cls_idx + 1] - PERCENT_TABLE[cls_idx]).wrapping_mul(if current == 0 {
            0
        } else {
            current - 1
        }) / status.total.get(),
    );
    status.percent.set(percent);

    if network_dedicated() {
        let last = last_dedicated_percent();
        let mut last_percent = last.get();

        /* Never display 0% */
        if percent == 0 {
            return Ok(());
        }
        /* Reset if percent is lower than the last recorded */
        if percent < last_percent {
            last_percent = 0;
            last.set(0);
        }
        /* Display every 5%, but 6% is also very valid.. just not smaller steps than 5% */
        if !percent.is_multiple_of(5) && percent <= last_percent.wrapping_add(5) {
            return Ok(());
        }
        /* Never show steps smaller than 2%, even if it is a mod 5% */
        if percent <= last_percent.wrapping_add(2) {
            return Ok(());
        }

        debug!(net, 3, "Map generation percentage complete: {}", percent);
        last.set(percent);

        return Ok(());
    }

    crate::window_func::set_window_dirty(
        WindowClass::WC_MODAL_PROGRESS,
        WindowNumber::from_base(0),
    );

    crate::video_driver::instance().game_loop_pause();
    Ok(())
}

/// `SetGeneratingWorldProgress`: set the total of a stage of the world generation.
///
/// Warning: this function isn't clever. Don't go from class 4 to 3. Go upwards, always.
/// Also, progress works if total is zero, total works if progress is zero.
pub(crate) fn set_generating_world_progress(
    cls: GenWorldProgress,
    total: u32,
) -> Result<(), Failure> {
    #[cfg(any(test, feature = "native-test-support"))]
    if observe_progress(true, cls, total) {
        return Err(Failure::Abort);
    }
    if total == 0 {
        return Ok(());
    }

    set_generating_world_progress_step(cls, 0, total)
}

/// `IncreaseGeneratingWorldProgress`: increases the current stage of the world generation with one.
///
/// Warning: this function isn't clever. Don't go from class 4 to 3. Go upwards, always.
/// Also, progress works if total is zero, total works if progress is zero.
pub(crate) fn increase_generating_world_progress(cls: GenWorldProgress) -> Result<(), Failure> {
    #[cfg(any(test, feature = "native-test-support"))]
    if observe_progress(false, cls, 0) {
        return Err(Failure::Abort);
    }
    /* In fact the param 'class' isn't needed.. but for some security reasons, we want it around */
    set_generating_world_progress_step(cls, 1, 0)
}

/// Properties of current genworld process
struct GenWorldInfo {
    /// Whether to abort the thread ASAP
    abort: Cell<bool>,
    /// What mode are we making a world in
    mode: Cell<GenWorldMode>,
    /// The `local_company` before generating
    lc: Cell<CompanyID>,
    /// X-size of the map
    size_x: Cell<u32>,
    /// Y-size of the map
    size_y: Cell<u32>,
    /// Proc that is called when done (can be `None`)
    proc: Cell<Option<GWDoneProc>>,
    /// Proc that is called when aborting (can be `None`)
    abortp: Cell<Option<GWAbortProc>>,
}
/// `GenWorldInfo`'s static members.
static GEN_WORLD_INFO: GameState<GenWorldInfo> = GameState::new(GenWorldInfo {
    abort: Cell::new(false),
    mode: Cell::new(GenWorldMode::GWM_NEWGAME),
    lc: Cell::new(CompanyID::from_base(0)),
    size_x: Cell::new(0),
    size_y: Cell::new(0),
    proc: Cell::new(None),
    abortp: Cell::new(None),
});
impl GenWorldInfo {
    /// The process-wide record.
    #[allow(
        unsafe_code,
        reason = "the module's contract: serialized access to a static of cells"
    )]
    fn get() -> &'static Self {
        // SAFETY: The module's contract: the game-state mutex serializes every access, and
        // each cell is read or written by value.
        unsafe { &*GEN_WORLD_INFO.get() }
    }
}

/// `_generating_world`: whether we are generating the map or not.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_generating_world")]
static GENERATING_WORLD: GameState<bool> = GameState::new(false);
/// `_generating_world`.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn generating() -> bool {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { GENERATING_WORLD.get().read() }
}
/// `_generating_world = value`.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_generating(value: bool) {
    // SAFETY: As for the load.
    unsafe { GENERATING_WORLD.get().write(value) }
}

/// Run `body` while `_generating_world` is true.
pub(crate) fn while_generating<T>(body: impl FnOnce() -> T) -> T {
    let old_generating_world = generating();
    set_generating(true);
    let result = body();
    set_generating(old_generating_world);
    result
}

/// The native frame of one `_GenerateWorld`: its `Backup<CompanyID>`, its exception and the
/// native storage of each phase.
#[repr(C)]
pub struct OpenTTDWorldFrame {
    _private: [u8; 0],
}

/// The native results of `GenerateObjects`' `CmdBuildObject` calls.
#[repr(C)]
pub struct ObjectCall {
    /// The command's result.
    pub out: *mut crate::services::CommandCost,
    /// Its scratch result.
    pub tmp: *mut crate::services::CommandCost,
    /// Its auxiliary result.
    pub aux: *mut crate::services::CommandCost,
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The tables, native leaves and frame services of world generation.
    "OpenTTDWorldServices" ["genworld"] => pub struct WorldServices {
        /// The native `GWDoneProc` `proc()`, in the frame.
        pub callback: extern "C" fn(*mut OpenTTDWorldFrame, extern "C-unwind" fn()) -> bool,
        /// `StartupEngines`' table.
        pub engines: *const crate::engine::Services,
        /// `GenerateIndustries`' table.
        pub industry: *const crate::industry::Services,
        /// The landscape generation table.
        pub landscape: *const crate::landscape_generation::GenerationServices,
        /// Build `GenerateObjects`' results in the frame.
        pub object_begin: extern "C" fn(*mut OpenTTDWorldFrame) -> ObjectCall,
        /// Release `GenerateObjects`' results.
        pub object_end: extern "C" fn(*mut OpenTTDWorldFrame),
        /// `GenerateObjects`' table.
        pub objects: *const crate::objects::ObjectServices,
        /// The frame's exception slot, for the Game Script core's frames.
        pub script_unwind: extern "C" fn(*mut OpenTTDWorldFrame) -> *mut ScriptUnwind,
        /// Release the session frame, moving its exception to the frame.
        pub session_end: extern "C" fn(*mut OpenTTDWorldFrame) -> bool,
        /// Build a session frame in the frame, for a Rust `GWDoneProc` or `SwitchToMode`.
        pub session_frame: extern "C" fn(*mut OpenTTDWorldFrame) -> *mut OpenTTDSessionFrame,
        /// `GenerateTowns`' table.
        pub town: *const crate::town::founding::FoundingServices,
        /// Build `GenerateTowns`' road command context in the frame.
        pub town_begin:
            extern "C" fn(*mut OpenTTDWorldFrame) -> *const crate::road_cmd::CommandContext,
        /// Release `GenerateTowns`' road command context.
        pub town_end: extern "C" fn(*mut OpenTTDWorldFrame),
    }
}
impl WorldServices {
    /// The engines' table.
    #[expect(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    pub(crate) fn engines(&self) -> &crate::engine::Services {
        // SAFETY: The module's contract.
        unsafe { &*self.engines }
    }
    /// The industries' table.
    #[expect(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    pub(crate) fn industry(&self) -> &crate::industry::Services {
        // SAFETY: The module's contract.
        unsafe { &*self.industry }
    }
    /// The landscape generation table.
    #[expect(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    pub(crate) fn landscape(&self) -> &landscape_generation::GenerationServices {
        // SAFETY: The module's contract.
        unsafe { &*self.landscape }
    }
    /// The shared table.
    #[expect(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: The module's contract.
        unsafe { &*self.landscape().shared }
    }
}

/// A world-generation abort or a native exception held by the native frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// World generation was aborted.
    Abort,
    /// A native exception, in the frame.
    Native,
}
/// A frame service's success: `Err` when it caught an exception into the frame.
fn native(success: bool) -> Result<(), Failure> {
    if success {
        Ok(())
    } else {
        Err(Failure::Native)
    }
}

/// `SetObjectToPlace(SPR_CURSOR_ZZZ, PAL_NONE, HT_NONE, WC_MAIN_WINDOW, 0)`.
fn place_cursor() {
    set_object_to_place(
        SPR_CURSOR_ZZZ,
        PAL_NONE,
        HighLightStyle::HT_NONE,
        WindowClass::WC_MAIN_WINDOW,
        WindowNumber::from_base(0),
    );
}

/// Generation is done; show windows again and delete the progress window.
fn cleanup_generation() {
    set_generating(false);

    set_mouse_cursor_busy(false);
    crate::progress::set_modal_progress(false);
    let info = GenWorldInfo::get();
    info.proc.set(None);
    info.abortp.set(None);

    crate::window_func::close_window_by_class(
        crate::window_type::WindowClass::WC_MODAL_PROGRESS,
        0,
    );
    show_first_error();
    mark_whole_screen_dirty();
}

/// The internal, real, generate function. It returns false when its frame holds a native
/// exception, which the session frame then holds.
#[inline(never)]
#[expect(
    unsafe_code,
    reason = "the module's contract: the generation tables and their callees' native storage"
)]
#[allow(
    clippy::too_many_lines,
    reason = "the original's one body, with its try and catch"
)]
#[allow(
    clippy::if_not_else,
    reason = "the original's `if (!landscape_generated) .. else ..` order"
)]
pub(crate) fn _generate_world(session: &crate::session::Session<'_>) -> crate::session::Outcome {
    let parent = session.services();
    let s = session.world();
    /* Make sure everything is done via OWNER_NONE. */
    let mut cur_company = CompanyBackup::with(CompanyID::OWNER_NONE);
    let mut storage = std::mem::MaybeUninit::<crate::session::WorldFrameStorage>::uninit();
    let frame = (parent.world_frame_begin)(storage.as_mut_ptr());
    let info = GenWorldInfo::get();

    let result = (|| -> Result<(), Failure> {
        set_generating(true);
        if network_dedicated() {
            debug!(net, 3, "Generating map, please wait...");
        }
        /* Set the Random() seed to generation_seed so we produce the same map with the same seed */
        let seed = settings_game().game_creation.generation_seed.get();
        // SAFETY: `SetSeed` only stores to the randomizer.
        unsafe { random_func::with_random_stream(|random| random.set_seed(seed)) };
        set_generating_world_progress(GenWorldProgress::GWP_MAP_INIT, 2)?;
        place_cursor();
        crate::script_object::initialize_randomizers();

        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_ENTER_GAMELOOP,
            false,
        );

        increase_generating_world_progress(GenWorldProgress::GWP_MAP_INIT)?;
        /* Must start economy early because of the costs. */
        crate::company::startup_economy(parent.company());
        if !crate::town::policy::check_town_road_types() {
            return Err(handle_generating_world_abortion());
        }

        let mut landscape_generated = false;

        /* Don't generate landscape items when in the scenario editor. */
        if info.mode.get() != GenWorldMode::GWM_EMPTY {
            // SAFETY: The module's contract.
            landscape_generated =
                unsafe { landscape_generation::generate_landscape(s.landscape, info.mode.get()) }?;
        }

        if !landscape_generated {
            set_generating_world_progress(GenWorldProgress::GWP_OBJECT, 1)?;

            let settings = settings_game();
            /* Make sure the tiles at the north border are void tiles if needed. */
            if settings.construction.freeform_edges.get() {
                let view = crate::map_func::World::new(parent.shared());
                let map = view.dimensions;
                for x in 0..map.size_x() {
                    crate::void_map::make_void(&view, map.tile_xy(x, 0), || {
                        settings.construction.freeform_edges.get()
                    });
                }
                for y in 0..view.size_y() {
                    crate::void_map::make_void(&view, map.tile_xy(0, y), || {
                        settings.construction.freeform_edges.get()
                    });
                }
            }

            /* Make the map the height of the setting */
            if crate::session::game_mode() != GameMode::GM_MENU {
                // SAFETY: The module's contract.
                unsafe {
                    landscape_generation::flat_empty_world(
                        s.landscape,
                        settings.game_creation.se_flat_world_height.get(),
                    );
                }
            }

            // SAFETY: The module's contract.
            unsafe { landscape_generation::convert_ground_tiles_into_water_tiles(s.landscape) };
            crate::map_func::World::new(parent.shared()).count_land_tiles();
            increase_generating_world_progress(GenWorldProgress::GWP_OBJECT)?;

            settings
                .game_creation
                .snow_line_height
                .set(DEF_SNOWLINE_HEIGHT);
        } else {
            generate_clear_tile(s.shared())?;
            crate::map_func::World::new(parent.shared()).count_land_tiles();

            /* Only generate towns, tree and industries in newgame mode. */
            if crate::session::game_mode() != GameMode::GM_EDITOR {
                let road = (s.town_begin)(frame);
                // SAFETY: The module's contract; `road` lives until `town_end`.
                let generated = unsafe {
                    crate::town::founding::generate_towns(
                        crate::town::founding::FoundTownContext { s: s.town, road },
                        settings_game().economy.town_layout.get(),
                        None,
                    )
                };
                (s.town_end)(frame);
                if !generated? {
                    return Err(handle_generating_world_abortion());
                }

                crate::industry::generate_industries(s.industry())?;

                let call = (s.object_begin)(frame);
                // SAFETY: The module's contract; the results live until `object_end`.
                let generated = unsafe {
                    crate::objects::generate_objects(s.objects, call.out, call.tmp, call.aux)
                };
                (s.object_end)(frame);
                generated?;

                let landscape = s.landscape();
                // SAFETY: The module's contract.
                unsafe { crate::trees::generate(landscape.trees, landscape.shared) }?;
            }
        }

        /* These are probably pointless when inside the scenario editor. */
        set_generating_world_progress(GenWorldProgress::GWP_GAME_INIT, 3)?;
        crate::company::startup_companies();
        increase_generating_world_progress(GenWorldProgress::GWP_GAME_INIT)?;
        crate::engine::startup_engines(s.engines());
        increase_generating_world_progress(GenWorldProgress::GWP_GAME_INIT)?;
        crate::disaster::startup_disasters();
        set_generating(false);

        native(crate::game::start_new((s.script_unwind)(frame)).is_ok())?;

        /* No need to run the tile loop in the scenario editor. */
        if info.mode.get() != GenWorldMode::GWM_EMPTY {
            set_generating_world_progress(GenWorldProgress::GWP_RUNTILELOOP, 0x500)?;
            for _ in 0..0x500 {
                landscape_generation::run_tile_loop(s.landscape());
                set_tick_counter(tick_counter().wrapping_add(1));
                increase_generating_world_progress(GenWorldProgress::GWP_RUNTILELOOP)?;
            }

            if crate::session::game_mode() != GameMode::GM_EDITOR
                && !crate::game::instance().is_null()
            {
                set_generating_world_progress(GenWorldProgress::GWP_RUNSCRIPT, 2500)?;
                set_generating(true);
                for _ in 0..2500 {
                    native(crate::game::game_loop((s.script_unwind)(frame)).is_ok())?;
                    increase_generating_world_progress(GenWorldProgress::GWP_RUNSCRIPT)?;
                    if crate::script_instance::is_sleeping(crate::game::instance()) {
                        break;
                    }
                }
                set_generating(false);
            }
        }

        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
            false,
        );

        reset_object_to_place();
        cur_company.trash();
        // `_current_company = _local_company = GenWorldInfo::lc`.
        let company = parent.company();
        (company.shared.set_local_company_id)(info.lc.get().base());
        set_current_company(info.lc.get());
        /* Show all vital windows again, because we have hidden them. */
        if crate::session::game_mode() != GameMode::GM_MENU {
            show_vital_windows();
        }

        set_generating_world_progress(GenWorldProgress::GWP_GAME_START, 1)?;
        /* Call any callback */
        match info.proc.get() {
            Some(GWDoneProc::Native(proc)) => native((s.callback)(frame, proc))?,
            Some(GWDoneProc::Session(proc)) => {
                let call = (s.session_frame)(frame);
                let _ = proc(&crate::session::Session::new(parent, call));
                native((s.session_end)(frame))?;
            }
            None => {}
        }
        increase_generating_world_progress(GenWorldProgress::GWP_GAME_START)?;

        cleanup_generation();

        crate::window::installed::show_newgrf_error();

        if network_dedicated() {
            debug!(net, 3, "Map generated, starting game");
        }
        debug!(
            desync,
            1,
            "new_map: {:08x}",
            settings_game().game_creation.generation_seed.get()
        );

        if crate::debug::level(|l| l.desync) > 0 {
            crate::session::save_desync_game();
        }
        Ok(())
    })();
    let result = match result {
        Ok(()) => 0,
        Err(Failure::Native) => 2,
        Err(Failure::Abort) => 'catch: {
            cleanup_generation();

            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
                true,
            );
            if cur_company.is_valid() {
                cur_company.restore();
            }

            if network_dedicated() {
                /* Exit the game to prevent a return to main menu.  */
                debug!(net, 0, "Generating map failed; closing server");
                crate::openttd::set_exit_game(true);
            } else {
                let call = (s.session_frame)(frame);
                let _ = crate::session::Session::new(parent, call)
                    .switch_to_mode(crate::session::switch_mode());
                if !(s.session_end)(frame) {
                    break 'catch 2;
                }
            }
            1
        }
    };
    crate::session::complete((parent.world_frame_end)(session.frame(), frame, result))
}

/// Set here the function, if any, that you want to be called when landscape generation is
/// done.
pub(crate) fn generate_world_set_callback(proc: Option<GWDoneProc>) {
    GenWorldInfo::get().proc.set(proc);
}

/// Set here the function, if any, that you want to be called when landscape generation is
/// aborted.
pub(crate) fn generate_world_set_abort_callback(proc: Option<GWAbortProc>) {
    GenWorldInfo::get().abortp.set(proc);
}

/// The registered `GenWorldInfo::abortp`, for a test's progress call that aborts.
#[cfg(test)]
pub(crate) fn abortp() -> Option<GWAbortProc> {
    GenWorldInfo::get().abortp.get()
}

/// Initializes the abortion process (`AbortGeneratingWorld`).
pub fn abort_generating_world() {
    GenWorldInfo::get().abort.set(true);
}

/// Is the generation being aborted? Returns the 'aborted' status (`IsGeneratingWorldAborted`).
#[must_use]
pub fn is_generating_world_aborted() -> bool {
    GenWorldInfo::get().abort.get() || crate::openttd::exit_game()
}

/// Reset the abort flag between cases in unit tests.
#[cfg(test)]
pub(crate) fn clear_abort_for_test() {
    GenWorldInfo::get().abort.set(false);
}

/// Really handle the abortion, i.e. clean up some of the mess (`HandleGeneratingWorldAbortion`).
pub(crate) fn handle_generating_world_abortion() -> Failure {
    /* Clean up - in SE create an empty map, otherwise, go to intro menu */
    crate::session::set_switch_mode(if crate::session::game_mode() == GameMode::GM_EDITOR {
        SwitchMode::SM_EDITOR
    } else {
        SwitchMode::SM_MENU
    });

    if let Some(abortp) = GenWorldInfo::get().abortp.get() {
        abortp();
    }

    Failure::Abort
}

/// `GenerateWorld`'s automatic height limit and new seed.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint result of std::max(.., std::min(..)) stored to the uint8_t map_height_limit"
)]
fn store_automatic_settings(session: &crate::session::Session<'_>) {
    let shared = session.services().shared();
    let settings = settings_game();
    let info = GenWorldInfo::get();
    if settings.construction.map_height_limit.get() == 0 {
        let estimated_height = if info.mode.get() == GenWorldMode::GWM_EMPTY
            && crate::session::game_mode() != GameMode::GM_MENU
        {
            u32::from(settings.game_creation.se_flat_world_height.get())
        } else if info.mode.get() == GenWorldMode::GWM_HEIGHTMAP {
            u32::from(settings.game_creation.heightmap_height.get())
        } else if settings.game_creation.land_generator.get() == LandscapeGenerator::LG_TERRAGENESIS
        {
            crate::tgp::get_estimation_tgp_map_height(shared)
        } else {
            0
        };

        settings.construction.map_height_limit.set(
            MAP_HEIGHT_LIMIT_AUTO_MINIMUM.max(
                MAX_MAP_HEIGHT_LIMIT
                    .min(estimated_height.wrapping_add(MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM)),
            ) as u8,
        );
    }

    if settings.game_creation.generation_seed.get() == GENERATE_NEW_SEED {
        settings
            .game_creation
            .generation_seed
            .set(random_func::interactive_random());
    }
}

/// Generate a world of `mode` (see [`GenWorldMode`]) at `size_x` by `size_y`, resetting the
/// game configuration if `reset_settings` (used for restart).
#[allow(
    unsafe_code,
    reason = "the module's contract: the town tables of InitializeBuildingCounts"
)]
#[allow(clippy::too_many_lines, reason = "the original's one body")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_GenerateWorld`, the profiling entry"
)]
pub(crate) fn generate_world(
    session: &crate::session::Session<'_>,
    mode: GenWorldMode,
    size_x: u32,
    size_y: u32,
    reset_settings: bool,
) -> crate::session::Outcome {
    let parent = session.services();
    let info = GenWorldInfo::get();
    if crate::progress::has_modal_progress() {
        return Ok(());
    }
    info.mode.set(mode);
    info.size_x.set(size_x);
    info.size_y.set(size_y);
    crate::progress::set_modal_progress(true);
    info.abort.set(false);
    info.abortp.set(None);
    info.lc
        .set(CompanyID::from_base((parent.shared().local_company)()));

    /* This disables some commands and stuff */
    crate::company::set_local_company(parent.company(), CompanyID::COMPANY_SPECTATOR);

    crate::misc::initialize_game(
        session,
        info.size_x.get(),
        info.size_y.get(),
        true,
        reset_settings,
    )?;
    prepare_generate_world_progress();

    store_automatic_settings(session);

    /* Load the right landscape stuff, and the NewGRFs! */
    crate::gfxinit::gfx_load_sprites();
    crate::type_registry::set_current_rail_type_label_list();
    crate::type_registry::set_current_road_type_label_list();
    // SAFETY: The module's contract; the counts are the process-wide ones.
    unsafe {
        crate::town::resolver::initialize_building_counts(
            std::ptr::null_mut(),
            crate::house::house_specs().len(),
        );
    }
    load_string_width_table(FontSizes::REQUIRED);

    /* Re-init the windowing system */
    reset_window_system();

    /* Create toolbars */
    setup_colours_and_initial_window();
    place_cursor();

    unshow_critical_error();
    close_all_non_vital_windows();
    crate::window_func::hide_vital_windows();

    show_generate_world_progress();

    /* Centre the view on the map */
    let view = crate::map_func::World::new(parent.shared());
    let map = view.dimensions;
    scroll_main_window_to_tile(map.tile_xy(map.size_x() / 2, view.size_y() / 2), true);

    _generate_world(session)
}

/// `GenerateWorld(mode, size_x, size_y, reset_settings, callback)`: a non-null `callback`
/// registers the procedure it holds, null included, first.
/// # Safety
/// The module's contract; a non-null `callback` is readable at entry.
#[allow(unsafe_code, reason = "a C ABI export for the native callers")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_generate_world_abi(
    s: &crate::session::Services,
    frame: *mut crate::session::Frame,
    mode: GenWorldMode,
    size_x: u32,
    size_y: u32,
    reset_settings: bool,
    callback: *const Option<extern "C-unwind" fn()>,
) -> u8 {
    if !callback.is_null() {
        // SAFETY: This function's contract.
        generate_world_set_callback(unsafe { callback.read() }.map(GWDoneProc::Native));
    }
    u8::from(
        generate_world(
            &crate::session::Session::new(s, frame),
            mode,
            size_x,
            size_y,
            reset_settings,
        )
        .is_ok(),
    )
}

/* clear_cmd.cpp */

/// `GenerateClearTile`: add rough and rocky tiles.
#[allow(
    clippy::cast_possible_truncation,
    reason = "(DiagDirection)GB(Random(), 0, 2), as the original"
)]
fn generate_clear_tile(shared: &crate::services::Services) -> Result<(), Failure> {
    /* add rough tiles */
    // One view for the entry's scale operations, ended before the first progress call.
    let (map, size_y) = {
        let view = crate::map_func::World::new(shared);
        (view.dimensions, view.size_y())
    };
    let mut i = map.scale_by_size(size_y, gb(random_func::random(), 0, 10) + 0x400);
    let gi = map.scale_by_size(size_y, gb(random_func::random(), 0, 7) + 0x80);

    set_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY, gi.wrapping_add(i))?;
    loop {
        increase_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY)?;
        // The view lives until the next progress call, which can yield the game-state mutex.
        let view = crate::map_func::World::new(shared);
        let tile = map.random_tile_seed(size_y, random_func::random());
        if view.is_tile_type(tile, TileType::MP_CLEAR) {
            // The proof is taken only on a clear tile: on another, it would assert.
            let clear = ClearTile::new(&view, tile);
            if !clear.is_clear_ground(ClearGround::CLEAR_DESERT) {
                clear.set_clear_ground_density(ClearGround::CLEAR_ROUGH, 3);
            }
        }
        i = i.wrapping_sub(1);
        if i == 0 {
            break;
        }
    }

    /* add rocky tiles */
    i = gi;
    loop {
        let r = random_func::random();
        let mut tile = map.random_tile_seed(size_y, r);

        increase_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY)?;
        let view = crate::map_func::World::new(shared);
        if view.is_tile_type(tile, TileType::MP_CLEAR)
            && !ClearTile::new(&view, tile).is_clear_ground(ClearGround::CLEAR_DESERT)
        {
            let mut j = gb(r, 16, 4) + 5;
            'get_out: loop {
                ClearTile::new(&view, tile).set_clear_ground_density(ClearGround::CLEAR_ROCKS, 3);
                mark_tile_dirty_by_tile(shared, tile);
                loop {
                    j -= 1;
                    if j == 0 {
                        break 'get_out;
                    }
                    let tile_new = tile
                        + map.tile_offs_by_diag_dir(DiagDirection::from_underlying(gb(
                            random_func::random(),
                            0,
                            2,
                        )
                            as u8));
                    if view.is_tile_type(tile_new, TileType::MP_CLEAR)
                        && !ClearTile::new(&view, tile_new)
                            .is_clear_ground(ClearGround::CLEAR_DESERT)
                    {
                        tile = tile_new;
                        break;
                    }
                }
            }
        }
        i = i.wrapping_sub(1);
        if i == 0 {
            break;
        }
    }
    Ok(())
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDWorldObject" ["genworld"] => ObjectCall { out, tmp, aux, };
}

/// `StartGeneratingLandscape` (`genworld_gui.cpp`): begin generating a landscape in `mode`.
pub fn start_generating_landscape(mode: GenerateLandscapeWindowMode) {
    close_all_non_vital_windows();
    clear_error_messages();

    /* Copy all XXX_newgame to XXX when coming from outside the editor */
    crate::session::make_newgame_settings_live();
    crate::newgrf_config::reset_grf_config(true);

    crate::sound::snd_confirm_beep();
    let switch = match mode {
        GenerateLandscapeWindowMode::GLWM_GENERATE => {
            if crate::session::game_mode() == GameMode::GM_EDITOR {
                SwitchMode::SM_GENRANDLAND
            } else {
                SwitchMode::SM_NEWGAME
            }
        }
        GenerateLandscapeWindowMode::GLWM_HEIGHTMAP => {
            if crate::session::game_mode() == GameMode::GM_EDITOR {
                SwitchMode::SM_LOAD_HEIGHTMAP
            } else {
                SwitchMode::SM_START_HEIGHTMAP
            }
        }
        GenerateLandscapeWindowMode::GLWM_SCENARIO => SwitchMode::SM_EDITOR,
        _ => crate::services_assert::not_reached(),
    };
    crate::session::set_switch_mode(switch);
}

/// `StartScenarioEditor` (`genworld_gui.cpp`): start with a scenario editor.
pub fn start_scenario_editor() {
    start_generating_landscape(GenerateLandscapeWindowMode::GLWM_SCENARIO);
}

/// `StartNewGameWithoutGUI` (`genworld_gui.cpp`): start a normal game without the GUI.
/// `seed` is the seed of the new game.
pub fn start_new_game_without_gui(seed: u32) {
    /* GenerateWorld takes care of the possible GENERATE_NEW_SEED value in 'seed' */
    settings_newgame().game_creation.generation_seed.set(seed);

    start_generating_landscape(GenerateLandscapeWindowMode::GLWM_GENERATE);
}

#[cfg(test)]
mod tests {
    use super::{
        Failure, GENERATE_NEW_SEED, GWAbortProc, GenWorldInfo, GenWorldMode, GenWorldProgress,
        abort_generating_world, gen_world_status, generate_world,
        generate_world_set_abort_callback, handle_generating_world_abortion,
        increase_generating_world_progress, is_generating_world_aborted, last_dedicated_percent,
        prepare_generate_world_progress, set_generating_world_progress, store_automatic_settings,
    };
    use crate::company_func::set_current_company;
    use crate::company_type::CompanyID;
    use crate::openttd::{GameMode, SwitchMode};
    use crate::pool::PoolTypes;
    use crate::random_func::testing::INTERACTIVE;
    use crate::settings_type::settings_game;
    use std::cell::Cell;

    thread_local! {
        static LOCAL: Cell<u8> = const { Cell::new(3) };
        static INITIALIZED: Cell<Option<(GenWorldMode, u32, u32)>> = const { Cell::new(None) };
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    extern "C" fn set_local_company_id(id: u8) {
        LOCAL.set(id);
    }
    /// `PoolBase::Clean` in `InitializeGame`: records the `GenWorldInfo` it observes.
    extern "C" fn clean_pools(_: PoolTypes) {
        let info = GenWorldInfo::get();
        INITIALIZED.set(Some((
            info.mode.get(),
            info.size_x.get(),
            info.size_y.get(),
        )));
        assert!(crate::progress::has_modal_progress());
    }

    /// `GenerateWorld`'s two setting stores, which no scenario reaches since each fixes the
    /// seed: with `map_height_limit` 0 the heightmap arm stores `max(30, min(255, estimate +
    /// 15))`, and `GENERATE_NEW_SEED` takes one `InteractiveRandom` draw. `GenWorldInfo`'s mode
    /// and sizes are written before `InitializeGame` runs, and `_local_company` becomes the
    /// spectator after `GenWorldInfo::lc` keeps it. A script that raises in `InitializeGame` ends
    /// the call there.
    #[test]
    fn generate_world_stores_the_height_limit_and_a_new_seed() {
        crate::window_func::testing::take();
        for (estimate, limit) in [(7_u8, 30_u8), (100, 115), (250, 255)] {
            LOCAL.set(3);
            set_current_company(CompanyID::from_base(3));
            INTERACTIVE.set(0x8765_4321, 0);
            INITIALIZED.set(None);
            let game_creation = &settings_game().game_creation;
            let height_limit = &settings_game().construction.map_height_limit;
            let seed = &game_creation.generation_seed;
            height_limit.set(0);
            seed.set(GENERATE_NEW_SEED);
            game_creation.heightmap_height.set(estimate);
            let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
                company_identity: crate::test_kit::no_companies,
                local_company,
                set_local_company_id,
                ..crate::test_tables::SHARED
            }));
            let identity: &'static _ = Box::leak(Box::new(crate::company_identity::Services {
                groups: crate::test_tables::groups_over_one_vehicle(0).0,
                ..crate::test_tables::COMPANY_IDENTITY
            }));
            let company: &'static _ = Box::leak(Box::new(crate::company::Services {
                identity,
                shared,
                ..crate::test_tables::COMPANY
            }));
            let session = crate::session::Services {
                company,
                ..crate::misc::testing::a_script_raises(shared, clean_pools)
            };

            let session = crate::session::Session::new(&session, std::ptr::null_mut());
            let outcome = generate_world(&session, GenWorldMode::GWM_HEIGHTMAP, 64, 128, false);

            store_automatic_settings(&session);

            // The exception of the script stays in the frame, and nothing is generated.
            assert_eq!(outcome, Err(()));
            crate::progress::set_modal_progress(false);
            assert!(INITIALIZED.get() == Some((GenWorldMode::GWM_HEIGHTMAP, 64, 128)));
            assert_eq!(height_limit.get(), limit, "estimate {estimate}");
            assert_eq!(seed.get(), 0x8765_4321);
            assert_eq!(INTERACTIVE.taken(), 1);
            assert_eq!(GenWorldInfo::get().lc.get(), CompanyID::from_base(3));
            assert_eq!(
                CompanyID::from_base(LOCAL.get()),
                CompanyID::COMPANY_SPECTATOR
            );
        }
        crate::window_func::testing::take();
    }

    /// `AbortGeneratingWorld` on one thread is what `IsGeneratingWorldAborted` answers on
    /// another. The abort callback set last runs, once, when the abortion is handled, and none
    /// runs after it is set to null; the game goes to the menu, or from the editor to an empty
    /// map.
    #[test]
    fn an_abort_requested_on_another_thread_runs_the_last_callback() {
        crate::services_assert::isolate_test!(isolate_test_record);
        thread_local! {
            static RAN: Cell<[u32; 2]> = const { Cell::new([0; 2]) };
        }
        extern "C" fn first() {
            RAN.set([RAN.get()[0] + 1, RAN.get()[1]]);
        }
        extern "C" fn second() {
            RAN.set([RAN.get()[0], RAN.get()[1] + 1]);
        }
        assert!(!is_generating_world_aborted());
        std::thread::spawn(abort_generating_world).join().unwrap();
        assert!(is_generating_world_aborted());
        assert!(
            std::thread::spawn(is_generating_world_aborted)
                .join()
                .unwrap()
        );

        for (mode, switch, proc, ran) in [
            (
                GameMode::GM_MENU,
                SwitchMode::SM_MENU,
                Some(second as GWAbortProc),
                [0, 1],
            ),
            (
                GameMode::GM_EDITOR,
                SwitchMode::SM_EDITOR,
                Some(second),
                [0, 1],
            ),
            (GameMode::GM_NORMAL, SwitchMode::SM_MENU, None, [0, 0]),
        ] {
            crate::session::set_game_mode(mode);
            RAN.set([0; 2]);
            generate_world_set_abort_callback(Some(first));
            generate_world_set_abort_callback(proc);
            assert!(matches!(handle_generating_world_abortion(), Failure::Abort));
            assert_eq!(RAN.get(), ran);
            assert_eq!(crate::session::switch_mode(), switch);
        }
    }

    /// `_SetGeneratingWorldProgress` computes `percent` from completed tasks (`current - 1`),
    /// throttles dedicated-server output to >=5% steps (or multiples of 5% with >2% delta), and
    /// resets `last_dedicated_percent` when a later world drops below it.
    #[test]
    fn dedicated_progress_uses_completed_tasks_and_resets_between_worlds() {
        crate::services_assert::isolate_test!(isolate_test_record);
        crate::progress::set_modal_progress(true);
        crate::network::set_network_dedicated(true);
        prepare_generate_world_progress();
        last_dedicated_percent().set(0);

        // GWP_TOWN spans [20, 40); total=10 => each completed task adds 2%.
        set_generating_world_progress(GenWorldProgress::GWP_TOWN, 10).unwrap();
        assert_eq!(gen_world_status().0, 20);
        assert_eq!(last_dedicated_percent().get(), 20);

        // current=1 => completed=0 => still 20% (not > last_percent + 2).
        increase_generating_world_progress(GenWorldProgress::GWP_TOWN).unwrap();
        assert_eq!(gen_world_status().0, 20);
        assert_eq!(last_dedicated_percent().get(), 20);

        // current=2 => completed=1 => 22% (not multiple of 5 and <= 25).
        increase_generating_world_progress(GenWorldProgress::GWP_TOWN).unwrap();
        assert_eq!(gen_world_status().0, 22);
        assert_eq!(last_dedicated_percent().get(), 20);

        // current=3 => completed=2 => 24% (still <= 25).
        increase_generating_world_progress(GenWorldProgress::GWP_TOWN).unwrap();
        assert_eq!(gen_world_status().0, 24);
        assert_eq!(last_dedicated_percent().get(), 20);

        // current=4 => completed=3 => 26% (> 25, emits 26).
        increase_generating_world_progress(GenWorldProgress::GWP_TOWN).unwrap();
        assert_eq!(gen_world_status().0, 26);
        assert_eq!(last_dedicated_percent().get(), 26);

        // Starting a new world at GWP_LANDSCAPE (5% < 26%) resets last_dedicated_percent to 0
        // and records 5%.
        set_generating_world_progress(GenWorldProgress::GWP_LANDSCAPE, 3).unwrap();
        assert_eq!(gen_world_status().0, 5);
        assert_eq!(last_dedicated_percent().get(), 5);

        crate::progress::set_modal_progress(false);
        crate::network::set_network_dedicated(false);
    }

    /// Both `set_generating_world_progress` and `increase_generating_world_progress` enter
    /// `handle_generating_world_abortion()` when an observer calls `abort_generating_world()`
    /// and returns `0`, running the registered `GWAbortProc` and switching mode.
    #[test]
    fn progress_calls_handle_real_abort_requested_by_observer() {
        crate::services_assert::isolate_test!(isolate_test_record);
        #[cfg(test)]
        thread_local! {
            static TRIGGER_SET: Cell<bool> = const { Cell::new(true) };
            static ABORT_RUNS: Cell<u32> = const { Cell::new(0) };
        }
        extern "C" fn on_abort() {
            ABORT_RUNS.set(ABORT_RUNS.get() + 1);
        }
        extern "C" fn observe(is_set: u8, _cls: u8, _total: u32) -> u8 {
            if (is_set != 0) == TRIGGER_SET.get() {
                abort_generating_world();
            }
            0
        }

        crate::progress::set_modal_progress(true);
        crate::network::set_network_dedicated(true);
        super::set_progress_observer(Some(observe));

        for (trigger_set, mode, expected_switch) in [
            (true, GameMode::GM_NORMAL, SwitchMode::SM_MENU),
            (true, GameMode::GM_EDITOR, SwitchMode::SM_EDITOR),
            (false, GameMode::GM_NORMAL, SwitchMode::SM_MENU),
            (false, GameMode::GM_EDITOR, SwitchMode::SM_EDITOR),
        ] {
            TRIGGER_SET.set(trigger_set);
            ABORT_RUNS.set(0);
            GenWorldInfo::get().abort.set(false);
            crate::session::set_game_mode(mode);
            crate::session::set_switch_mode(SwitchMode::SM_NONE);
            prepare_generate_world_progress();
            generate_world_set_abort_callback(Some(on_abort));

            let outcome = if trigger_set {
                set_generating_world_progress(GenWorldProgress::GWP_LANDSCAPE, 3)
            } else {
                set_generating_world_progress(GenWorldProgress::GWP_LANDSCAPE, 3).unwrap();
                assert_eq!(ABORT_RUNS.get(), 0);
                increase_generating_world_progress(GenWorldProgress::GWP_LANDSCAPE)
            };
            assert!(
                matches!(outcome, Err(Failure::Abort)),
                "trigger_set={trigger_set} mode={mode:?}"
            );
            assert_eq!(
                ABORT_RUNS.get(),
                1,
                "trigger_set={trigger_set} mode={mode:?}"
            );
            assert_eq!(
                crate::session::switch_mode(),
                expected_switch,
                "trigger_set={trigger_set} mode={mode:?}"
            );
        }

        super::set_progress_observer(None);
        GenWorldInfo::get().abort.set(false);
        crate::progress::set_modal_progress(false);
        crate::network::set_network_dedicated(false);
    }
}
