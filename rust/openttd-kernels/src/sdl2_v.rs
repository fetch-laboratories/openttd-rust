/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base of the SDL2 video drivers (`video/sdl2_v.h`, `video/sdl2_v.cpp`).
//!
//! # Contract
//!
//! - Every SDL rendering, surface, and event-polling call and every field of [`SdlVideoState`]
//!   (other than [`VideoDriverBase`]'s game-thread fields, whose concurrency contract lives in
//!   [`crate::video_driver`], and `edit_box_focused`) is accessed on the main thread only.
//! - `edit_box_focused` (an [`AtomicBool`]) and `SDL_StartTextInput`/`SDL_StopTextInput` in
//!   [`SdlVideoState::edit_box_gained_focus`] / [`SdlVideoState::edit_box_lost_focus`] run while
//!   game state is serialized (either before/after `ottd:game`, or while holding
//!   [`VideoDriverBase`]'s game-state mutex, including when `ottd:game` closes a focused edit box
//!   during `reset_window_system`).
//! - Every call into SDL2 uses the library's own symbol from [`crate::sdl2`] so
//!   `openttd-gui-input` observes it at the same boundary as the original C++ driver.
//! - No borrow of [`SdlVideoState`] spans a callback into the window system, blitter, or driver
//!   registry.

use crate::blitter::current_blitter;
use crate::debug::{Bytes, debug};
use crate::driver::{
    cur_resolution_height, cur_resolution_width, get_driver_param_bool, get_driver_param_int,
    rightclick_emulate, set_resolutions, toggle_full_screen, with_resolutions,
};
use crate::fileio_func::fio_find_full_path;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::geometry_func::bounding_rect;
use crate::geometry_type::{Dimension, Rect};
use crate::gfx_func::cursor::{cursor, undraw_mouse_cursor, update_cursor_position};
use crate::gfx_func::screen::{
    ctrl_pressed, fullscreen, game_size_changed, mark_whole_screen_dirty, screen_address,
    screen_dst_ptr, screen_size, set_ctrl_pressed, set_dirkeys, set_fullscreen,
    set_left_button_clicked, set_left_button_down, set_right_button_clicked, set_right_button_down,
    set_shift_pressed,
};
use crate::gfx_type::{Colour, Palette, WindowKeyCodes};
use crate::math::{delta, is_inside_bs};
use crate::openttd::shutdown::handle_exit_game_request;
use crate::palette::copy_palette;
use crate::raw_field::write_field;
use crate::sdl2;
use crate::services_assert::native_assert;
use crate::session::{Outcome, Session};
use crate::settings_type::settings_client;
use crate::stdio::c_string;
use crate::string_func::is_valid_char;
use crate::string_type::CharSetFilter;
use crate::utf8::decode as decode_utf8;
use crate::video_driver::{
    DEFAULT_SCREEN_SIZE, GuiTick, VideoDriver, VideoDriverBase, get_caption, update_auto_resolution,
};
use crate::window::input::{
    focused_window_is_console, handle_ctrl_changed, handle_keypress, handle_text_input,
};
use crate::window::mouse::handle_mouse_events;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

/// Default list of resolutions when SDL reports none (`default_resolutions`).
const DEFAULT_RESOLUTIONS: [Dimension; 11] = [
    Dimension {
        width: 640,
        height: 480,
    },
    Dimension {
        width: 800,
        height: 600,
    },
    Dimension {
        width: 1024,
        height: 768,
    },
    Dimension {
        width: 1152,
        height: 864,
    },
    Dimension {
        width: 1280,
        height: 800,
    },
    Dimension {
        width: 1280,
        height: 960,
    },
    Dimension {
        width: 1280,
        height: 1024,
    },
    Dimension {
        width: 1400,
        height: 1050,
    },
    Dimension {
        width: 1600,
        height: 1200,
    },
    Dimension {
        width: 1680,
        height: 1050,
    },
    Dimension {
        width: 1920,
        height: 1200,
    },
];

/// `SDLVkMapping`: one range mapping from SDL keycodes to `OpenTTD` [`WindowKeyCodes`].
struct SdlVkMapping {
    vk_from: i32,
    vk_count: u8,
    map_to: u16,
    unprintable: bool,
}

impl SdlVkMapping {
    /// Construct a range mapping matching `SDLVkMapping`'s constexpr constructor.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "each key range has at most 26 entries"
    )]
    const fn new(
        vk_first: i32,
        vk_last: i32,
        map_first: u16,
        map_last: u16,
        unprintable: bool,
    ) -> Self {
        let () = [()][((vk_last - vk_first) != (map_last - map_first) as i32) as usize];
        Self {
            vk_from: vk_first,
            vk_count: (vk_last - vk_first + 1) as u8,
            map_to: map_first,
            unprintable,
        }
    }
}

/// Helper for a printable single-key mapping (`AS`).
const fn as_key(vk: i32, map: u8) -> SdlVkMapping {
    SdlVkMapping::new(vk, vk, map as u16, map as u16, false)
}
/// Helper for a printable key-range mapping (`AM`).
const fn am_key(vk_first: i32, vk_last: i32, map_first: u8, map_last: u8) -> SdlVkMapping {
    SdlVkMapping::new(vk_first, vk_last, map_first as u16, map_last as u16, false)
}
/// Helper for an unprintable single-key mapping (`AS_UP`).
const fn as_up(vk: i32, map: WindowKeyCodes) -> SdlVkMapping {
    let code = map.to_underlying();
    SdlVkMapping::new(vk, vk, code, code, true)
}
/// Helper for an unprintable key-range mapping (`AM_UP`).
const fn am_up(
    vk_first: i32,
    vk_last: i32,
    map_first: WindowKeyCodes,
    map_last: WindowKeyCodes,
) -> SdlVkMapping {
    SdlVkMapping::new(
        vk_first,
        vk_last,
        map_first.to_underlying(),
        map_last.to_underlying(),
        true,
    )
}
/// Helper for a printable single-key mapping to a `WindowKeyCodes` constant.
const fn as_wkc(vk: i32, map: WindowKeyCodes) -> SdlVkMapping {
    let code = map.to_underlying();
    SdlVkMapping::new(vk, vk, code, code, false)
}

/// `_vk_mapping`: mapping from SDL keycodes to `OpenTTD` keycodes.
const VK_MAPPING: [SdlVkMapping; 45] = [
    // Pageup stuff + up/down
    as_up(sdl2::SDLK_PAGEUP, WindowKeyCodes::WKC_PAGEUP),
    as_up(sdl2::SDLK_PAGEDOWN, WindowKeyCodes::WKC_PAGEDOWN),
    as_up(sdl2::SDLK_UP, WindowKeyCodes::WKC_UP),
    as_up(sdl2::SDLK_DOWN, WindowKeyCodes::WKC_DOWN),
    as_up(sdl2::SDLK_LEFT, WindowKeyCodes::WKC_LEFT),
    as_up(sdl2::SDLK_RIGHT, WindowKeyCodes::WKC_RIGHT),
    as_up(sdl2::SDLK_HOME, WindowKeyCodes::WKC_HOME),
    as_up(sdl2::SDLK_END, WindowKeyCodes::WKC_END),
    as_up(sdl2::SDLK_INSERT, WindowKeyCodes::WKC_INSERT),
    as_up(sdl2::SDLK_DELETE, WindowKeyCodes::WKC_DELETE),
    // Map letters & digits
    am_key(sdl2::SDLK_A, sdl2::SDLK_Z, b'A', b'Z'),
    am_key(sdl2::SDLK_0, sdl2::SDLK_9, b'0', b'9'),
    as_up(sdl2::SDLK_ESCAPE, WindowKeyCodes::WKC_ESC),
    as_up(sdl2::SDLK_PAUSE, WindowKeyCodes::WKC_PAUSE),
    as_up(sdl2::SDLK_BACKSPACE, WindowKeyCodes::WKC_BACKSPACE),
    as_wkc(sdl2::SDLK_SPACE, WindowKeyCodes::WKC_SPACE),
    as_wkc(sdl2::SDLK_RETURN, WindowKeyCodes::WKC_RETURN),
    as_wkc(sdl2::SDLK_TAB, WindowKeyCodes::WKC_TAB),
    // Function keys
    am_up(
        sdl2::SDLK_F1,
        sdl2::SDLK_F12,
        WindowKeyCodes::WKC_F1,
        WindowKeyCodes::WKC_F12,
    ),
    // Numeric part.
    as_key(sdl2::SDLK_KP_1, b'1'),
    as_key(sdl2::SDLK_KP_2, b'2'),
    as_key(sdl2::SDLK_KP_3, b'3'),
    as_key(sdl2::SDLK_KP_4, b'4'),
    as_key(sdl2::SDLK_KP_5, b'5'),
    as_key(sdl2::SDLK_KP_6, b'6'),
    as_key(sdl2::SDLK_KP_7, b'7'),
    as_key(sdl2::SDLK_KP_8, b'8'),
    as_key(sdl2::SDLK_KP_9, b'9'),
    as_key(sdl2::SDLK_KP_0, b'0'),
    as_wkc(sdl2::SDLK_KP_DIVIDE, WindowKeyCodes::WKC_NUM_DIV),
    as_wkc(sdl2::SDLK_KP_MULTIPLY, WindowKeyCodes::WKC_NUM_MUL),
    as_wkc(sdl2::SDLK_KP_MINUS, WindowKeyCodes::WKC_NUM_MINUS),
    as_wkc(sdl2::SDLK_KP_PLUS, WindowKeyCodes::WKC_NUM_PLUS),
    as_wkc(sdl2::SDLK_KP_ENTER, WindowKeyCodes::WKC_NUM_ENTER),
    as_wkc(sdl2::SDLK_KP_PERIOD, WindowKeyCodes::WKC_NUM_DECIMAL),
    // Other non-letter keys
    as_wkc(sdl2::SDLK_SLASH, WindowKeyCodes::WKC_SLASH),
    as_wkc(sdl2::SDLK_SEMICOLON, WindowKeyCodes::WKC_SEMICOLON),
    as_wkc(sdl2::SDLK_EQUALS, WindowKeyCodes::WKC_EQUALS),
    as_wkc(sdl2::SDLK_LEFTBRACKET, WindowKeyCodes::WKC_L_BRACKET),
    as_wkc(sdl2::SDLK_BACKSLASH, WindowKeyCodes::WKC_BACKSLASH),
    as_wkc(sdl2::SDLK_RIGHTBRACKET, WindowKeyCodes::WKC_R_BRACKET),
    as_wkc(sdl2::SDLK_QUOTE, WindowKeyCodes::WKC_SINGLEQUOTE),
    as_wkc(sdl2::SDLK_COMMA, WindowKeyCodes::WKC_COMMA),
    as_wkc(sdl2::SDLK_MINUS, WindowKeyCodes::WKC_MINUS),
    as_wkc(sdl2::SDLK_PERIOD, WindowKeyCodes::WKC_PERIOD),
];

/// `ConvertSdlKeyIntoMy`: convert SDL2 `scancode`/`sym`/`mod` to an `OpenTTD` keycode and Unicode character.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideBS converts signed int32_t difference to size_t (sdl2_v.cpp)"
)]
fn convert_sdl_key_into_my(scancode: c_int, sym: i32, mod_bits: u16) -> (u32, u32) {
    let mut key: u32 = 0;
    let mut unprintable = false;

    for map in &VK_MAPPING {
        if is_inside_bs(
            sym as isize as usize,
            map.vk_from as isize as usize,
            usize::from(map.vk_count),
        ) {
            key = sym
                .wrapping_sub(map.vk_from)
                .cast_unsigned()
                .wrapping_add(u32::from(map.map_to));
            unprintable = map.unprintable;
            break;
        }
    }

    // check scancode for BACKQUOTE key, because we want the key left of "1", not anything else (on non-US keyboards)
    if scancode == sdl2::SDL_SCANCODE_GRAVE {
        key = u32::from(WindowKeyCodes::WKC_BACKQUOTE.to_underlying());
    }

    let mod_ = u32::from(mod_bits);
    // META are the command keys on mac
    if (mod_ & sdl2::KMOD_GUI) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_META.to_underlying());
    }
    if (mod_ & sdl2::KMOD_SHIFT) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_SHIFT.to_underlying());
    }
    if (mod_ & sdl2::KMOD_CTRL) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_CTRL.to_underlying());
    }
    if (mod_ & sdl2::KMOD_ALT) != 0 {
        key |= u32::from(WindowKeyCodes::WKC_ALT.to_underlying());
    }

    // The mod keys have no character. Prevent '?'
    let character = if (mod_ & sdl2::KMOD_GUI) != 0
        || (mod_ & sdl2::KMOD_CTRL) != 0
        || (mod_ & sdl2::KMOD_ALT) != 0
        || unprintable
    {
        u32::from(WindowKeyCodes::WKC_NONE.to_underlying())
    } else {
        sym.cast_unsigned()
    };

    (key, character)
}

/// `ConvertSdlKeycodeIntoMy`: like [`convert_sdl_key_into_my`], but takes an `SDL_Keycode` as
/// input instead of an `SDL_Keysym`.
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "calls SDL_GetScancodeFromKey; IsInsideBS converts signed int32_t difference to size_t"
)]
fn convert_sdl_keycode_into_my(kc: i32) -> u32 {
    let mut key: u32 = 0;

    for map in &VK_MAPPING {
        if is_inside_bs(
            kc as isize as usize,
            map.vk_from as isize as usize,
            usize::from(map.vk_count),
        ) {
            key = kc
                .wrapping_sub(map.vk_from)
                .cast_unsigned()
                .wrapping_add(u32::from(map.map_to));
            break;
        }
    }

    // check scancode for BACKQUOTE key, because we want the key left
    // of "1", not anything else (on non-US keyboards)
    // SAFETY: `SDL_GetScancodeFromKey` takes a value keycode with no pointer preconditions.
    let sc = unsafe { sdl2::SDL_GetScancodeFromKey(kc) };
    if sc == sdl2::SDL_SCANCODE_GRAVE {
        key = u32::from(WindowKeyCodes::WKC_BACKQUOTE.to_underlying());
    }

    key
}

/// `FindResolutions`: query SDL display modes and update `_resolutions`.
#[expect(unsafe_code, reason = "queries SDL display modes")]
fn find_resolutions() {
    let mut list = Vec::new();

    // SAFETY: SDL video subsystem is initialized on the main thread.
    let num_displays = unsafe { sdl2::SDL_GetNumVideoDisplays() };
    for display in 0..num_displays {
        // SAFETY: As above.
        let num_modes = unsafe { sdl2::SDL_GetNumDisplayModes(display) };
        for i in 0..num_modes {
            let mut mode = sdl2::DisplayMode::default();
            // SAFETY: `mode` is a live writable `SDL_DisplayMode`.
            unsafe { sdl2::SDL_GetDisplayMode(display, i, &raw mut mode) };

            if mode.w < 640 || mode.h < 480 {
                continue;
            }
            let dim = Dimension {
                width: mode.w.cast_unsigned(),
                height: mode.h.cast_unsigned(),
            };
            if list.contains(&dim) {
                continue;
            }
            list.push(dim);
        }
    }

    // We have found no resolutions, show the default list
    if list.is_empty() {
        list.extend_from_slice(&DEFAULT_RESOLUTIONS);
    }

    set_resolutions(&list);
}

/// `GetAvailableVideoMode`: clamp the wanted resolution to the closest available fullscreen mode.
fn get_available_video_mode(w: &mut u32, h: &mut u32) {
    // All modes available?
    if !fullscreen() {
        return;
    }

    with_resolutions(|resolutions| {
        if resolutions.is_empty() {
            return;
        }

        // Is the wanted mode among the available modes?
        if resolutions.contains(&Dimension {
            width: *w,
            height: *h,
        }) {
            return;
        }

        // Use the closest possible resolution
        let mut best = 0;
        let mut best_delta =
            delta(resolutions[0].width, *w).wrapping_mul(delta(resolutions[0].height, *h));
        for (i, res) in resolutions.iter().enumerate().skip(1) {
            let newdelta = delta(res.width, *w).wrapping_mul(delta(res.height, *h));
            if newdelta < best_delta {
                best = i;
                best_delta = newdelta;
            }
        }
        *w = resolutions[best].width;
        *h = resolutions[best].height;
    });
}

/// `FindStartupDisplay`: select the monitor to open the main window on.
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "queries SDL displays and mouse coordinates; IsInsideBS compares as size_t"
)]
fn find_startup_display(startup_display: u32) -> i32 {
    // SAFETY: SDL video subsystem is initialized on the main thread.
    let num_displays = unsafe { sdl2::SDL_GetNumVideoDisplays() };

    // If the user indicated a valid monitor, use that.
    if is_inside_bs(startup_display as usize, 0, num_displays as isize as usize) {
        return startup_display.cast_signed();
    }

    // Mouse position decides which display to use.
    let (mut mx, mut my) = (0, 0);
    // SAFETY: `mx` and `my` are live writable `c_int`s.
    unsafe { sdl2::SDL_GetGlobalMouseState(&raw mut mx, &raw mut my) };
    for display in 0..num_displays {
        let mut r = sdl2::Rect::default();
        // SAFETY: `r` is a live writable `SDL_Rect`.
        if unsafe { sdl2::SDL_GetDisplayBounds(display, &raw mut r) } == 0
            && is_inside_bs(
                mx as isize as usize,
                r.x as isize as usize,
                r.w as isize as usize,
            )
            && is_inside_bs(
                my as isize as usize,
                r.y as isize as usize,
                r.h as isize as usize,
            )
        {
            debug!(
                driver,
                1,
                "SDL2: Mouse is at ({}, {}), use display {} ({}, {}, {}, {})",
                mx,
                my,
                display,
                r.x,
                r.y,
                r.w,
                r.h
            );
            return display;
        }
    }

    0
}

/// `InitializeSDL`: initialize the SDL2 video subsystem if not already initialized.
#[expect(unsafe_code, reason = "initializes SDL2 video subsystem")]
fn initialize_sdl() -> Result<(), Cow<'static, [u8]>> {
    // Check if the video-driver is already initialized.
    // SAFETY: SDL calls with static hint strings and integer flags.
    unsafe {
        if sdl2::SDL_WasInit(sdl2::SDL_INIT_VIDEO) != 0 {
            return Ok(());
        }

        if sdl2::HAS_HINT_APP_NAME {
            sdl2::SDL_SetHint(sdl2::SDL_HINT_APP_NAME.as_ptr(), c"OpenTTD".as_ptr());
        }

        if sdl2::SDL_InitSubSystem(sdl2::SDL_INIT_VIDEO) < 0 {
            return Err(Cow::Owned(sdl2::get_error()));
        }
    }
    Ok(())
}

/// Empty `Palette` for static initialization.
const EMPTY_PALETTE: Palette = Palette {
    palette: [Colour::new(0, 0, 0, 0); 256],
    first_dirty: 0,
    count_dirty: 0,
};

/// `VideoDriver_SDL_Base` per-driver state, instantiated once per concrete SDL2 video backend.
pub(crate) struct SdlVideoState {
    /// Shared `VideoDriver` loop, timing, and game-thread state.
    pub(crate) base: GameState<VideoDriverBase>,
    /// Main SDL window (`sdl_window`).
    sdl_window: Cell<*mut sdl2::Window>,
    /// Current palette to use for drawing (`local_palette`).
    local_palette: RefCell<Palette>,
    /// Video buffer was locked by the main thread (`buffer_locked`).
    buffer_locked: Cell<bool>,
    /// Rectangle encompassing the dirty area of the video buffer (`dirty_rect`).
    dirty_rect: Cell<Rect>,
    /// Information string about selected driver (`driver_info`).
    driver_info: RefCell<Vec<u8>>,
    /// True to indicate that keyboard input is in text input mode, and `SDL_TEXTINPUT` events are
    /// enabled (`edit_box_focused`). Serialized by `game_state_mutex` while `ottd:game` runs.
    edit_box_focused: AtomicBool,
    /// Startup display index (`startup_display`).
    startup_display: Cell<i32>,
}

impl SdlVideoState {
    /// Construct initial state matching `VideoDriver_SDL_Base`'s constructor.
    pub(crate) const fn new(uses_hardware_acceleration: bool) -> Self {
        Self {
            base: GameState::new(VideoDriverBase::new_with_accel(uses_hardware_acceleration)),
            sdl_window: Cell::new(null_mut()),
            local_palette: RefCell::new(EMPTY_PALETTE),
            buffer_locked: Cell::new(false),
            dirty_rect: Cell::new(Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            }),
            driver_info: RefCell::new(Vec::new()),
            edit_box_focused: AtomicBool::new(false),
            startup_display: Cell::new(0),
        }
    }

    /// Borrow the driver's [`VideoDriverBase`].
    #[expect(unsafe_code, reason = "borrows the driver's VideoDriverBase")]
    pub(crate) fn base(&'static self) -> &'static VideoDriverBase {
        // SAFETY: The module's contract and `video_driver`'s contract.
        unsafe { &*self.base.get() }
    }

    /// Reset all base fields on `Start`, matching a fresh `VideoDriver_SDL_Base` instance.
    fn reset(&'static self) {
        self.base().reset();
        self.sdl_window.set(null_mut());
        *self.local_palette.borrow_mut() = EMPTY_PALETTE;
        self.buffer_locked.set(false);
        self.dirty_rect.set(Rect::default());
        self.driver_info.borrow_mut().clear();
        self.edit_box_focused.store(false, Ordering::Relaxed);
        self.startup_display.set(0);
    }

    /// Current `SDL_Window *`.
    pub(crate) fn sdl_window(&self) -> *mut sdl2::Window {
        self.sdl_window.get()
    }

    /// Current dirty rectangle.
    pub(crate) fn dirty_rect(&self) -> Rect {
        self.dirty_rect.get()
    }

    /// Replace the dirty rectangle.
    pub(crate) fn set_dirty_rect(&self, rect: Rect) {
        self.dirty_rect.set(rect);
    }

    /// Mutably access `local_palette` without holding a borrow across external calls.
    pub(crate) fn with_local_palette<R>(&self, f: impl FnOnce(&mut Palette) -> R) -> R {
        f(&mut self.local_palette.borrow_mut())
    }

    /// Immutably borrow `local_palette`; callers must not invoke anything that mutates
    /// `local_palette` while the borrow is active.
    pub(crate) fn with_local_palette_ref<R>(&self, f: impl FnOnce(&Palette) -> R) -> R {
        f(&self.local_palette.borrow())
    }

    /// Append bytes to `driver_info`.
    #[cfg(feature = "opengl")]
    pub(crate) fn push_driver_info(&self, bytes: &[u8]) {
        self.driver_info.borrow_mut().extend_from_slice(bytes);
    }

    /// Borrow `driver_info` for `GetInfoString` without copying.
    pub(crate) fn with_driver_info(&self, f: impl FnOnce(&[u8])) {
        f(&self.driver_info.borrow());
    }

    /// `VideoDriver_SDL_Base::MakeDirty`.
    pub(crate) fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        let r = Rect {
            left,
            top,
            right: left.wrapping_add(width),
            bottom: top.wrapping_add(height),
        };
        self.dirty_rect.set(bounding_rect(self.dirty_rect.get(), r));
    }

    /// `VideoDriver_SDL_Base::CheckPaletteAnim`.
    pub(crate) fn check_palette_anim(&self) {
        if !self.with_local_palette(|pal| copy_palette(pal, false)) {
            return;
        }
        let (width, height) = screen_size();
        self.make_dirty(0, 0, width, height);
    }

    /// `VideoDriver_SDL_Base::GetScreenSize`.
    #[expect(unsafe_code, reason = "queries current SDL display mode")]
    pub(crate) fn get_screen_size(&self) -> Dimension {
        let mut mode = sdl2::DisplayMode::default();
        // SAFETY: `mode` is a live writable `SDL_DisplayMode`.
        if unsafe { sdl2::SDL_GetCurrentDisplayMode(self.startup_display.get(), &raw mut mode) }
            != 0
        {
            return DEFAULT_SCREEN_SIZE;
        }
        Dimension {
            width: mode.w.cast_unsigned(),
            height: mode.h.cast_unsigned(),
        }
    }

    /// `VideoDriver_SDL_Base::ClientSizeChanged`: indicate to the driver the client-side might
    /// have changed.
    pub(crate) fn client_size_changed(
        &self,
        backend: &impl SdlBackend,
        w: i32,
        h: i32,
        force: bool,
    ) {
        // Allocate backing store of the new size.
        if backend.allocate_backing_store(w, h, force) {
            self.with_local_palette(|pal| copy_palette(pal, true));

            current_blitter().post_resize();

            game_size_changed();
        }
    }

    /// `VideoDriver_SDL_Base::CreateMainWindow`: create the main SDL window with `flags`.
    #[expect(unsafe_code, reason = "creates the SDL window and loads its BMP icon")]
    pub(crate) fn create_main_window(&self, w: u32, h: u32, mut flags: u32) -> bool {
        if !self.sdl_window.get().is_null() {
            return true;
        }

        flags |= sdl2::SDL_WINDOW_SHOWN | sdl2::SDL_WINDOW_RESIZABLE;

        if fullscreen() {
            flags |= sdl2::SDL_WINDOW_FULLSCREEN;
        }

        let mut x = sdl2::SDL_WINDOWPOS_UNDEFINED;
        let mut y = sdl2::SDL_WINDOWPOS_UNDEFINED;
        let mut bounds = sdl2::Rect::default();
        // SAFETY: `bounds` is a live writable `SDL_Rect`.
        if unsafe { sdl2::SDL_GetDisplayBounds(self.startup_display.get(), &raw mut bounds) } == 0 {
            x = bounds
                .x
                .wrapping_add(0.max(bounds.w.wrapping_sub(w.cast_signed())) / 2);
            y = bounds
                .y
                .wrapping_add(0.max(bounds.h.wrapping_sub(h.cast_signed())) / 4); // decent desktops have taskbars at the bottom
        }

        let caption = c_string(&get_caption());
        // SAFETY: `caption` is a valid NUL-terminated C string.
        let window = unsafe {
            sdl2::SDL_CreateWindow(
                caption.as_ptr(),
                x,
                y,
                w.cast_signed(),
                h.cast_signed(),
                flags,
            )
        };
        self.sdl_window.set(window);

        if window.is_null() {
            debug!(
                driver,
                0,
                "SDL2: Couldn't allocate a window to draw on: {}",
                Bytes(&sdl2::get_error())
            );
            return false;
        }

        let icon_path = fio_find_full_path(Subdirectory::BASESET_DIR, b"openttd.32.bmp");
        if !icon_path.is_empty() {
            // Give the application an icon
            let icon_path_c = c_string(&icon_path);
            // SAFETY: `icon_path_c` is NUL-terminated; `icon` is checked non-null before use and
            // freed after `SDL_SetWindowIcon`.
            unsafe {
                let icon = sdl2::load_bmp(icon_path_c.as_ptr());
                if !icon.is_null() {
                    // Get the colourkey, which will be magenta
                    let rgbmap = sdl2::SDL_MapRGB((*icon).format, 255, 0, 255);

                    sdl2::SDL_SetColorKey(icon, sdl2::SDL_TRUE, rgbmap);
                    sdl2::SDL_SetWindowIcon(window, icon);
                    sdl2::SDL_FreeSurface(icon);
                }
            }
        }

        true
    }

    /// `VideoDriver_SDL_Base::CreateMainSurface`.
    #[expect(unsafe_code, reason = "calls SDL_SetWindowSize when resizing")]
    pub(crate) fn create_main_surface(
        &self,
        backend: &impl SdlBackend,
        mut w: u32,
        mut h: u32,
        resize: bool,
    ) -> bool {
        get_available_video_mode(&mut w, &mut h);
        debug!(driver, 1, "SDL2: using mode {}x{}", w, h);

        if !backend.create_main_window(w, h, 0) {
            return false;
        }
        if resize {
            // SAFETY: `sdl_window` is live (guaranteed by `create_main_window` returning true).
            unsafe {
                sdl2::SDL_SetWindowSize(self.sdl_window.get(), w.cast_signed(), h.cast_signed());
            };
        }
        self.client_size_changed(backend, w.cast_signed(), h.cast_signed(), true);

        // When in full screen, we will always have the mouse cursor
        // within the window, even though SDL does not give us the
        // appropriate event to know this.
        if fullscreen() {
            cursor().in_window.set(true);
        }

        true
    }

    /// `VideoDriver_SDL_Base::ClaimMousePointer`.
    #[expect(unsafe_code, reason = "calls SDL_ShowCursor")]
    pub(crate) fn claim_mouse_pointer() -> bool {
        // SAFETY: Takes an integer toggle with no preconditions.
        unsafe { sdl2::SDL_ShowCursor(0) };
        true
    }

    /// `VideoDriver_SDL_Base::EditBoxGainedFocus`: this is called to indicate that an edit box has
    /// gained focus, text input mode should be enabled.
    #[expect(unsafe_code, reason = "calls SDL_StartTextInput")]
    pub(crate) fn edit_box_gained_focus(&'static self) {
        native_assert!(self.base().is_game_state_serialized());
        if !self.edit_box_focused.load(Ordering::Relaxed) {
            // SAFETY: Serialized by `game_state_mutex` while `ottd:game` runs, with SDL video
            // initialized.
            unsafe { sdl2::SDL_StartTextInput() };
            self.edit_box_focused.store(true, Ordering::Relaxed);
        }
    }

    /// `VideoDriver_SDL_Base::EditBoxLostFocus`: this is called to indicate that an edit box has
    /// lost focus, text input mode should be disabled.
    #[expect(unsafe_code, reason = "calls SDL_StopTextInput")]
    pub(crate) fn edit_box_lost_focus(&'static self) {
        native_assert!(self.base().is_game_state_serialized());
        if self.edit_box_focused.load(Ordering::Relaxed) {
            // SAFETY: Serialized by `game_state_mutex` while `ottd:game` runs (including when
            // `ottd:game` closes a focused edit box during `reset_window_system`), with SDL video
            // initialized.
            unsafe { sdl2::SDL_StopTextInput() };
            self.edit_box_focused.store(false, Ordering::Relaxed);
        }
    }

    /// `VideoDriver_SDL_Base::GetListOfMonitorRefreshRates`.
    #[expect(unsafe_code, reason = "queries SDL monitor refresh rates")]
    pub(crate) fn get_list_of_monitor_refresh_rates() -> Vec<i32> {
        let mut rates = Vec::new();
        // SAFETY: Main thread with initialized SDL video subsystem.
        let num_displays = unsafe { sdl2::SDL_GetNumVideoDisplays() };
        for i in 0..num_displays {
            let mut mode = sdl2::DisplayMode::default();
            // SAFETY: `mode` is a live writable `SDL_DisplayMode`.
            if unsafe { sdl2::SDL_GetDisplayMode(i, 0, &raw mut mode) } != 0 {
                continue;
            }
            if mode.refresh_rate != 0 {
                rates.push(mode.refresh_rate);
            }
        }
        rates
    }

    /// Compute `(wheel_step, dv_wheel, dh_wheel)` for `SDL_MOUSEWHEEL`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "SDL_MOUSEWHEEL pre-2.18 casts int wheel delta to float via f64"
    )]
    fn mouse_wheel_deltas(
        x: i32,
        y: i32,
        precise: Option<(f32, f32)>,
        multiplier: u8,
    ) -> (i32, f32, f32) {
        // Handle 2D scrolling.
        const SCROLL_BUILTIN_MULTIPLIER: f32 = 14.0;
        let wheel_step = match y.cmp(&0) {
            std::cmp::Ordering::Greater => -1,
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Equal => 0,
        };

        let mult = f32::from(multiplier);
        let (dx, dy) = match precise {
            Some((precise_x, precise_y)) => (precise_x, precise_y),
            None => (f64::from(x) as f32, f64::from(y) as f32),
        };
        (
            wheel_step,
            -(dy * SCROLL_BUILTIN_MULTIPLIER * mult),
            dx * SCROLL_BUILTIN_MULTIPLIER * mult,
        )
    }

    /// `SDL_MOUSEWHEEL` branch of [`Self::poll_event`].
    fn handle_mouse_wheel(x: i32, y: i32, precise: Option<(f32, f32)>) {
        let (wheel_step, dv, dh) = Self::mouse_wheel_deltas(
            x,
            y,
            precise,
            settings_client().gui.scrollwheel_multiplier.get(),
        );
        if wheel_step != 0 {
            cursor()
                .wheel
                .set(cursor().wheel.get().wrapping_add(wheel_step));
        }
        cursor().v_wheel.set(cursor().v_wheel.get() + dv);
        cursor().h_wheel.set(cursor().h_wheel.get() + dh);
        cursor().wheel_moved.set(true);
    }

    /// `SDL_KEYDOWN` branch of [`Self::poll_event`].
    fn handle_key_down(&self, repeat: u8, scancode: c_int, sym: i32, mod_bits: u16) {
        // Toggle full-screen on ALT + ENTER/F
        let mod_ = u32::from(mod_bits);
        if (mod_ & (sdl2::KMOD_ALT | sdl2::KMOD_GUI)) != 0
            && (sym == sdl2::SDLK_RETURN || sym == sdl2::SDLK_F)
        {
            if repeat == 0 {
                let _ = toggle_full_screen(!fullscreen());
            }
            return;
        }

        let (keycode, character) = convert_sdl_key_into_my(scancode, sym, mod_bits);
        // Only handle non-text keys here. Text is handled in
        // SDL_TEXTINPUT below.
        let wkc = |k: WindowKeyCodes| u32::from(k.to_underlying());
        if !self.edit_box_focused.load(Ordering::Relaxed)
            || keycode == wkc(WindowKeyCodes::WKC_DELETE)
            || keycode == wkc(WindowKeyCodes::WKC_NUM_ENTER)
            || keycode == wkc(WindowKeyCodes::WKC_LEFT)
            || keycode == wkc(WindowKeyCodes::WKC_RIGHT)
            || keycode == wkc(WindowKeyCodes::WKC_UP)
            || keycode == wkc(WindowKeyCodes::WKC_DOWN)
            || keycode == wkc(WindowKeyCodes::WKC_HOME)
            || keycode == wkc(WindowKeyCodes::WKC_END)
            || (keycode & wkc(WindowKeyCodes::WKC_META)) != 0
            || (keycode & wkc(WindowKeyCodes::WKC_CTRL)) != 0
            || (keycode & wkc(WindowKeyCodes::WKC_ALT)) != 0
            || (keycode >= wkc(WindowKeyCodes::WKC_F1) && keycode <= wkc(WindowKeyCodes::WKC_F12))
            || !is_valid_char(character, CharSetFilter::CS_ALPHANUMERAL)
        {
            handle_keypress(keycode, character);
        }
    }

    /// `SDL_WINDOWEVENT` branch of [`Self::poll_event`].
    #[expect(unsafe_code, reason = "calls SDL_SetRelativeMouseMode on window enter")]
    fn handle_window_event(&self, backend: &impl SdlBackend, event: u8, size: Option<(i32, i32)>) {
        if event == sdl2::SDL_WINDOWEVENT_EXPOSED {
            // Force a redraw of the entire screen.
            let (width, height) = screen_size();
            self.make_dirty(0, 0, width, height);
        } else if let Some((data1, data2)) = size {
            let w = data1.max(64);
            let h = data2.max(64);
            self.create_main_surface(
                backend,
                w.cast_unsigned(),
                h.cast_unsigned(),
                w != data1 || h != data2,
            );
        } else if event == sdl2::SDL_WINDOWEVENT_ENTER {
            // mouse entered the window, enable cursor
            cursor().in_window.set(true);
            // Ensure pointer lock will not occur.
            // SAFETY: Takes an integer flag with no preconditions.
            unsafe { sdl2::SDL_SetRelativeMouseMode(sdl2::SDL_FALSE) };
        } else if event == sdl2::SDL_WINDOWEVENT_LEAVE {
            // mouse left the window, undraw cursor
            undraw_mouse_cursor();
            cursor().in_window.set(false);
        }
    }

    /// `SDL_MOUSEMOTION` branch of [`Self::poll_event`].
    #[expect(
        unsafe_code,
        reason = "reads SDL_MOUSEMOTION coordinates, coalesces queued motion, and warps cursor"
    )]
    fn handle_mouse_motion(&self, ev: &mut MaybeUninit<sdl2::Event>) {
        // SAFETY: `ev.type == SDL_MOUSEMOTION`; SDL initializes `motion.x` and `motion.y`.
        let (mut x, mut y) = unsafe {
            let motion = &raw const (*ev.as_ptr()).motion;
            ((*motion).x, (*motion).y)
        };

        if cursor().fix_at.get() {
            // Get all queued mouse events now in case we have to warp the cursor. In the
            // end, we only care about the current mouse position and not bygone events.
            // SAFETY: `ev` is writable and `SDL_MOUSEMOTION` populates `motion.x`/`y`.
            while unsafe {
                sdl2::SDL_PeepEvents(
                    ev.as_mut_ptr(),
                    1,
                    sdl2::SDL_GETEVENT,
                    sdl2::SDL_MOUSEMOTION,
                    sdl2::SDL_MOUSEMOTION,
                )
            } != 0
            {
                // SAFETY: `SDL_PeepEvents` returned an `SDL_MOUSEMOTION` event.
                (x, y) = unsafe {
                    let motion = &raw const (*ev.as_ptr()).motion;
                    ((*motion).x, (*motion).y)
                };
            }
        }

        if update_cursor_position(x, y) {
            let pos = cursor().pos.get();
            // SAFETY: `sdl_window` is live on the main thread.
            unsafe { sdl2::SDL_WarpMouseInWindow(self.sdl_window.get(), pos.x, pos.y) };
        }
        handle_mouse_events();
    }

    /// `SDL_TEXTINPUT` branch of [`Self::poll_event`].
    #[expect(
        unsafe_code,
        reason = "reads NUL-terminated SDL_TEXTINPUT text at its original address"
    )]
    fn handle_text_input_event(&self, ev_ptr: *const sdl2::Event) {
        if !self.edit_box_focused.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: `ev.type == SDL_TEXTINPUT`; SDL writes a NUL-terminated string into
        // `ev.text.text`. Take its address without copying the uninitialized tail past NUL.
        let text_ptr = unsafe { (&raw const (*ev_ptr).text.text).cast::<c_char>() };
        // SAFETY: `text_ptr` is NUL-terminated at its original address within `ev`.
        let kc = unsafe { sdl2::SDL_GetKeyFromName(text_ptr) };
        let keycode = convert_sdl_keycode_into_my(kc);
        // SAFETY: `CStr::from_ptr` reads only up to the NUL terminator.
        let text_bytes = unsafe { CStr::from_ptr(text_ptr) }.to_bytes();

        if keycode == u32::from(WindowKeyCodes::WKC_BACKQUOTE.to_underlying())
            && focused_window_is_console()
        {
            let decoded = decode_utf8(text_bytes);
            if decoded.length > 0 {
                handle_keypress(keycode, decoded.codepoint);
            }
        } else {
            handle_text_input(text_bytes, false, None);
        }
    }

    /// `VideoDriver_SDL_Base::PollEvent`.
    #[expect(
        unsafe_code,
        reason = "polls SDL events and reads only the fields SDL initializes through raw pointers"
    )]
    pub(crate) fn poll_event(&self, backend: &impl SdlBackend) -> bool {
        // Use MaybeUninit and read only the specific fields SDL initializes for each event type
        // through raw field pointers; SDL copies the entire queued union from its internal buffer,
        // so unread padding, text tail bytes, and newer-runtime fields may be uninitialized.
        let mut ev = MaybeUninit::<sdl2::Event>::zeroed();

        // SAFETY: `ev` is an aligned 56-byte `SDL_Event` slot.
        if unsafe { sdl2::SDL_PollEvent(ev.as_mut_ptr()) } == 0 {
            return false;
        }

        let ev_ptr = ev.as_ptr();
        // SAFETY: Every `SDL_Event` initializes its leading `type` field.
        match unsafe { (*ev_ptr).r#type } {
            sdl2::SDL_MOUSEMOTION => {
                self.handle_mouse_motion(&mut ev);
            }

            sdl2::SDL_MOUSEWHEEL => {
                // SAFETY: `ev.type == SDL_MOUSEWHEEL`; SDL initializes `wheel.x` and `wheel.y`,
                // and `precise_x`/`precise_y` when headers >= 2.18.0 and runtime >= 2.0.18.
                let (x, y, precise) = unsafe {
                    let wheel = &raw const (*ev_ptr).wheel;
                    let precise = (sdl2::version_at_least(2, 18, 0)
                        && sdl2::runtime_version_at_least(2, 0, 18))
                    .then(|| ((*wheel).precise_x, (*wheel).precise_y));
                    ((*wheel).x, (*wheel).y, precise)
                };
                Self::handle_mouse_wheel(x, y, precise);
            }

            sdl2::SDL_MOUSEBUTTONDOWN => {
                // SAFETY: `ev.type == SDL_MOUSEBUTTONDOWN`; SDL initializes `button.button`.
                let mut button = unsafe { (*ev_ptr).button.button };
                if rightclick_emulate()
                    // SAFETY: Main thread with initialized SDL video subsystem.
                    && (unsafe { sdl2::SDL_GetModState() } & sdl2::KMOD_CTRL) != 0
                {
                    button = sdl2::SDL_BUTTON_RIGHT;
                }

                match button {
                    sdl2::SDL_BUTTON_LEFT => {
                        set_left_button_down(true);
                    }
                    sdl2::SDL_BUTTON_RIGHT => {
                        set_right_button_down(true);
                        set_right_button_clicked(true);
                    }
                    _ => {}
                }
                handle_mouse_events();
            }

            sdl2::SDL_MOUSEBUTTONUP => {
                // SAFETY: `ev.type == SDL_MOUSEBUTTONUP`; SDL initializes `button.button`.
                let button = unsafe { (*ev_ptr).button.button };
                if rightclick_emulate() {
                    set_right_button_down(false);
                    set_left_button_down(false);
                    set_left_button_clicked(false);
                } else if button == sdl2::SDL_BUTTON_LEFT {
                    set_left_button_down(false);
                    set_left_button_clicked(false);
                } else if button == sdl2::SDL_BUTTON_RIGHT {
                    set_right_button_down(false);
                }
                handle_mouse_events();
            }

            sdl2::SDL_QUIT => {
                handle_exit_game_request();
            }

            sdl2::SDL_KEYDOWN => {
                // SAFETY: `ev.type == SDL_KEYDOWN`; SDL initializes `repeat` and
                // `keysym.{scancode,sym,mod}`.
                let (repeat, scancode, sym, mod_bits) = unsafe {
                    let key = &raw const (*ev_ptr).key;
                    (
                        (*key).repeat,
                        (*key).keysym.scancode,
                        (*key).keysym.sym,
                        (*key).keysym.mod_,
                    )
                };
                self.handle_key_down(repeat, scancode, sym, mod_bits);
            }

            sdl2::SDL_TEXTINPUT => {
                self.handle_text_input_event(ev_ptr);
            }

            sdl2::SDL_WINDOWEVENT => {
                // SAFETY: `ev.type == SDL_WINDOWEVENT`; SDL initializes `window.event`, and
                // `data1`/`data2` for `SDL_WINDOWEVENT_SIZE_CHANGED`.
                let (event, size) = unsafe {
                    let win = &raw const (*ev_ptr).window;
                    let event = (*win).event;
                    let size = (event == sdl2::SDL_WINDOWEVENT_SIZE_CHANGED)
                        .then(|| ((*win).data1, (*win).data2));
                    (event, size)
                };
                self.handle_window_event(backend, event, size);
            }

            _ => {}
        }

        true
    }

    /// `VideoDriver_SDL_Base::Initialize`.
    fn initialize(&self) -> Result<(), Cow<'static, [u8]>> {
        // UpdateAutoResolution runs before SDL starts so GetScreenSize fails and gives 640x480
        // when resolution is 0x0, matching the original quirk.
        update_auto_resolution(|| self.get_screen_size());

        initialize_sdl()?;

        find_resolutions();
        debug!(
            driver,
            2,
            "Resolution for display: {}x{}",
            cur_resolution_width(),
            cur_resolution_height()
        );

        Ok(())
    }

    /// `VideoDriver_SDL_Base::Start`.
    #[expect(unsafe_code, reason = "calls SDL setup functions on the main thread")]
    pub(crate) fn start(
        &'static self,
        backend: &impl SdlBackend,
        parm: &[&[u8]],
    ) -> Result<(), Cow<'static, [u8]>> {
        self.reset();

        if current_blitter().screen_depth() == 0 {
            return Err(Cow::Borrowed(b"Only real blitters supported"));
        }

        self.initialize()?;

        if sdl2::HAS_HINT_MOUSE_AUTO_CAPTURE && get_driver_param_bool(parm, b"no_mouse_capture") {
            // By default SDL captures the mouse, while a button is pressed.
            // This is annoying during debugging, when OpenTTD is suspended while the button was pressed.
            // SAFETY: Static NUL-terminated hint name and value.
            if unsafe {
                sdl2::SDL_SetHint(sdl2::SDL_HINT_MOUSE_AUTO_CAPTURE.as_ptr(), c"0".as_ptr())
            } == 0
            {
                return Err(Cow::Owned(sdl2::get_error()));
            }
        }

        self.startup_display.set(find_startup_display(
            get_driver_param_int(parm, b"display", -1).cast_unsigned(),
        ));

        if !self.create_main_surface(
            backend,
            cur_resolution_width(),
            cur_resolution_height(),
            false,
        ) {
            return Err(Cow::Owned(sdl2::get_error()));
        }

        // SAFETY: SDL video subsystem is initialized; returns a static driver name string.
        let dname_ptr = unsafe { sdl2::SDL_GetCurrentVideoDriver() };
        let dname = if dname_ptr.is_null() {
            b"".as_slice()
        } else {
            // SAFETY: Non-null NUL-terminated string after successful video init.
            unsafe { CStr::from_ptr(dname_ptr) }.to_bytes()
        };
        debug!(driver, 1, "SDL2: using driver '{}'", Bytes(dname));

        {
            let mut info = self.driver_info.borrow_mut();
            info.clear();
            info.extend_from_slice(backend.get_name().as_bytes());
            info.extend_from_slice(b" (");
            info.extend_from_slice(dname);
            info.push(b')');
        }

        mark_whole_screen_dirty();

        // SAFETY: Main thread with initialized SDL video subsystem.
        unsafe { sdl2::SDL_StopTextInput() };
        self.edit_box_focused.store(false, Ordering::Relaxed);

        self.base().is_game_threaded.set(
            !get_driver_param_bool(parm, b"no_threads")
                && !get_driver_param_bool(parm, b"no_thread"),
        );

        Ok(())
    }

    /// `VideoDriver_SDL_Base::Stop`.
    #[expect(unsafe_code, reason = "shuts down the SDL2 video subsystem")]
    pub(crate) fn stop() {
        // SAFETY: Called on driver shutdown; SDL guards repeated quits internally.
        unsafe {
            sdl2::SDL_QuitSubSystem(sdl2::SDL_INIT_VIDEO);
            if sdl2::SDL_WasInit(sdl2::SDL_INIT_EVERYTHING) == 0 {
                sdl2::SDL_Quit(); // If there's nothing left, quit SDL
            }
        }
    }

    /// `VideoDriver_SDL_Base::InputLoop`.
    #[expect(unsafe_code, reason = "reads SDL modifier and keyboard state")]
    pub(crate) fn input_loop(&'static self) {
        // SAFETY: Main thread with initialized SDL video subsystem; `keys` points to SDL's
        // internal array indexed by valid `SDL_Scancode` constants (< `SDL_NUM_SCANCODES`).
        let (mod_, tab, left, up, right, down) = unsafe {
            let mod_ = sdl2::SDL_GetModState();
            let keys = sdl2::SDL_GetKeyboardState(null_mut());
            (
                mod_,
                *keys.add(sdl2::SDL_SCANCODE_TAB) != 0,
                *keys.add(sdl2::SDL_SCANCODE_LEFT) != 0,
                *keys.add(sdl2::SDL_SCANCODE_UP) != 0,
                *keys.add(sdl2::SDL_SCANCODE_RIGHT) != 0,
                *keys.add(sdl2::SDL_SCANCODE_DOWN) != 0,
            )
        };

        let old_ctrl_pressed = ctrl_pressed();

        set_ctrl_pressed((mod_ & sdl2::KMOD_CTRL) != 0);
        set_shift_pressed((mod_ & sdl2::KMOD_SHIFT) != 0);

        // Speedup when pressing tab, except when using ALT+TAB
        // to switch to another application.
        self.base()
            .fast_forward_key_pressed
            .set(tab && (mod_ & sdl2::KMOD_ALT) == 0);

        // Determine which directional keys are down.
        let dirkeys =
            u8::from(left) | (u8::from(up) << 1) | (u8::from(right) << 2) | (u8::from(down) << 3);
        set_dirkeys(dirkeys);

        if old_ctrl_pressed != ctrl_pressed() {
            handle_ctrl_changed();
        }
    }

    /// `VideoDriver_SDL_Base::LoopOnce`.
    fn loop_once(&'static self, session: &Session<'_>, driver: &impl GuiTick) -> Outcome {
        if crate::openttd::exit_game() {
            return Ok(());
        }

        self.base().tick_gui(session, driver)?;

        self.base().sleep_till_next_tick();
        Ok(())
    }

    /// `VideoDriver_SDL_Base::MainLoop`.
    pub(crate) fn main_loop(
        &'static self,
        session: &Session<'_>,
        driver: &impl GuiTick,
    ) -> Outcome {
        VideoDriverBase::start_game_thread(&self.base);

        while !crate::openttd::exit_game() {
            self.loop_once(session, driver)?;
        }

        self.base().stop_game_thread();
        Ok(())
    }

    /// `VideoDriver_SDL_Base::ChangeResolution`.
    pub(crate) fn change_resolution(&self, backend: &impl SdlBackend, w: i32, h: i32) -> bool {
        self.create_main_surface(backend, w.cast_unsigned(), h.cast_unsigned(), true)
    }

    /// `VideoDriver_SDL_Base::ToggleFullscreen`.
    #[expect(
        unsafe_code,
        reason = "queries display mode and toggles SDL fullscreen"
    )]
    pub(crate) fn toggle_fullscreen(&self, fullscreen: bool) -> bool {
        // Remember current window size
        let (mut w, mut h) = (0, 0);
        let window = self.sdl_window.get();
        // SAFETY: `window` is live and `w`, `h` are writable.
        unsafe { sdl2::SDL_GetWindowSize(window, &raw mut w, &raw mut h) };

        if fullscreen {
            // Find fullscreen window size
            let mut dm = sdl2::DisplayMode::default();
            // SAFETY: `window` is live and `dm` is writable.
            let display = unsafe { sdl2::SDL_GetWindowDisplayIndex(window) };
            // SAFETY: `dm` is writable.
            if unsafe { sdl2::SDL_GetCurrentDisplayMode(display, &raw mut dm) } < 0 {
                debug!(
                    driver,
                    0,
                    "SDL_GetCurrentDisplayMode() failed: {}",
                    Bytes(&sdl2::get_error())
                );
            } else {
                // SAFETY: `window` is live.
                unsafe { sdl2::SDL_SetWindowSize(window, dm.w, dm.h) };
            }
        }

        debug!(
            driver,
            1,
            "SDL2: Setting {}",
            if fullscreen { "fullscreen" } else { "windowed" }
        );
        let flags = if fullscreen {
            sdl2::SDL_WINDOW_FULLSCREEN
        } else {
            0
        };
        // SAFETY: `window` is live.
        let ret = unsafe { sdl2::SDL_SetWindowFullscreen(window, flags) };
        if ret == 0 {
            // Switching resolution succeeded, set fullscreen value of window.
            set_fullscreen(fullscreen);
            if !fullscreen {
                // SAFETY: `window` is live.
                unsafe { sdl2::SDL_SetWindowSize(window, w, h) };
            }
        } else {
            debug!(
                driver,
                0,
                "SDL_SetWindowFullscreen() failed: {}",
                Bytes(&sdl2::get_error())
            );
        }

        invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 3, false);
        ret == 0
    }

    /// `VideoDriver_SDL_Base::AfterBlitterChange`.
    #[expect(unsafe_code, reason = "queries SDL window size")]
    pub(crate) fn after_blitter_change(&self, backend: &impl SdlBackend) -> bool {
        native_assert!(current_blitter().screen_depth() != 0);
        let (mut w, mut h) = (0, 0);
        // SAFETY: `sdl_window` is live and `w`, `h` are writable.
        unsafe { sdl2::SDL_GetWindowSize(self.sdl_window.get(), &raw mut w, &raw mut h) };
        self.create_main_surface(backend, w.cast_unsigned(), h.cast_unsigned(), false)
    }

    /// `VideoDriver_SDL_Base::LockVideoBuffer`.
    #[expect(unsafe_code, reason = "writes `_screen.dst_ptr` on the main thread")]
    pub(crate) fn lock_video_buffer(&self, backend: &impl SdlBackend) -> bool {
        if self.buffer_locked.get() {
            return false;
        }
        self.buffer_locked.set(true);

        let ptr = backend.get_video_pointer();
        write_field!(screen_address(), dst_ptr, ptr);
        native_assert!(!ptr.is_null());

        true
    }

    /// `VideoDriver_SDL_Base::UnlockVideoBuffer`.
    #[expect(unsafe_code, reason = "clears `_screen.dst_ptr` on the main thread")]
    pub(crate) fn unlock_video_buffer(&self, backend: &impl SdlBackend) {
        if !screen_dst_ptr().is_null() {
            // Hand video buffer back to the drawing backend.
            backend.release_video_pointer();
            write_field!(screen_address(), dst_ptr, null_mut());
        }

        self.buffer_locked.set(false);
    }
}

/// The operations that [`SdlVideoState`] calls on each concrete SDL2 backend (`sdl2_default_v` and
/// `sdl2_opengl_v`).
pub(crate) trait SdlBackend: VideoDriver {
    /// `(Re-)create the backing store.`
    fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool;
    /// Get a pointer to the video buffer.
    fn get_video_pointer(&self) -> *mut c_void;
    /// Hand video buffer back to the painting backend.
    fn release_video_pointer(&self);
    /// Create the main window (overridden by `sdl2_opengl_v` to add `SDL_WINDOW_OPENGL`).
    fn create_main_window(&self, w: u32, h: u32, flags: u32) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_wheel_uses_precise_or_integer_deltas() {
        let (step, dv, dh) = SdlVideoState::mouse_wheel_deltas(1, 2, Some((0.5, 1.25)), 2);
        assert_eq!(step, -1);
        assert!((dv - (-1.25 * 14.0 * 2.0)).abs() < 1e-4);
        assert!((dh - (0.5 * 14.0 * 2.0)).abs() < 1e-4);

        let (step, dv, dh) = SdlVideoState::mouse_wheel_deltas(1, -2, None, 2);
        assert_eq!(step, 1);
        assert!((dv - (2.0 * 14.0 * 2.0)).abs() < 1e-4);
        assert!((dh - (1.0 * 14.0 * 2.0)).abs() < 1e-4);
    }
}
