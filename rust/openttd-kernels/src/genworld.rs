/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Complete world-generation lifecycle and canonical process-wide state.
//! Native map/pool/resources remain behind typed services. The native bool
//! alias shares static storage; accesses hold the game-state mutex and end
//! before any progress yield or synchronous callback. No panic unwinds.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::too_many_lines,
    clippy::cast_possible_truncation
)]
use crate::direction_type::DiagDirection;

/// `GenWorldProgress : uint8_t`.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Progress(pub u8);
/// `GWP_LANDSCAPE`.
pub const GWP_LANDSCAPE: Progress = Progress(1);
/// `GWP_RIVER`.
pub const GWP_RIVER: Progress = Progress(2);
/// Native `LandscapeGenerator : uint8_t`. Order of these enums has to be the same as in
/// `lang/english.txt`. Otherwise you will get inconsistent behaviour.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LandscapeGenerator(pub u8);
impl LandscapeGenerator {
    /// The original landscape generator
    pub const LG_ORIGINAL: Self = Self(0);
    /// `TerraGenesis` Perlin landscape generator
    pub const LG_TERRAGENESIS: Self = Self(1);
}
/// `CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY`: value for custom terrain type in difficulty
/// settings.
pub const CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY: u32 = 5;
/// `CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY`.
pub const CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY: u8 = 4;
/// Original map height limit (`MAP_HEIGHT_LIMIT_ORIGINAL`).
pub(crate) const MAP_HEIGHT_LIMIT_ORIGINAL: u32 = 15;

use crate::bitmath_func::gb;
use crate::clear_map::{CLEAR_DESERT, CLEAR_ROCKS, CLEAR_ROUGH};
use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::game_state::GameState;
use crate::landscape_generation;
use crate::openttd::{GameMode, SwitchMode};
use crate::raw_field::{read_field, write_field};
use crate::services::ClearGroundType;
use crate::tile_type::{DEF_SNOWLINE_HEIGHT, MAX_MAP_HEIGHT_LIMIT, MP_CLEAR, TileIndex};

/// Native `GenWorldMode`, retaining its full byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mode(pub u8);
pub const GWM_EMPTY: Mode = Mode(1);
pub const GWM_NEWGAME: Mode = Mode(0);
pub const GWM_RANDOM: Mode = Mode(2);
impl Mode {
    /// Generate a newgame from a heightmap
    pub const GWM_HEIGHTMAP: Self = Self(3);
}
pub const MAP_HEIGHT_LIMIT_AUTO_MINIMUM: u32 = 30;
pub const MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM: u32 = 15;
pub const GENERATE_NEW_SEED: u32 = u32::MAX;
pub const GWP_MAP_INIT: Progress = Progress(0);
pub const GWP_ROUGH_ROCKY: Progress = Progress(3);
pub const GWP_OBJECT: Progress = Progress(7);
pub const GWP_GAME_INIT: Progress = Progress(9);
pub const GWP_RUNTILELOOP: Progress = Progress(10);
pub const GWP_RUNSCRIPT: Progress = Progress(11);
pub const GWP_GAME_START: Progress = Progress(12);
pub type Callback = Option<extern "C" fn()>;

#[derive(Clone, Copy)]
enum Completion {
    Native(Callback),
    NewGame,
    Editor,
}
pub(crate) fn session_callback(editor: bool) {
    write_field!(
        INFO.get(),
        done,
        if editor {
            Completion::Editor
        } else {
            Completion::NewGame
        }
    );
}
struct Info {
    abort: bool,
    mode: Mode,
    local_company: CompanyID,
    size_x: u32,
    size_y: u32,
    done: Completion,
    abort_callback: Callback,
    generating: bool,
}
// Native bool lvalues address only `generating`. No owner reference is formed,
// and every field access ends before progress/yield or callback reentry.
static INFO: GameState<Info> = GameState::new(Info {
    abort: false,
    mode: Mode(0),
    local_company: CompanyID(0),
    size_x: 0,
    size_y: 0,
    done: Completion::Native(None),
    abort_callback: None,
    generating: false,
});
#[repr(C)]
pub struct Frame {
    _private: [u8; 0],
}
#[repr(C)]
pub struct SetupFrame {
    _opaque: [u8; 0],
}

#[repr(C)]
pub struct LandscapeCall {
    pub frame: *mut landscape_generation::Frame,
    pub decoder: *const crate::heightmap::Input,
}
#[repr(C)]
pub struct TownCall {
    pub frame: *mut crate::town::founding::Frame,
    pub names: *mut crate::town::names::NameFrame,
    pub road: *const crate::road_cmd::CommandContext,
    pub layout: crate::town::founding::TownLayout,
}
#[repr(C)]
pub struct ObjectCall {
    pub frame: *mut crate::objects::GenerationFrame,
    pub out: *mut crate::services::CommandCost,
    pub tmp: *mut crate::services::CommandCost,
    pub aux: *mut crate::services::CommandCost,
}

#[repr(C)]
pub struct WorldServices {
    pub landscape: *const landscape_generation::GenerationServices,
    pub company: *const crate::timer_game_common::ClockCompany,
    pub town: *const crate::town::founding::FoundingServices,
    pub industry: *const crate::industry::Services,
    pub industry_generation: *const crate::industry::GenerationServices,
    pub objects: *const crate::objects::ObjectServices,
    pub engines: *const crate::engine::Services,
    pub disasters: *const crate::disaster::Services,
    pub modal: extern "C" fn() -> bool,
    pub set_modal: extern "C" fn(bool),
    pub initialize: extern "C" fn(*mut SetupFrame, u32, u32, bool) -> bool,
    pub prepare_progress: extern "C" fn(),
    pub height_limit: extern "C" fn(u8),
    pub session: *const crate::session::Services,
    pub session_frame: extern "C" fn(*mut Frame) -> *mut crate::session::Frame,
    pub session_end: extern "C" fn(*mut Frame) -> bool,
    pub set_seed: extern "C" fn(u32),
    pub interactive_random: extern "C" fn() -> u32,
    pub random_seed: extern "C" fn(u32),
    pub load_sprites: extern "C" fn(*mut SetupFrame) -> bool,
    pub string_widths: extern "C" fn(),
    pub reset_windows: extern "C" fn(),
    pub setup_windows: extern "C" fn(),
    pub unshow_error: extern "C" fn(),
    pub close_windows: extern "C" fn(),
    pub hide_windows: extern "C" fn(),
    pub show_progress: extern "C" fn(),
    pub show_windows: extern "C" fn(),
    pub reset_object: extern "C" fn(),
    pub show_grf_error: extern "C" fn(),
    pub randomizers: extern "C" fn(),
    pub startup_companies: extern "C" fn(),
    pub place_cursor: extern "C" fn(),
    pub scroll: extern "C" fn(TileIndex),
    pub busy: extern "C" fn(bool),
    pub close_progress: extern "C" fn(),
    pub show_error: extern "C" fn(),
    pub set_progress: extern "C" fn(*mut Frame, Progress, u32) -> bool,
    pub increase_progress: extern "C" fn(*mut Frame, Progress) -> bool,
    pub count_land: extern "C" fn(),
    pub landscape_begin: extern "C" fn(*mut Frame) -> LandscapeCall,
    pub landscape_end: extern "C" fn(*mut Frame) -> bool,
    pub town_begin: extern "C" fn(*mut Frame) -> TownCall,
    pub town_end: extern "C" fn(*mut Frame) -> bool,
    pub industry_builder: extern "C" fn() -> *mut crate::industry::Builder,
    pub industry_begin: extern "C" fn(*mut Frame) -> *mut crate::industry::GenerationContext,
    pub industry_end: extern "C" fn(*mut Frame),
    pub object_begin: extern "C" fn(*mut Frame) -> ObjectCall,
    pub object_end: extern "C" fn(*mut Frame),
    pub tree_end: extern "C" fn(*mut Frame),
    pub loop_begin: extern "C" fn(*mut Frame) -> *const landscape_generation::Loop,
    pub loop_end: extern "C" fn(*mut Frame),
    pub advance_tick: extern "C" fn(),
    pub script_start: extern "C" fn(*mut Frame) -> bool,
    pub script_loop: extern "C" fn(*mut Frame) -> bool,
    pub script_exists: extern "C" fn() -> bool,
    pub script_sleeping: extern "C" fn() -> bool,
    pub trash_company: extern "C" fn(*mut Frame),
    pub company_valid: extern "C" fn(*mut Frame) -> bool,
    pub restore_company: extern "C" fn(*mut Frame),
    pub callback: extern "C" fn(*mut Frame, Callback) -> bool,
    pub exception_kind: extern "C" fn(*mut Frame) -> u8,
    pub dedicated: extern "C" fn() -> bool,
    pub exit_game: extern "C" fn() -> bool,
    pub set_exit: extern "C" fn(),
    pub save: extern "C" fn(*mut Frame) -> bool,
}

/// `_generating_world` at the caller's serialized observation point.
pub(crate) fn generating() -> bool {
    read_field!(INFO.get(), generating)
}

/// `_generating_world = value` at the caller's serialized point.
pub(crate) fn set_generating(value: bool) {
    write_field!(INFO.get(), generating, value);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_generating_world() -> *mut bool {
    unsafe { std::ptr::addr_of_mut!((*INFO.get()).generating) }
}
pub(crate) fn set_native_callback(callback: Callback) {
    write_field!(INFO.get(), done, Completion::Native(callback));
}
/// `GenerateWorldSetAbortCallback`.
pub(crate) fn set_abort_callback(callback: Callback) {
    write_field!(INFO.get(), abort_callback, callback);
}
#[cfg(feature = "native-test-support")]
pub(crate) fn abort_callback() -> Callback {
    read_field!(INFO.get(), abort_callback)
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_world_request_abort() {
    write_field!(INFO.get(), abort, true);
}
/// # Safety
/// The immutable native service table is live; serialized game-state entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_world_aborted_abi(s: &WorldServices) -> u8 {
    u8::from(read_field!(INFO.get(), abort) || (s.exit_game)())
}
/// # Safety
/// The native exception frame is live; callbacks catch before returning to Rust.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_world_handle_abort_abi(
    s: &WorldServices,
    frame: *mut Frame,
) -> u8 {
    crate::session::set_switch_mode(if crate::session::game_mode() == GameMode::GM_EDITOR {
        SwitchMode::SM_EDITOR
    } else {
        SwitchMode::SM_MENU
    });
    if let Some(callback) = read_field!(INFO.get(), abort_callback) {
        return u8::from((s.callback)(frame, Some(callback)));
    }
    u8::from(true)
}
/// # Safety
/// Live call-local native frame and immutable services. Native exceptions return
/// through the frame; no owner borrow spans initialization, resources or progress.
pub(crate) unsafe fn setup(
    s: &WorldServices,
    frame: *mut SetupFrame,
    mode: Mode,
    size_x: u32,
    size_y: u32,
    reset_settings: bool,
) -> bool {
    if (s.modal)() {
        return false;
    }
    write_field!(INFO.get(), mode, mode);
    write_field!(INFO.get(), size_x, size_x);
    write_field!(INFO.get(), size_y, size_y);
    (s.set_modal)(true);
    write_field!(INFO.get(), abort, false);
    write_field!(INFO.get(), abort_callback, None);
    write_field!(
        INFO.get(),
        local_company,
        CompanyID((unsafe { &*(*s.company).services }.shared.local_company)())
    );
    crate::company::set_local_company(unsafe { &*(*s.company).services }, CompanyID::SPECTATOR);
    if !(s.initialize)(
        frame,
        read_field!(INFO.get(), size_x),
        read_field!(INFO.get(), size_y),
        reset_settings,
    ) {
        return false;
    }
    (s.prepare_progress)();
    let settings = unsafe { (*(*s.landscape).shared).settings() };
    if unsafe { settings.height_limit.read() } == 0 {
        let mode = read_field!(INFO.get(), mode);
        let height = if mode == GWM_EMPTY && crate::session::game_mode() != GameMode::GM_MENU {
            u32::from(unsafe { settings.se_flat_world_height.read() })
        } else if mode == Mode::GWM_HEIGHTMAP {
            u32::from(unsafe { settings.heightmap_height.read() })
        } else if LandscapeGenerator(unsafe { settings.land_generator.read() })
            == LandscapeGenerator::LG_TERRAGENESIS
        {
            crate::tgp::get_estimation_tgp_map_height(unsafe { &*(*s.landscape).shared })
        } else {
            0
        };
        (s.height_limit)(
            height
                .wrapping_add(MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM)
                .clamp(MAP_HEIGHT_LIMIT_AUTO_MINIMUM, MAX_MAP_HEIGHT_LIMIT) as u8,
        );
    }
    if generation_seed(s) == GENERATE_NEW_SEED {
        (s.set_seed)((s.interactive_random)());
    }
    if !(s.load_sprites)(frame) {
        return false;
    }
    crate::type_registry::openttd_rust_rail_saved_current();
    crate::type_registry::openttd_rust_road_saved_current();
    let town = unsafe { &*s.town };
    let growth = unsafe { &*town.growth };
    unsafe {
        crate::town::resolver::initialize_building_counts(
            growth,
            &*town.shared,
            std::ptr::null_mut(),
            (growth.house_count)() as usize,
        );
    }
    (s.string_widths)();
    (s.reset_windows)();
    (s.setup_windows)();
    (s.place_cursor)();
    (s.unshow_error)();
    (s.close_windows)();
    (s.hide_windows)();
    (s.show_progress)();
    let a = unsafe { &*s.landscape };
    let shared = unsafe { &*a.shared };
    let map = shared.map();
    let size_y = (shared.map_max_y)() + 1;
    (s.scroll)(map.tile_xy(map.size_x() / 2, size_y / 2));
    true
}
#[derive(Clone, Copy)]
enum Failure {
    Abort,
    Native,
}
fn native(success: bool) -> Result<(), Failure> {
    if success {
        Ok(())
    } else {
        Err(Failure::Native)
    }
}
struct World<'a> {
    s: &'a WorldServices,
    frame: *mut Frame,
}
impl World<'_> {
    fn set_progress(&self, stage: Progress, total: u32) -> Result<(), Failure> {
        native((self.s.set_progress)(self.frame, stage, total))
    }
    fn increase(&self, stage: Progress) -> Result<(), Failure> {
        native((self.s.increase_progress)(self.frame, stage))
    }
    fn cleanup(&self) {
        write_field!(INFO.get(), generating, false);
        (self.s.busy)(false);
        (self.s.set_modal)(false);
        write_field!(INFO.get(), done, Completion::Native(None));
        write_field!(INFO.get(), abort_callback, None);
        (self.s.close_progress)();
        (self.s.show_error)();
        (unsafe { &*(*self.s.landscape).shared }.screen_dirty)();
    }
    fn abort(&self) -> Result<(), Failure> {
        native(unsafe { openttd_rust_world_handle_abort_abi(self.s, self.frame) != 0 })?;
        Err(Failure::Abort)
    }
    fn clear_tiles(&self) -> Result<(), Failure> {
        let a = unsafe { &*self.s.landscape };
        let shared = unsafe { &*a.shared };
        let clear = unsafe { &*a.clear };
        let map = shared.map();
        let size_y = (shared.map_max_y)() + 1;
        let mut count = map.scale_by_size(size_y, gb(shared.random(), 0, 10) + 0x400);
        let rocky = map.scale_by_size(size_y, gb(shared.random(), 0, 7) + 0x80);
        self.set_progress(GWP_ROUGH_ROCKY, rocky.wrapping_add(count))?;
        loop {
            self.increase(GWP_ROUGH_ROCKY)?;
            let tile = map.random_tile_seed(size_y, shared.random()).0;
            if (shared.tile_type)(tile) == MP_CLEAR && (shared.clear_ground)(tile).0 != CLEAR_DESERT
            {
                (clear.set_ground)(tile, ClearGroundType(CLEAR_ROUGH), 3);
            }
            count = count.wrapping_sub(1);
            if count == 0 {
                break;
            }
        }
        count = rocky;
        loop {
            let r = shared.random();
            let mut tile = map.random_tile_seed(size_y, r).0;
            self.increase(GWP_ROUGH_ROCKY)?;
            if (shared.tile_type)(tile) == MP_CLEAR && (shared.clear_ground)(tile).0 != CLEAR_DESERT
            {
                let mut remaining = gb(r, 16, 4) + 5;
                'patch: loop {
                    (clear.set_ground)(tile, ClearGroundType(CLEAR_ROCKS), 3);
                    (shared.mark_dirty)(tile);
                    loop {
                        remaining = remaining.wrapping_sub(1);
                        if remaining == 0 {
                            break 'patch;
                        }
                        let next = (TileIndex(tile)
                            + map.tile_offs_by_diag_dir(
                                DiagDirection(gb(shared.random(), 0, 2) as u8),
                                crate::map_func::native_check,
                            ))
                        .0;
                        if (shared.tile_type)(next) == MP_CLEAR
                            && (shared.clear_ground)(next).0 != CLEAR_DESERT
                        {
                            tile = next;
                            break;
                        }
                    }
                }
            }
            count = count.wrapping_sub(1);
            if count == 0 {
                break;
            }
        }
        Ok(())
    }
    fn landscape(&self) -> Result<bool, Failure> {
        let s = self.s;
        let call = (s.landscape_begin)(self.frame);
        let mode = read_field!(INFO.get(), mode);
        let generated = unsafe {
            landscape_generation::generate_landscape(s.landscape, call.frame, call.decoder, mode)
        };
        native((s.landscape_end)(self.frame))?;
        Ok(generated)
    }
    fn populate(&self) -> Result<(), Failure> {
        let s = self.s;
        let call = (s.town_begin)(self.frame);
        let mut result = false;
        let completed = unsafe {
            crate::town::founding::generate_towns(
                crate::town::founding::FoundTownContext {
                    s: s.town,
                    road: call.road,
                    frame: call.frame,
                    name_frame: call.names,
                },
                call.layout,
                None,
                &mut result,
            )
        };
        (s.town_end)(self.frame);
        native(completed)?;
        if !result {
            return self.abort();
        }
        let context = (s.industry_begin)(self.frame);
        let completed = unsafe {
            crate::industry::generate_industries(
                (s.industry_builder)(),
                context,
                &*s.industry,
                &*s.industry_generation,
            )
        };
        (s.industry_end)(self.frame);
        native(completed)?;
        let call = (s.object_begin)(self.frame);
        let completed = unsafe {
            crate::objects::generate_objects(s.objects, call.out, call.tmp, call.aux, call.frame)
        };
        (s.object_end)(self.frame);
        native(completed)?;
        let a = unsafe { &*s.landscape };
        let aborted = unsafe { crate::trees::generate(a.trees, a.shared) };
        if aborted {
            (s.tree_end)(self.frame);
            return Err(Failure::Native);
        }
        Ok(())
    }
    fn tile_loop(&self) {
        let s = self.s;
        let call = unsafe { &*(s.loop_begin)(self.frame) };
        unsafe {
            crate::tile_loop::run(call.settings, call.services);
        }
        (s.loop_end)(self.frame);
    }
    #[allow(clippy::if_not_else)]
    fn generate(&self) -> Result<(), Failure> {
        let s = self.s;
        write_field!(INFO.get(), generating, true);
        if (s.dedicated)() {
            debug!(net, 3, "Generating map, please wait...");
        }
        (s.random_seed)(generation_seed(s));
        self.set_progress(GWP_MAP_INIT, 2)?;
        (s.place_cursor)();
        (s.randomizers)();
        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_ENTER_GAMELOOP,
            false,
        );
        self.increase(GWP_MAP_INIT)?;
        let company = unsafe { &*s.company };
        crate::company::startup_economy(unsafe { &*company.services }, (s.industry_builder)());
        if !crate::town::policy::road_types(unsafe { &*(*s.town).growth }) {
            return self.abort();
        }
        let generated = read_field!(INFO.get(), mode) != GWM_EMPTY && self.landscape()?;
        if !generated {
            self.set_progress(GWP_OBJECT, 1)?;
            let a = unsafe { &*s.landscape };
            let shared = unsafe { &*a.shared };
            if unsafe { shared.settings().freeform_edges.read() } {
                let map = shared.map();
                let view = crate::map_func::World::new(shared);
                let freeform = || unsafe { shared.settings().freeform_edges.read() };
                for x in 0..map.size_x() {
                    crate::void_map::make_void_raw(&view, map.tile_xy(x, 0).0, freeform);
                }
                for y in 0..=(shared.map_max_y)() {
                    crate::void_map::make_void_raw(&view, map.tile_xy(0, y).0, freeform);
                }
            }
            if crate::session::game_mode() != GameMode::GM_MENU {
                let settings = shared.settings();
                unsafe {
                    landscape_generation::flat_empty_world(
                        s.landscape,
                        settings.se_flat_world_height.read(),
                    );
                }
            }
            unsafe {
                landscape_generation::convert_ground_tiles_into_water_tiles(s.landscape);
            }
            (s.count_land)();
            self.increase(GWP_OBJECT)?;
            shared.settings().set_snow_line_height(DEF_SNOWLINE_HEIGHT);
        } else {
            self.clear_tiles()?;
            (s.count_land)();
            if crate::session::game_mode() != GameMode::GM_EDITOR {
                self.populate()?;
            }
        }
        self.set_progress(GWP_GAME_INIT, 3)?;
        (s.startup_companies)();
        self.increase(GWP_GAME_INIT)?;
        unsafe {
            crate::engine::startup_engines(&*s.engines);
        }
        self.increase(GWP_GAME_INIT)?;
        unsafe {
            crate::disaster::startup_disasters(s.disasters);
        }
        write_field!(INFO.get(), generating, false);
        native((s.script_start)(self.frame))?;
        if read_field!(INFO.get(), mode) != GWM_EMPTY {
            self.set_progress(GWP_RUNTILELOOP, 0x500)?;
            for _ in 0..0x500 {
                self.tile_loop();
                (s.advance_tick)();
                self.increase(GWP_RUNTILELOOP)?;
            }
            if crate::session::game_mode() != GameMode::GM_EDITOR && (s.script_exists)() {
                self.set_progress(GWP_RUNSCRIPT, 2500)?;
                write_field!(INFO.get(), generating, true);
                for _ in 0..2500 {
                    native((s.script_loop)(self.frame))?;
                    self.increase(GWP_RUNSCRIPT)?;
                    if (s.script_sleeping)() {
                        break;
                    }
                }
                write_field!(INFO.get(), generating, false);
            }
        }
        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
            false,
        );
        (s.reset_object)();
        (s.trash_company)(self.frame);
        // `_current_company = _local_company = GenWorldInfo::lc`.
        let company = unsafe { &*(*s.company).services };
        let lc = read_field!(INFO.get(), local_company);
        (company.shared.set_local_company_id)(lc.0);
        (company.finance.set_current_company)(lc.0);
        if crate::session::game_mode() != GameMode::GM_MENU {
            (s.show_windows)();
        }
        self.set_progress(GWP_GAME_START, 1)?;
        match read_field!(INFO.get(), done) {
            Completion::Native(Some(callback)) => native((s.callback)(self.frame, Some(callback)))?,
            Completion::Native(None) => {}
            Completion::Editor => crate::company::set_local_company(
                unsafe { &*(*s.company).services },
                CompanyID::NONE,
            ),
            Completion::NewGame => {
                let frame = (s.session_frame)(self.frame);
                let _ = crate::session::Session::new(unsafe { &*s.session }, frame)
                    .make_new_game_done();
                native((s.session_end)(self.frame))?;
            }
        }
        self.increase(GWP_GAME_START)?;
        self.cleanup();
        (s.show_grf_error)();
        if (s.dedicated)() {
            debug!(net, 3, "Map generated, starting game");
        }
        debug!(desync, 1, "new_map: {:08x}", generation_seed(s));
        if crate::debug::level(|l| l.desync) > 0 {
            native((s.save)(self.frame))?;
        }
        Ok(())
    }
}
/// # Safety
/// The native Backup<CompanyID> and exception/resource frames live through the
/// synchronous call. Named throwing services catch inside those frames; Rust
/// panics abort. No native container or owner borrow spans reentry or yielding.
fn run(s: &WorldServices, frame: *mut Frame) -> u8 {
    let world = World { s, frame };
    match world.generate() {
        Ok(()) => 0,
        Err(Failure::Native) if (s.exception_kind)(frame) != 1 => 2,
        Err(_) => {
            world.cleanup();
            crate::newgrf_storage::switch_mode(
                crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_GAMELOOP,
                true,
            );
            if (s.company_valid)(frame) {
                (s.restore_company)(frame);
            }
            if (s.dedicated)() {
                debug!(net, 0, "Generating map failed; closing server");
                (s.set_exit)();
            } else {
                let call = (s.session_frame)(frame);
                let _ = crate::session::Session::new(unsafe { &*s.session }, call)
                    .switch_to_mode(crate::session::switch_mode());
                if !(s.session_end)(frame) {
                    return 2;
                }
            }
            1
        }
    }
}

/// `_settings_game.game_creation.generation_seed`, read through the shared catalog.
fn generation_seed(s: &WorldServices) -> u32 {
    unsafe { (*(*s.landscape).shared).settings().generation_seed.read() }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDWorldLandscape" ["genworld"] => LandscapeCall { frame, decoder, };
    "OpenTTDWorldTown" ["genworld"] => TownCall { frame, names, road, layout, };
    "OpenTTDWorldObject" ["genworld"] => ObjectCall { frame, out, tmp, aux, };
    "OpenTTDWorldServices" ["genworld"] => WorldServices {
        landscape,
        company,
        town,
        industry,
        industry_generation,
        objects,
        engines,
        disasters,
        modal,
        set_modal,
        initialize,
        prepare_progress,
        height_limit,
        session,
        session_frame,
        session_end,
        set_seed,
        interactive_random,
        random_seed,
        load_sprites,
        string_widths,
        reset_windows,
        setup_windows,
        unshow_error,
        close_windows,
        hide_windows,
        show_progress,
        show_windows,
        reset_object,
        show_grf_error,
        randomizers,
        startup_companies,
        place_cursor,
        scroll,
        busy,
        close_progress,
        show_error,
        set_progress,
        increase_progress,
        count_land,
        landscape_begin,
        landscape_end,
        town_begin,
        town_end,
        industry_builder,
        industry_begin,
        industry_end,
        object_begin,
        object_end,
        tree_end,
        loop_begin,
        loop_end,
        advance_tick,
        script_start,
        script_loop,
        script_exists,
        script_sleeping,
        trash_company,
        company_valid,
        restore_company,
        callback,
        exception_kind,
        dedicated,
        exit_game,
        set_exit,
        save,
    };
}

/// `GenerateWorld` to its `_GenerateWorld()`: set up the generation of `mode` at `size_x` by
/// `size_y`, resetting the settings if `reset_settings`, and generate the world unless the
/// setup stops.
pub(crate) fn generate_world(
    session: &crate::session::Session<'_>,
    mode: Mode,
    size_x: u32,
    size_y: u32,
    reset_settings: bool,
) -> crate::session::Outcome {
    let s = session.services();
    let setup = (s.world_setup_begin)(session.frame());
    let ready =
        unsafe { self::setup(session.world(), setup, mode, size_x, size_y, reset_settings) };
    crate::session::complete((s.world_setup_end)(session.frame()))?;
    if ready {
        crate::session::complete(generate(s, session.frame()))?;
    }
    Ok(())
}

/// # Safety
/// The native setup and profiling frames stay live through synchronous generation.
/// A nonnull callback pointer is readable at entry; its nullable value is copied
/// before setup and never borrowed across generation or callback reentry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_session_generate_abi(
    s: &crate::session::Services,
    frame: *mut crate::session::Frame,
    kind: Mode,
    x: u32,
    y: u32,
    reset: bool,
    callback: *const Callback,
) -> u8 {
    if !callback.is_null() {
        set_native_callback(unsafe { callback.read() });
    }
    u8::from(generate_world(&crate::session::Session::new(s, frame), kind, x, y, reset).is_ok())
}

// This is the candidate profiling entry replacing the original _GenerateWorld.
#[inline(never)]
pub(crate) fn generate(
    session: &crate::session::Services,
    parent: *mut crate::session::Frame,
) -> bool {
    let mut storage = std::mem::MaybeUninit::<crate::session::WorldFrameStorage>::uninit();
    let frame = (session.world_frame_begin)(storage.as_mut_ptr());
    let result = run(unsafe { &*(session.world)() }, frame);
    (session.world_frame_end)(parent, frame, result)
}
