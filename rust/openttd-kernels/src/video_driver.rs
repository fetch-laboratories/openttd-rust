/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base of all video drivers (`video/video_driver.hpp`, `video/video_driver.cpp`), with the
//! settings that `video/video_driver.cpp` and `video/win32_v.cpp` define, the main-thread command
//! queue, and dispatch to the active Rust [`VideoDriver`].
//!
//! # Contract
//!
//! - A Rust driver's state lives in statics of its module; [`VideoDriverBase`] stores per-driver
//!   loop state in [`Cell`] fields copied out before every call so no borrow spans a callback.
//! - Unlocked accesses outside the game-state mutex match the original:
//!   - Between two game loops, `ottd:game` reads `_pause_mode`, `_game_speed` (both relaxed
//!     atomics in [`crate::session`] and [`crate::gfx_func::screen`]) and `_exit_game` (atomic in
//!     [`crate::openttd`]).
//!   - Around the lock, the main thread reads `refresh_rate` and `_video_vsync`, accesses
//!     `_screen` and its `dst_ptr`, the current blitter and its palette, and `OpenGLBackend`.
//!   - While painting, the main thread records `PFE_VIDEO` directly under `VIDEO_PF_DATA`
//!     ([`crate::framerate_type`]), publishing immediately without racing against the game thread.
//! - The active driver pointer is published atomically in [`crate::driver`] so any thread (fatal
//!   errors, crash handler) may query or stop it without taking a lock.

use crate::driver::{DriverFactory, DriverType, Maker};
mod opengl_factories;
use crate::game_state::GameState;
use crate::geometry_type::Dimension;
use crate::gfx_type::MILLISECONDS_PER_TICK;
use crate::misc::steady_clock_nanoseconds;
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
use crate::services::ByteSpan;
use crate::session::{Outcome, Session};
use std::borrow::Cow;
use std::cell::Cell;
#[cfg(openttd_tsan)]
use std::ffi::c_void;
use std::ops::{Deref, DerefMut};
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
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
pub(crate) static VIDEO_HW_ACCEL: GameState<bool> = GameState::new(false);
/// `_video_vsync`: whether we should use vsync (only if active video driver supports HW
/// acceleration).
pub(crate) static VIDEO_VSYNC: GameState<bool> = GameState::new(false);

/// `_video_hw_accel`.
#[expect(unsafe_code, reason = "one load of the serialized static")]
#[must_use]
pub fn video_hw_accel() -> bool {
    // SAFETY: The module's contract.
    unsafe { VIDEO_HW_ACCEL.get().read() }
}

/// `_video_hw_accel = value`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
pub fn set_video_hw_accel(value: bool) {
    // SAFETY: The module's contract.
    unsafe { VIDEO_HW_ACCEL.get().write(value) };
}

/// `_video_vsync`: whether vsync is enabled (read on the main thread around the game-state lock).
#[expect(unsafe_code, reason = "one load of the main-thread-visible setting")]
#[must_use]
pub fn video_vsync() -> bool {
    // SAFETY: The module's contract: only the main thread reads `_video_vsync` outside the lock,
    // and only the main thread's UI / settings change it.
    unsafe { VIDEO_VSYNC.get().read() }
}

/// `_video_vsync = value`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
pub fn set_video_vsync(value: bool) {
    // SAFETY: The module's contract.
    unsafe { VIDEO_VSYNC.get().write(value) };
}
/// `_window_maximize`: whether the game starts in a maximized window.
#[cfg(all(windows, not(openttd_dedicated)))]
pub(crate) static WINDOW_MAXIMIZE: GameState<bool> = GameState::new(false);

/// `_window_maximize`.
#[cfg(all(windows, not(openttd_dedicated)))]
#[expect(unsafe_code, reason = "one load of the serialized window setting")]
pub(crate) fn window_maximize() -> bool {
    // SAFETY: The module's contract: accessed on the main thread under the game-state mutex.
    unsafe { WINDOW_MAXIMIZE.get().read() }
}

/// `_window_maximize = maximize`.
#[cfg(all(windows, not(openttd_dedicated)))]
#[expect(unsafe_code, reason = "one store of the serialized window setting")]
pub(crate) fn set_window_maximize(maximize: bool) {
    // SAFETY: The module's contract: accessed on the main thread under the game-state mutex.
    unsafe { WINDOW_MAXIMIZE.get().write(maximize) };
}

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

    /// `~Driver`: called when the active driver is replaced or at process exit.
    fn destroy(&self) {}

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
        #[cfg(all(feature = "allegro", not(openttd_dedicated)))]
        Some(crate::allegro_v::factory()),
        #[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
        Some(crate::sdl2_default_v::factory()),
        #[cfg(all(windows, not(openttd_dedicated)))]
        Some(crate::win32_gdi_v::factory()),
    ]
    .into_iter()
    .flatten()
    .chain(opengl_factories::factories())
}

/// The active video driver, if any, readable on any thread.
pub(crate) fn active() -> Option<&'static dyn VideoDriver> {
    crate::driver::active_video_driver()
}

/// Whether a video driver is active (`VideoDriver::GetInstance() != nullptr`).
pub(crate) fn has_instance() -> bool {
    active().is_some()
}

/// `VideoDriver::GetInstance()`, where the original dereferences the pointer without a check.
pub(crate) fn instance() -> &'static dyn VideoDriver {
    active().expect("the start of the game selects a video driver")
}

/// `VideoDriver::GetInstance()->HasGUI()`: whether the video driver has a graphical user interface
/// with the end user.
pub(crate) fn has_gui() -> bool {
    instance().has_gui()
}

/// `VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasGUI()`, on any thread.
pub(crate) fn no_driver_or_has_gui() -> bool {
    active().is_none_or(VideoDriver::has_gui)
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

/// Copy `driver`'s info string into an owned buffer.
pub(crate) fn info_string(driver: &dyn VideoDriver) -> Vec<u8> {
    let mut out = Vec::new();
    driver.with_info_string(&mut |info| out.extend_from_slice(info));
    out
}

/// `VideoDriver::GetInstance()->GetInfoString()`.
#[must_use]
pub fn get_info_string() -> Vec<u8> {
    info_string(instance())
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

/// `VideoDriver::GetCaption`: get the caption to use for the game's title bar.
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
pub(crate) fn get_caption() -> Vec<u8> {
    [b"OpenTTD ", crate::rev::openttd_revision()].concat()
}

/// Wait till the first successful drawing tick before marking the driver as operational
/// (`static bool first_draw_tick` in `VideoDriver::Tick`).
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
static FIRST_DRAW_TICK: AtomicBool = AtomicBool::new(true);

/// Callbacks that [`VideoDriverBase::tick_gui`] invokes on a GUI video driver during the draw
/// tick.
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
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

/// RAII guard that removes and drops the game thread's mutex guard from [`VideoDriverBase`] when
/// `GameLoop` finishes (normally or on error), ensuring `game_state_mutex` is always released.
#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
struct GameLoopGuardSlot(&'static VideoDriverBase);

#[cfg(all(
    not(openttd_dedicated),
    any(feature = "sdl2", windows, feature = "allegro")
))]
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    pub(crate) fast_forward_key_pressed: Cell<bool>,
    /// `fast_forward_via_key`: the fast-forward was enabled by key press (main thread only).
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    pub(crate) fast_forward_via_key: Cell<bool>,
    /// `is_game_threaded`.
    pub(crate) is_game_threaded: Cell<bool>,
    /// `uses_hardware_acceleration`: whether the driver supports hardware acceleration / vsync.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    uses_hardware_acceleration: bool,
    /// `game_thread`: running game-loop thread, if any (main thread only).
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    game_thread: Cell<Option<JoinHandle<()>>>,
    /// `game_state_mutex`: serializes game state between `ottd:game` and the draw tick.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    game_state_mutex: VideoMutex<()>,
    /// `game_thread_wait_mutex`: ensures `ottd:game` yields when drawing wants the game-state
    /// lock.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    game_thread_wait_mutex: VideoMutex<()>,
    /// Guard held by `ottd:game` while inside `GameLoop`; taken and re-acquired by
    /// [`Self::game_loop_pause`]. Only accessed while holding `game_state_mutex` or before
    /// `ottd:game` starts.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    game_loop_guard: Cell<Option<VideoMutexGuard<'static, ()>>>,
}

impl VideoDriverBase {
    /// Initial state matching `VideoDriver`'s constructor.
    pub(crate) const fn new() -> Self {
        #[cfg(all(
            not(openttd_dedicated),
            any(feature = "sdl2", windows, feature = "allegro")
        ))]
        {
            Self::new_with_accel(false)
        }
        #[cfg(not(all(
            not(openttd_dedicated),
            any(feature = "sdl2", windows, feature = "allegro")
        )))]
        {
            Self {
                next_game_tick: Cell::new(0),
                next_draw_tick: Cell::new(0),
                is_game_threaded: Cell::new(true),
            }
        }
    }

    /// Initial state matching `VideoDriver`'s constructor with hardware acceleration flag.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    pub(crate) const fn new_with_accel(uses_hardware_acceleration: bool) -> Self {
        Self {
            next_game_tick: Cell::new(0),
            next_draw_tick: Cell::new(0),
            fast_forward_key_pressed: Cell::new(false),
            fast_forward_via_key: Cell::new(false),
            is_game_threaded: Cell::new(true),
            uses_hardware_acceleration,
            game_thread: Cell::new(None),
            game_state_mutex: VideoMutex::new(()),
            game_thread_wait_mutex: VideoMutex::new(()),
            game_loop_guard: Cell::new(None),
        }
    }

    /// Reset to `VideoDriver`'s constructor defaults on `Start`.
    pub(crate) fn reset(&self) {
        self.next_game_tick.set(0);
        self.next_draw_tick.set(0);
        #[cfg(all(
            not(openttd_dedicated),
            any(feature = "sdl2", windows, feature = "allegro")
        ))]
        {
            self.fast_forward_key_pressed.set(false);
            self.fast_forward_via_key.set(false);
            drop(self.game_thread.take());
            drop(self.game_loop_guard.take());
        }
        self.is_game_threaded.set(true);
    }

    /// Run `body` on the main thread while holding `game_thread_wait_mutex` and `game_state_mutex`.
    #[cfg(all(feature = "allegro", not(openttd_dedicated)))]
    pub(crate) fn with_game_state_lock(&self, body: impl FnOnce()) {
        let _lock_wait = self.game_thread_wait_mutex.lock();
        let _lock_state = self.game_state_mutex.lock();
        body();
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    fn game_loop_locked(&'static self, session: &Session<'_>, on_game_thread: bool) -> Outcome {
        self.advance_game_tick();

        if on_game_thread {
            let guard = self.game_state_mutex.lock();
            self.game_loop_guard.set(Some(guard));
            let _slot = GameLoopGuardSlot(self);
            session.game_loop()
        } else {
            let _guard = self.game_state_mutex.lock();
            session.game_loop()
        }
    }

    /// `VideoDriver::GameThread`: loop on `ottd:game` until `_exit_game`, turning any captured
    /// C++ exception into the original `FatalError` before ending its native frame.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    #[expect(
        unsafe_code,
        reason = "borrows the static GameState<VideoDriverBase> on the spawned game thread"
    )]
    pub(crate) fn start_game_thread(base_slot: &'static GameState<Self>) {
        // SAFETY: Called on the main thread before `ottd:game` runs.
        let base = unsafe { &*base_slot.get() };
        if base.is_game_threaded.get() {
            let handle = crate::thread::start_new_thread("ottd:game", move || {
                // SAFETY: While `ottd:game` runs, only it accesses `next_game_tick`, both
                // mutexes are `Sync`, and `game_loop_guard` is accessed only while holding
                // `game_state_mutex`.
                let base = unsafe { &*base_slot.get() };
                base.game_thread_body(crate::command_post::session());
            });
            base.is_game_threaded.set(handle.is_some());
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
    pub(crate) fn stop_game_thread(&self) {
        if !self.is_game_threaded.get() {
            return;
        }
        if let Some(handle) = self.game_thread.take() {
            let _ = handle.join();
        }
    }

    /// `VideoDriver::GameLoopPause`: pause the game-loop for a bit, releasing the game-state lock.
    /// This allows, if the draw-tick requested this, the drawing to happen.
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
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

        self.game_loop_guard.set(Some(self.game_state_mutex.lock()));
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
    #[cfg(all(
        not(openttd_dedicated),
        any(feature = "sdl2", windows, feature = "allegro")
    ))]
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
                let _lock_state = self.game_state_mutex.lock();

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

#[cfg(test)]
mod tests {
    use super::{VideoMutex, drain_command_queue, queue_on_main_thread};
    use crate::command_type::{CommandCost, DoCommandFlags};
    use crate::company_type::Owner;
    use crate::landscape_cmd::clear_command;
    use crate::landscape_cmd::fixture::Commands as FixtureCommands;
    use crate::map_func::World;
    use crate::road_cmd::clear_tile_road;
    use crate::road_map::MakeRoadNormal;
    use crate::road_type::{RoadBits, RoadType};
    use crate::table::strings::STR_ERROR_ROAD_VEHICLE_IN_THE_WAY;
    use crate::test_kit::TestStations;
    use crate::tile_type::TileIndex;
    use crate::town_type::TownID;
    use crate::vehicle::VehicleRef;
    use crate::vehicle::occupancy::{
        ensure_no_vehicle_on_ground,
        fixture::{assert_vehicle_hashes_empty, free_vehicle},
        update_position,
    };
    use crate::vehicle_base::VehicleRecord;
    use crate::vehicle_type::VehicleType;
    use std::sync::{Arc, Mutex};

    struct CrossThreadContext {
        shared: &'static crate::services::Services,
        command: &'static crate::services::CommandServices,
        vehicle: *mut VehicleRecord,
    }
    #[expect(
        unsafe_code,
        reason = "the test serializes all reads and writes through VideoMutex and thread join"
    )]
    // SAFETY: `shared`, `command`, and `vehicle` remain live for the entire test and are accessed
    // strictly under `VideoMutex` (and after worker thread join).
    unsafe impl Send for CrossThreadContext {}

    /// `#506`: a road vehicle placed into the tile occupancy hash on the game worker thread
    /// under `VideoMutex` must remain visible on the main thread when `drain_command_queue()`
    /// runs, causing both `clear_tile_road` and `clear_command` to fail with
    /// `STR_ERROR_ROAD_VEHICLE_IN_THE_WAY`, and queued closures must drain in FIFO order.
    #[test]
    #[expect(
        unsafe_code,
        reason = "initializes fixture company and cleans up test vehicle"
    )]
    fn cross_thread_occupancy_visible_on_main_thread_and_blocks_road_clear() {
        let main_tid = std::thread::current().id();
        let stations = TestStations::new();
        let fixture = FixtureCommands::new((6, 6), &stations, |_| {});
        let tile = TileIndex::from_base(20 * 64 + 20);
        // SAFETY: Fixture company record owned by this test.
        unsafe {
            (*fixture.company(0)).finances.money = 1_000_000;
        }
        fixture.map.with_world(|w| {
            w.make_road_normal(
                tile,
                MakeRoadNormal {
                    bits: RoadBits::ROAD_X,
                    road_rt: RoadType::ROADTYPE_ROAD,
                    tram_rt: RoadType::INVALID_ROADTYPE,
                    town: TownID::from_base(0),
                    road: Owner::from_base(0),
                    tram: Owner::OWNER_NONE,
                },
            );
        });

        let vehicle = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_ROAD);
        let vref = VehicleRef::of(vehicle);
        vref.set_tile(tile);
        vref.set_z_pos(0);

        let game_mutex = Arc::new(VideoMutex::new(()));
        let order = Arc::new(Mutex::new(Vec::<u32>::new()));
        let shared = fixture.shared;
        let ctx = CrossThreadContext {
            shared,
            command: fixture.command,
            vehicle,
        };
        let worker_mutex = Arc::clone(&game_mutex);
        let worker_order = Arc::clone(&order);

        let worker = std::thread::spawn(move || {
            let ctx = ctx;
            let worker_tid = std::thread::current().id();
            assert_ne!(worker_tid, main_tid);
            let _guard = worker_mutex.lock();
            let v = VehicleRef::of(ctx.vehicle);
            update_position(v, ctx.shared.map());
            assert_eq!(
                ensure_no_vehicle_on_ground(&World::new(ctx.shared), tile),
                Some(VehicleType::VEH_ROAD)
            );

            let order_first = Arc::clone(&worker_order);
            let order_second = Arc::clone(&worker_order);
            queue_on_main_thread(move || {
                let ctx = ctx;
                assert_eq!(std::thread::current().id(), main_tid);
                assert_eq!(
                    ensure_no_vehicle_on_ground(&World::new(ctx.shared), tile),
                    Some(VehicleType::VEH_ROAD)
                );
                let (mut road_cost, mut road_ret) = (CommandCost::new(), CommandCost::new());
                clear_tile_road(
                    FixtureCommands::road(),
                    &mut road_cost,
                    &mut road_ret,
                    tile,
                    DoCommandFlags::EMPTY,
                );
                assert!(!road_cost.succeeded());
                assert_eq!(
                    road_cost.get_error_message(),
                    STR_ERROR_ROAD_VEHICLE_IN_THE_WAY
                );

                let mut clear_cost = CommandCost::new();
                clear_command(ctx.command, &mut clear_cost, tile, DoCommandFlags::EMPTY);
                assert!(!clear_cost.succeeded());
                assert_eq!(
                    clear_cost.get_error_message(),
                    STR_ERROR_ROAD_VEHICLE_IN_THE_WAY
                );
                order_first.lock().unwrap().push(1);
            });
            queue_on_main_thread(move || {
                assert_eq!(std::thread::current().id(), main_tid);
                order_second.lock().unwrap().push(2);
            });
            worker_tid
        });

        let worker_tid = worker.join().expect("worker thread completed");
        assert_ne!(worker_tid, main_tid);

        {
            let _guard = game_mutex.lock();
            drain_command_queue();
        }
        assert_eq!(*order.lock().unwrap(), [1, 2]);

        // SAFETY: Test owns `vehicle` and removes it from the tile hash before freeing.
        unsafe { free_vehicle(vehicle) };
        assert_vehicle_hashes_empty();
    }
}
