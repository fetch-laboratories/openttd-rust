/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the Allegro video driver (`video/allegro_v.h`, `video/allegro_v.cpp`).
//!
//! Implementing threaded pushing of data to the display is not faster (it's a few percent slower)
//! in contrast to the results gained with threading it for SDL.
//!
//! # Contract
//!
//! - All Allegro calls and state accesses run on the main thread under the contract of
//!   [`crate::allegro`] and [`crate::video_driver`], except `close_button_callback`, which
//!   Allegro's X11 background thread may invoke without holding `game_state_mutex`; that callback
//!   only increments [`CLOSE_REQUESTS`] atomically, and the main thread drains pending requests
//!   under `game_thread_wait_mutex` + `game_state_mutex`.
//! - `LOCAL_PALETTE` is borrowed only inside short leaf scopes and never across a callback that
//!   can reenter palette animation.

use crate::bitmath_func::{clr_bit, find_first_bit, has_bit};
use crate::geometry_type::PointDimension;
use crate::gfx_type::{Colour, WindowKeyCodes};
use crate::math::is_inside_bs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[cfg(feature = "allegro")]
use crate::allegro::{self, allegro_functions};
#[cfg(feature = "allegro")]
use crate::blitter::{PaletteAnimation, current_blitter};
#[cfg(feature = "allegro")]
use crate::debug::{Bytes, debug};
#[cfg(feature = "allegro")]
use crate::driver::{
    DEFAULT_RESOLUTIONS, DriverFactory, clear_resolutions, cur_resolution_height,
    cur_resolution_width, find_closest_resolution, get_driver_param_bool, push_resolution_unique,
    resolution_count, rightclick_emulate, set_resolutions, sort_resolutions, toggle_full_screen,
};
#[cfg(feature = "allegro")]
use crate::error_func::user_error;
#[cfg(feature = "allegro")]
use crate::framerate_type::PerformanceMeasurer;
#[cfg(feature = "allegro")]
use crate::game_state::GameState;
#[cfg(feature = "allegro")]
use crate::geometry_type::{Dimension, Point};
#[cfg(feature = "allegro")]
use crate::gfx_func::cursor::{cursor, update_cursor_position};
#[cfg(feature = "allegro")]
use crate::gfx_func::screen::{
    ctrl_pressed, fullscreen, game_size_changed, mark_whole_screen_dirty, screen_address,
    screen_size, set_ctrl_pressed, set_dirkeys, set_fullscreen, set_left_button_clicked,
    set_left_button_down, set_right_button_clicked, set_right_button_down, set_shift_pressed,
};
#[cfg(feature = "allegro")]
use crate::gfx_type::Palette;
#[cfg(feature = "allegro")]
use crate::openttd::shutdown::handle_exit_game_request;
#[cfg(feature = "allegro")]
use crate::palette::copy_palette;
#[cfg(feature = "allegro")]
use crate::raw_field::write_field;
#[cfg(feature = "allegro")]
use crate::session::{Outcome, Session};
#[cfg(feature = "allegro")]
use crate::stdio::c_string;
#[cfg(feature = "allegro")]
use crate::video_driver::{
    DEFAULT_SCREEN_SIZE, GuiTick, VideoDriver, VideoDriverBase, get_caption, update_auto_resolution,
};
#[cfg(feature = "allegro")]
use crate::window::input::{handle_ctrl_changed, handle_keypress};
#[cfg(feature = "allegro")]
use crate::window::mouse::handle_mouse_events;
#[cfg(feature = "allegro")]
use std::borrow::Cow;
#[cfg(feature = "allegro")]
use std::cell::{Cell, RefCell};
#[cfg(feature = "allegro")]
use std::ffi::{c_char, c_int, c_ulong, c_void};
#[cfg(feature = "allegro")]
use std::mem::MaybeUninit;
#[cfg(feature = "allegro")]
use std::ptr::null_mut;

/// Maximum number of individual dirty rectangles kept before falling back to a full-screen blit.
const MAX_DIRTY_RECTS: usize = 100;

/// Allegro 4 `RGB` palette entry (`allegro/palette.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
    filler: u8,
}

/// Allegro 4 `KB_*_FLAG` modifier bits (`allegro/keyboard.h`).
const KB_SHIFT_FLAG: i32 = 0x0001;
const KB_CTRL_FLAG: i32 = 0x0002;
const KB_ALT_FLAG: i32 = 0x0004;

/// Allegro 4 `KEY_*` scancode constants (`allegro/keyboard.h`).
const KEY_A: u16 = 1;
#[cfg(any(feature = "allegro", test))]
const KEY_F: u16 = 6;
const KEY_Z: u16 = 26;
const KEY_0: u16 = 27;
const KEY_9: u16 = 36;
const KEY_0_PAD: u16 = 37;
const KEY_9_PAD: u16 = 46;
const KEY_F1: u16 = 47;
const KEY_F12: u16 = 58;
const KEY_ESC: u16 = 59;
const KEY_TILDE: u16 = 60;
const KEY_MINUS: u16 = 61;
const KEY_EQUALS: u16 = 62;
const KEY_BACKSPACE: u16 = 63;
const KEY_TAB: u16 = 64;
const KEY_OPENBRACE: u16 = 65;
const KEY_CLOSEBRACE: u16 = 66;
const KEY_ENTER: u16 = 67;
const KEY_QUOTE: u16 = 69;
const KEY_BACKSLASH: u16 = 70;
const KEY_COMMA: u16 = 72;
const KEY_STOP: u16 = 73;
const KEY_SLASH: u16 = 74;
const KEY_SPACE: u16 = 75;
const KEY_INSERT: u16 = 76;
const KEY_DEL: u16 = 77;
const KEY_HOME: u16 = 78;
const KEY_END: u16 = 79;
const KEY_PGUP: u16 = 80;
const KEY_PGDN: u16 = 81;
const KEY_LEFT: u16 = 82;
const KEY_RIGHT: u16 = 83;
const KEY_UP: u16 = 84;
const KEY_DOWN: u16 = 85;
const KEY_SLASH_PAD: u16 = 86;
const KEY_ASTERISK: u16 = 87;
const KEY_MINUS_PAD: u16 = 88;
const KEY_PLUS_PAD: u16 = 89;
const KEY_DEL_PAD: u16 = 90;
const KEY_ENTER_PAD: u16 = 91;
const KEY_PAUSE: u16 = 93;
const KEY_SEMICOLON: u16 = 105;

/// `LEFT_BUTTON` / `RIGHT_BUTTON` bit indices in Allegro's `mouse_b`.
const LEFT_BUTTON: u8 = 0;
const RIGHT_BUTTON: u8 = 1;

/// `AllegroVkMapping`.
struct AllegroVkMapping {
    vk_from: u16,
    vk_count: u8,
    map_to: u8,
}

/// Single-key mapping entry (`AS`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "original AllegroVkMapping stores uint8_t map_to for WKC_* base codes"
)]
const fn single(vk: u16, map_to: WindowKeyCodes) -> AllegroVkMapping {
    AllegroVkMapping {
        vk_from: vk,
        vk_count: 1,
        map_to: map_to.to_underlying() as u8,
    }
}

/// Range mapping entry (`AM`) to ASCII bytes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "original AllegroVkMapping stores uint8_t vk_count (at most 26 keys)"
)]
const fn range(vk_from: u16, vk_to: u16, map_to: u8) -> AllegroVkMapping {
    AllegroVkMapping {
        vk_from,
        vk_count: (vk_to - vk_from + 1) as u8,
        map_to,
    }
}

/// Range mapping entry (`AM`) to `WindowKeyCodes`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "original AllegroVkMapping stores uint8_t vk_count and map_to"
)]
const fn range_wkc(vk_from: u16, vk_to: u16, map_to: WindowKeyCodes) -> AllegroVkMapping {
    AllegroVkMapping {
        vk_from,
        vk_count: (vk_to - vk_from + 1) as u8,
        map_to: map_to.to_underlying() as u8,
    }
}

/// `_vk_mapping`: maps Allegro scancodes to `OpenTTD` `WKC_*` keycodes.
const VK_MAPPING: &[AllegroVkMapping] = &[
    // Pageup stuff + up/down
    range_wkc(KEY_PGUP, KEY_PGDN, WindowKeyCodes::WKC_PAGEUP),
    single(KEY_UP, WindowKeyCodes::WKC_UP),
    single(KEY_DOWN, WindowKeyCodes::WKC_DOWN),
    single(KEY_LEFT, WindowKeyCodes::WKC_LEFT),
    single(KEY_RIGHT, WindowKeyCodes::WKC_RIGHT),
    single(KEY_HOME, WindowKeyCodes::WKC_HOME),
    single(KEY_END, WindowKeyCodes::WKC_END),
    single(KEY_INSERT, WindowKeyCodes::WKC_INSERT),
    single(KEY_DEL, WindowKeyCodes::WKC_DELETE),
    // Map letters & digits
    range(KEY_A, KEY_Z, b'A'),
    range(KEY_0, KEY_9, b'0'),
    single(KEY_ESC, WindowKeyCodes::WKC_ESC),
    single(KEY_PAUSE, WindowKeyCodes::WKC_PAUSE),
    single(KEY_BACKSPACE, WindowKeyCodes::WKC_BACKSPACE),
    single(KEY_SPACE, WindowKeyCodes::WKC_SPACE),
    single(KEY_ENTER, WindowKeyCodes::WKC_RETURN),
    single(KEY_TAB, WindowKeyCodes::WKC_TAB),
    // Function keys
    range_wkc(KEY_F1, KEY_F12, WindowKeyCodes::WKC_F1),
    // Numeric part.
    range(KEY_0_PAD, KEY_9_PAD, b'0'),
    single(KEY_SLASH_PAD, WindowKeyCodes::WKC_NUM_DIV),
    single(KEY_ASTERISK, WindowKeyCodes::WKC_NUM_MUL),
    single(KEY_MINUS_PAD, WindowKeyCodes::WKC_NUM_MINUS),
    single(KEY_PLUS_PAD, WindowKeyCodes::WKC_NUM_PLUS),
    single(KEY_ENTER_PAD, WindowKeyCodes::WKC_NUM_ENTER),
    single(KEY_DEL_PAD, WindowKeyCodes::WKC_DELETE),
    // Other non-letter keys
    single(KEY_SLASH, WindowKeyCodes::WKC_SLASH),
    single(KEY_SEMICOLON, WindowKeyCodes::WKC_SEMICOLON),
    single(KEY_EQUALS, WindowKeyCodes::WKC_EQUALS),
    single(KEY_OPENBRACE, WindowKeyCodes::WKC_L_BRACKET),
    single(KEY_BACKSLASH, WindowKeyCodes::WKC_BACKSLASH),
    single(KEY_CLOSEBRACE, WindowKeyCodes::WKC_R_BRACKET),
    single(KEY_QUOTE, WindowKeyCodes::WKC_SINGLEQUOTE),
    single(KEY_COMMA, WindowKeyCodes::WKC_COMMA),
    single(KEY_MINUS, WindowKeyCodes::WKC_MINUS),
    single(KEY_STOP, WindowKeyCodes::WKC_PERIOD),
    single(KEY_TILDE, WindowKeyCodes::WKC_BACKQUOTE),
];

/// Map an Allegro scancode and `key_shifts` bitmask to an `OpenTTD` `WKC_*` keycode
/// (`ConvertAllegroKeyIntoMy`).
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideBS converts int scancode to size_t as in the original"
)]
fn map_allegro_key(scancode: i32, shifts: i32) -> u32 {
    let mut key: u32 = 0;

    for map in VK_MAPPING {
        if is_inside_bs(
            scancode as usize,
            usize::from(map.vk_from),
            usize::from(map.vk_count),
        ) {
            key = scancode
                .cast_unsigned()
                .wrapping_sub(u32::from(map.vk_from))
                .wrapping_add(u32::from(map.map_to));
            break;
        }
    }

    if (shifts & KB_SHIFT_FLAG) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_SHIFT.to_underlying());
    }
    if (shifts & KB_CTRL_FLAG) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_CTRL.to_underlying());
    }
    if (shifts & KB_ALT_FLAG) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_ALT.to_underlying());
    }

    key
}

/// Convert an 8-bit RGB [`Colour`] to Allegro 4's 6-bit VGA [`Rgb`] (`UpdatePalette`).
const fn scale_palette_entry(colour: Colour) -> Rgb {
    Rgb {
        r: colour.r / 4,
        g: colour.g / 4,
        b: colour.b / 4,
        filler: 0,
    }
}

/// Fixed-capacity dirty-rectangle queue matching `_dirty_rects[100]` and `_num_dirty_rects`.
struct DirtyRects {
    rects: [PointDimension; MAX_DIRTY_RECTS],
    count: usize,
}

/// Result of taking queued dirty rectangles for a `Paint` pass.
#[derive(Debug, PartialEq, Eq)]
enum DirtyFlush<'a> {
    /// Nothing was marked dirty.
    Empty,
    /// More than 100 rectangles were queued; blit the entire screen once.
    FullScreen,
    /// Up to 100 individual rectangles to blit.
    Rects(&'a [PointDimension]),
}

impl DirtyRects {
    const EMPTY: Self = Self {
        rects: [PointDimension {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        }; MAX_DIRTY_RECTS],
        count: 0,
    };

    /// `VideoDriver_Allegro::MakeDirty`.
    fn push(&mut self, left: i32, top: i32, width: i32, height: i32) {
        if self.count < self.rects.len() {
            self.rects[self.count] = PointDimension {
                x: left,
                y: top,
                width,
                height,
            };
        }
        self.count = self.count.wrapping_add(1);
    }

    /// Take the queued count, resetting `_num_dirty_rects` to 0 and returning the flush mode.
    fn take(&mut self) -> DirtyFlush<'_> {
        let n = self.count;
        if n == 0 {
            return DirtyFlush::Empty;
        }
        self.count = 0;
        if n > self.rects.len() {
            DirtyFlush::FullScreen
        } else {
            DirtyFlush::Rects(&self.rects[..n])
        }
    }
}

/// Press/click state of one mouse button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ButtonState {
    down: bool,
    clicked: bool,
}

/// Mouse button state transitions emitted by the Allegro `mouse_b` diff loop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MouseButtons {
    left: ButtonState,
    right: ButtonState,
}

/// Process transitions between `prev_button_state` and `cur_mouse_b` (`PollEvent`).
/// Returns `true` if any button changed.
fn apply_mouse_button_diff(
    prev_button_state: i32,
    cur_mouse_b: i32,
    emulate_rightclick: bool,
    ctrl_held: bool,
    buttons: &mut MouseButtons,
) -> bool {
    if prev_button_state == cur_mouse_b {
        return false;
    }

    let mut diff = (prev_button_state ^ cur_mouse_b).cast_unsigned();
    let cur_bits = cur_mouse_b.cast_unsigned();
    while diff != 0 {
        let mut button = find_first_bit(u64::from(diff));
        clr_bit(&mut diff, button);
        if has_bit(cur_bits, button) {
            // Pressed mouse button
            if emulate_rightclick && ctrl_held {
                button = RIGHT_BUTTON;
                clr_bit(&mut diff, RIGHT_BUTTON);
            }
            match button {
                LEFT_BUTTON => buttons.left.down = true,
                RIGHT_BUTTON => {
                    buttons.right.down = true;
                    buttons.right.clicked = true;
                }
                _ => {
                    // ignore rest
                }
            }
        } else {
            // Released mouse button
            if emulate_rightclick {
                buttons.right.down = false;
                buttons.left.down = false;
                buttons.left.clicked = false;
            } else if button == LEFT_BUTTON {
                buttons.left.down = false;
                buttons.left.clicked = false;
            } else if button == RIGHT_BUTTON {
                buttons.right.down = false;
            }
        }
    }
    true
}

/// Convert a change in Allegro's `mouse_z` wheel counter to `_cursor.wheel` (`PollEvent`).
const fn wheel_delta(prev_mouse_z: i32, cur_mouse_z: i32) -> Option<i32> {
    if prev_mouse_z == cur_mouse_z {
        None
    } else {
        Some(if prev_mouse_z.wrapping_sub(cur_mouse_z) < 0 {
            -1
        } else {
            1
        })
    }
}

/// Pending window close requests posted by Allegro's X11 background worker callback.
///
/// Allegro 4 invokes `set_close_button_callback` once per X11 `WM_DELETE_WINDOW` message on its
/// background thread without holding `game_state_mutex`. Counting requests in an atomic preserves
/// multiplicity while letting the main thread handle them under serialization before advancing the
/// next tick.
static CLOSE_REQUESTS: AtomicUsize = AtomicUsize::new(0);

/// Whether the process-lived Allegro close callback should record incoming close requests.
///
/// Allegro 4's X11 `set_close_button_callback` writes its callback pointer without taking the
/// dispatcher lock, so `Stop` leaves the callback installed (matching pinned `VideoDriver_Allegro`)
/// and disarms delivery atomically here instead.
static CLOSE_CALLBACK_ARMED: AtomicBool = AtomicBool::new(false);

/// Record one close request from Allegro's callback while armed.
fn record_close_request() {
    if CLOSE_CALLBACK_ARMED.load(Ordering::Acquire) {
        CLOSE_REQUESTS.fetch_add(1, Ordering::Release);
    }
}

/// Clear stale close requests and arm delivery for an active driver session.
fn arm_close_requests() {
    CLOSE_REQUESTS.store(0, Ordering::Release);
    CLOSE_CALLBACK_ARMED.store(true, Ordering::Release);
}

/// Atomically disarm close request delivery and discard any pending requests.
fn disarm_close_requests() {
    CLOSE_CALLBACK_ARMED.store(false, Ordering::Release);
    CLOSE_REQUESTS.store(0, Ordering::Release);
}

/// Atomically drain all pending close requests and invoke `handle` once per request.
fn drain_close_requests_with(mut handle: impl FnMut()) {
    let count = CLOSE_REQUESTS.swap(0, Ordering::AcqRel);
    for _ in 0..count {
        handle();
    }
}

/// Production `VideoDriverAllegro::main_loop` control flow.
///
/// Drains pending close requests before starting the game thread so a close queued during startup
/// (including bootstrap entry) exits before the worker runs its first tick, and drains again before
/// each GUI tick and before each sleep.
fn run_main_loop<E>(
    mut exit_game: impl FnMut() -> bool,
    mut drain_closes: impl FnMut(),
    mut start_game_thread: impl FnMut(),
    mut stop_game_thread: impl FnMut(),
    mut tick_gui: impl FnMut() -> Result<(), E>,
    mut sleep_till_next_tick: impl FnMut(),
) -> Result<(), E> {
    drain_closes();
    if exit_game() {
        return Ok(());
    }

    start_game_thread();

    loop {
        drain_closes();
        if exit_game() {
            break;
        }

        let result = tick_gui();
        if result.is_err() {
            stop_game_thread();
            return result;
        }

        drain_closes();
        if exit_game() {
            break;
        }

        sleep_till_next_tick();
    }

    stop_game_thread();
    Ok(())
}

#[cfg(feature = "allegro")]
mod ffi {
    use super::{Rgb, allegro_functions, c_char, c_int, c_ulong, c_void};

    /// `GFX_AUTODETECT_FULLSCREEN` (`allegro/gfx.h`).
    pub(super) const GFX_AUTODETECT_FULLSCREEN: c_int = 1;
    /// `GFX_AUTODETECT_WINDOWED` (`allegro/gfx.h`).
    pub(super) const GFX_AUTODETECT_WINDOWED: c_int = 2;
    /// `MOUSE_CURSOR_NONE` (`allegro/mouse.h`).
    pub(super) const MOUSE_CURSOR_NONE: c_int = 0;
    /// `MOUSE_CURSOR_ARROW` (`allegro/mouse.h`).
    pub(super) const MOUSE_CURSOR_ARROW: c_int = 2;
    /// `KEY_MAX` (`allegro/keyboard.h`).
    pub(super) const KEY_MAX: usize = 127;

    /// Allegro 4 `GFX_MODE` (`allegro/gfx.h`).
    #[repr(C)]
    pub(super) struct GfxMode {
        pub(super) width: c_int,
        pub(super) height: c_int,
        pub(super) bpp: c_int,
    }

    /// Allegro 4 `GFX_MODE_LIST` (`allegro/gfx.h`).
    #[repr(C)]
    pub(super) struct GfxModeList {
        pub(super) num_modes: c_int,
        pub(super) mode: *mut GfxMode,
    }

    /// Prefix of Allegro 4 `GFX_DRIVER` (`allegro/gfx.h`); only `id` is read.
    #[repr(C)]
    pub(super) struct GfxDriver {
        pub(super) id: c_int,
    }

    /// Allegro 4 `BITMAP` (`allegro/gfx.h`).
    #[repr(C)]
    pub(super) struct Bitmap {
        pub(super) w: c_int,
        pub(super) h: c_int,
        clip: c_int,
        pub(super) cl: c_int,
        pub(super) cr: c_int,
        pub(super) ct: c_int,
        pub(super) cb: c_int,
        vtable: *mut c_void,
        write_bank: *mut c_void,
        read_bank: *mut c_void,
        dat: *mut c_void,
        id: c_ulong,
        extra: *mut c_void,
        x_ofs: c_int,
        y_ofs: c_int,
        seg: c_int,
        /// `ZERO_SIZE_ARRAY(unsigned char *, line)`: flexible array of row pointers.
        pub(super) line: [*mut u8; 0],
    }

    allegro_functions! {
        pub(super) static mut screen: *mut Bitmap;
        pub(super) static mut gfx_driver: *mut GfxDriver;
        pub(super) static mut mouse_x: c_int;
        pub(super) static mut mouse_y: c_int;
        pub(super) static mut mouse_z: c_int;
        pub(super) static mut mouse_b: c_int;
        pub(super) static mut key_shifts: c_int;
        pub(super) static mut key: [c_char; KEY_MAX];

        pub(super) fn blit(
            source: *mut Bitmap,
            dest: *mut Bitmap,
            source_x: c_int,
            source_y: c_int,
            dest_x: c_int,
            dest_y: c_int,
            width: c_int,
            height: c_int,
        );
        pub(super) fn set_palette_range(
            p: *const Rgb,
            from: c_int,
            to: c_int,
            retracesync: c_int,
        );
        pub(super) fn set_gfx_mode(
            card: c_int,
            w: c_int,
            h: c_int,
            v_w: c_int,
            v_h: c_int,
        ) -> c_int;
        pub(super) fn set_color_depth(depth: c_int);
        pub(super) fn get_gfx_mode_list(card: c_int) -> *mut GfxModeList;
        pub(super) fn destroy_gfx_mode_list(gfx_mode_list: *mut GfxModeList);
        pub(super) fn create_bitmap_ex(
            color_depth: c_int,
            width: c_int,
            height: c_int,
        ) -> *mut Bitmap;
        pub(super) fn poll_mouse() -> c_int;
        pub(super) fn position_mouse(x: c_int, y: c_int);
        pub(super) fn poll_keyboard() -> c_int;
        pub(super) fn keypressed() -> c_int;
        pub(super) fn ureadkey(scancode: *mut c_int) -> c_int;
        pub(super) fn install_timer() -> c_int;
        pub(super) fn install_mouse() -> c_int;
        pub(super) fn install_keyboard() -> c_int;
        pub(super) fn set_window_title(name: *const c_char);
        pub(super) fn set_close_button_callback(proc: Option<extern "C" fn()>) -> c_int;
        pub(super) fn enable_hardware_cursor();
        pub(super) fn disable_hardware_cursor();
        pub(super) fn select_mouse_cursor(cursor: c_int);
        pub(super) fn show_mouse(bmp: *mut Bitmap);
        pub(super) fn get_refresh_rate() -> c_int;
    }

    /// Read row pointer `bitmap->line[row]`.
    ///
    /// # Safety
    /// `bitmap` is a valid Allegro `BITMAP` with more than `row` lines.
    #[expect(unsafe_code, reason = "reads BITMAP::line flexible array element")]
    pub(super) unsafe fn bitmap_line(bitmap: *mut Bitmap, row: usize) -> *mut u8 {
        // SAFETY: `bitmap` is live and `row < bitmap->h`, so `line[row]` is in bounds.
        unsafe {
            (&raw const (*bitmap).line)
                .cast::<*mut u8>()
                .add(row)
                .read()
        }
    }

    /// Volatile read of Allegro's `key[scancode] != 0`.
    #[expect(unsafe_code, reason = "volatile read of Allegro's key[] array")]
    pub(super) fn key_down(scancode: u16) -> bool {
        // SAFETY: Every `KEY_*` constant is strictly less than `KEY_MAX`, and Allegro declares
        // `key` as `volatile char[]` updated by its background input thread.
        unsafe {
            (&raw const key)
                .cast::<c_char>()
                .add(usize::from(scancode))
                .read_volatile()
                != 0
        }
    }

    /// Volatile read of Allegro's `key_shifts`.
    #[expect(unsafe_code, reason = "volatile read of Allegro's key_shifts global")]
    pub(super) fn read_key_shifts() -> i32 {
        // SAFETY: Allegro declares `key_shifts` as `volatile int`.
        unsafe { (&raw const key_shifts).read_volatile() }
    }

    /// `keypressed() != 0`.
    #[expect(unsafe_code, reason = "calls Allegro's keypressed()")]
    pub(super) fn key_pressed() -> bool {
        // SAFETY: Main thread with Allegro keyboard installed.
        unsafe { keypressed() != 0 }
    }

    /// Volatile read of Allegro's `mouse_b`.
    #[expect(unsafe_code, reason = "volatile read of Allegro's mouse_b global")]
    pub(super) fn read_mouse_buttons() -> i32 {
        // SAFETY: Allegro declares `mouse_b` as `volatile int`.
        unsafe { (&raw const mouse_b).read_volatile() }
    }

    /// Volatile reads of Allegro's `(mouse_x, mouse_y)`.
    #[expect(
        unsafe_code,
        reason = "volatile reads of Allegro's mouse_x and mouse_y globals"
    )]
    pub(super) fn read_mouse_pos() -> (i32, i32) {
        // SAFETY: Allegro declares `mouse_x` and `mouse_y` as `volatile int`.
        unsafe {
            (
                (&raw const mouse_x).read_volatile(),
                (&raw const mouse_y).read_volatile(),
            )
        }
    }

    /// Volatile read of Allegro's `mouse_z`.
    #[expect(unsafe_code, reason = "volatile read of Allegro's mouse_z global")]
    pub(super) fn read_mouse_wheel() -> i32 {
        // SAFETY: Allegro declares `mouse_z` as `volatile int`.
        unsafe { (&raw const mouse_z).read_volatile() }
    }
}

/// `VideoDriver_Allegro`: the Allegro video driver.
#[cfg(feature = "allegro")]
struct VideoDriverAllegro;

/// Static thin-pointer slot for publishing the active driver atomically.
#[cfg(feature = "allegro")]
static DRIVER: &dyn VideoDriver = &VideoDriverAllegro;

/// Shared `VideoDriver` loop state for `VideoDriver_Allegro`.
#[cfg(feature = "allegro")]
static BASE: GameState<VideoDriverBase> = GameState::new(VideoDriverBase::new());

/// `_allegro_screen`: off-screen Allegro bitmap backing `_screen`.
#[cfg(feature = "allegro")]
static ALLEGRO_SCREEN: GameState<Cell<*mut ffi::Bitmap>> = GameState::new(Cell::new(null_mut()));

/// `_dirty_rects` and `_num_dirty_rects`.
#[cfg(feature = "allegro")]
static DIRTY_RECTS: GameState<RefCell<DirtyRects>> =
    GameState::new(RefCell::new(DirtyRects::EMPTY));

/// Initial zeroed [`Palette`].
#[cfg(feature = "allegro")]
const EMPTY_PALETTE: Palette = Palette {
    palette: [Colour {
        b: 0,
        g: 0,
        r: 0,
        a: 0,
    }; 256],
    first_dirty: 0,
    count_dirty: 0,
};

/// `_local_palette`: current palette to use for drawing.
#[cfg(feature = "allegro")]
static LOCAL_PALETTE: GameState<RefCell<Palette>> = GameState::new(RefCell::new(EMPTY_PALETTE));

/// `UpdatePalette`'s `static PALETTE pal`.
#[cfg(feature = "allegro")]
static PALETTE_BUF: GameState<RefCell<[Rgb; 256]>> = GameState::new(RefCell::new(
    [Rgb {
        r: 0,
        g: 0,
        b: 0,
        filler: 0,
    }; 256],
));

/// `PollEvent`'s `static int prev_button_state` and `static int prev_mouse_z`.
#[cfg(feature = "allegro")]
static PREV_BUTTON_STATE: GameState<Cell<i32>> = GameState::new(Cell::new(0));
#[cfg(feature = "allegro")]
static PREV_MOUSE_Z: GameState<Cell<i32>> = GameState::new(Cell::new(0));

/// `FVideoDriver_Allegro`: factory for the Allegro video driver.
#[cfg(feature = "allegro")]
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(4, "allegro", "Allegro Video Driver", &DRIVER, false)
}

/// Borrow [`BASE`].
#[cfg(feature = "allegro")]
#[expect(unsafe_code, reason = "borrows the driver's VideoDriverBase")]
fn base() -> &'static VideoDriverBase {
    // SAFETY: The module's contract.
    unsafe { &*BASE.get() }
}

/// Borrow [`ALLEGRO_SCREEN`].
#[cfg(feature = "allegro")]
#[expect(unsafe_code, reason = "borrows the driver's main-thread bitmap slot")]
fn allegro_screen() -> &'static Cell<*mut ffi::Bitmap> {
    // SAFETY: The module's contract: accessed on the main thread.
    unsafe { &*ALLEGRO_SCREEN.get() }
}

/// Access [`DIRTY_RECTS`] inside a leaf closure.
#[cfg(feature = "allegro")]
#[expect(unsafe_code, reason = "borrows the driver's main-thread dirty rects")]
fn with_dirty_rects<R>(body: impl FnOnce(&mut DirtyRects) -> R) -> R {
    // SAFETY: The module's contract: accessed on the main thread; borrow ends before returning.
    let mut dirty = unsafe { &*DIRTY_RECTS.get() }.borrow_mut();
    body(&mut dirty)
}

/// Access [`LOCAL_PALETTE`] mutably inside a leaf closure.
#[cfg(feature = "allegro")]
#[expect(unsafe_code, reason = "borrows the driver's main-thread local palette")]
fn with_local_palette_mut<R>(body: impl FnOnce(&mut Palette) -> R) -> R {
    // SAFETY: The module's contract: accessed on the main thread; borrow ends before returning.
    let mut local = unsafe { &*LOCAL_PALETTE.get() }.borrow_mut();
    body(&mut local)
}

/// Access [`LOCAL_PALETTE`] immutably inside a leaf closure.
#[cfg(feature = "allegro")]
#[expect(unsafe_code, reason = "borrows the driver's main-thread local palette")]
fn with_local_palette_ref<R>(body: impl FnOnce(&Palette) -> R) -> R {
    // SAFETY: The module's contract: accessed on the main thread; borrow ends before returning.
    let local = unsafe { &*LOCAL_PALETTE.get() }.borrow();
    body(&local)
}

/// Callback registered with `set_close_button_callback`.
#[cfg(feature = "allegro")]
extern "C" fn close_button_callback() {
    record_close_request();
}

/// `UpdatePalette`: update Allegro's hardware palette from `_local_palette`.
#[cfg(feature = "allegro")]
#[expect(
    unsafe_code,
    clippy::cast_possible_wrap,
    reason = "calls Allegro set_palette_range with the original int indices"
)]
fn update_palette(start: u32, count: u32) {
    let end = start.wrapping_add(count);
    // SAFETY: The module's contract: `PALETTE_BUF` is accessed only on the main thread.
    let mut pal = unsafe { &*PALETTE_BUF.get() }.borrow_mut();
    with_local_palette_ref(|local| {
        let mut i = start;
        while i != end {
            let idx = i as usize;
            pal[idx] = scale_palette_entry(local.palette[idx]);
            i = i.wrapping_add(1);
        }
    });
    let ptr = pal.as_ptr();
    // SAFETY: `pal` holds 256 valid `RGB` entries for the duration of the call.
    unsafe { ffi::set_palette_range(ptr, start as c_int, end.wrapping_sub(1) as c_int, 1) };
}

/// `InitPalette`.
#[cfg(feature = "allegro")]
fn init_palette() {
    update_palette(0, 256);
}

/// `GetVideoModes`.
#[cfg(feature = "allegro")]
#[expect(
    unsafe_code,
    reason = "queries Allegro graphics driver and available video modes"
)]
fn get_video_modes() {
    // Need to set a gfx_mode as there is NO other way to autodetect for
    // cards ourselves... and we need a card to get the modes.
    let card = if fullscreen() {
        ffi::GFX_AUTODETECT_FULLSCREEN
    } else {
        ffi::GFX_AUTODETECT_WINDOWED
    };
    // SAFETY: Main thread with Allegro initialized.
    unsafe { ffi::set_gfx_mode(card, 640, 480, 0, 0) };

    // SAFETY: `gfx_driver` is set by `set_gfx_mode`; `mode_list` is checked for null.
    let mode_list = unsafe { ffi::get_gfx_mode_list((*ffi::gfx_driver).id) };
    if mode_list.is_null() {
        set_resolutions(&DEFAULT_RESOLUTIONS);
        return;
    }

    clear_resolutions();

    // SAFETY: `mode_list` is non-null and `mode` is terminated by an entry with `bpp == 0`.
    unsafe {
        let modes = (*mode_list).mode;
        let mut i = 0;
        loop {
            let mode = &*modes.add(i);
            if mode.bpp == 0 {
                break;
            }
            let w = mode.width.cast_unsigned();
            let h = mode.height.cast_unsigned();
            if w >= 640 && h >= 480 {
                push_resolution_unique(Dimension {
                    width: w,
                    height: h,
                });
            }
            i += 1;
        }
    }

    sort_resolutions();

    // SAFETY: `mode_list` came from `get_gfx_mode_list` and is non-null.
    unsafe { ffi::destroy_gfx_mode_list(mode_list) };
}

/// `CreateMainSurface`.
#[cfg(feature = "allegro")]
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "calls Allegro video setup and mirrors C++ pointer/size conversions for `_screen`"
)]
fn create_main_surface(mut w: u32, mut h: u32) -> bool {
    let bpp = i32::from(current_blitter().screen_depth());
    if bpp == 0 {
        user_error(b"Can't use a blitter that blits 0 bpp for normal visuals");
    }
    // SAFETY: Main thread with Allegro initialized.
    unsafe { ffi::set_color_depth(bpp) };

    find_closest_resolution(&mut w, &mut h);
    let card = if fullscreen() {
        ffi::GFX_AUTODETECT_FULLSCREEN
    } else {
        ffi::GFX_AUTODETECT_WINDOWED
    };
    // SAFETY: Main thread with Allegro initialized.
    if unsafe { ffi::set_gfx_mode(card, w.cast_signed(), h.cast_signed(), 0, 0) } != 0 {
        debug!(
            driver,
            0,
            "Allegro: Couldn't allocate a window to draw on '{}'",
            Bytes(&allegro::last_error())
        );
        return false;
    }

    // The size of the screen might be bigger than the part we can actually draw on!
    // So calculate the size based on the top, bottom, left and right
    // SAFETY: `screen` is live after `set_gfx_mode` returned 0; `create_bitmap_ex` allocates a
    // memory bitmap whose `line[0]` points to its pixel buffer, and `screen` has at least two rows.
    let (bmp, width, height, pitch, dst_ptr) = unsafe {
        let scr = ffi::screen;
        let bmp = ffi::create_bitmap_ex(bpp, (*scr).cr - (*scr).cl, (*scr).cb - (*scr).ct);
        allegro_screen().set(bmp);
        let scr_line0 = ffi::bitmap_line(scr, 0);
        let scr_line1 = ffi::bitmap_line(scr, 1);
        let pitch = (scr_line1
            .addr()
            .wrapping_sub(scr_line0.addr())
            .cast_signed()
            / (bpp / 8) as isize) as i32;
        let dst_ptr = ffi::bitmap_line(bmp, 0).cast::<c_void>();
        (bmp, (*bmp).w, (*bmp).h, pitch, dst_ptr)
    };

    let screen = screen_address();
    write_field!(screen, width, width);
    write_field!(screen, height, height);
    write_field!(screen, pitch, pitch);
    write_field!(screen, dst_ptr, dst_ptr);

    // Initialise the screen so we don't blit garbage to the screen
    // SAFETY: `dst_ptr` points to the newly created bitmap's pixel buffer; matches C++'s
    // `std::fill_n(..., static_cast<size_t>(_screen.height) * _screen.pitch, 0)`.
    unsafe {
        std::ptr::write_bytes(
            dst_ptr.cast::<u8>(),
            0,
            (height as usize).wrapping_mul(pitch as usize),
        );
    }

    // Set the mouse at the place where we expect it
    // SAFETY: Main thread with mouse installed.
    unsafe { ffi::poll_mouse() };
    let (mx, my) = ffi::read_mouse_pos();
    cursor().pos.set(Point { x: mx, y: my });

    current_blitter().post_resize();

    init_palette();

    let caption = c_string(&get_caption());
    // SAFETY: `caption` is NUL-terminated; Allegro cursor and mouse calls run on the main thread.
    unsafe {
        ffi::set_window_title(caption.as_ptr());
        ffi::enable_hardware_cursor();
        ffi::select_mouse_cursor(ffi::MOUSE_CURSOR_ARROW);
        ffi::show_mouse(bmp);
    }

    game_size_changed();

    true
}

#[cfg(feature = "allegro")]
impl VideoDriverAllegro {
    /// Drain pending close requests while already holding `game_state_mutex`.
    fn drain_close_requests_locked() {
        drain_close_requests_with(handle_exit_game_request);
    }

    /// Drain pending close requests before advancing the loop, taking `game_thread_wait_mutex` and
    /// `game_state_mutex` only when at least one request is queued.
    fn drain_pending_close_requests() {
        if CLOSE_REQUESTS.load(Ordering::Acquire) == 0 {
            return;
        }
        base().with_game_state_lock(Self::drain_close_requests_locked);
    }
}

#[cfg(feature = "allegro")]
impl GuiTick for VideoDriverAllegro {
    fn lock_video_buffer(&self) -> bool {
        false
    }

    #[expect(
        unsafe_code,
        reason = "polls Allegro mouse/keyboard state and invokes Allegro cursor/key functions"
    )]
    fn poll_event(&self) -> bool {
        Self::drain_close_requests_locked();

        // SAFETY: Main thread with Allegro mouse and keyboard installed.
        unsafe { ffi::poll_mouse() };

        let mut mouse_action = false;

        // Mouse buttons
        let cur_b = ffi::read_mouse_buttons();
        // SAFETY: `PREV_BUTTON_STATE` is accessed only on the main thread.
        let prev_button_slot = unsafe { &*PREV_BUTTON_STATE.get() };
        let prev_b = prev_button_slot.get();
        if prev_b != cur_b {
            let shifts = ffi::read_key_shifts();
            let mut buttons = MouseButtons {
                left: ButtonState {
                    down: crate::gfx_func::screen::left_button_down(),
                    clicked: crate::gfx_func::screen::left_button_clicked(),
                },
                right: ButtonState {
                    down: crate::gfx_func::screen::right_button_down(),
                    clicked: crate::gfx_func::screen::right_button_clicked(),
                },
            };
            if apply_mouse_button_diff(
                prev_b,
                cur_b,
                rightclick_emulate(),
                (shifts & KB_CTRL_FLAG) != 0,
                &mut buttons,
            ) {
                set_left_button_down(buttons.left.down);
                set_left_button_clicked(buttons.left.clicked);
                set_right_button_down(buttons.right.down);
                set_right_button_clicked(buttons.right.clicked);
                prev_button_slot.set(cur_b);
                mouse_action = true;
            }
        }

        // Mouse movement
        let (mx, my) = ffi::read_mouse_pos();
        if update_cursor_position(mx, my) {
            let pos = cursor().pos.get();
            // SAFETY: Main thread with Allegro mouse installed.
            unsafe { ffi::position_mouse(pos.x, pos.y) };
        }
        let delta = cursor().delta.get();
        if delta.x != 0 || delta.y != 0 {
            mouse_action = true;
        }

        // Read `mouse_z` after `position_mouse`, which calls `update_mouse` and can publish wheel
        // changes in the same poll.
        let cur_z = ffi::read_mouse_wheel();
        // SAFETY: `PREV_MOUSE_Z` is accessed only on the main thread.
        let prev_z_slot = unsafe { &*PREV_MOUSE_Z.get() };
        if let Some(wheel) = wheel_delta(prev_z_slot.get(), cur_z) {
            cursor().wheel.set(wheel);
            prev_z_slot.set(cur_z);
            mouse_action = true;
        }

        if mouse_action {
            handle_mouse_events();
        }

        // SAFETY: Main thread with Allegro keyboard installed.
        unsafe { ffi::poll_keyboard() };
        let shifts = ffi::read_key_shifts();
        if (shifts & KB_ALT_FLAG) != 0 && (ffi::key_down(KEY_ENTER) || ffi::key_down(KEY_F)) {
            let _ = toggle_full_screen(!fullscreen());
        } else if ffi::key_pressed() {
            let mut scancode: c_int = 0;
            // SAFETY: `scancode` is a live writable `c_int`.
            let unicode = unsafe { ffi::ureadkey(&raw mut scancode) };
            let keycode = map_allegro_key(scancode, ffi::read_key_shifts());
            handle_keypress(keycode, unicode.cast_unsigned());
        }

        false
    }

    fn input_loop(&self) {
        let old_ctrl_pressed = ctrl_pressed();
        let shifts = ffi::read_key_shifts();

        let new_ctrl = (shifts & KB_CTRL_FLAG) != 0;
        set_ctrl_pressed(new_ctrl);
        set_shift_pressed((shifts & KB_SHIFT_FLAG) != 0);

        // Speedup when pressing tab, except when using ALT+TAB
        // to switch to another application.
        base()
            .fast_forward_key_pressed
            .set(ffi::key_down(KEY_TAB) && (shifts & KB_ALT_FLAG) == 0);

        // Determine which directional keys are down.
        let dirkeys = u8::from(ffi::key_down(KEY_LEFT))
            | (u8::from(ffi::key_down(KEY_UP)) << 1)
            | (u8::from(ffi::key_down(KEY_RIGHT)) << 2)
            | (u8::from(ffi::key_down(KEY_DOWN)) << 3);
        set_dirkeys(dirkeys);

        if old_ctrl_pressed != new_ctrl {
            handle_ctrl_changed();
        }
    }

    fn populate_system_sprites(&self) {}

    fn check_palette_anim(&self) {
        if !with_local_palette_mut(|local| copy_palette(local, false)) {
            return;
        }

        let blitter = current_blitter();
        match blitter.use_palette_animation() {
            PaletteAnimation::VideoBackend => {
                let (first, count) = with_local_palette_ref(|local| {
                    (
                        local.first_dirty.cast_unsigned(),
                        local.count_dirty.cast_unsigned(),
                    )
                });
                update_palette(first, count);
            }
            PaletteAnimation::Blitter => {
                with_local_palette_ref(|local| blitter.palette_animate(local));
            }
            PaletteAnimation::None => {}
            _ => crate::services_assert::not_reached(),
        }
    }

    #[expect(
        unsafe_code,
        reason = "records PFE_VIDEO measurement and blits dirty rectangles to Allegro's screen"
    )]
    fn paint(&self) {
        let mut measurer_storage = MaybeUninit::uninit();
        // SAFETY: Running on the main thread; when `is_game_threaded` is true, `new_video` defers
        // publication to the next draw tick under the game-state mutex.
        let _framerate = unsafe {
            PerformanceMeasurer::new_video(&mut measurer_storage, base().is_game_threaded.get())
        };

        let src = allegro_screen().get();
        with_dirty_rects(|dirty| match dirty.take() {
            DirtyFlush::Empty => {}
            DirtyFlush::FullScreen => {
                // SAFETY: `src` and `screen` are live Allegro bitmaps on the main thread.
                unsafe {
                    ffi::blit(src, ffi::screen, 0, 0, 0, 0, (*src).w, (*src).h);
                }
            }
            DirtyFlush::Rects(rects) => {
                for r in rects {
                    // SAFETY: `src` and `screen` are live Allegro bitmaps on the main thread.
                    unsafe {
                        ffi::blit(src, ffi::screen, r.x, r.y, r.x, r.y, r.width, r.height);
                    }
                }
            }
        });
    }

    fn unlock_video_buffer(&self) {}
}

#[cfg(feature = "allegro")]
impl VideoDriver for VideoDriverAllegro {
    #[expect(
        unsafe_code,
        reason = "initializes Allegro subsystems, debug signal handlers, and close callback"
    )]
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        disarm_close_requests();
        base().reset();
        allegro::install_core().map_err(|e| Cow::Borrowed(e.as_bytes()))?;

        update_auto_resolution(|| DEFAULT_SCREEN_SIZE);

        // SAFETY: Main thread after `allegro::install_core()` succeeded.
        unsafe {
            ffi::install_timer();
            ffi::install_mouse();
            ffi::install_keyboard();
        }

        if crate::map_func::NATIVE_DEBUG {
            // Allegro replaces SEGV/ABRT signals meaning that the debugger will never
            // be triggered, so rereplace the signals and make the debugger useful.
            // SAFETY: Restoring default signal dispositions (`SIG_DFL`) has no preconditions.
            unsafe {
                libc::signal(libc::SIGABRT, libc::SIG_DFL);
                libc::signal(libc::SIGSEGV, libc::SIG_DFL);
            }
        }

        get_video_modes();
        if !create_main_surface(cur_resolution_width(), cur_resolution_height()) {
            return Err(Cow::Borrowed(b"Failed to set up Allegro video"));
        }
        mark_whole_screen_dirty();
        arm_close_requests();
        // SAFETY: `close_button_callback` is a process-lived `extern "C" fn()`.
        unsafe { ffi::set_close_button_callback(Some(close_button_callback)) };

        base().is_game_threaded.set(
            !get_driver_param_bool(parm, b"no_threads")
                && !get_driver_param_bool(parm, b"no_thread"),
        );

        Ok(())
    }

    fn stop(&self) {
        // Leave the process-lived callback registered (matching pinned `VideoDriver_Allegro::Stop`
        // and avoiding Allegro X11's unlocked callback pointer write during shutdown) and disarm
        // request delivery atomically before tearing down Allegro.
        disarm_close_requests();
        allegro::uninstall();
    }

    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        with_dirty_rects(|dirty| dirty.push(left, top, width, height));
    }

    fn main_loop(&self, session: &Session<'_>) -> Outcome {
        run_main_loop(
            crate::openttd::exit_game,
            Self::drain_pending_close_requests,
            || VideoDriverBase::start_game_thread(&BASE),
            || base().stop_game_thread(),
            || base().tick_gui(session, self),
            || base().sleep_till_next_tick(),
        )
    }

    fn change_resolution(&self, w: i32, h: i32) -> bool {
        create_main_surface(w.cast_unsigned(), h.cast_unsigned())
    }

    fn toggle_fullscreen(&self, fullscreen: bool) -> bool {
        set_fullscreen(fullscreen);
        get_video_modes(); // get the list of available video modes
        if resolution_count() == 0
            || !self.change_resolution(
                cur_resolution_width().cast_signed(),
                cur_resolution_height().cast_signed(),
            )
        {
            // switching resolution failed, put back full_screen to original status
            set_fullscreen(!crate::gfx_func::screen::fullscreen());
            return false;
        }
        true
    }

    fn after_blitter_change(&self) -> bool {
        let (w, h) = screen_size();
        create_main_surface(w.cast_unsigned(), h.cast_unsigned())
    }

    #[expect(unsafe_code, reason = "hides Allegro's hardware mouse cursor")]
    fn claim_mouse_pointer(&self) -> bool {
        // SAFETY: Main thread with Allegro initialized.
        unsafe {
            ffi::select_mouse_cursor(ffi::MOUSE_CURSOR_NONE);
            ffi::show_mouse(null_mut());
            ffi::disable_hardware_cursor();
        }
        true
    }

    #[expect(unsafe_code, reason = "queries Allegro's refresh rate")]
    fn get_list_of_monitor_refresh_rates(&self) -> Vec<i32> {
        // SAFETY: Main thread with Allegro initialized.
        let refresh_rate = unsafe { ffi::get_refresh_rate() };
        if refresh_rate != 0 {
            vec![refresh_rate]
        } else {
            Vec::new()
        }
    }

    fn get_name(&self) -> &'static str {
        "allegro"
    }

    fn game_loop_pause(&self) {
        base().game_loop_pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_covers_ranges_singles_modifiers_and_unmapped() {
        assert_eq!(
            map_allegro_key(i32::from(KEY_PGUP), 0),
            u32::from(WindowKeyCodes::WKC_PAGEUP.to_underlying())
        );
        assert_eq!(
            map_allegro_key(i32::from(KEY_PGDN), 0),
            u32::from(WindowKeyCodes::WKC_PAGEDOWN.to_underlying())
        );
        assert_eq!(map_allegro_key(i32::from(KEY_A), 0), u32::from(b'A'));
        assert_eq!(map_allegro_key(i32::from(KEY_F), 0), u32::from(b'F'));
        assert_eq!(map_allegro_key(i32::from(KEY_Z), 0), u32::from(b'Z'));
        assert_eq!(map_allegro_key(i32::from(KEY_0), 0), u32::from(b'0'));
        assert_eq!(map_allegro_key(i32::from(KEY_9), 0), u32::from(b'9'));
        assert_eq!(map_allegro_key(i32::from(KEY_0_PAD), 0), u32::from(b'0'));
        assert_eq!(map_allegro_key(i32::from(KEY_9_PAD), 0), u32::from(b'9'));
        assert_eq!(
            map_allegro_key(i32::from(KEY_F1), 0),
            u32::from(WindowKeyCodes::WKC_F1.to_underlying())
        );
        assert_eq!(
            map_allegro_key(i32::from(KEY_F12), 0),
            u32::from(WindowKeyCodes::WKC_F12.to_underlying())
        );
        assert_eq!(
            map_allegro_key(i32::from(KEY_TILDE), 0),
            u32::from(WindowKeyCodes::WKC_BACKQUOTE.to_underlying())
        );
        assert_eq!(
            map_allegro_key(i32::from(KEY_SEMICOLON), 0),
            u32::from(WindowKeyCodes::WKC_SEMICOLON.to_underlying())
        );
        assert_eq!(
            map_allegro_key(i32::from(KEY_DEL_PAD), 0),
            u32::from(WindowKeyCodes::WKC_DELETE.to_underlying())
        );

        let all_mods = KB_SHIFT_FLAG | KB_CTRL_FLAG | KB_ALT_FLAG;
        assert_eq!(
            map_allegro_key(i32::from(KEY_ENTER), all_mods),
            u32::from(
                WindowKeyCodes::WKC_RETURN.to_underlying()
                    | WindowKeyCodes::WKC_SHIFT.to_underlying()
                    | WindowKeyCodes::WKC_CTRL.to_underlying()
                    | WindowKeyCodes::WKC_ALT.to_underlying()
            )
        );

        // Unmapped scancode keeps modifiers only.
        assert_eq!(
            map_allegro_key(126, KB_CTRL_FLAG),
            u32::from(WindowKeyCodes::WKC_CTRL.to_underlying())
        );
        assert_eq!(map_allegro_key(-1, 0), 0);
    }

    #[test]
    fn palette_scaling_divides_rgb_by_four_and_zeroes_filler() {
        assert_eq!(
            scale_palette_entry(Colour {
                b: 255,
                g: 128,
                r: 3,
                a: 255,
            }),
            Rgb {
                r: 0,
                g: 32,
                b: 63,
                filler: 0,
            }
        );
    }

    #[test]
    fn dirty_rects_keeps_up_to_100_and_falls_back_to_fullscreen_above_100() {
        let mut dirty = DirtyRects::EMPTY;
        assert_eq!(dirty.take(), DirtyFlush::Empty);

        for i in 0..MAX_DIRTY_RECTS {
            let v = i32::try_from(i).unwrap();
            dirty.push(v, v + 1, 10, 20);
        }
        match dirty.take() {
            DirtyFlush::Rects(rects) => {
                assert_eq!(rects.len(), MAX_DIRTY_RECTS);
                assert_eq!(
                    rects[99],
                    PointDimension {
                        x: 99,
                        y: 100,
                        width: 10,
                        height: 20,
                    }
                );
            }
            other => panic!("expected 100 rects, got {other:?}"),
        }
        assert_eq!(dirty.take(), DirtyFlush::Empty);

        for i in 0..=MAX_DIRTY_RECTS {
            let v = i32::try_from(i).unwrap();
            dirty.push(v, 0, 1, 1);
        }
        assert_eq!(dirty.take(), DirtyFlush::FullScreen);
        assert_eq!(dirty.take(), DirtyFlush::Empty);
    }

    #[test]
    fn mouse_button_diff_handles_press_release_and_rightclick_emulation() {
        let mut buttons = MouseButtons::default();
        assert!(!apply_mouse_button_diff(0, 0, false, false, &mut buttons));

        // Normal left press and release.
        assert!(apply_mouse_button_diff(0, 1, false, false, &mut buttons));
        assert!(buttons.left.down);
        assert!(!buttons.right.down);
        buttons.left.clicked = true;
        assert!(apply_mouse_button_diff(1, 0, false, false, &mut buttons));
        assert!(!buttons.left.down);
        assert!(!buttons.left.clicked);

        // Normal right press and release (right_clicked stays sticky until cleared by mouse loop).
        assert!(apply_mouse_button_diff(0, 2, false, false, &mut buttons));
        assert!(buttons.right.down);
        assert!(buttons.right.clicked);
        assert!(apply_mouse_button_diff(2, 0, false, false, &mut buttons));
        assert!(!buttons.right.down);
        assert!(buttons.right.clicked);

        // Emulated right click: Ctrl + left button maps to right press and clears right bit from
        // diff when both change together; release clears both left and right states.
        buttons = MouseButtons {
            left: ButtonState {
                down: true,
                clicked: true,
            },
            right: ButtonState::default(),
        };
        assert!(apply_mouse_button_diff(0, 3, true, true, &mut buttons));
        assert!(buttons.right.down);
        assert!(buttons.right.clicked);

        assert!(apply_mouse_button_diff(3, 2, true, false, &mut buttons));
        assert!(!buttons.right.down);
        assert!(!buttons.left.down);
        assert!(!buttons.left.clicked);
    }

    #[test]
    fn wheel_delta_matches_original_sign() {
        assert_eq!(wheel_delta(5, 5), None);
        assert_eq!(wheel_delta(5, 6), Some(-1));
        assert_eq!(wheel_delta(5, 4), Some(1));
    }

    #[test]
    fn close_requests_preserve_multiplicity_arm_disarm_and_drain_in_production_loop() {
        // 1. A close queued during startup exits before the game thread starts.
        arm_close_requests();
        record_close_request();
        record_close_request();

        let events = std::cell::RefCell::new(Vec::new());
        let exited = std::cell::Cell::new(false);
        let result: Result<(), ()> = run_main_loop(
            || exited.get(),
            || {
                drain_close_requests_with(|| {
                    events.borrow_mut().push("close");
                    exited.set(true);
                });
            },
            || events.borrow_mut().push("start"),
            || events.borrow_mut().push("stop"),
            || {
                events.borrow_mut().push("tick");
                Ok(())
            },
            || events.borrow_mut().push("sleep"),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(*events.borrow(), ["close", "close"]);

        // 2. A close queued during sleep drains before the next due tick and preserves
        // multiplicity.
        arm_close_requests();
        events.borrow_mut().clear();
        exited.set(false);
        let result: Result<(), ()> = run_main_loop(
            || exited.get(),
            || {
                drain_close_requests_with(|| {
                    events.borrow_mut().push("close");
                    exited.set(true);
                });
            },
            || events.borrow_mut().push("start"),
            || events.borrow_mut().push("stop"),
            || {
                events.borrow_mut().push("tick");
                Ok(())
            },
            || {
                events.borrow_mut().push("sleep");
                record_close_request();
                record_close_request();
                record_close_request();
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(
            *events.borrow(),
            ["start", "tick", "sleep", "close", "close", "close", "stop"]
        );

        // 3. Disarming discards pending requests and suppresses late callbacks during shutdown.
        record_close_request();
        disarm_close_requests();
        record_close_request();
        let mut again = 0;
        drain_close_requests_with(|| again += 1);
        assert_eq!(again, 0);
    }
}
