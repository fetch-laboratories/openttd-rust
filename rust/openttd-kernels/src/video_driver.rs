/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base of all video drivers (`video/video_driver.hpp`, `video/video_driver.cpp`), with the
//! settings that `video/video_driver.cpp` and `video/win32_v.cpp` define, the main-thread command
//! queue, and dispatch to either a Rust [`VideoDriver`] or a C++ `NativeVideoDriver`.
//!
//! # Contract
//!
//! - [`Services`] is bound before `main`, for the process.
//! - A Rust driver's state lives in statics of its module; [`VideoDriverBase`] stores per-driver
//!   loop state in [`Cell`] fields copied out before every call so no borrow spans a callback.
//! - C++ reads and writes `_video_hw_accel`, `_video_vsync` and `_window_maximize` in place under
//!   the game-state mutex.
//! - Unlocked accesses outside the game-state mutex match the original:
//!   - Between two game loops, `ottd:game` reads `_pause_mode`, `_game_speed` (both relaxed
//!     atomics in [`crate::session`] and [`crate::gfx_func::screen`]) and `_exit_game` (atomic in
//!     [`crate::openttd`]).
//!   - Around the lock, the main thread reads `refresh_rate` and `_video_vsync`, accesses
//!     `_screen` and its `dst_ptr`, the current blitter and its palette, and `OpenGLBackend`.
//!   - While painting, the main thread records `PFE_VIDEO` under a dedicated lock when threaded
//!     ([`crate::framerate_type`]), and the next draw tick publishes it under the game-state lock.
//! - The active driver pointer is published atomically in [`crate::driver`] so any thread (fatal
//!   errors, crash handler) may query or stop it without taking a lock.

use crate::driver::{DriverFactory, DriverType, Maker};
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::Dimension;
use crate::gfx_type::MILLISECONDS_PER_TICK;
use crate::misc::steady_clock_nanoseconds;
use crate::services::ByteSpan;
use crate::session::{Outcome, Session};
use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::c_void;
use std::ops::{Deref, DerefMut};
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
use std::thread::JoinHandle;

/// `VideoDriver::DEFAULT_WINDOW_WIDTH`: default window width.
pub(crate) const DEFAULT_WINDOW_WIDTH: u32 = 640;
/// `VideoDriver::DEFAULT_WINDOW_HEIGHT`: default window height.
pub(crate) const DEFAULT_WINDOW_HEIGHT: u32 = 480;
/// Default screen size returned by `VideoDriver::GetScreenSize`.
pub(crate) const DEFAULT_SCREEN_SIZE: Dimension = Dimension {
    width: DEFAULT_WINDOW_WIDTH,
    height: DEFAULT_WINDOW_HEIGHT,
};
/// `VideoDriver::ALLOWED_DRIFT`: how many times videodriver can miss deadlines without it being
/// overly compensated.
const ALLOWED_DRIFT: i64 = 5;

/// `_video_hw_accel`: whether to consider hardware accelerated video drivers on startup.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_video_hw_accel")]
pub(crate) static VIDEO_HW_ACCEL: GameState<bool> = GameState::new(false);
/// `_video_vsync`: whether we should use vsync (only if active video driver supports HW
/// acceleration).
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_video_vsync")]
pub(crate) static VIDEO_VSYNC: GameState<bool> = GameState::new(false);
/// `_window_maximize`: whether the game starts in a maximized window.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_window_maximize")]
pub(crate) static WINDOW_MAXIMIZE: GameState<bool> = GameState::new(false);

/// A mutex whose lock and unlock transitions emit `ThreadSanitizer` acquire/release annotations in
/// `TSan` builds, where C++ alone is instrumented and a plain `std::sync::Mutex` would otherwise
/// hide synchronization between C++ accesses protected by the lock.
pub(crate) struct VideoMutex<T>(Mutex<T>);

impl<T> VideoMutex<T> {
    /// Wrap `value` in a new mutex.
    pub(crate) const fn new(value: T) -> Self {
        Self(Mutex::new(value))
    }

    /// Acquire the mutex, ignoring poisoning as the original's `std::mutex` has none.
    #[cfg(not(openttd_tsan))]
    pub(crate) fn lock(&self) -> VideoMutexGuard<'_, T> {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        VideoMutexGuard { guard }
    }

    /// Acquire the mutex and notify ThreadSanitizer of the acquire edge.
    #[cfg(openttd_tsan)]
    #[expect(
        unsafe_code,
        reason = "annotates the mutex acquire edge for ThreadSanitizer"
    )]
    pub(crate) fn lock(&self) -> VideoMutexGuard<'_, T> {
        unsafe extern "C" {
            fn __tsan_acquire(addr: *const c_void);
        }
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let addr = std::ptr::from_ref(&self.0).cast();
        // SAFETY: `addr` identifies this live mutex while the guard borrows `self`.
        unsafe { __tsan_acquire(addr) };
        VideoMutexGuard { addr, guard }
    }
}

/// Guard held while a [`VideoMutex`] is locked.
pub(crate) struct VideoMutexGuard<'a, T> {
    #[cfg(openttd_tsan)]
    addr: *const c_void,
    guard: MutexGuard<'a, T>,
}

impl<T> Deref for VideoMutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for VideoMutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

#[cfg(openttd_tsan)]
impl<T> Drop for VideoMutexGuard<'_, T> {
    #[expect(
        unsafe_code,
        reason = "annotates the mutex release edge for ThreadSanitizer before unlock"
    )]
    fn drop(&mut self) {
        unsafe extern "C" {
            fn __tsan_release(addr: *const c_void);
        }
        // SAFETY: `self.guard` is still locked until after `Drop::drop` returns, so the release
        // annotation precedes the mutex unlock.
        unsafe { __tsan_release(self.addr) };
    }
}

/// `VideoDriver`: the base of all video drivers.
pub(crate) trait VideoDriver: Sync {
    /// `Start`: start this driver with the parameters passed to it, or an error message.
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>>;

    /// `Stop`: stop this driver.
    fn stop(&self);

    /// `MakeDirty`: mark a particular area dirty.
    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32);

    /// `MainLoop`: perform the actual drawing and main loop.
    fn main_loop(&self, session: &Session<'_>) -> Outcome;

    /// `ChangeResolution`: change the resolution of the window. Returns true if the change
    /// succeeded.
    fn change_resolution(&self, w: i32, h: i32) -> bool;

    /// `ToggleFullscreen`: change the full screen setting. Returns true if the change succeeded.
    fn toggle_fullscreen(&self, fullscreen: bool) -> bool;

    /// `ToggleVsync`: change the vsync setting.
    fn toggle_vsync(&self, _vsync: bool) {}

    /// `AfterBlitterChange`: callback invoked after the blitter was changed. Returns true if no
    /// error.
    fn after_blitter_change(&self) -> bool {
        true
    }

    /// `ClaimMousePointer`.
    fn claim_mouse_pointer(&self) -> bool {
        true
    }

    /// `UseSystemCursor`: get whether the mouse cursor is drawn by the video driver.
    fn use_system_cursor(&self) -> bool {
        false
    }

    /// `HasGUI`: whether the driver has a graphical user interface with the end user.
    /// Or in other words, whether we should spawn a thread for world generation and `NewGRF`
    /// scanning so the graphical updates can keep coming. Otherwise progress has to be shown on
    /// the console, which uses by definition another thread/process for display purposes.
    /// Returns `true` for all drivers except null and dedicated.
    fn has_gui(&self) -> bool {
        true
    }

    /// `HasAnimBuffer`: does this video driver support a separate animation buffer in addition to
    /// the colour buffer?
    fn has_anim_buffer(&self) -> bool {
        false
    }

    /// `GetAnimBuffer`: get a pointer to the animation buffer of the video back-end, or null if
    /// no animation buffer is supported.
    fn get_anim_buffer(&self) -> *mut u8 {
        std::ptr::null_mut()
    }

    /// `EditBoxLostFocus`: an edit box lost the input focus. Abort character compositing if
    /// necessary.
    fn edit_box_lost_focus(&self) {}

    /// `EditBoxGainedFocus`: an edit box gained the input focus.
    fn edit_box_gained_focus(&self) {}

    /// `GetListOfMonitorRefreshRates`: get a list of refresh rates of each available monitor.
    fn get_list_of_monitor_refresh_rates(&self) -> Vec<i32> {
        Vec::new()
    }

    /// `GetName`: get the name of this driver.
    fn get_name(&self) -> &'static str;

    /// `GetInfoString`: pass the driver's info string to `sink` without an intermediate copy.
    fn with_info_string(&self, sink: &mut dyn FnMut(&[u8])) {
        sink(self.get_name().as_bytes());
    }

    /// `GameLoopPause`: pause the game-loop for a bit, releasing the game-state lock.
    fn game_loop_pause(&self) {}

    /// `LockVideoBuffer`: make sure the video buffer is ready for drawing. Returns true if the
    /// video buffer has to be unlocked.
    fn lock_video_buffer(&self) -> bool {
        false
    }

    /// `UnlockVideoBuffer`: unlock a previously locked video buffer.
    fn unlock_video_buffer(&self) {}
}

/// A factory of a Rust video driver.
pub(crate) const fn factory(
    priority: i32,
    name: &'static str,
    description: &'static str,
    driver: &'static &'static dyn VideoDriver,
    uses_hardware_acceleration: bool,
) -> DriverFactory {
    DriverFactory {
        r#type: DriverType::DT_VIDEO,
        priority,
        name: name.as_bytes(),
        description: description.as_bytes(),
        maker: Maker::Video {
            driver,
            uses_hardware_acceleration,
        },
    }
}

/// The factories of the Rust video drivers that this build has.
pub(crate) fn factories() -> impl Iterator<Item = DriverFactory> {
    [
        Some(crate::dedicated_v::factory()),
        Some(crate::null_v::factory()),
        #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
        Some(crate::sdl2_default_v::factory()),
        #[cfg(all(feature = "sdl2", feature = "opengl", not(openttd_dedicated)))]
        Some(crate::sdl2_opengl_v::factory()),
    ]
    .into_iter()
    .flatten()
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The public methods of a C++ `NativeVideoDriver`, bound once by `src/video/video_driver.cpp`.
    "OpenTTDVideoDriverServices" ["video_driver"] => pub struct Services {
        /// `NativeVideoDriver::AfterBlitterChange()`.
        pub after_blitter_change: extern "C" fn(*mut c_void) -> u8,
        /// `NativeVideoDriver::ChangeResolution(w, h)`.
        pub change_resolution: extern "C" fn(*mut c_void, i32, i32) -> u8,
        /// `NativeVideoDriver::ClaimMousePointer()`.
        pub claim_mouse_pointer: extern "C" fn(*mut c_void) -> u8,
        /// `NativeVideoDriver::EditBoxGainedFocus()`.
        pub edit_box_gained_focus: extern "C" fn(*mut c_void),
        /// `NativeVideoDriver::EditBoxLostFocus()`.
        pub edit_box_lost_focus: extern "C" fn(*mut c_void),
        /// `NativeVideoDriver::GameLoopPause()`.
        pub game_loop_pause: extern "C" fn(*mut c_void),
        /// `NativeVideoDriver::GetAnimBuffer()`.
        pub get_anim_buffer: extern "C" fn(*mut c_void) -> *mut u8,
        /// `NativeVideoDriver::GetInfoString()`, valid while the driver lives and does not change.
        pub get_info_string: extern "C" fn(*mut c_void) -> ByteSpan,
        /// `NativeVideoDriver::GetListOfMonitorRefreshRates()`, calling the sink for each rate.
        pub get_list_of_monitor_refresh_rates:
            extern "C" fn(*mut c_void, extern "C" fn(*mut c_void, i32), *mut c_void),
        /// `NativeVideoDriver::HasAnimBuffer()`.
        pub has_anim_buffer: extern "C" fn(*mut c_void) -> u8,
        /// `NativeVideoDriver::HasGUI()`.
        pub has_gui: extern "C" fn(*mut c_void) -> u8,
        /// `NativeVideoDriver::LockVideoBuffer()`.
        pub lock_video_buffer: extern "C" fn(*mut c_void) -> u8,
        /// `NativeVideoDriver::MainLoop()`.
        pub main_loop: extern "C" fn(*mut c_void),
        /// `NativeVideoDriver::MakeDirty(left, top, width, height)`.
        pub make_dirty: extern "C" fn(*mut c_void, i32, i32, i32, i32),
        /// `NativeVideoDriver::ToggleFullscreen(fullscreen)`.
        pub toggle_fullscreen: extern "C" fn(*mut c_void, u8) -> u8,
        /// `NativeVideoDriver::ToggleVsync(vsync)`.
        pub toggle_vsync: extern "C" fn(*mut c_void, u8),
        /// `NativeVideoDriver::UnlockVideoBuffer()`.
        pub unlock_video_buffer: extern "C" fn(*mut c_void),
        /// `NativeVideoDriver::UseSystemCursor()`.
        pub use_system_cursor: extern "C" fn(*mut c_void) -> u8,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound table for C++ video drivers.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn services() -> &'static Services {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the C++ video driver table for the process.
#[expect(unsafe_code, reason = "exports the binding under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_bind(table: *const Services) {
    SERVICES.exchange(table);
}

/// The active video driver, either Rust or a C++ `NativeVideoDriver`.
#[derive(Clone, Copy)]
pub(crate) enum Instance {
    /// One of Rust's.
    Rust(&'static dyn VideoDriver),
    /// A C++ `NativeVideoDriver`, by the address of its `Driver`.
    Native(*mut c_void),
}

impl Instance {
    /// `Stop`.
    pub(crate) fn stop(self) {
        match self {
            Self::Rust(driver) => driver.stop(),
            Self::Native(driver) => (crate::driver::services().stop)(driver),
        }
    }

    /// `MakeDirty`.
    pub(crate) fn make_dirty(self, left: i32, top: i32, width: i32, height: i32) {
        match self {
            Self::Rust(driver) => driver.make_dirty(left, top, width, height),
            Self::Native(driver) => (services().make_dirty)(driver, left, top, width, height),
        }
    }

    /// `MainLoop`.
    pub(crate) fn main_loop(self, session: &Session<'_>) -> Outcome {
        match self {
            Self::Rust(driver) => driver.main_loop(session),
            Self::Native(driver) => {
                (services().main_loop)(driver);
                Ok(())
            }
        }
    }

    /// `ChangeResolution`.
    pub(crate) fn change_resolution(self, w: i32, h: i32) -> bool {
        match self {
            Self::Rust(driver) => driver.change_resolution(w, h),
            Self::Native(driver) => (services().change_resolution)(driver, w, h) != 0,
        }
    }

    /// `ToggleFullscreen`.
    pub(crate) fn toggle_fullscreen(self, fullscreen: bool) -> bool {
        match self {
            Self::Rust(driver) => driver.toggle_fullscreen(fullscreen),
            Self::Native(driver) => (services().toggle_fullscreen)(driver, fullscreen.into()) != 0,
        }
    }

    /// `ToggleVsync`.
    pub(crate) fn toggle_vsync(self, vsync: bool) {
        match self {
            Self::Rust(driver) => driver.toggle_vsync(vsync),
            Self::Native(driver) => (services().toggle_vsync)(driver, vsync.into()),
        }
    }

    /// `AfterBlitterChange`.
    pub(crate) fn after_blitter_change(self) -> bool {
        match self {
            Self::Rust(driver) => driver.after_blitter_change(),
            Self::Native(driver) => (services().after_blitter_change)(driver) != 0,
        }
    }

    /// `ClaimMousePointer`.
    pub(crate) fn claim_mouse_pointer(self) -> bool {
        match self {
            Self::Rust(driver) => driver.claim_mouse_pointer(),
            Self::Native(driver) => (services().claim_mouse_pointer)(driver) != 0,
        }
    }

    /// `UseSystemCursor`.
    pub(crate) fn use_system_cursor(self) -> bool {
        match self {
            Self::Rust(driver) => driver.use_system_cursor(),
            Self::Native(driver) => (services().use_system_cursor)(driver) != 0,
        }
    }

    /// `HasGUI`.
    pub(crate) fn has_gui(self) -> bool {
        match self {
            Self::Rust(driver) => driver.has_gui(),
            Self::Native(driver) => (services().has_gui)(driver) != 0,
        }
    }

    /// `HasAnimBuffer`.
    pub(crate) fn has_anim_buffer(self) -> bool {
        match self {
            Self::Rust(driver) => driver.has_anim_buffer(),
            Self::Native(driver) => (services().has_anim_buffer)(driver) != 0,
        }
    }

    /// `GetAnimBuffer`.
    pub(crate) fn get_anim_buffer(self) -> *mut u8 {
        match self {
            Self::Rust(driver) => driver.get_anim_buffer(),
            Self::Native(driver) => (services().get_anim_buffer)(driver),
        }
    }

    /// `EditBoxLostFocus`.
    pub(crate) fn edit_box_lost_focus(self) {
        match self {
            Self::Rust(driver) => driver.edit_box_lost_focus(),
            Self::Native(driver) => (services().edit_box_lost_focus)(driver),
        }
    }

    /// `EditBoxGainedFocus`.
    pub(crate) fn edit_box_gained_focus(self) {
        match self {
            Self::Rust(driver) => driver.edit_box_gained_focus(),
            Self::Native(driver) => (services().edit_box_gained_focus)(driver),
        }
    }

    /// `GetListOfMonitorRefreshRates`, forwarding each rate directly to `push` without an
    /// intermediate allocation on the native path.
    pub(crate) fn write_monitor_refresh_rates(
        self,
        push: extern "C" fn(*mut c_void, i32),
        target: *mut c_void,
    ) {
        match self {
            Self::Rust(driver) => {
                for rate in driver.get_list_of_monitor_refresh_rates() {
                    push(target, rate);
                }
            }
            Self::Native(driver) => {
                (services().get_list_of_monitor_refresh_rates)(driver, push, target);
            }
        }
    }

    /// `GetListOfMonitorRefreshRates`, collected into a `Vec` for Rust callers.
    pub(crate) fn get_list_of_monitor_refresh_rates(self) -> Vec<i32> {
        #[expect(unsafe_code, reason = "sink pushes into the caller's local Vec")]
        extern "C" fn push(target: *mut c_void, rate: i32) {
            // SAFETY: `get_list_of_monitor_refresh_rates` passes its own live local `Vec<i32>`.
            unsafe { (*target.cast::<Vec<i32>>()).push(rate) };
        }
        match self {
            Self::Rust(driver) => driver.get_list_of_monitor_refresh_rates(),
            Self::Native(_) => {
                let mut rates = Vec::new();
                self.write_monitor_refresh_rates(push, (&raw mut rates).cast());
                rates
            }
        }
    }

    /// `GetInfoString`, forwarding the live bytes directly to a synchronous C string sink without
    /// constructing a Rust slice across an arbitrary callback.
    pub(crate) fn write_info_string(self, sink: crate::news_func::Sink, target: *mut c_void) {
        match self {
            Self::Rust(driver) => {
                driver.with_info_string(&mut |info| sink(target, info.as_ptr(), info.len()));
            }
            Self::Native(driver) => {
                let span = (services().get_info_string)(driver);
                sink(target, span.data, span.size);
            }
        }
    }

    /// `GetInfoString`, copied directly into an owned buffer for Rust callers before returning.
    #[expect(unsafe_code, reason = "copies the native driver's live info string")]
    pub(crate) fn get_info_string(self) -> Vec<u8> {
        match self {
            Self::Rust(driver) => {
                let mut out = Vec::new();
                driver.with_info_string(&mut |info| out.extend_from_slice(info));
                out
            }
            Self::Native(driver) => {
                let span = (services().get_info_string)(driver);
                // SAFETY: The native driver returns a view into its live `driver_info` or static
                // name, copied immediately before any callback can replace the driver.
                unsafe { span.bytes() }.to_vec()
            }
        }
    }

    /// `GameLoopPause`.
    pub(crate) fn game_loop_pause(self) {
        match self {
            Self::Rust(driver) => driver.game_loop_pause(),
            Self::Native(driver) => (services().game_loop_pause)(driver),
        }
    }

    /// `LockVideoBuffer`.
    pub(crate) fn lock_video_buffer(self) -> bool {
        match self {
            Self::Rust(driver) => driver.lock_video_buffer(),
            Self::Native(driver) => (services().lock_video_buffer)(driver) != 0,
        }
    }

    /// `UnlockVideoBuffer`.
    pub(crate) fn unlock_video_buffer(self) {
        match self {
            Self::Rust(driver) => driver.unlock_video_buffer(),
            Self::Native(driver) => (services().unlock_video_buffer)(driver),
        }
    }
}

/// The active video driver, if any, readable on any thread.
pub(crate) fn active() -> Option<Instance> {
    crate::driver::active_video_driver()
}

/// Whether a video driver is active (`VideoDriver::GetInstance() != nullptr`).
pub(crate) fn has_instance() -> bool {
    active().is_some()
}

/// `VideoDriver::GetInstance()`, where the original dereferences the pointer without a check.
pub(crate) fn instance() -> Instance {
    active().expect("the start of the game selects a video driver")
}

/// `VideoDriver::GetInstance()->HasGUI()`: whether the video driver has a graphical user interface
/// with the end user.
pub(crate) fn has_gui() -> bool {
    instance().has_gui()
}

/// `VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasGUI()`, on any thread.
pub(crate) fn no_driver_or_has_gui() -> bool {
    active().is_none_or(Instance::has_gui)
}

/// `VideoDriver::GetInstance()->ToggleVsync(vsync)`.
pub fn toggle_vsync(vsync: bool) {
    instance().toggle_vsync(vsync);
}

/// `VideoDriver::GetInstance()->GetListOfMonitorRefreshRates()`.
#[must_use]
pub fn get_list_of_monitor_refresh_rates() -> Vec<i32> {
    instance().get_list_of_monitor_refresh_rates()
}

/// `VideoDriver::GetInstance()->GetInfoString()`.
#[must_use]
pub fn get_info_string() -> Vec<u8> {
    instance().get_info_string()
}

/// `VideoDriver::VideoBufferLocker`: helper struct to ensure the video buffer is locked and ready
/// for drawing. The destructor makes sure the buffer is unlocked no matter how the scope is exited.
pub(crate) struct VideoBufferLocker {
    /// Stores if the lock did anything that has to be undone.
    unlock: bool,
}

impl VideoBufferLocker {
    /// Lock the active video driver's buffer.
    pub(crate) fn new() -> Self {
        Self {
            unlock: instance().lock_video_buffer(),
        }
    }
}

impl Drop for VideoBufferLocker {
    fn drop(&mut self) {
        if self.unlock {
            instance().unlock_video_buffer();
        }
    }
}

/// One queued main-thread task.
type MainThreadCommand = Box<dyn FnOnce() + Send>;

/// The single main-thread command queue shared by all video drivers.
static CMD_QUEUE: VideoMutex<Vec<MainThreadCommand>> = VideoMutex::new(Vec::new());

/// `VideoDriver::QueueOnMainThread`: queue a function to be called on the main thread with game
/// state lock held and video buffer locked. Queued functions will be executed on the next draw
/// tick.
pub(crate) fn queue_on_main_thread(func: impl FnOnce() + Send + 'static) {
    CMD_QUEUE.lock().push(Box::new(func));
}

/// `VideoDriver::DrainCommandQueue`: execute all queued commands.
pub(crate) fn drain_command_queue() {
    let cmds = {
        // Exchange queue with an empty one to limit the time we
        // hold the mutex. This also ensures that queued functions can
        // add new functions to the queue without everything blocking.
        std::mem::take(&mut *CMD_QUEUE.lock())
    };

    for f in cmds {
        f();
    }
}

/// `_video_vsync`: whether vsync is enabled (read on the main thread around the game-state lock).
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
#[expect(unsafe_code, reason = "one load of the main-thread-visible setting")]
pub(crate) fn video_vsync() -> bool {
    // SAFETY: The module's contract: only the main thread reads `_video_vsync` outside the lock,
    // and only the main thread's UI / settings change it.
    unsafe { VIDEO_VSYNC.get().read() }
}

/// `VideoDriver::GetCaption`: get the caption to use for the game's title bar.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
pub(crate) fn get_caption() -> Vec<u8> {
    [b"OpenTTD ", crate::rev::openttd_revision()].concat()
}

/// Wait till the first successful drawing tick before marking the driver as operational
/// (`static bool first_draw_tick` in `VideoDriver::Tick`).
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
static FIRST_DRAW_TICK: AtomicBool = AtomicBool::new(true);

/// Callbacks that [`VideoDriverBase::tick_gui`] invokes on a GUI video driver during the draw
/// tick.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
pub(crate) trait GuiTick {
    /// `LockVideoBuffer`.
    fn lock_video_buffer(&self) -> bool;
    /// `PollEvent`.
    fn poll_event(&self) -> bool;
    /// `InputLoop`.
    fn input_loop(&self);
    /// `PopulateSystemSprites`.
    fn populate_system_sprites(&self);
    /// `CheckPaletteAnim`.
    fn check_palette_anim(&self);
    /// `Paint`.
    fn paint(&self);
    /// `UnlockVideoBuffer`.
    fn unlock_video_buffer(&self);
}

/// Guard holding [`VideoDriverBase::game_state_mutex`] while tracking that the lock is held.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
struct GameStateLockGuard<'a> {
    base: &'a VideoDriverBase,
    _guard: VideoMutexGuard<'a, ()>,
}

#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
impl Drop for GameStateLockGuard<'_> {
    fn drop(&mut self) {
        self.base.game_state_locked.store(false, Ordering::Relaxed);
    }
}

/// RAII guard that removes and drops the game thread's mutex guard from [`VideoDriverBase`] when
/// `GameLoop` finishes (normally or on error), ensuring `game_state_mutex` is always released.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
struct GameLoopGuardSlot(&'static VideoDriverBase);

#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
impl Drop for GameLoopGuardSlot {
    fn drop(&mut self) {
        drop(self.0.game_loop_guard.take());
    }
}

/// Shared loop state of `VideoDriver`, kept in [`Cell`] fields copied out before every call so no
/// borrow spans a callback.
pub(crate) struct VideoDriverBase {
    /// `next_game_tick`, in nanoseconds from the steady clock epoch. Touched only by `ottd:game`
    /// when `is_game_threaded` is true, and only by the main thread otherwise.
    pub(crate) next_game_tick: Cell<i64>,
    /// `next_draw_tick`, in nanoseconds from the steady clock epoch (main thread only).
    pub(crate) next_draw_tick: Cell<i64>,
    /// `fast_forward_key_pressed`: the fast-forward key is being pressed (main thread only).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) fast_forward_key_pressed: Cell<bool>,
    /// `fast_forward_via_key`: the fast-forward was enabled by key press (main thread only).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) fast_forward_via_key: Cell<bool>,
    /// `is_game_threaded`.
    pub(crate) is_game_threaded: Cell<bool>,
    /// `uses_hardware_acceleration`: whether the driver supports hardware acceleration / vsync.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    uses_hardware_acceleration: bool,
    /// `game_thread`: running game-loop thread, if any (main thread only).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_thread: Cell<Option<JoinHandle<()>>>,
    /// Whether `ottd:game` is currently running.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_thread_running: AtomicBool,
    /// Whether `game_state_mutex` is currently held by a [`GameStateLockGuard`].
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_state_locked: AtomicBool,
    /// `game_state_mutex`: serializes game state between `ottd:game` and the draw tick.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_state_mutex: VideoMutex<()>,
    /// `game_thread_wait_mutex`: ensures `ottd:game` yields when drawing wants the game-state
    /// lock.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_thread_wait_mutex: VideoMutex<()>,
    /// Guard held by `ottd:game` while inside `GameLoop`; taken and re-acquired by
    /// [`Self::game_loop_pause`]. Only accessed while holding `game_state_mutex` or before
    /// `ottd:game` starts.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    game_loop_guard: Cell<Option<GameStateLockGuard<'static>>>,
}

impl VideoDriverBase {
    /// Initial state matching `VideoDriver`'s constructor.
    pub(crate) const fn new() -> Self {
        #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
        {
            Self::new_with_accel(false)
        }
        #[cfg(not(all(feature = "sdl2", not(openttd_dedicated))))]
        {
            Self {
                next_game_tick: Cell::new(0),
                next_draw_tick: Cell::new(0),
                is_game_threaded: Cell::new(true),
            }
        }
    }

    /// Initial state matching `VideoDriver`'s constructor with hardware acceleration flag.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) const fn new_with_accel(uses_hardware_acceleration: bool) -> Self {
        Self {
            next_game_tick: Cell::new(0),
            next_draw_tick: Cell::new(0),
            fast_forward_key_pressed: Cell::new(false),
            fast_forward_via_key: Cell::new(false),
            is_game_threaded: Cell::new(true),
            uses_hardware_acceleration,
            game_thread: Cell::new(None),
            game_thread_running: AtomicBool::new(false),
            game_state_locked: AtomicBool::new(false),
            game_state_mutex: VideoMutex::new(()),
            game_thread_wait_mutex: VideoMutex::new(()),
            game_loop_guard: Cell::new(None),
        }
    }

    /// Acquire `game_state_mutex` and mark it held for [`Self::is_game_state_serialized`].
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    fn lock_game_state(&self) -> GameStateLockGuard<'_> {
        let guard = self.game_state_mutex.lock();
        self.game_state_locked.store(true, Ordering::Relaxed);
        GameStateLockGuard {
            base: self,
            _guard: guard,
        }
    }

    /// Whether game state is currently serialized (either no game thread is running or
    /// `game_state_mutex` is held).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) fn is_game_state_serialized(&self) -> bool {
        !self.game_thread_running.load(Ordering::Acquire)
            || self.game_state_locked.load(Ordering::Relaxed)
    }

    /// Reset to `VideoDriver`'s constructor defaults on `Start`.
    pub(crate) fn reset(&self) {
        self.next_game_tick.set(0);
        self.next_draw_tick.set(0);
        #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
        {
            self.fast_forward_key_pressed.set(false);
            self.fast_forward_via_key.set(false);
            drop(self.game_thread.take());
            self.game_thread_running.store(false, Ordering::Release);
            drop(self.game_loop_guard.take());
            self.game_state_locked.store(false, Ordering::Relaxed);
        }
        self.is_game_threaded.set(true);
    }

    /// `VideoDriver::GetGameInterval`, in nanoseconds.
    fn get_game_interval() -> i64 {
        // If we are paused, run on normal speed.
        if crate::session::pause_mode().any() {
            return i64::from(MILLISECONDS_PER_TICK) * 1_000_000;
        }
        // Infinite speed, as quickly as you can.
        let speed = crate::gfx_func::screen::game_speed();
        if speed == 0 {
            return 0;
        }

        let micros = i64::from(MILLISECONDS_PER_TICK) * 1_000 * 100 / i64::from(speed);
        micros * 1_000
    }

    /// `VideoDriver::GetDrawInterval`, in nanoseconds.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    fn get_draw_interval(&self) -> i64 {
        // If vsync, draw interval is decided by the display driver
        if video_vsync() && self.uses_hardware_acceleration {
            return 0;
        }
        let refresh_rate = i64::from(
            crate::settings_type::settings_client()
                .gui
                .refresh_rate
                .get(),
        );
        (1_000_000 / refresh_rate) * 1_000
    }

    /// Update `next_game_tick` and clamp drift before running one game-loop iteration.
    fn advance_game_tick(&self) {
        let next = self
            .next_game_tick
            .get()
            .wrapping_add(Self::get_game_interval());
        self.next_game_tick.set(next);

        // Avoid next_game_tick getting behind more and more if it cannot keep up.
        let now = steady_clock_nanoseconds();
        if next < now.wrapping_sub(ALLOWED_DRIFT.wrapping_mul(Self::get_game_interval())) {
            self.next_game_tick.set(now);
        }
    }

    /// `VideoDriver::GameLoop` without mutex (for windowless single-threaded drivers).
    fn game_loop(&self, session: &Session<'_>) -> Outcome {
        self.advance_game_tick();
        session.game_loop()
    }

    /// `VideoDriver::GameLoop` under `game_state_mutex`, storing the guard in `game_loop_guard`
    /// while running on `ottd:game` so [`Self::game_loop_pause`] can yield it.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    fn game_loop_locked(&'static self, session: &Session<'_>, on_game_thread: bool) -> Outcome {
        self.advance_game_tick();

        if on_game_thread {
            let guard = self.lock_game_state();
            self.game_loop_guard.set(Some(guard));
            let _slot = GameLoopGuardSlot(self);
            session.game_loop()
        } else {
            let _guard = self.lock_game_state();
            session.game_loop()
        }
    }

    /// `VideoDriver::GameThread`: loop on `ottd:game` until `_exit_game`, turning any captured
    /// C++ exception into the original `FatalError` before ending its native frame.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    fn game_thread_body(&'static self, s: &'static crate::session::Services) {
        let mut storage = std::mem::MaybeUninit::<crate::session::FrameStorage>::uninit();
        let frame = (s.state_frame_begin)(storage.as_mut_ptr());
        let session = Session::new(s, frame);

        while !crate::openttd::exit_game() {
            if self.game_loop_locked(&session, true).is_err() {
                // Run the error slot before `state_frame_end`, because `state_frame_end` with a
                // null parent rethrows out of a `noexcept` function and would lose the original
                // `"Unhandled exception in {} thread: {}"` message.
                (s.thread_exception)(frame, ByteSpan::of(b"ottd:game"));
                break;
            }

            let now = steady_clock_nanoseconds();
            let next = self.next_game_tick.get();
            if next > now {
                std::thread::sleep(std::time::Duration::from_nanos(
                    next.wrapping_sub(now).cast_unsigned(),
                ));
            } else {
                // Ensure we yield this thread if drawings wants to take a lock on
                // the game state. This is mainly because most OSes have an
                // optimization that if you unlock/lock a mutex in the same thread
                // quickly, it will never context switch even if there is another
                // thread waiting to take the lock on the same mutex.
                let _wait = self.game_thread_wait_mutex.lock();
            }
        }

        (s.state_frame_end)(std::ptr::null_mut(), frame);
    }

    /// `VideoDriver::StartGameThread`: start the loop for game-tick.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    #[expect(
        unsafe_code,
        reason = "borrows the static GameState<VideoDriverBase> on the spawned game thread"
    )]
    pub(crate) fn start_game_thread(base_slot: &'static GameState<Self>) {
        // SAFETY: Called on the main thread before `ottd:game` runs.
        let base = unsafe { &*base_slot.get() };
        if base.is_game_threaded.get() {
            base.game_thread_running.store(true, Ordering::Release);
            let handle = crate::thread::start_new_thread("ottd:game", move || {
                // SAFETY: While `ottd:game` runs, only it accesses `next_game_tick`, both
                // mutexes are `Sync`, and `game_loop_guard` is accessed only while holding
                // `game_state_mutex`.
                let base = unsafe { &*base_slot.get() };
                base.game_thread_body(crate::command_post::session());
            });
            let started = handle.is_some();
            if !started {
                base.game_thread_running.store(false, Ordering::Release);
            }
            base.is_game_threaded.set(started);
            base.game_thread.set(handle);
        }

        crate::debug::debug!(
            driver,
            1,
            "using {}thread for game-loop",
            if base.is_game_threaded.get() {
                ""
            } else {
                "no "
            }
        );
    }

    /// `VideoDriver::StopGameThread`: stop the loop for the game-tick. This can still tick at
    /// most one time before truly shutting down.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) fn stop_game_thread(&self) {
        if !self.is_game_threaded.get() {
            return;
        }
        if let Some(handle) = self.game_thread.take() {
            let _ = handle.join();
        }
        self.game_thread_running.store(false, Ordering::Release);
    }

    /// `VideoDriver::GameLoopPause`: pause the game-loop for a bit, releasing the game-state lock.
    /// This allows, if the draw-tick requested this, the drawing to happen.
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    pub(crate) fn game_loop_pause(&'static self) {
        // If we are not called from the game-thread's loop, ignore this request.
        let Some(guard) = self.game_loop_guard.take() else {
            return;
        };

        drop(guard);

        {
            // See game_thread_body() for more details on this lock.
            let _wait = self.game_thread_wait_mutex.lock();
        }

        self.game_loop_guard.set(Some(self.lock_game_state()));
    }

    /// `VideoDriver::Tick` for drivers without a GUI (no draw tick).
    pub(crate) fn tick(&self, session: &Session<'_>) -> Outcome {
        if !self.is_game_threaded.get() && steady_clock_nanoseconds() >= self.next_game_tick.get() {
            self.game_loop(session)?;

            // For things like dedicated server, don't run a separate draw-tick.
            crate::window::mouse::input_loop();
            crate::window::update::update_windows();
            self.next_draw_tick.set(self.next_game_tick.get());
        }
        Ok(())
    }

    /// `VideoDriver::Tick` for drivers with a GUI (`HasGUI() == true`).
    #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
    #[expect(
        unsafe_code,
        reason = "drains deferred PFE_VIDEO measurements while holding the game-state mutex"
    )]
    pub(crate) fn tick_gui(&'static self, session: &Session<'_>, driver: &impl GuiTick) -> Outcome {
        if !self.is_game_threaded.get() && steady_clock_nanoseconds() >= self.next_game_tick.get() {
            self.game_loop_locked(session, false)?;
        }

        let now = steady_clock_nanoseconds();
        if now >= self.next_draw_tick.get() {
            let interval = self.get_draw_interval();
            let next = self.next_draw_tick.get().wrapping_add(interval);
            self.next_draw_tick.set(next);
            // Avoid next_draw_tick getting behind more and more if it cannot keep up.
            if next < now.wrapping_sub(ALLOWED_DRIFT.wrapping_mul(self.get_draw_interval())) {
                self.next_draw_tick.set(now);
            }

            // Locking video buffer can block (especially with vsync enabled), do it before taking
            // game state lock.
            driver.lock_video_buffer();

            {
                // Tell the game-thread to stop so we can have a go.
                let _lock_wait = self.game_thread_wait_mutex.lock();
                let _lock_state = self.lock_game_state();

                // Publish deferred PFE_VIDEO measurements from the previous paint into `_pf_data`
                // while holding the game-state lock, before any window or command reads it.
                // SAFETY: Running on the main thread while `_lock_state` holds `game_state_mutex`.
                unsafe { crate::framerate_type::process_pending_video_measurements() };

                // Keep the interactive randomizer a bit more random by requesting
                // new values when-ever we can.
                let _ = crate::random_func::interactive_random();

                drain_command_queue();

                while driver.poll_event() {}
                driver.input_loop();

                // Check if the fast-forward button is still pressed.
                if self.fast_forward_key_pressed.get()
                    && !crate::network::networking()
                    && crate::session::game_mode() != crate::openttd::GameMode::GM_MENU
                {
                    crate::gfx_func::screen::change_game_speed(true);
                    self.fast_forward_via_key.set(true);
                } else if self.fast_forward_via_key.get() {
                    crate::gfx_func::screen::change_game_speed(false);
                    self.fast_forward_via_key.set(false);
                }

                crate::window::mouse::input_loop();

                // Prevent drawing when switching mode, as windows can be removed when they should
                // still appear.
                if crate::session::game_mode() == crate::openttd::GameMode::GM_BOOTSTRAP
                    || crate::session::switch_mode() == crate::openttd::SwitchMode::SM_NONE
                    || crate::progress::has_modal_progress()
                {
                    crate::window::update::update_windows();
                }

                driver.populate_system_sprites();
            }

            driver.check_palette_anim();
            driver.paint();

            driver.unlock_video_buffer();

            // Wait till the first successful drawing tick before marking the driver as operational.
            if FIRST_DRAW_TICK.swap(false, Ordering::Relaxed) {
                crate::driver::mark_video_driver_operational();
            }
        }
        Ok(())
    }

    /// `VideoDriver::SleepTillNextTick`: sleep till the next tick is about to happen.
    pub(crate) fn sleep_till_next_tick(&self) {
        let mut next_tick = self.next_draw_tick.get();
        let now = steady_clock_nanoseconds();

        if !self.is_game_threaded.get() {
            next_tick = next_tick.min(self.next_game_tick.get());
        }

        if next_tick > now {
            std::thread::sleep(std::time::Duration::from_nanos(
                next_tick.wrapping_sub(now).cast_unsigned(),
            ));
        }
    }
}

/// `VideoDriver::UpdateAutoResolution`: apply resolution auto-detection and clamp to sensible
/// defaults. Calls `get_screen_size` only when either current dimension is zero.
pub(crate) fn update_auto_resolution(get_screen_size: impl FnOnce() -> Dimension) {
    if crate::driver::cur_resolution_width() == 0 || crate::driver::cur_resolution_height() == 0 {
        // Auto-detect a good resolution. We aim for 75% of the screen size.
        // Limit width times height times bytes per pixel to fit a 32 bit
        // integer, This way all internal drawing routines work correctly.
        let res = get_screen_size();
        let limit = u32::from(u16::MAX) / 2;
        crate::driver::set_cur_resolution_width(crate::math::clamp_u(
            res.width.wrapping_mul(3) / 4,
            DEFAULT_WINDOW_WIDTH,
            limit,
        ));
        crate::driver::set_cur_resolution_height(crate::math::clamp_u(
            res.height.wrapping_mul(3) / 4,
            DEFAULT_WINDOW_HEIGHT,
            limit,
        ));
    }
}

/// Disable the MSVC assertion message box (`_set_error_mode(_OUT_TO_STDERR)`). The two
/// `_CrtSetReport*` calls exist only in a debug runtime, which this build refuses.
#[cfg(windows)]
#[expect(unsafe_code, reason = "C runtime call taking an integer mode")]
pub(crate) fn disable_msvc_assert_dialog() {
    /// `_OUT_TO_STDERR`.
    const OUT_TO_STDERR: std::ffi::c_int = 1;
    unsafe extern "C" {
        fn _set_error_mode(mode: std::ffi::c_int) -> std::ffi::c_int;
    }
    // SAFETY: The call takes a plain integer constant.
    unsafe { _set_error_mode(OUT_TO_STDERR) };
}

/* Exports for the C++ `VideoDriver` face (video_driver.hpp) and `NativeVideoDriver::DrainCommandQueue`. */

/// `VideoDriver::GetInstance() != nullptr`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_has_instance() -> u8 {
    has_instance().into()
}

/// `VideoDriver::MakeDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_make_dirty(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) {
    instance().make_dirty(left, top, width, height);
}

/// `VideoDriver::MainLoop`, for `HandleBootstrap` (`bootstrap_gui.cpp`).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_main_loop(
    s: &'static crate::session::Services,
    frame: *mut crate::session::Frame,
) {
    let _ = instance().main_loop(&Session::new(s, frame));
}

/// `VideoDriver::GameLoopPause`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_game_loop_pause() {
    instance().game_loop_pause();
}

/// `VideoDriver::ToggleVsync`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_toggle_vsync(vsync: u8) {
    toggle_vsync(vsync != 0);
}

/// `VideoDriver::GetListOfMonitorRefreshRates`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_monitor_refresh_rates(
    push: extern "C" fn(*mut c_void, i32),
    target: *mut c_void,
) {
    instance().write_monitor_refresh_rates(push, target);
}

/// `VideoDriver::GetInfoString`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_info_string(
    sink: crate::news_func::Sink,
    target: *mut c_void,
) {
    instance().write_info_string(sink, target);
}

/// `NativeVideoDriver::UpdateAutoResolution`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_update_auto_resolution(
    get_screen_size: extern "C" fn(*mut c_void, *mut Dimension),
    driver: *mut c_void,
) {
    update_auto_resolution(|| {
        let mut size = Dimension::default();
        get_screen_size(driver, &raw mut size);
        size
    });
}

/// `NativeVideoDriver::DrainCommandQueue`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_video_driver_drain_command_queue() {
    drain_command_queue();
}

/// Send wrapper for a raw pointer handed from a native fixture to the main-thread queue.
struct SendPtr(*mut c_void);
#[expect(
    unsafe_code,
    reason = "transfers a fixture callback's context pointer across threads"
)]
// SAFETY: The caller of `openttd_rust_video_driver_queue_on_main_thread` transfers ownership of
// `data` to the callback that runs on the main thread.
unsafe impl Send for SendPtr {}

/// `VideoDriver::QueueOnMainThread`, for the `threaded-console.cpp` fixture (#736).
///
/// # Safety
/// `func` may safely run on the main thread with `data`, and owns or outlives `data`.
#[expect(unsafe_code, reason = "a C ABI export for a kept native fixture")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_video_driver_queue_on_main_thread(
    func: extern "C" fn(*mut c_void),
    data: *mut c_void,
) {
    let data = SendPtr(data);
    queue_on_main_thread(move || {
        let data = data;
        func(data.0);
    });
}
