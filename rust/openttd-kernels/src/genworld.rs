/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functions to generate a map (`genworld.cpp`), the constants of `genworld.h`, and
//! `GenerateClearTile` (`clear_cmd.cpp`).
//!
//! Entry contract: the game-state mutex is held, except inside a progress call or a callback,
//! which may yield it; the tables a [`WorldServices`] names are live for the process; `frame`
//! is the native frame of the generation in progress. Native map storage, windows and scripts
//! stay behind the table's leaves and frame services; every frame service that can throw
//! catches into the frame and returns false. `GenWorldInfo` and `_generating_world` are
//! process-wide cells: each access is one load or store and ends before a progress call or
//! callback, and C++ reaches `_generating_world` through its address.
use crate::bitmath_func::gb;
use crate::clear_map::{ClearGround, ClearTile};
use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::direction_type::DiagDirection;
use crate::game_state::GameState;
use crate::landscape_generation;
use crate::openttd::{GameMode, SwitchMode};
use crate::tile_type::{DEF_SNOWLINE_HEIGHT, MAX_MAP_HEIGHT_LIMIT, TileIndex, TileType};
use std::cell::Cell;

/// Constants related to world generation (`LandscapeGenerator : uint8_t`). Order of these
/// enums has to be the same as in `lang/english.txt`. Otherwise you will get inconsistent
/// behaviour.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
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
    /// A native procedure, called through the frame.
    Native(extern "C" fn()),
    /// A Rust procedure of the session, such as `MakeNewGameDone`.
    Session(fn(&crate::session::Session<'_>) -> crate::session::Outcome),
}
/// Called when genworld is aborted
pub type GWAbortProc = extern "C" fn();

/// Current stage of world generation process (`GenWorldProgress : uint8_t`).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GenWorldProgress(u8);
impl GenWorldProgress {
    /// Initialize/allocate the map, start economy
    pub const GWP_MAP_INIT: Self = Self(0);
    /// Create the landscape
    pub const GWP_LANDSCAPE: Self = Self(1);
    /// Create the rivers
    pub const GWP_RIVER: Self = Self(2);
    /// Make rough and rocky areas
    pub const GWP_ROUGH_ROCKY: Self = Self(3);
    /// Generate objects (radio tower, light houses)
    pub const GWP_OBJECT: Self = Self(7);
    /// Initialize the game
    pub const GWP_GAME_INIT: Self = Self(9);
    /// Runs the tile loop 1280 times to make snow etc
    pub const GWP_RUNTILELOOP: Self = Self(10);
    /// Runs the game script at most 2500 times, or when ever the script sleeps
    pub const GWP_RUNSCRIPT: Self = Self(11);
    /// Really prepare to start the game
    pub const GWP_GAME_START: Self = Self(12);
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

/// Whether we are generating the map or not.
static GENERATING_WORLD: GameState<Cell<bool>> = GameState::new(Cell::new(false));
/// `_generating_world`'s cell, which C++ also reaches through its address.
#[allow(
    unsafe_code,
    reason = "the module's contract: serialized access to a static cell C++ aliases"
)]
fn generating_world() -> &'static Cell<bool> {
    // SAFETY: The module's contract: the game-state mutex serializes every access, Rust's
    // and C++'s, and the cell is read or written by value.
    unsafe { &*GENERATING_WORLD.get() }
}
/// `_generating_world`.
pub(crate) fn generating() -> bool {
    generating_world().get()
}
/// `_generating_world = value`.
pub(crate) fn set_generating(value: bool) {
    generating_world().set(value);
}
/// `&_generating_world`, for the native `extern bool &`.
#[allow(unsafe_code, reason = "a C ABI export the native alias binds")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_generating_world() -> *mut bool {
    generating_world().as_ptr()
}

/// The native frame of one `_GenerateWorld`: its `Backup<CompanyID>`, its exception and the
/// native storage of each phase.
#[repr(C)]
pub struct Frame {
    _private: [u8; 0],
}
/// The native frame of `GenerateWorld`'s setup, which holds its exception.
#[repr(C)]
pub struct SetupFrame {
    _private: [u8; 0],
}

/// The native storage of `GenerateLandscape`.
#[repr(C)]
pub struct LandscapeCall {
    /// The generation's frame.
    pub frame: *mut landscape_generation::Frame,
    /// The heightmap reader.
    pub decoder: *const crate::heightmap::Input,
}
/// The native storage of `GenerateTowns`.
#[repr(C)]
pub struct TownCall {
    /// The founding frame.
    pub frame: *mut crate::town::founding::Frame,
    /// The road command context.
    pub road: *const crate::road_cmd::CommandContext,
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

/// The tables, native leaves and frame services of world generation.
#[repr(C)]
pub struct WorldServices {
    /// `StartupDisasters`' table.
    pub disasters: *const crate::disaster::Services,
    /// `StartupEngines`' table.
    pub engines: *const crate::engine::Services,
    /// `GenerateIndustries`' table.
    pub industry: *const crate::industry::Services,
    /// `GenerateIndustries`' generation table.
    pub industry_generation: *const crate::industry::GenerationServices,
    /// The landscape generation table.
    pub landscape: *const landscape_generation::GenerationServices,
    /// `GenerateObjects`' table.
    pub objects: *const crate::objects::ObjectServices,
    /// `GenerateTowns`' table.
    pub town: *const crate::town::founding::FoundingServices,

    /// `TimerGameTick::counter++`.
    pub advance_tick: extern "C" fn(),
    /// `SetMouseCursorBusy(busy)`.
    pub busy: extern "C" fn(bool),
    /// `CloseAllNonVitalWindows`.
    pub close_windows: extern "C" fn(),
    /// `_network_dedicated`.
    pub dedicated: extern "C" fn() -> bool,
    /// `_exit_game`.
    pub exit_game: extern "C" fn() -> bool,
    /// `HideVitalWindows`.
    pub hide_windows: extern "C" fn(),
    /// `InteractiveRandom`.
    pub interactive_random: extern "C" fn() -> u32,
    /// `HasModalProgress`.
    pub modal: extern "C" fn() -> bool,
    /// `SetObjectToPlace(SPR_CURSOR_ZZZ, PAL_NONE, HT_NONE, WC_MAIN_WINDOW, 0)`.
    pub place_cursor: extern "C" fn(),
    /// `PrepareGenerateWorldProgress`.
    pub prepare_progress: extern "C" fn(),
    /// `&_random`, which `ScriptObject::InitializeRandomizers` copies.
    pub random: *const crate::random_func::Randomizer,
    /// `_random.SetSeed(seed)`.
    pub random_seed: extern "C" fn(u32),
    /// `ResetObjectToPlace`.
    pub reset_object: extern "C" fn(),
    /// `ResetWindowSystem`.
    pub reset_windows: extern "C" fn(),
    /// `ScrollMainWindowToTile(tile, true)`.
    pub scroll: extern "C" fn(TileIndex),
    /// `_exit_game = true`.
    pub set_exit: extern "C" fn(),
    /// `SetModalProgress(modal)`.
    pub set_modal: extern "C" fn(bool),
    /// `SetupColoursAndInitialWindow`.
    pub setup_windows: extern "C" fn(),
    /// `ShowFirstError`.
    pub show_error: extern "C" fn(),
    /// `ShowNewGRFError`.
    pub show_grf_error: extern "C" fn(),
    /// `ShowGenerateWorldProgress`.
    pub show_progress: extern "C" fn(),
    /// `ShowVitalWindows`.
    pub show_windows: extern "C" fn(),
    /// `StartupCompanies`.
    pub startup_companies: extern "C" fn(),
    /// `LoadStringWidthTable`.
    pub string_widths: extern "C" fn(),
    /// `UnshowCriticalError`.
    pub unshow_error: extern "C" fn(),

    /// The native `GWDoneProc` or `GWAbortProc` `proc()`, in the frame.
    pub callback: extern "C" fn(*mut Frame, extern "C" fn()) -> bool,
    /// `_cur_company.IsValid()`.
    pub company_valid: extern "C" fn(*mut Frame) -> bool,
    /// The frame's exception: 0 for none, 1 for `AbortGenerateWorldSignal`, 2 for any other.
    pub exception_kind: extern "C" fn(*mut Frame) -> u8,
    /// `IncreaseGeneratingWorldProgress(cls)`, in the frame; false when it threw.
    pub increase_progress: extern "C" fn(*mut Frame, GenWorldProgress) -> bool,
    /// Build `GenerateIndustries`' context in the frame.
    pub industry_begin: extern "C" fn(*mut Frame) -> *mut crate::industry::GenerationContext,
    /// Release the industry generation context, moving its exception to the frame.
    pub industry_end: extern "C" fn(*mut Frame),
    /// `InitializeGame(size_x, size_y, true, reset_settings)`, in the setup frame.
    pub initialize: extern "C" fn(*mut SetupFrame, u32, u32, bool) -> bool,
    /// Build `GenerateLandscape`'s native storage in the frame.
    pub landscape_begin: extern "C" fn(*mut Frame) -> LandscapeCall,
    /// Release `GenerateLandscape`'s storage, moving its exception to the frame.
    pub landscape_end: extern "C" fn(*mut Frame) -> bool,
    /// `GfxLoadSprites`, in the setup frame.
    pub load_sprites: extern "C" fn(*mut SetupFrame) -> bool,
    /// Build `GenerateObjects`' results in the frame.
    pub object_begin: extern "C" fn(*mut Frame) -> ObjectCall,
    /// Release `GenerateObjects`' results.
    pub object_end: extern "C" fn(*mut Frame),
    /// `_cur_company.Restore()`.
    pub restore_company: extern "C" fn(*mut Frame),
    /// `SaveOrLoad` of the desync dump, in the frame.
    pub save: extern "C" fn(*mut Frame) -> bool,
    /// The frame's exception slot, for the Game Script core's frames.
    pub script_unwind: extern "C" fn(*mut Frame) -> *mut crate::script_instance::ScriptUnwind,
    /// Release the session frame, moving its exception to the frame.
    pub session_end: extern "C" fn(*mut Frame) -> bool,
    /// Build a session frame in the frame, for a Rust `GWDoneProc` or `SwitchToMode`.
    pub session_frame: extern "C" fn(*mut Frame) -> *mut crate::session::Frame,
    /// `SetGeneratingWorldProgress(cls, total)`, in the frame; false when it threw.
    pub set_progress: extern "C" fn(*mut Frame, GenWorldProgress, u32) -> bool,
    /// Build `GenerateTowns`' native storage in the frame.
    pub town_begin: extern "C" fn(*mut Frame) -> TownCall,
    /// Release `GenerateTowns`' storage, moving its exception to the frame.
    pub town_end: extern "C" fn(*mut Frame) -> bool,
    /// `_cur_company.Trash()`.
    pub trash_company: extern "C" fn(*mut Frame),
    /// Move `GenerateTrees`' exception to the frame.
    pub tree_end: extern "C" fn(*mut Frame),
}
impl WorldServices {
    /// The landscape generation table.
    #[allow(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    pub(crate) fn landscape(&self) -> &landscape_generation::GenerationServices {
        // SAFETY: The module's contract.
        unsafe { &*self.landscape }
    }
    /// The shared table.
    #[allow(
        unsafe_code,
        reason = "the module's contract: the process-lifetime table"
    )]
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: The module's contract.
        unsafe { &*self.landscape().shared }
    }
}

/// An `AbortGenerateWorldSignal` or another exception, held by the native frame.
#[derive(Clone, Copy)]
pub(crate) enum Failure {
    /// `throw AbortGenerateWorldSignal()`.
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

/// The tables and the native frame of the generation in progress.
pub(crate) struct GenWorld<'a> {
    /// The world generation table.
    pub(crate) s: &'a WorldServices,
    /// The generation's native frame.
    pub(crate) frame: *mut Frame,
}
impl GenWorld<'_> {
    /// `SetGeneratingWorldProgress(cls, total)`.
    pub(crate) fn set_generating_world_progress(
        &self,
        cls: GenWorldProgress,
        total: u32,
    ) -> Result<(), Failure> {
        native((self.s.set_progress)(self.frame, cls, total))
    }
    /// `IncreaseGeneratingWorldProgress(cls)`.
    pub(crate) fn increase_generating_world_progress(
        &self,
        cls: GenWorldProgress,
    ) -> Result<(), Failure> {
        /* In fact the param 'class' isn't needed.. but for some security reasons, we want it around */
        native((self.s.increase_progress)(self.frame, cls))
    }
}

/// Generation is done; show windows again and delete the progress window.
fn cleanup_generation(s: &WorldServices) {
    set_generating(false);

    (s.busy)(false);
    (s.set_modal)(false);
    let info = GenWorldInfo::get();
    info.proc.set(None);
    info.abortp.set(None);

    crate::window_func::close_window_by_class(
        crate::window_type::WindowClass::WC_MODAL_PROGRESS,
        0,
    );
    (s.show_error)();
    (s.shared().screen_dirty)();
}

/// The internal, real, generate function. It returns false when its frame holds an exception
/// that is not `AbortGenerateWorldSignal`, which the session frame then holds.
#[inline(never)]
#[allow(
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
    let mut storage = std::mem::MaybeUninit::<crate::session::WorldFrameStorage>::uninit();
    /* Make sure everything is done via OWNER_NONE. */
    let frame = (parent.world_frame_begin)(storage.as_mut_ptr());
    let world = GenWorld { s, frame };
    let info = GenWorldInfo::get();

    let result = (|| -> Result<(), Failure> {
        set_generating(true);
        if (s.dedicated)() {
            debug!(net, 3, "Generating map, please wait...");
        }
        /* Set the Random() seed to generation_seed so we produce the same map with the same seed */
        (s.random_seed)(parent.shared().settings().generation_seed());
        world.set_generating_world_progress(GenWorldProgress::GWP_MAP_INIT, 2)?;
        (s.place_cursor)();
        // SAFETY: C++ fills `random` with `&_random`, which nothing writes during the call.
        unsafe { crate::script_object::initialize_randomizers(s.random) };

        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_ENTER_GAMELOOP,
            false,
        );

        world.increase_generating_world_progress(GenWorldProgress::GWP_MAP_INIT)?;
        /* Must start economy early because of the costs. */
        crate::company::startup_economy(parent.company());
        // SAFETY: The module's contract.
        if !crate::town::policy::check_town_road_types(unsafe { &*(*s.town).growth }) {
            return Err(handle_generating_world_abortion(&world));
        }

        let mut landscape_generated = false;

        /* Don't generate landscape items when in the scenario editor. */
        if info.mode.get() != GenWorldMode::GWM_EMPTY {
            let call = (s.landscape_begin)(frame);
            // SAFETY: The module's contract; the call's storage lives until `landscape_end`.
            landscape_generated = unsafe {
                landscape_generation::generate_landscape(
                    s.landscape,
                    call.frame,
                    call.decoder,
                    info.mode.get(),
                )
            };
            native((s.landscape_end)(frame))?;
        }

        if !landscape_generated {
            world.set_generating_world_progress(GenWorldProgress::GWP_OBJECT, 1)?;

            let settings = parent.shared().settings();
            /* Make sure the tiles at the north border are void tiles if needed. */
            if settings.freeform_edges() {
                let view = crate::map_func::World::new(parent.shared());
                let map = view.dimensions;
                for x in 0..map.size_x() {
                    crate::void_map::make_void(&view, map.tile_xy(x, 0), || {
                        settings.freeform_edges()
                    });
                }
                for y in 0..view.size_y() {
                    crate::void_map::make_void(&view, map.tile_xy(0, y), || {
                        settings.freeform_edges()
                    });
                }
            }

            /* Make the map the height of the setting */
            if crate::session::game_mode() != GameMode::GM_MENU {
                // SAFETY: The module's contract.
                unsafe {
                    landscape_generation::flat_empty_world(
                        s.landscape,
                        settings.se_flat_world_height(),
                    );
                }
            }

            // SAFETY: The module's contract.
            unsafe { landscape_generation::convert_ground_tiles_into_water_tiles(s.landscape) };
            crate::map_func::World::new(parent.shared()).count_land_tiles();
            world.increase_generating_world_progress(GenWorldProgress::GWP_OBJECT)?;

            settings.set_snow_line_height(DEF_SNOWLINE_HEIGHT);
        } else {
            generate_clear_tile(&world)?;
            crate::map_func::World::new(parent.shared()).count_land_tiles();

            /* Only generate towns, tree and industries in newgame mode. */
            if crate::session::game_mode() != GameMode::GM_EDITOR {
                let call = (s.town_begin)(frame);
                let mut result = false;
                // SAFETY: The module's contract; the call's storage lives until `town_end`.
                let completed = unsafe {
                    crate::town::founding::generate_towns(
                        crate::town::founding::FoundTownContext {
                            s: s.town,
                            road: call.road,
                            frame: call.frame,
                        },
                        parent.shared().settings().town_layout(),
                        None,
                        &mut result,
                    )
                };
                (s.town_end)(frame);
                native(completed)?;
                if !result {
                    return Err(handle_generating_world_abortion(&world));
                }

                let context = (s.industry_begin)(frame);
                // SAFETY: The module's contract; the context lives until `industry_end`.
                let completed = unsafe {
                    crate::industry::generate_industries(
                        context,
                        &*s.industry,
                        &*s.industry_generation,
                    )
                };
                (s.industry_end)(frame);
                native(completed)?;

                let call = (s.object_begin)(frame);
                // SAFETY: The module's contract; the results live until `object_end`.
                let completed = unsafe {
                    crate::objects::generate_objects(
                        s.objects, &world, call.out, call.tmp, call.aux,
                    )
                };
                (s.object_end)(frame);
                native(completed)?;

                let landscape = s.landscape();
                // SAFETY: The module's contract.
                if unsafe { crate::trees::generate(landscape.trees, landscape.shared) } {
                    (s.tree_end)(frame);
                    return Err(Failure::Native);
                }
            }
        }

        /* These are probably pointless when inside the scenario editor. */
        world.set_generating_world_progress(GenWorldProgress::GWP_GAME_INIT, 3)?;
        (s.startup_companies)();
        world.increase_generating_world_progress(GenWorldProgress::GWP_GAME_INIT)?;
        // SAFETY: The module's contract.
        crate::engine::startup_engines(unsafe { &*s.engines });
        world.increase_generating_world_progress(GenWorldProgress::GWP_GAME_INIT)?;
        // SAFETY: The module's contract.
        unsafe { crate::disaster::startup_disasters(s.disasters) };
        set_generating(false);

        native(crate::game::start_new((s.script_unwind)(frame)).is_ok())?;

        /* No need to run the tile loop in the scenario editor. */
        if info.mode.get() != GenWorldMode::GWM_EMPTY {
            world.set_generating_world_progress(GenWorldProgress::GWP_RUNTILELOOP, 0x500)?;
            for _ in 0..0x500 {
                landscape_generation::run_tile_loop(s.landscape());
                (s.advance_tick)();
                world.increase_generating_world_progress(GenWorldProgress::GWP_RUNTILELOOP)?;
            }

            if crate::session::game_mode() != GameMode::GM_EDITOR
                && !crate::game::instance().is_null()
            {
                world.set_generating_world_progress(GenWorldProgress::GWP_RUNSCRIPT, 2500)?;
                set_generating(true);
                for _ in 0..2500 {
                    native(crate::game::game_loop((s.script_unwind)(frame)).is_ok())?;
                    world.increase_generating_world_progress(GenWorldProgress::GWP_RUNSCRIPT)?;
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

        (s.reset_object)();
        (s.trash_company)(frame);
        // `_current_company = _local_company = GenWorldInfo::lc`.
        let company = parent.company();
        (company.shared.set_local_company_id)(info.lc.get().base());
        (company.finance.set_current_company)(info.lc.get().base());
        /* Show all vital windows again, because we have hidden them. */
        if crate::session::game_mode() != GameMode::GM_MENU {
            (s.show_windows)();
        }

        world.set_generating_world_progress(GenWorldProgress::GWP_GAME_START, 1)?;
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
        world.increase_generating_world_progress(GenWorldProgress::GWP_GAME_START)?;

        cleanup_generation(s);

        (s.show_grf_error)();

        if (s.dedicated)() {
            debug!(net, 3, "Map generated, starting game");
        }
        debug!(
            desync,
            1,
            "new_map: {:08x}",
            parent.shared().settings().generation_seed()
        );

        if crate::debug::level(|l| l.desync) > 0 {
            native((s.save)(frame))?;
        }
        Ok(())
    })();
    let result = match result {
        Ok(()) => 0,
        Err(Failure::Native) if (s.exception_kind)(frame) != 1 => 2,
        Err(_) => 'catch: {
            cleanup_generation(s);

            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
                true,
            );
            if (s.company_valid)(frame) {
                (s.restore_company)(frame);
            }

            if (s.dedicated)() {
                /* Exit the game to prevent a return to main menu.  */
                debug!(net, 0, "Generating map failed; closing server");
                (s.set_exit)();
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

/// Initializes the abortion process
pub(crate) fn abort_generating_world() {
    GenWorldInfo::get().abort.set(true);
}
/// `AbortGeneratingWorld`.
#[allow(unsafe_code, reason = "a C ABI export for the native callers")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_world_request_abort() {
    abort_generating_world();
}

/// Is the generation being aborted? Returns the 'aborted' status.
pub(crate) fn is_generating_world_aborted(s: &WorldServices) -> bool {
    GenWorldInfo::get().abort.get() || (s.exit_game)()
}
/// `IsGeneratingWorldAborted`.
#[allow(unsafe_code, reason = "a C ABI export for the native callers")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_world_aborted_abi(s: &WorldServices) -> u8 {
    u8::from(is_generating_world_aborted(s))
}

/// Really handle the abortion, i.e. clean up some of the mess. Returns what the original
/// throws: [`Failure::Abort`], or [`Failure::Native`] when the abort procedure threw into the
/// frame.
pub(crate) fn handle_generating_world_abortion(world: &GenWorld<'_>) -> Failure {
    /* Clean up - in SE create an empty map, otherwise, go to intro menu */
    crate::session::set_switch_mode(if crate::session::game_mode() == GameMode::GM_EDITOR {
        SwitchMode::SM_EDITOR
    } else {
        SwitchMode::SM_MENU
    });

    if let Some(abortp) = GenWorldInfo::get().abortp.get()
        && !(world.s.callback)(world.frame, abortp)
    {
        return Failure::Native;
    }

    Failure::Abort
}
/// `HandleGeneratingWorldAbortion`: 1 when the native caller throws
/// `AbortGenerateWorldSignal`, 0 when it rethrows the frame's exception.
#[allow(unsafe_code, reason = "a C ABI export for the native callers")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_world_handle_abort_abi(s: &WorldServices, frame: *mut Frame) -> u8 {
    u8::from(matches!(
        handle_generating_world_abortion(&GenWorld { s, frame }),
        Failure::Abort
    ))
}

/// Generate a world of `mode` (see [`GenWorldMode`]) at `size_x` by `size_y`, resetting the
/// game configuration if `reset_settings` (used for restart).
#[allow(
    unsafe_code,
    reason = "the module's contract: the town tables of InitializeBuildingCounts"
)]
#[allow(clippy::too_many_lines, reason = "the original's one body")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint result of std::max(.., std::min(..)) stored to the uint8_t map_height_limit"
)]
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
    let s = session.world();
    let settings = parent.shared().settings();
    let info = GenWorldInfo::get();
    let setup = (parent.world_setup_begin)(session.frame());
    let ready = 'setup: {
        if (s.modal)() {
            break 'setup false;
        }
        info.mode.set(mode);
        info.size_x.set(size_x);
        info.size_y.set(size_y);
        (s.set_modal)(true);
        info.abort.set(false);
        info.abortp.set(None);
        info.lc
            .set(CompanyID::from_base((parent.shared().local_company)()));

        /* This disables some commands and stuff */
        crate::company::set_local_company(parent.company(), CompanyID::COMPANY_SPECTATOR);

        if !(s.initialize)(setup, info.size_x.get(), info.size_y.get(), reset_settings) {
            break 'setup false;
        }
        (s.prepare_progress)();

        if settings.map_height_limit() == 0 {
            let estimated_height = if info.mode.get() == GenWorldMode::GWM_EMPTY
                && crate::session::game_mode() != GameMode::GM_MENU
            {
                u32::from(settings.se_flat_world_height())
            } else if info.mode.get() == GenWorldMode::GWM_HEIGHTMAP {
                u32::from(settings.heightmap_height())
            } else if settings.land_generator() == LandscapeGenerator::LG_TERRAGENESIS {
                crate::tgp::get_estimation_tgp_map_height(parent.shared())
            } else {
                0
            };

            settings.set_map_height_limit(
                MAP_HEIGHT_LIMIT_AUTO_MINIMUM.max(
                    MAX_MAP_HEIGHT_LIMIT
                        .min(estimated_height.wrapping_add(MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM)),
                ) as u8,
            );
        }

        if settings.generation_seed() == GENERATE_NEW_SEED {
            settings.set_generation_seed((s.interactive_random)());
        }

        /* Load the right landscape stuff, and the NewGRFs! */
        if !(s.load_sprites)(setup) {
            break 'setup false;
        }
        crate::type_registry::set_current_rail_type_label_list();
        crate::type_registry::set_current_road_type_label_list();
        // SAFETY: The module's contract; the counts are the process-wide ones.
        unsafe {
            crate::town::resolver::initialize_building_counts(
                std::ptr::null_mut(),
                crate::house::house_specs().len(),
            );
        }
        (s.string_widths)();

        /* Re-init the windowing system */
        (s.reset_windows)();

        /* Create toolbars */
        (s.setup_windows)();
        (s.place_cursor)();

        (s.unshow_error)();
        (s.close_windows)();
        (s.hide_windows)();

        (s.show_progress)();

        /* Centre the view on the map */
        let view = crate::map_func::World::new(parent.shared());
        let map = view.dimensions;
        (s.scroll)(map.tile_xy(map.size_x() / 2, view.size_y() / 2));
        true
    };
    crate::session::complete((parent.world_setup_end)(session.frame()))?;
    if ready {
        _generate_world(session)?;
    }
    Ok(())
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
    callback: *const Option<extern "C" fn()>,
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
fn generate_clear_tile(world: &GenWorld<'_>) -> Result<(), Failure> {
    let shared = world.s.shared();

    /* add rough tiles */
    // One view for the entry's scale operations, ended before the first progress call.
    let (map, size_y) = {
        let view = crate::map_func::World::new(shared);
        (view.dimensions, view.size_y())
    };
    let mut i = map.scale_by_size(size_y, gb(shared.random(), 0, 10) + 0x400);
    let gi = map.scale_by_size(size_y, gb(shared.random(), 0, 7) + 0x80);

    world.set_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY, gi.wrapping_add(i))?;
    loop {
        world.increase_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY)?;
        // The view lives until the next progress call, which can yield the game-state mutex.
        let view = crate::map_func::World::new(shared);
        let tile = map.random_tile_seed(size_y, shared.random());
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
        let r = shared.random();
        let mut tile = map.random_tile_seed(size_y, r);

        world.increase_generating_world_progress(GenWorldProgress::GWP_ROUGH_ROCKY)?;
        let view = crate::map_func::World::new(shared);
        if view.is_tile_type(tile, TileType::MP_CLEAR)
            && !ClearTile::new(&view, tile).is_clear_ground(ClearGround::CLEAR_DESERT)
        {
            let mut j = gb(r, 16, 4) + 5;
            'get_out: loop {
                ClearTile::new(&view, tile).set_clear_ground_density(ClearGround::CLEAR_ROCKS, 3);
                (shared.mark_dirty)(tile.base());
                loop {
                    j -= 1;
                    if j == 0 {
                        break 'get_out;
                    }
                    let tile_new = tile
                        + map.tile_offs_by_diag_dir(DiagDirection::from_underlying(gb(
                            shared.random(),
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
    "OpenTTDWorldLandscape" ["genworld"] => LandscapeCall { frame, decoder, };
    "OpenTTDWorldTown" ["genworld"] => TownCall { frame, road, };
    "OpenTTDWorldObject" ["genworld"] => ObjectCall { out, tmp, aux, };
    "OpenTTDWorldServices" ["genworld"] => WorldServices {
        disasters,
        engines,
        industry,
        industry_generation,
        landscape,
        objects,
        town,

        advance_tick,
        busy,
        close_windows,
        dedicated,
        exit_game,
        hide_windows,
        interactive_random,
        modal,
        place_cursor,
        prepare_progress,
        random,
        random_seed,
        reset_object,
        reset_windows,
        scroll,
        set_exit,
        set_modal,
        setup_windows,
        show_error,
        show_grf_error,
        show_progress,
        show_windows,
        startup_companies,
        string_widths,
        unshow_error,

        callback,
        company_valid,
        exception_kind,
        increase_progress,
        industry_begin,
        industry_end,
        initialize,
        landscape_begin,
        landscape_end,
        load_sprites,
        object_begin,
        object_end,
        restore_company,
        save,
        script_unwind,
        session_end,
        session_frame,
        set_progress,
        town_begin,
        town_end,
        trash_company,
        tree_end,
    };
}

#[cfg(test)]
mod tests {
    use super::{
        Failure, Frame, GENERATE_NEW_SEED, GWAbortProc, GenWorld, GenWorldInfo, GenWorldMode,
        SetupFrame, WorldServices, abort_generating_world, generate_world,
        generate_world_set_abort_callback, handle_generating_world_abortion,
        is_generating_world_aborted,
    };
    use crate::company_type::CompanyID;
    use crate::openttd::{GameMode, SwitchMode};
    use std::cell::Cell;

    thread_local! {
        static LOCAL: Cell<u8> = const { Cell::new(3) };
        static CURRENT: Cell<u8> = const { Cell::new(3) };
        static DRAWS: Cell<u32> = const { Cell::new(0) };
        static INITIALIZED: Cell<Option<(GenWorldMode, u32, u32)>> = const { Cell::new(None) };
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn nothing() {}
    extern "C" fn set_modal(_: bool) {}
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    extern "C" fn current_company() -> u8 {
        CURRENT.get()
    }
    extern "C" fn set_local_company_id(id: u8) {
        LOCAL.set(id);
    }
    extern "C" fn set_current_company(id: u8) {
        CURRENT.set(id);
    }
    /// `InitializeGame`: records the `GenWorldInfo` it observes.
    extern "C" fn initialize(_: *mut SetupFrame, size_x: u32, size_y: u32, _: bool) -> bool {
        let info = GenWorldInfo::get();
        assert_eq!((size_x, size_y), (info.size_x.get(), info.size_y.get()));
        INITIALIZED.set(Some((info.mode.get(), size_x, size_y)));
        true
    }
    extern "C" fn interactive_random() -> u32 {
        DRAWS.set(DRAWS.get() + 1);
        0x8765_4321
    }
    /// `GfxLoadSprites`, which threw: the front stops after both setting stores.
    extern "C" fn load_sprites(_: *mut SetupFrame) -> bool {
        false
    }
    extern "C" fn setup_begin(_: *mut crate::session::Frame) -> *mut SetupFrame {
        std::ptr::null_mut()
    }
    extern "C" fn setup_end(_: *mut crate::session::Frame) -> bool {
        true
    }
    const WORLD: WorldServices = WorldServices {
        interactive_random,
        modal: no,
        prepare_progress: nothing,
        set_modal,
        initialize,
        load_sprites,
        ..crate::test_tables::WORLD
    };
    extern "C" fn world() -> *const WorldServices {
        &WORLD
    }

    /// `GenerateWorld`'s two setting stores, which no scenario reaches since each fixes the
    /// seed: with `map_height_limit` 0 the heightmap arm stores `max(30, min(255, estimate +
    /// 15))`, and `GENERATE_NEW_SEED` takes one `InteractiveRandom` draw. `GenWorldInfo`'s mode
    /// and sizes are written before `InitializeGame` runs, and `_local_company` becomes the
    /// spectator after `GenWorldInfo::lc` keeps it.
    #[test]
    fn generate_world_stores_the_height_limit_and_a_new_seed() {
        crate::window_func::testing::take();
        for (estimate, limit) in [(7_u8, 30_u8), (100, 115), (250, 255)] {
            LOCAL.set(3);
            CURRENT.set(3);
            DRAWS.set(0);
            INITIALIZED.set(None);
            let height_limit: &'static Cell<u8> = Box::leak(Box::new(Cell::new(0)));
            let seed: &'static Cell<u32> = Box::leak(Box::new(Cell::new(GENERATE_NEW_SEED)));
            let heightmap_height: &'static u8 = Box::leak(Box::new(estimate));
            let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
                map_height_limit: height_limit.as_ptr(),
                generation_seed: seed.as_ptr(),
                heightmap_height,
                ..crate::settings_type::SettingAddresses::NULL
            }));
            let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
                company_identity: crate::test_kit::no_companies,
                current_company,
                local_company,
                screen_dirty: nothing,
                set_local_company_id,
                settings,
                ..crate::test_tables::SHARED
            }));
            let finance: &'static _ = Box::leak(Box::new(crate::company::FinanceServices {
                set_current_company,
                ..crate::test_tables::FINANCE
            }));
            let identity: &'static _ = Box::leak(Box::new(crate::company_identity::Services {
                groups: crate::test_tables::groups_over_one_vehicle(0).0,
                ..crate::test_tables::COMPANY_IDENTITY
            }));
            let company: &'static _ = Box::leak(Box::new(crate::company::Services {
                close_construction_windows: nothing,
                finance,
                identity,
                shared,
                ..crate::test_tables::COMPANY
            }));
            let session = crate::session::Services {
                company,
                shared,
                world,
                world_setup_begin: setup_begin,
                world_setup_end: setup_end,
                ..crate::test_tables::SESSION
            };

            let outcome = generate_world(
                &crate::session::Session::new(&session, std::ptr::null_mut()),
                GenWorldMode::GWM_HEIGHTMAP,
                64,
                32,
                true,
            );

            assert_eq!(outcome, Ok(()));
            assert!(INITIALIZED.get() == Some((GenWorldMode::GWM_HEIGHTMAP, 64, 32)));
            assert_eq!(height_limit.get(), limit, "estimate {estimate}");
            assert_eq!(seed.get(), 0x8765_4321);
            assert_eq!(DRAWS.get(), 1);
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
        if crate::services_assert::isolate_test_record(
            "genworld::tests::an_abort_requested_on_another_thread_runs_the_last_callback",
        ) {
            return;
        }
        thread_local! {
            static RAN: Cell<[u32; 2]> = const { Cell::new([0; 2]) };
        }
        extern "C" fn first() {
            RAN.set([RAN.get()[0] + 1, RAN.get()[1]]);
        }
        extern "C" fn second() {
            RAN.set([RAN.get()[0], RAN.get()[1] + 1]);
        }
        extern "C" fn callback(_: *mut Frame, proc: GWAbortProc) -> bool {
            proc();
            true
        }
        const ABORTED: WorldServices = WorldServices {
            callback,
            exit_game: no,
            ..crate::test_tables::WORLD
        };
        assert!(!is_generating_world_aborted(&ABORTED));
        std::thread::spawn(abort_generating_world).join().unwrap();
        assert!(is_generating_world_aborted(&ABORTED));
        assert!(
            std::thread::spawn(|| is_generating_world_aborted(&ABORTED))
                .join()
                .unwrap()
        );

        let world = GenWorld {
            s: &ABORTED,
            frame: std::ptr::null_mut(),
        };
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
            assert!(matches!(
                handle_generating_world_abortion(&world),
                Failure::Abort
            ));
            assert_eq!(RAN.get(), ran);
            assert_eq!(crate::session::switch_mode(), switch);
        }
    }
}
