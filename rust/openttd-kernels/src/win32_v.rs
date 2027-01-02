/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base of the Windows video drivers (`video/win32_v.h`, `video/win32_v.cpp`).
//!
//! # Contract
//!
//! - Every Win32 window, GDI, IME, and message-pump call and every field of [`Win32VideoState`]
//!   (other than [`VideoDriverBase`]'s game-thread fields, whose concurrency contract lives in
//!   [`crate::video_driver`], and the atomic `main_wnd`/`fullscreen` fields read by any-thread
//!   fatal-error teardown in [`Win32VideoState::stop`]) is accessed on the main thread only.
//! - File-scope and function-static Win32 driver state (`LOCAL_PALETTE`, `IME_UTF8_BUF`,
//!   `BCK_RESOLUTION`, `IMM_PROPS`, `PREV_CHAR`, `WNDPROC_KEYCODE`, `WNDPROC_CONSOLE`,
//!   `WND_CLASS_REGISTERED`) lives in process-wide [`GameState`] statics (never `thread_local!`)
//!   and is accessed only on the main thread.
//! - No Rust borrow of [`Win32VideoState`], `LOCAL_PALETTE`, or `IME_UTF8_BUF` spans a Win32
//!   call (which may reenter `wnd_proc_gdi`), window-system callback, or blitter call.

use crate::debug::debug;
use crate::gfx_type::WindowKeyCodes;
use crate::math::is_inside_bs;
use crate::string_func::{
    utf16_decode_surrogate, utf16_is_lead_surrogate, utf16_is_trail_surrogate,
};
use crate::utf8;

#[cfg(windows)]
use windows_sys::Win32::Foundation::CO_E_NOTINITIALIZED;
#[cfg(windows)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_ADD, VK_BACK, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F12,
    VK_INSERT, VK_MULTIPLY, VK_NUMPAD0, VK_NUMPAD9, VK_PAUSE, VK_PRIOR, VK_RETURN, VK_SPACE,
    VK_SUBTRACT, VK_TAB,
};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WHEEL_DELTA, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP,
    WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
};

#[cfg(all(not(windows), test))]
mod test_sdk_consts {
    pub(super) const VK_BACK: u16 = 0x08;
    pub(super) const VK_TAB: u16 = 0x09;
    pub(super) const VK_RETURN: u16 = 0x0D;
    pub(super) const VK_PAUSE: u16 = 0x13;
    pub(super) const VK_ESCAPE: u16 = 0x1B;
    pub(super) const VK_SPACE: u16 = 0x20;
    pub(super) const VK_PRIOR: u16 = 0x21;
    pub(super) const VK_DOWN: u16 = 0x28;
    pub(super) const VK_INSERT: u16 = 0x2D;
    pub(super) const VK_DELETE: u16 = 0x2E;
    pub(super) const VK_NUMPAD0: u16 = 0x60;
    pub(super) const VK_NUMPAD9: u16 = 0x69;
    pub(super) const VK_MULTIPLY: u16 = 0x6A;
    pub(super) const VK_ADD: u16 = 0x6B;
    pub(super) const VK_SUBTRACT: u16 = 0x6D;
    pub(super) const VK_DECIMAL: u16 = 0x6E;
    pub(super) const VK_DIVIDE: u16 = 0x6F;
    pub(super) const VK_F1: u16 = 0x70;
    pub(super) const VK_F12: u16 = 0x7B;

    pub(super) const WHEEL_DELTA: u32 = 120;

    pub(super) const WMSZ_LEFT: u32 = 1;
    pub(super) const WMSZ_RIGHT: u32 = 2;
    pub(super) const WMSZ_TOP: u32 = 3;
    pub(super) const WMSZ_TOPLEFT: u32 = 4;
    pub(super) const WMSZ_TOPRIGHT: u32 = 5;
    pub(super) const WMSZ_BOTTOM: u32 = 6;
    pub(super) const WMSZ_BOTTOMLEFT: u32 = 7;
    pub(super) const WMSZ_BOTTOMRIGHT: u32 = 8;

    pub(super) const CO_E_NOTINITIALIZED: i32 = 0x8004_01F0_u32.cast_signed();
}
#[cfg(all(not(windows), test))]
use test_sdk_consts::{
    CO_E_NOTINITIALIZED, VK_ADD, VK_BACK, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_ESCAPE,
    VK_F1, VK_F12, VK_INSERT, VK_MULTIPLY, VK_NUMPAD0, VK_NUMPAD9, VK_PAUSE, VK_PRIOR, VK_RETURN,
    VK_SPACE, VK_SUBTRACT, VK_TAB, WHEEL_DELTA, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT,
    WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
};

/// `SCROLL_BUILTIN_MULTIPLIER`: `14.0f / WHEEL_DELTA`.
fn scroll_builtin_multiplier() -> f32 {
    const DELTA: u16 = {
        let [b0, b1, b2, b3] = WHEEL_DELTA.to_le_bytes();
        let () = [()][(b2 != 0 || b3 != 0) as usize];
        u16::from_le_bytes([b0, b1])
    };
    14.0 / f32::from(DELTA)
}

/// What `wglext.h` of the OpenGL registry declares and `win32_opengl_v` uses.
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_DEBUG_BIT_ARB: i32 = 0x0001;
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_CORE_PROFILE_BIT_ARB: i32 = 0x0001;
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_MAJOR_VERSION_ARB: i32 = 0x2091;
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_MINOR_VERSION_ARB: i32 = 0x2092;
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_FLAGS_ARB: i32 = 0x2094;
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const WGL_CONTEXT_PROFILE_MASK_ARB: i32 = 0x9126;

/// `Win32VkMapping`: one range mapping from Win32 virtual keys to `OpenTTD` [`WindowKeyCodes`].
struct Win32VkMapping {
    vk_from: u8,
    vk_count: u8,
    map_to: u8,
}

/// Single-key mapping (`AS`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "virtual-key and mapped WindowKeyCodes base values fit in u8"
)]
const fn as_key(vk: u16, map_to: WindowKeyCodes) -> Win32VkMapping {
    let code = map_to.to_underlying();
    let () = [()][(vk > u8::MAX as u16 || code > u8::MAX as u16) as usize];
    Win32VkMapping {
        vk_from: vk as u8,
        vk_count: 1,
        map_to: code as u8,
    }
}

/// Key-range mapping (`AM`) to `WindowKeyCodes`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "virtual-key and mapped WindowKeyCodes base values fit in u8"
)]
const fn am_wkc(
    vk_from: u16,
    vk_to: u16,
    map_from: WindowKeyCodes,
    map_to: WindowKeyCodes,
) -> Win32VkMapping {
    let from = map_from.to_underlying();
    let to = map_to.to_underlying();
    let () = [()][(vk_from > u8::MAX as u16
        || vk_to > u8::MAX as u16
        || (vk_to - vk_from) != (to - from)
        || from > u8::MAX as u16) as usize];
    Win32VkMapping {
        vk_from: vk_from as u8,
        vk_count: (vk_to - vk_from + 1) as u8,
        map_to: from as u8,
    }
}

/// Key-range mapping (`AM`) to ASCII bytes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "virtual-key range bounds fit in u8"
)]
const fn am_byte(vk_from: u16, vk_to: u16, map_from: u8, map_to: u8) -> Win32VkMapping {
    let () = [()][(vk_from > u8::MAX as u16
        || vk_to > u8::MAX as u16
        || (vk_to - vk_from) != (map_to - map_from) as u16) as usize];
    Win32VkMapping {
        vk_from: vk_from as u8,
        vk_count: (vk_to - vk_from + 1) as u8,
        map_to: map_from,
    }
}

/// `_vk_mapping`: mapping from Win32 virtual keys to `OpenTTD` keycodes.
const VK_MAPPING: [Win32VkMapping; 27] = [
    // Pageup stuff + up/down
    am_wkc(
        VK_PRIOR,
        VK_DOWN,
        WindowKeyCodes::WKC_PAGEUP,
        WindowKeyCodes::WKC_DOWN,
    ),
    // Map letters & digits
    am_byte(b'A' as u16, b'Z' as u16, b'A', b'Z'),
    am_byte(b'0' as u16, b'9' as u16, b'0', b'9'),
    as_key(VK_ESCAPE, WindowKeyCodes::WKC_ESC),
    as_key(VK_PAUSE, WindowKeyCodes::WKC_PAUSE),
    as_key(VK_BACK, WindowKeyCodes::WKC_BACKSPACE),
    am_wkc(
        VK_INSERT,
        VK_DELETE,
        WindowKeyCodes::WKC_INSERT,
        WindowKeyCodes::WKC_DELETE,
    ),
    as_key(VK_SPACE, WindowKeyCodes::WKC_SPACE),
    as_key(VK_RETURN, WindowKeyCodes::WKC_RETURN),
    as_key(VK_TAB, WindowKeyCodes::WKC_TAB),
    // Function keys
    am_wkc(
        VK_F1,
        VK_F12,
        WindowKeyCodes::WKC_F1,
        WindowKeyCodes::WKC_F12,
    ),
    // Numeric part
    am_byte(VK_NUMPAD0, VK_NUMPAD9, b'0', b'9'),
    as_key(VK_DIVIDE, WindowKeyCodes::WKC_NUM_DIV),
    as_key(VK_MULTIPLY, WindowKeyCodes::WKC_NUM_MUL),
    as_key(VK_SUBTRACT, WindowKeyCodes::WKC_NUM_MINUS),
    as_key(VK_ADD, WindowKeyCodes::WKC_NUM_PLUS),
    as_key(VK_DECIMAL, WindowKeyCodes::WKC_NUM_DECIMAL),
    // Other non-letter keys
    as_key(0xBF, WindowKeyCodes::WKC_SLASH),
    as_key(0xBA, WindowKeyCodes::WKC_SEMICOLON),
    as_key(0xBB, WindowKeyCodes::WKC_EQUALS),
    as_key(0xDB, WindowKeyCodes::WKC_L_BRACKET),
    as_key(0xDC, WindowKeyCodes::WKC_BACKSLASH),
    as_key(0xDD, WindowKeyCodes::WKC_R_BRACKET),
    as_key(0xDE, WindowKeyCodes::WKC_SINGLEQUOTE),
    as_key(0xBC, WindowKeyCodes::WKC_COMMA),
    as_key(0xBD, WindowKeyCodes::WKC_MINUS),
    as_key(0xBE, WindowKeyCodes::WKC_PERIOD),
];

/// Pure core of `MapWindowsKey`: map a Win32 virtual-key code with modifier flags.
pub(crate) fn map_windows_key_with_mods(sym: u32, shift: bool, ctrl: bool, alt: bool) -> u32 {
    let mut key = 0;

    for map in &VK_MAPPING {
        if is_inside_bs(
            sym as usize,
            usize::from(map.vk_from),
            usize::from(map.vk_count),
        ) {
            key = sym
                .wrapping_sub(u32::from(map.vk_from))
                .wrapping_add(u32::from(map.map_to));
            break;
        }
    }

    if shift {
        key |= u32::from(WindowKeyCodes::WKC_SHIFT.to_underlying());
    }
    if ctrl {
        key |= u32::from(WindowKeyCodes::WKC_CTRL.to_underlying());
    }
    if alt {
        key |= u32::from(WindowKeyCodes::WKC_ALT.to_underlying());
    }
    key
}

/// Pure UTF-16 surrogate state machine of `HandleCharMsg`.
/// Returns `None` when `charcode` is a lead surrogate stored in `prev_char`, or `Some(decoded)`
/// when a complete Unicode scalar should be forwarded to `handle_keypress`.
pub(crate) fn resolve_utf16_char(prev_char: &mut u32, mut charcode: u32) -> Option<u32> {
    // Did we get a lead surrogate? If yes, store and exit.
    if utf16_is_lead_surrogate(charcode) {
        if *prev_char != 0 {
            debug!(
                driver,
                1, "Got two UTF-16 lead surrogates, dropping the first one"
            );
        }
        *prev_char = charcode;
        return None;
    }

    // Stored lead surrogate and incoming trail surrogate? Combine and forward to input handling.
    if *prev_char != 0 {
        if utf16_is_trail_surrogate(charcode) {
            charcode = utf16_decode_surrogate(*prev_char, charcode);
        } else {
            debug!(
                driver,
                1,
                "Got an UTF-16 lead surrogate without a trail surrogate, dropping the lead surrogate"
            );
        }
    }
    *prev_char = 0;

    Some(charcode)
}

/// Pure core of `HandleIMEComposition`'s `GCS_CURSORPOS` caret conversion: convert caret position
/// from UTF-16 code units in `utf16` to a byte offset in `utf8`.
pub(crate) fn ime_caret_utf8_offset(utf16: &[u16], utf8_buf: &[u8], mut caret_bytes: i32) -> usize {
    let mut caret = 0;
    let end = utf8_buf.len();
    let mut idx = 0;
    while idx < utf16.len() && utf16[idx] != 0 && caret < end && caret_bytes > 0 {
        // Skip DBCS lead bytes or leading surrogates.
        if utf16_is_lead_surrogate(u32::from(utf16[idx])) {
            idx += 1;
            caret_bytes -= 1;
        }
        caret = utf8::next(utf8_buf, caret);
        idx += 1;
        caret_bytes -= 1;
    }
    caret
}

/// Pure luminance check of `IsDarkModeEnabled`: if the foreground colour is a light colour, the
/// system is running in dark mode.
pub(crate) const fn is_foreground_light(r: u8, g: u8, b: u8) -> bool {
    (5 * g as u32 + 2 * r as u32 + b as u32) > (8 * 128)
}

/// Pure core of `WM_SIZING` edge clamping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SizingRect {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

/// Compute clamped client dimensions `(w, h)` (at least `64x64`) from outer window size and frame
/// insets (`WM_SIZING`).
pub(crate) fn clamped_client_size(rect: SizingRect, frame_w: i32, frame_h: i32) -> (i32, i32) {
    let w = rect
        .right
        .wrapping_sub(rect.left)
        .wrapping_sub(frame_w)
        .max(64);
    let h = rect
        .bottom
        .wrapping_sub(rect.top)
        .wrapping_sub(frame_h)
        .max(64);
    (w, h)
}

/// Apply the `WM_SIZING` edge-adjustment switch to `rect` for outer dimensions `(w, h)`.
pub(crate) fn apply_sizing_edge(edge: u32, rect: &mut SizingRect, w: i32, h: i32) {
    match edge {
        WMSZ_BOTTOM => {
            rect.bottom = rect.top.wrapping_add(h);
        }
        WMSZ_BOTTOMLEFT => {
            rect.bottom = rect.top.wrapping_add(h);
            rect.left = rect.right.wrapping_sub(w);
        }
        WMSZ_BOTTOMRIGHT => {
            rect.bottom = rect.top.wrapping_add(h);
            rect.right = rect.left.wrapping_add(w);
        }
        WMSZ_LEFT => {
            rect.left = rect.right.wrapping_sub(w);
        }
        WMSZ_RIGHT => {
            rect.right = rect.left.wrapping_add(w);
        }
        WMSZ_TOP => {
            rect.top = rect.bottom.wrapping_sub(h);
        }
        WMSZ_TOPLEFT => {
            rect.top = rect.bottom.wrapping_sub(h);
            rect.left = rect.right.wrapping_sub(w);
        }
        WMSZ_TOPRIGHT => {
            rect.top = rect.bottom.wrapping_sub(h);
            rect.right = rect.left.wrapping_add(w);
        }
        _ => {}
    }
}

/// Pure core of `WM_MOUSEWHEEL`: returns `(wheel_step, dv_wheel)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<float>(delta)` of an `int` wheel delta (`win32_v.cpp`)"
)]
pub(crate) fn vertical_wheel_delta(delta: i32, scrollwheel_multiplier: u8) -> (i32, f32) {
    let step = match delta.cmp(&0) {
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Greater => -1,
        std::cmp::Ordering::Equal => 0,
    };
    let dv = -(f64::from(delta) as f32)
        * scroll_builtin_multiplier()
        * f32::from(scrollwheel_multiplier);
    (step, dv)
}

/// Pure core of `WM_MOUSEHWHEEL`: returns `dh_wheel`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<float>(delta)` of an `int` wheel delta (`win32_v.cpp`)"
)]
pub(crate) fn horizontal_wheel_delta(delta: i32, scrollwheel_multiplier: u8) -> f32 {
    (f64::from(delta) as f32) * scroll_builtin_multiplier() * f32::from(scrollwheel_multiplier)
}

/// Build the `wglCreateContextAttribsARB` attribute array for `(major, minor)`.
/// Terminates the list before `WGL_CONTEXT_PROFILE_MASK_ARB` if `WGL_ARB_create_context_profile`
/// isn't supported.
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) const fn build_wgl_context_attribs(
    major: i32,
    minor: i32,
    debug_driver_level: i32,
    has_profile: bool,
) -> [i32; 9] {
    [
        WGL_CONTEXT_MAJOR_VERSION_ARB,
        major,
        WGL_CONTEXT_MINOR_VERSION_ARB,
        minor,
        WGL_CONTEXT_FLAGS_ARB,
        if debug_driver_level >= 8 {
            WGL_CONTEXT_DEBUG_BIT_ARB
        } else {
            0
        },
        // Terminate list if WGL_ARB_create_context_profile isn't supported.
        if has_profile {
            WGL_CONTEXT_PROFILE_MASK_ARB
        } else {
            0
        },
        WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
        0,
    ]
}

/// Retry a `WinRT` activation call once after invoking `CoIncrementMTAUsage` (when available)
/// when the first attempt fails with `CO_E_NOTINITIALIZED`, matching C++/WinRT's
/// `get_activation_factory` path (which retries once regardless of the `CoIncrementMTAUsage`
/// return code whenever the entry point exists).
fn activate_with_mta_retry<T>(
    mut activate: impl FnMut() -> Result<T, i32>,
    ensure_mta: Option<impl FnOnce()>,
) -> Result<T, i32> {
    match activate() {
        Err(CO_E_NOTINITIALIZED) => {
            if let Some(increment_mta) = ensure_mta {
                increment_mta();
                activate()
            } else {
                Err(CO_E_NOTINITIALIZED)
            }
        }
        result => result,
    }
}

/// Try creating an OpenGL 4.5 context via `try_create`, falling back to 3.2 on failure.
#[cfg(any(
    test,
    all(windows, not(openttd_dedicated), any(feature = "opengl", test))
))]
pub(crate) fn try_create_wgl_context<T>(
    debug_level: i32,
    has_profile: bool,
    mut try_create: impl FnMut(&[i32; 9]) -> Option<T>,
) -> Option<T> {
    // Try for OpenGL 4.5 first.
    let mut attribs = build_wgl_context_attribs(4, 5, debug_level, has_profile);
    if let Some(rc) = try_create(&attribs) {
        return Some(rc);
    }

    // Try again for a 3.2 context.
    attribs[1] = 3;
    attribs[3] = 2;
    try_create(&attribs)
}

#[cfg(windows)]
mod platform {
    use super::{
        SizingRect, activate_with_mta_retry, apply_sizing_edge, clamped_client_size,
        horizontal_wheel_delta, ime_caret_utf8_offset, is_foreground_light,
        map_windows_key_with_mods, resolve_utf16_char, vertical_wheel_delta,
    };
    use crate::bitmath_func::{gb, has_bit};
    use crate::blitter::current_blitter;
    use crate::debug::debug;
    use crate::driver::{
        DEFAULT_RESOLUTIONS, cur_resolution, cur_resolution_height, cur_resolution_width,
        set_cur_resolution, set_resolutions, toggle_full_screen,
    };
    use crate::error_func::user_error;
    use crate::game_state::GameState;
    use crate::geometry_func::bounding_rect;
    use crate::geometry_type::{Dimension, Rect};
    use crate::gfx_func::cursor::{cursor, undraw_mouse_cursor, update_cursor_position};
    use crate::gfx_func::screen::{
        adjust_gui_zoom, ctrl_pressed, fullscreen, game_size_changed, left_button_down,
        right_button_down, screen_address, screen_dst_ptr, screen_size, set_ctrl_pressed,
        set_dirkeys, set_fullscreen, set_left_button_clicked, set_left_button_down,
        set_right_button_clicked, set_right_button_down, set_shift_pressed, support8bpp,
    };
    use crate::gfx_type::{Colour, Palette, Support8bpp, WindowKeyCodes};
    use crate::library_loader::{get_symbol, open_library};
    use crate::openttd::shutdown::handle_exit_game_request;
    use crate::palette::copy_palette;
    use crate::raw_field::write_field;
    use crate::services_assert::native_assert;
    use crate::session::{Outcome, Session};
    use crate::settings_type::settings_client;
    use crate::stdio::ottd2fs_terminated;
    use crate::video_driver::{
        GuiTick, VideoDriver, VideoDriverBase, get_caption, set_window_maximize,
        update_auto_resolution, window_maximize,
    };
    use crate::win32::{convert_from_fs, from_wide, my_show_cursor};
    use crate::window::input::{handle_ctrl_changed, handle_keypress, handle_text_input};
    use crate::window::mouse::handle_mouse_events;
    use crate::window::opening::re_init_all_windows;
    use crate::window::{edit_box_in_global_focus, focused_window};
    use crate::window_func::invalidate_window_classes_data;
    use crate::window_type::WindowClass;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::mem::zeroed;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, S_OK, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CDS_FULLSCREEN, CDS_TEST, ChangeDisplaySettingsW, ClientToScreen, DEVMODEW,
        DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
        EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, GetUpdateRect, HDC, HMONITOR,
        MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromWindow, SetRect,
        SetRectEmpty, ValidateRect,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::SystemInformation::{
        OSVERSIONINFOEXW, VER_MAJORVERSION, VER_MINORVERSION, VER_SERVICEPACKMAJOR,
        VerSetConditionMask, VerifyVersionInfoW,
    };
    use windows_sys::Win32::UI::Input::Ime::{
        CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, CPS_CANCEL, GCS_COMPATTR,
        GCS_COMPCLAUSE, GCS_COMPSTR, GCS_CURSORPOS, GCS_DELTASTART, GCS_RESULTCLAUSE,
        GCS_RESULTREADCLAUSE, GCS_RESULTREADSTR, GCS_RESULTSTR, IME_PROP_AT_CARET,
        IME_PROP_SPECIAL_UI, IMN_OPENCANDIDATE, ISC_SHOWUICOMPOSITIONWINDOW,
        ImmGetCompositionStringW, ImmGetContext, ImmGetProperty, ImmNotifyIME, ImmReleaseContext,
        ImmSetCandidateWindow, ImmSetCompositionWindow, NI_COMPOSITIONSTR,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyW, ReleaseCapture,
        SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_DOWN, VK_F10,
        VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRect, CREATESTRUCTW, CS_OWNDC, CreateWindowExW, DefWindowProcW, DestroyWindow,
        DispatchMessageW, GWL_STYLE, GWLP_USERDATA, GetDesktopWindow, GetSystemMetrics,
        GetWindowLongPtrW, GetWindowLongW, GetWindowRect, IDC_ARROW, LoadCursorW, LoadIconW, MSG,
        PM_NOYIELD, PM_QS_INPUT, PM_REMOVE, PeekMessageW, RegisterClassW, SIZE_MAXIMIZED,
        SIZE_MINIMIZED, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED,
        SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetCursorPos,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE,
        WM_CHAR, WM_CLOSE, WM_CREATE, WM_DEADCHAR, WM_DESTROY, WM_DPICHANGED, WM_IME_COMPOSITION,
        WM_IME_ENDCOMPOSITION, WM_IME_NOTIFY, WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION,
        WM_INPUTLANGCHANGE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL,
        WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PALETTECHANGED, WM_QUERYNEWPALETTE,
        WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SIZING,
        WM_SYSKEYDOWN, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_POPUP,
    };
    use windows_sys::core::{BOOL, GUID, HRESULT};
    use windows_sys::w;

    /// `WM_MOUSELEAVE` (`winuser.h`).
    const WM_MOUSELEAVE: u32 = 0x02A3;
    /// `IGP_PROPERTY` (`imm.h`).
    const IGP_PROPERTY: u32 = 4;
    /// `VER_GREATER_EQUAL` (`winnt.h`).
    const VER_GREATER_EQUAL: u8 = 3;
    /// `DWMWA_USE_IMMERSIVE_DARK_MODE` (`dwmapi.h`).
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    /// `DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1` (`dwmapi.h`).
    const DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1: u32 = 19;
    /// `Windows::UI::ViewManagement::UIColorType::Foreground`.
    const UI_COLOR_TYPE_FOREGROUND: i32 = 1;

    /// Empty `Palette` for static initialization.
    const EMPTY_PALETTE: Palette = Palette {
        palette: [Colour::new(0, 0, 0, 0); 256],
        first_dirty: 0,
        count_dirty: 0,
    };

    /// `_bck_resolution`: saved non-fullscreen/non-maximized resolution.
    static BCK_RESOLUTION: GameState<Cell<Dimension>> = GameState::new(Cell::new(Dimension {
        width: 0,
        height: 0,
    }));
    /// `_imm_props`: current keyboard layout IME property flags.
    static IMM_PROPS: GameState<Cell<u32>> = GameState::new(Cell::new(0));
    /// `_local_palette`: current palette to use for drawing, shared by GDI and OpenGL backends.
    static LOCAL_PALETTE: GameState<RefCell<Palette>> = GameState::new(RefCell::new(EMPTY_PALETTE));
    /// `static char utf8_buf[1024]` of `HandleIMEComposition`.
    static IME_UTF8_BUF: GameState<[u8; 1024]> = GameState::new([0; 1024]);
    /// `static char32_t prev_char` of `HandleCharMsg`.
    static PREV_CHAR: GameState<Cell<u32>> = GameState::new(Cell::new(0));
    /// `static uint32_t keycode` of `WndProcGdi`.
    static WNDPROC_KEYCODE: GameState<Cell<u32>> = GameState::new(Cell::new(0));
    /// `static bool console` of `WndProcGdi`.
    static WNDPROC_CONSOLE: GameState<Cell<bool>> = GameState::new(Cell::new(false));
    /// `static bool registered` of `RegisterWndClass`.
    static WND_CLASS_REGISTERED: GameState<Cell<bool>> = GameState::new(Cell::new(false));

    /// Access `_local_palette` mutably for a short leaf closure that invokes no callbacks.
    #[expect(
        unsafe_code,
        reason = "borrows the process-wide main-thread palette static"
    )]
    pub(crate) fn with_local_palette<R>(f: impl FnOnce(&mut Palette) -> R) -> R {
        // SAFETY: The module's contract: accessed only on the main thread; `f` does not reenter.
        f(&mut unsafe { &*LOCAL_PALETTE.get() }.borrow_mut())
    }

    /// Access `_local_palette` immutably for a short leaf closure that invokes no callbacks.
    #[expect(
        unsafe_code,
        reason = "borrows the process-wide main-thread palette static"
    )]
    pub(crate) fn with_local_palette_ref<R>(f: impl FnOnce(&Palette) -> R) -> R {
        // SAFETY: The module's contract: accessed only on the main thread; `f` does not reenter.
        f(&unsafe { &*LOCAL_PALETTE.get() }.borrow())
    }

    /// Read `_bck_resolution`.
    #[expect(unsafe_code, reason = "copies the main-thread backup resolution")]
    fn bck_resolution() -> Dimension {
        // SAFETY: The module's contract: accessed on the main thread only.
        unsafe { &*BCK_RESOLUTION.get() }.get()
    }

    /// Write `_bck_resolution`.
    #[expect(unsafe_code, reason = "stores the main-thread backup resolution")]
    fn set_bck_resolution(dim: Dimension) {
        // SAFETY: The module's contract: accessed on the main thread only.
        unsafe { &*BCK_RESOLUTION.get() }.set(dim);
    }

    /// Read `_imm_props`.
    #[expect(unsafe_code, reason = "reads the main-thread IME property flags")]
    fn imm_props() -> u32 {
        // SAFETY: The module's contract: accessed on the main thread only.
        unsafe { &*IMM_PROPS.get() }.get()
    }

    /// Write `_imm_props`.
    #[expect(unsafe_code, reason = "stores the main-thread IME property flags")]
    fn set_imm_props(props: u32) {
        // SAFETY: The module's contract: accessed on the main thread only.
        unsafe { &*IMM_PROPS.get() }.set(props);
    }

    /// `LOWORD(l)` as `u16`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Win32 LOWORD extracts the low 16 bits of LPARAM/WPARAM"
    )]
    const fn loword(v: usize) -> u16 {
        (v & 0xFFFF) as u16
    }

    /// `HIWORD(l)` as `u16`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Win32 HIWORD extracts bits 16..32 of LPARAM/WPARAM"
    )]
    const fn hiword(v: usize) -> u16 {
        ((v >> 16) & 0xFFFF) as u16
    }

    /// `MapWindowsKey`: map a Win32 virtual-key code plus current modifier state.
    #[expect(unsafe_code, reason = "reads Win32 async modifier key states")]
    fn map_windows_key(sym: u32) -> u32 {
        // SAFETY: `GetAsyncKeyState` takes a virtual-key code with no preconditions.
        let (shift, ctrl, alt) = unsafe {
            (
                GetAsyncKeyState(i32::from(VK_SHIFT)) < 0,
                GetAsyncKeyState(i32::from(VK_CONTROL)) < 0,
                GetAsyncKeyState(i32::from(VK_MENU)) < 0,
            )
        };
        map_windows_key_with_mods(sym, shift, ctrl, alt)
    }

    /// `HandleCharMsg`: forward key presses to the window system.
    #[expect(unsafe_code, reason = "updates the main-thread surrogate state static")]
    fn handle_char_msg(keycode: u32, charcode: u32) -> LRESULT {
        // SAFETY: The module's contract: accessed only on the main thread; copied out before
        // invoking `handle_keypress`.
        let prev_cell = unsafe { &*PREV_CHAR.get() };
        let mut prev = prev_cell.get();
        let resolved = resolve_utf16_char(&mut prev, charcode);
        prev_cell.set(prev);

        if let Some(decoded) = resolved {
            handle_keypress(keycode, decoded);
        }

        0
    }

    /// `DrawIMECompositionString`: should we draw the composition string ourself, i.e is this a
    /// normal IME?
    fn draw_ime_composition_string() -> bool {
        let props = imm_props();
        (props & IME_PROP_AT_CARET) != 0 && (props & IME_PROP_SPECIAL_UI) == 0
    }

    /// `SetCompositionPos`: set position of the composition window to the caret position.
    #[expect(unsafe_code, reason = "calls Win32 IMM composition window APIs")]
    fn set_composition_pos(hwnd: HWND) {
        // SAFETY: `hwnd` is a valid Win32 window handle on the main thread.
        let h_imc = unsafe { ImmGetContext(hwnd) };
        if !h_imc.is_null() {
            let mut cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT { x: 0, y: 0 },
                rcArea: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
            };

            if edit_box_in_global_focus()
                && let Some(focused) = focused_window()
            {
                // Get caret position.
                let pt = focused.get_caret_position();
                cf.ptCurrentPos.x = focused.left().wrapping_add(pt.x);
                cf.ptCurrentPos.y = focused.top().wrapping_add(pt.y);
            }
            // SAFETY: `h_imc` is non-null and `cf` is a live initialized `COMPOSITIONFORM`.
            unsafe { ImmSetCompositionWindow(h_imc, &raw const cf) };
        }
        // SAFETY: Matches original unconditional `ImmReleaseContext(hwnd, hIMC)`.
        unsafe { ImmReleaseContext(hwnd, h_imc) };
    }

    /// `SetCandidatePos`: set the position of the candidate window.
    #[expect(unsafe_code, reason = "calls Win32 IMM candidate window APIs")]
    fn set_candidate_pos(hwnd: HWND) {
        // SAFETY: `hwnd` is a valid Win32 window handle on the main thread.
        let h_imc = unsafe { ImmGetContext(hwnd) };
        if !h_imc.is_null() {
            let mut cf = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: POINT { x: 0, y: 0 },
                rcArea: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
            };

            if edit_box_in_global_focus()
                && let Some(focused) = focused_window()
            {
                let pt = focused.get_caret_position();
                cf.ptCurrentPos.x = focused.left().wrapping_add(pt.x);
                cf.ptCurrentPos.y = focused.top().wrapping_add(pt.y);
                if focused.window_class() == WindowClass::WC_CONSOLE {
                    cf.rcArea.left = focused.left();
                    cf.rcArea.top = focused.top();
                    cf.rcArea.right = focused.left().wrapping_add(focused.width());
                    cf.rcArea.bottom = focused.top().wrapping_add(focused.height());
                } else if let Some(nested) = focused.nested_focus() {
                    cf.rcArea.left = focused.left().wrapping_add(nested.pos_x());
                    cf.rcArea.top = focused.top().wrapping_add(nested.pos_y());
                    cf.rcArea.right = cf
                        .rcArea
                        .left
                        .wrapping_add(nested.current_x().cast_signed());
                    cf.rcArea.bottom = cf.rcArea.top.wrapping_add(nested.current_y().cast_signed());
                }
            } else {
                // SAFETY: `cf.rcArea` is a live writable `RECT`.
                unsafe { SetRectEmpty(&raw mut cf.rcArea) };
            }
            // SAFETY: `h_imc` is non-null and `cf` is a live initialized `CANDIDATEFORM`.
            unsafe { ImmSetCandidateWindow(h_imc, &raw const cf) };
        }
        // SAFETY: Matches original unconditional `ImmReleaseContext(hwnd, hIMC)`.
        unsafe { ImmReleaseContext(hwnd, h_imc) };
    }

    /// `HandleIMEComposition`: handle `WM_IME_COMPOSITION` messages.
    #[expect(
        unsafe_code,
        reason = "reads IME composition strings via Win32 IMM APIs and updates static IME buffer"
    )]
    fn handle_ime_composition(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let mut flags = lparam.cast_unsigned();
        // SAFETY: `hwnd` is a live Win32 window handle on the main thread.
        let h_imc = unsafe { ImmGetContext(hwnd) };

        if !h_imc.is_null() {
            if (flags & GCS_RESULTSTR as usize) != 0 {
                // Read result string from the IME.
                // Length is always in bytes, even in UNICODE build.
                // SAFETY: Passing null buffer queries the byte length.
                let len = unsafe { ImmGetCompositionStringW(h_imc, GCS_RESULTSTR, null_mut(), 0) };
                if len > 0 {
                    let units = (len.cast_unsigned() as usize) / size_of::<u16>();
                    let mut str_buf = vec![0u16; units + 1];
                    // SAFETY: `str_buf` has at least `len` writable bytes.
                    let len = unsafe {
                        ImmGetCompositionStringW(
                            h_imc,
                            GCS_RESULTSTR,
                            str_buf.as_mut_ptr().cast(),
                            len.cast_unsigned(),
                        )
                    };
                    // Transmit text to windowing system.
                    if len > 0 {
                        let actual = ((len.cast_unsigned() as usize) / size_of::<u16>()).min(units);
                        handle_text_input(b"", true, None); // Clear marked string.
                        let text = from_wide(&str_buf[..actual]);
                        handle_text_input(&text, false, None);
                    }
                }
                set_composition_pos(hwnd);

                // Don't pass the result string on to the default window proc.
                flags &=
                    !((GCS_RESULTSTR | GCS_RESULTCLAUSE | GCS_RESULTREADCLAUSE | GCS_RESULTREADSTR)
                        as usize);
            }

            if (flags & GCS_COMPSTR as usize) != 0 && draw_ime_composition_string() {
                // Read composition string from the IME.
                // Length is always in bytes, even in UNICODE build.
                // SAFETY: Passing null buffer queries the byte length.
                let len = unsafe { ImmGetCompositionStringW(h_imc, GCS_COMPSTR, null_mut(), 0) };
                let mut sent = false;
                if len > 0 {
                    let units = (len.cast_unsigned() as usize) / size_of::<u16>();
                    let mut str_buf = vec![0u16; units + 1];
                    // SAFETY: `str_buf` has at least `len` writable bytes.
                    let len = unsafe {
                        ImmGetCompositionStringW(
                            h_imc,
                            GCS_COMPSTR,
                            str_buf.as_mut_ptr().cast(),
                            len.cast_unsigned(),
                        )
                    };
                    if len > 0 {
                        let actual = ((len.cast_unsigned() as usize) / size_of::<u16>()).min(units);
                        str_buf[actual] = 0;

                        // Convert caret position from bytes in the input string to a position in
                        // the UTF-8 encoded string.
                        // SAFETY: Queries cursor position in UTF-16 code units.
                        let caret_bytes = unsafe {
                            ImmGetCompositionStringW(h_imc, GCS_CURSORPOS, null_mut(), 0)
                        };

                        // Write into process-wide `IME_UTF8_BUF`, then copy into a local buffer
                        // so no borrow of `IME_UTF8_BUF` spans `handle_text_input`.
                        let mut local_utf8 = [0u8; 1024];
                        let (utf8_len, caret_offset) = {
                            // SAFETY: The module's contract: main thread only, borrow ends here.
                            let dst = unsafe { &mut *IME_UTF8_BUF.get() };
                            let utf8 = convert_from_fs(&str_buf[..actual], dst);
                            let caret =
                                ime_caret_utf8_offset(&str_buf[..actual], utf8, caret_bytes);
                            let utf8_len = utf8.len();
                            local_utf8[..utf8_len].copy_from_slice(utf8);
                            (utf8_len, caret)
                        };

                        handle_text_input(&local_utf8[..utf8_len], true, Some(caret_offset));
                        sent = true;
                    }
                }
                if !sent {
                    handle_text_input(b"", true, None);
                }

                flags &= !((GCS_COMPSTR
                    | GCS_COMPATTR
                    | GCS_COMPCLAUSE
                    | GCS_CURSORPOS
                    | GCS_DELTASTART) as usize);
            }
        }
        // SAFETY: Matches original unconditional `ImmReleaseContext(hwnd, hIMC)`.
        unsafe { ImmReleaseContext(hwnd, h_imc) };

        let remaining = flags.cast_signed();
        if remaining != 0 {
            // SAFETY: Forwards remaining IME flags to Win32 default window procedure.
            unsafe { DefWindowProcW(hwnd, WM_IME_COMPOSITION, wparam, remaining) }
        } else {
            0
        }
    }

    /// `CancelIMEComposition`: clear the current composition string.
    #[expect(unsafe_code, reason = "cancels Win32 IME composition")]
    fn cancel_ime_composition(hwnd: HWND) {
        // SAFETY: `hwnd` is the driver's window handle on the main thread.
        let h_imc = unsafe { ImmGetContext(hwnd) };
        if !h_imc.is_null() {
            // SAFETY: `h_imc` is non-null.
            unsafe { ImmNotifyIME(h_imc, NI_COMPOSITIONSTR, CPS_CANCEL, 0) };
        }
        // SAFETY: Matches original unconditional `ImmReleaseContext(hwnd, hIMC)`.
        unsafe { ImmReleaseContext(hwnd, h_imc) };
        // Clear any marked string from the current edit box.
        handle_text_input(b"", true, None);
    }

    /// `IsWindows10OrGreater` (`<versionhelpers.h>`).
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "calls VerifyVersionInfoW; sizeof(OSVERSIONINFOEXW) fits in u32"
    )]
    fn is_windows_10_or_greater() -> bool {
        // SAFETY: `OSVERSIONINFOEXW` is a POD C struct; zero-initialization is valid.
        let mut osvi: OSVERSIONINFOEXW = unsafe { zeroed() };
        osvi.dwOSVersionInfoSize = size_of::<OSVERSIONINFOEXW>() as u32;
        osvi.dwMajorVersion = 10;
        osvi.dwMinorVersion = 0;
        osvi.wServicePackMajor = 0;

        // SAFETY: `VerSetConditionMask` and `VerifyVersionInfoW` operate on local `osvi`.
        unsafe {
            let mut mask = VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL);
            mask = VerSetConditionMask(mask, VER_MINORVERSION, VER_GREATER_EQUAL);
            mask = VerSetConditionMask(mask, VER_SERVICEPACKMAJOR, VER_GREATER_EQUAL);
            VerifyVersionInfoW(
                &raw mut osvi,
                VER_MAJORVERSION | VER_MINORVERSION | VER_SERVICEPACKMAJOR,
                mask,
            ) != 0
        }
    }

    /// `HSTRING_HEADER` (`hstring.h`): 24 bytes on 64-bit Windows, 20 bytes on 32-bit Windows,
    /// pointer-aligned.
    #[repr(C)]
    struct HStringHeader {
        #[cfg(target_pointer_width = "64")]
        reserved: [usize; 3],
        #[cfg(target_pointer_width = "32")]
        reserved: [usize; 5],
    }

    /// `Windows::UI::Color` (`windows.ui.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinRtColor {
        a: u8,
        r: u8,
        g: u8,
        b: u8,
    }

    /// `WindowsCreateStringReference` signature from `combase.dll`.
    type WindowsCreateStringReferenceFn = unsafe extern "system" fn(
        source_string: *const u16,
        length: u32,
        hstring_header: *mut HStringHeader,
        string: *mut *mut c_void,
    ) -> HRESULT;

    /// `RoGetActivationFactory` signature from `combase.dll`.
    type RoGetActivationFactoryFn = unsafe extern "system" fn(
        activatable_class_id: *mut c_void,
        iid: *const GUID,
        factory: *mut *mut c_void,
    ) -> HRESULT;

    /// `CoIncrementMTAUsage` signature from `combase.dll` / `ole32.dll`.
    type CoIncrementMtaUsageFn = unsafe extern "system" fn(cookie: *mut *mut c_void) -> HRESULT;

    /// Cached `WinRT` entry points loaded dynamically from `combase.dll` so older Windows versions
    /// never fail at load time.
    struct CombaseProcs {
        create_string_reference: WindowsCreateStringReferenceFn,
        get_activation_factory: RoGetActivationFactoryFn,
        increment_mta_usage: Option<CoIncrementMtaUsageFn>,
    }

    /// Process-wide cache of `combase.dll` `WinRT` entry points.
    static COMBASE: OnceLock<Option<CombaseProcs>> = OnceLock::new();

    /// Load `combase.dll` entry points once per process.
    #[expect(
        unsafe_code,
        reason = "transmutes dynamically loaded combase.dll symbols to their documented WinRT signatures"
    )]
    fn combase_procs() -> Option<&'static CombaseProcs> {
        COMBASE
            .get_or_init(|| {
                let dll = open_library(b"combase.dll").ok()?;
                let create_sym = get_symbol(dll, b"WindowsCreateStringReference").ok()?;
                let factory_sym = get_symbol(dll, b"RoGetActivationFactory").ok()?;
                let mta_sym = get_symbol(dll, b"CoIncrementMTAUsage").ok().or_else(|| {
                    let ole = open_library(b"ole32.dll").ok()?;
                    get_symbol(ole, b"CoIncrementMTAUsage").ok()
                });
                // SAFETY: `combase.dll`/`ole32.dll` export these symbols with the WinRT `system` ABI.
                unsafe {
                    Some(CombaseProcs {
                        create_string_reference: std::mem::transmute::<
                            *mut c_void,
                            WindowsCreateStringReferenceFn,
                        >(create_sym.as_ptr()),
                        get_activation_factory: std::mem::transmute::<
                            *mut c_void,
                            RoGetActivationFactoryFn,
                        >(factory_sym.as_ptr()),
                        increment_mta_usage: mta_sym.map(|sym| {
                            std::mem::transmute::<*mut c_void, CoIncrementMtaUsageFn>(sym.as_ptr())
                        }),
                    })
                }
            })
            .as_ref()
    }

    /// Owned COM interface pointer that invokes `IUnknown::Release` (vtable slot 2) on drop.
    struct ComPtr(*mut c_void);

    impl ComPtr {
        /// Read raw interface pointer.
        fn as_ptr(&self) -> *mut c_void {
            self.0
        }
    }

    impl Drop for ComPtr {
        #[expect(unsafe_code, reason = "calls IUnknown::Release on COM vtable slot 2")]
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is a live COM interface pointer returned by WinRT/COM.
                unsafe {
                    let vtable = *self.0.cast::<*const *const c_void>();
                    let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*vtable.add(2));
                    release(self.0);
                }
            }
        }
    }

    /// `IID_IActivationFactory`: `{00000035-0000-0000-C000-000000000046}`.
    static IID_IACTIVATION_FACTORY: GUID =
        GUID::from_u128(0x0000_0035_0000_0000_c000_0000_0000_0046);
    /// `IID_IUISettings3`: `{03021BE4-5254-4781-8194-5168F7D06D7B}`.
    static IID_IUI_SETTINGS3: GUID = GUID::from_u128(0x0302_1be4_5254_4781_8194_5168_f7d0_6d7b);
    /// Runtime class name `Windows.UI.ViewManagement.UISettings` (36 UTF-16 code units).
    const UI_SETTINGS_CLASS_LEN: u32 = 36;

    /// `IsDarkModeEnabled`: check whether the Windows 10+ theme foreground colour is light.
    #[expect(
        unsafe_code,
        reason = "activates Windows.UI.ViewManagement.UISettings via documented WinRT COM vtables"
    )]
    fn is_dark_mode_enabled() -> bool {
        if !is_windows_10_or_greater() {
            return false;
        }
        let Some(procs) = combase_procs() else {
            return false;
        };

        // The official documented way to find out if the system is running in dark mode is to
        // check the brightness of the current theme's colour.
        // See: https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-windows-themes#know-when-dark-mode-is-enabled
        //
        // There are other variants floating around on the Internet, but they all rely on internal,
        // undocumented Windows functions that may or may not work in the future.
        // SAFETY: `HStringHeader` is a POD WinRT header struct; zero-initialization is valid.
        let mut header: HStringHeader = unsafe { zeroed() };
        let mut class_id: *mut c_void = null_mut();
        // SAFETY: `w!(...)` is NUL-terminated with 36 UTF-16 code units; `header` outlives
        // `class_id`.
        let hr = unsafe {
            (procs.create_string_reference)(
                w!("Windows.UI.ViewManagement.UISettings"),
                UI_SETTINGS_CLASS_LEN,
                &raw mut header,
                &raw mut class_id,
            )
        };
        if hr < 0 {
            return false;
        }

        let Ok(factory) = activate_with_mta_retry(
            || {
                let mut raw_factory: *mut c_void = null_mut();
                // SAFETY: `class_id` is a valid fast-pass HSTRING and `IID_IACTIVATION_FACTORY` is static.
                let hr = unsafe {
                    (procs.get_activation_factory)(
                        class_id,
                        &raw const IID_IACTIVATION_FACTORY,
                        &raw mut raw_factory,
                    )
                };
                if hr < 0 || raw_factory.is_null() {
                    Err(hr)
                } else {
                    Ok(ComPtr(raw_factory))
                }
            },
            procs.increment_mta_usage.map(|increment_mta| {
                move || {
                    let mut cookie: *mut c_void = null_mut();
                    // SAFETY: `cookie` is writable; MTA usage stays active for the process as in
                    // C++/WinRT, which retries activation regardless of the returned HRESULT.
                    let _ = unsafe { increment_mta(&raw mut cookie) };
                }
            }),
        ) else {
            return false;
        };

        let mut raw_instance: *mut c_void = null_mut();
        // SAFETY: `IActivationFactory::ActivateInstance` is vtable slot 6.
        let hr = unsafe {
            let vtable = *factory.as_ptr().cast::<*const *const c_void>();
            let activate: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                std::mem::transmute(*vtable.add(6));
            activate(factory.as_ptr(), &raw mut raw_instance)
        };
        if hr < 0 || raw_instance.is_null() {
            return false;
        }
        let instance = ComPtr(raw_instance);

        let mut raw_settings3: *mut c_void = null_mut();
        // SAFETY: `IUnknown::QueryInterface` is vtable slot 0.
        let hr = unsafe {
            let vtable = *instance.as_ptr().cast::<*const *const c_void>();
            let query_interface: unsafe extern "system" fn(
                *mut c_void,
                *const GUID,
                *mut *mut c_void,
            ) -> HRESULT = std::mem::transmute(*vtable.add(0));
            query_interface(
                instance.as_ptr(),
                &raw const IID_IUI_SETTINGS3,
                &raw mut raw_settings3,
            )
        };
        if hr < 0 || raw_settings3.is_null() {
            return false;
        }
        let settings3 = ComPtr(raw_settings3);

        let mut foreground = WinRtColor::default();
        // SAFETY: `IUISettings3::GetColorValue` is vtable slot 6.
        let hr = unsafe {
            let vtable = *settings3.as_ptr().cast::<*const *const c_void>();
            let get_color_value: unsafe extern "system" fn(
                *mut c_void,
                i32,
                *mut WinRtColor,
            ) -> HRESULT = std::mem::transmute(*vtable.add(6));
            get_color_value(
                settings3.as_ptr(),
                UI_COLOR_TYPE_FOREGROUND,
                &raw mut foreground,
            )
        };
        if hr < 0 {
            return false;
        }

        // If the Foreground colour is a light colour, the system is running in dark mode.
        is_foreground_light(foreground.r, foreground.g, foreground.b)
    }

    /// `DwmSetWindowAttribute` signature from `dwmapi.dll`.
    type DwmSetWindowAttributeFn =
        unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT;

    /// Process-wide cache of `DwmSetWindowAttribute` from `dwmapi.dll`.
    static DWM_SET_WINDOW_ATTRIBUTE: OnceLock<Option<DwmSetWindowAttributeFn>> = OnceLock::new();

    /// Load `DwmSetWindowAttribute` once per process.
    #[expect(
        unsafe_code,
        reason = "transmutes dynamically loaded DwmSetWindowAttribute to its Win32 signature"
    )]
    fn dwm_set_window_attribute() -> Option<DwmSetWindowAttributeFn> {
        *DWM_SET_WINDOW_ATTRIBUTE.get_or_init(|| {
            let dll = open_library(b"dwmapi.dll").ok()?;
            let sym = get_symbol(dll, b"DwmSetWindowAttribute").ok()?;
            // SAFETY: `dwmapi.dll` exports `DwmSetWindowAttribute` with this signature.
            unsafe {
                Some(std::mem::transmute::<*mut c_void, DwmSetWindowAttributeFn>(
                    sym.as_ptr(),
                ))
            }
        })
    }

    /// `SetDarkModeForWindow`: enable or disable immersive dark mode chrome on Windows 10+.
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "calls DwmSetWindowAttribute; sizeof(BOOL) is 4"
    )]
    fn set_dark_mode_for_window(hwnd: HWND, dark_mode: bool) {
        // Only build if SDK is Windows 10+.
        if !is_windows_10_or_greater() {
            return;
        }

        // This function is documented, but not supported on all Windows 10/11 SDK builds. For this
        // reason, the code uses dynamic loading and ignores any errors for a best-effort result.
        let Some(dwm_set_attr) = dwm_set_window_attribute() else {
            return;
        };

        // Contrary to the published documentation, DWMWA_USE_IMMERSIVE_DARK_MODE does not change the
        // window chrome according to the current theme, but forces it to either light or dark mode.
        // As such, the set value has to depend on the current theming mode.
        let value: BOOL = i32::from(dark_mode);
        let value_size = size_of::<BOOL>() as u32;
        // SAFETY: `hwnd` is live and `value` is a live `BOOL`.
        unsafe {
            if dwm_set_attr(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const value).cast(),
                value_size,
            ) != S_OK
            {
                // Ignore errors. It works or it doesn't.
                dwm_set_attr(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
                    (&raw const value).cast(),
                    value_size,
                );
            }
        }
    }

    /// Per-driver dispatch pair stored in `GWLP_USERDATA` on `WM_CREATE`.
    pub(crate) struct WndProcTarget {
        /// Base state of the active Win32 video driver.
        pub(crate) state: fn() -> &'static Win32VideoState,
        /// Backend operations of the active Win32 video driver.
        pub(crate) backend: &'static dyn Win32Backend,
    }

    /// `WM_MOUSEMOVE` handler of [`wnd_proc_gdi`].
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "calls TrackMouseEvent, PeekMessageW, ClientToScreen, SetCursorPos"
    )]
    fn handle_wm_mousemove(hwnd: HWND, lparam: LPARAM) -> LRESULT {
        let mut x = i32::from(loword(lparam.cast_unsigned()).cast_signed());
        let mut y = i32::from(hiword(lparam.cast_unsigned()).cast_signed());

        // If the mouse was not in the window and it has moved it means it has
        // come into the window, so start drawing the mouse. Also start
        // tracking the mouse for exiting the window
        if !cursor().in_window.get() {
            cursor().in_window.set(true);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `tme` is a valid initialized `TRACKMOUSEEVENT`.
            unsafe { TrackMouseEvent(&raw mut tme) };
        }

        if cursor().fix_at.get() {
            // Get all queued mouse events now in case we have to warp the cursor. In the
            // end, we only care about the current mouse position and not bygone events.
            // SAFETY: `MSG` is a POD C struct initialized by `PeekMessageW`.
            let mut m: MSG = unsafe { zeroed() };
            // SAFETY: `m` is writable and `hwnd` is live.
            while unsafe {
                PeekMessageW(
                    &raw mut m,
                    hwnd,
                    WM_MOUSEMOVE,
                    WM_MOUSEMOVE,
                    PM_REMOVE | PM_NOYIELD | PM_QS_INPUT,
                )
            } != 0
            {
                x = i32::from(loword(m.lParam.cast_unsigned()).cast_signed());
                y = i32::from(hiword(m.lParam.cast_unsigned()).cast_signed());
            }
        }

        if update_cursor_position(x, y) {
            let pos = cursor().pos.get();
            let mut pt = POINT { x: pos.x, y: pos.y };
            // SAFETY: `hwnd` is live and `pt` is writable.
            unsafe {
                ClientToScreen(hwnd, &raw mut pt);
                SetCursorPos(pt.x, pt.y);
            }
        }
        my_show_cursor(false, false);
        handle_mouse_events();
        0
    }

    /// `WM_KEYDOWN` handler of [`wnd_proc_gdi`].
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "calls MapVirtualKeyW and updates main-thread WndProc keycode/console statics"
    )]
    fn handle_wm_keydown(wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // No matter the keyboard layout, we will map the '~' to the console.
        let scancode = gb(lparam.cast_unsigned() as u32, 16, 8);
        let mapped = if scancode == 41 {
            u32::from(WindowKeyCodes::WKC_BACKQUOTE.to_underlying())
        } else {
            map_windows_key(wparam as u32)
        };
        // SAFETY: The module's contract: accessed on the main thread only.
        let keycode_cell = unsafe { &*WNDPROC_KEYCODE.get() };
        keycode_cell.set(mapped);

        // SAFETY: `MapVirtualKeyW` takes integer arguments with no preconditions.
        let charcode = unsafe { MapVirtualKeyW(wparam as u32, MAPVK_VK_TO_CHAR) };

        // No character translation?
        if charcode == 0 {
            handle_keypress(mapped, 0);
            return 0;
        }

        // If an edit box is in focus, wait for the corresponding WM_CHAR message.
        if !edit_box_in_global_focus() {
            // SAFETY: The module's contract: accessed on the main thread only.
            let console_cell = unsafe { &*WNDPROC_CONSOLE.get() };
            // Is the console key a dead key? If yes, ignore the first key down event.
            if has_bit(charcode, 31) && !console_cell.get() && scancode == 41 {
                console_cell.set(true);
                return 0;
            }
            console_cell.set(false);

            // IMEs and other input methods sometimes send a WM_CHAR without a WM_KEYDOWN,
            // clear the keycode so a previous WM_KEYDOWN doesn't become 'stuck'.
            let cur_keycode = keycode_cell.replace(0);

            return handle_char_msg(cur_keycode, u32::from(loword(charcode as usize)));
        }

        0
    }

    /// `WM_SIZING` handler of [`wnd_proc_gdi`].
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "reads and writes WM_SIZING's RECT pointer and queries window style"
    )]
    fn handle_wm_sizing(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let r_ptr = std::ptr::with_exposed_provenance_mut::<RECT>(lparam.cast_unsigned());
        // SAFETY: `RECT` is a POD C struct.
        let mut r2: RECT = unsafe { zeroed() };
        // SAFETY: `hwnd` is live and `r2` is writable.
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) }.cast_unsigned();
        // SAFETY: `r2` is writable.
        unsafe {
            SetRect(&raw mut r2, 0, 0, 0, 0);
            AdjustWindowRect(&raw mut r2, style, 0);
        }

        // SAFETY: `WM_SIZING` passes a live writable `RECT *` in `lparam`.
        let mut sizing = unsafe {
            SizingRect {
                left: (*r_ptr).left,
                top: (*r_ptr).top,
                right: (*r_ptr).right,
                bottom: (*r_ptr).bottom,
            }
        };
        let (w, h) = clamped_client_size(
            sizing,
            r2.right.wrapping_sub(r2.left),
            r2.bottom.wrapping_sub(r2.top),
        );
        // SAFETY: `r2` is writable.
        unsafe {
            SetRect(&raw mut r2, 0, 0, w, h);
            AdjustWindowRect(&raw mut r2, style, 0);
        }
        let outer_w = r2.right.wrapping_sub(r2.left);
        let outer_h = r2.bottom.wrapping_sub(r2.top);

        apply_sizing_edge(wparam as u32, &mut sizing, outer_w, outer_h);
        // SAFETY: Writes updated dimensions back into `WM_SIZING`'s `RECT *`.
        unsafe {
            (*r_ptr).left = sizing.left;
            (*r_ptr).top = sizing.top;
            (*r_ptr).right = sizing.right;
            (*r_ptr).bottom = sizing.bottom;
        }
        1
    }

    /// `WM_ACTIVATE` handler of [`wnd_proc_gdi`].
    #[expect(
        unsafe_code,
        reason = "minimizes/restores fullscreen window and display mode on activation"
    )]
    fn handle_wm_activate(hwnd: HWND, wparam: WPARAM, target: Option<&WndProcTarget>) {
        // Don't do anything if we are closing openttd
        if !crate::openttd::exit_game()
            && let Some(target) = target
        {
            let active = u32::from(loword(wparam)) != WA_INACTIVE;
            let minimized = hiword(wparam) != 0;
            if (target.state)().fullscreen.load(Ordering::Relaxed) {
                if active && minimized {
                    // Restore the game window
                    let d = bck_resolution(); // Save current non-fullscreen window size as it will be overwritten by ShowWindow.
                    // SAFETY: `hwnd` is live.
                    unsafe { ShowWindow(hwnd, SW_RESTORE) };
                    set_bck_resolution(d);
                    (target.state)().make_window(target.backend, true, true);
                } else if !active && !minimized {
                    // Minimise the window and restore desktop
                    // SAFETY: `hwnd` is live; null restores default display mode.
                    unsafe {
                        ShowWindow(hwnd, SW_MINIMIZE);
                        ChangeDisplaySettingsW(null(), 0);
                    }
                }
            }
        }
    }

    /// Handle mouse button and wheel messages (`WM_*BUTTON*`, `WM_MOUSELEAVE`, `WM_MOUSEMOVE`,
    /// `WM_MOUSEWHEEL`, `WM_MOUSEHWHEEL`). Returns `Some(result)` when handled.
    #[expect(unsafe_code, reason = "calls SetCapture and ReleaseCapture")]
    fn handle_wm_mouse(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_LBUTTONDOWN => {
                // SAFETY: `hwnd` is live.
                unsafe { SetCapture(hwnd) };
                set_left_button_down(true);
                handle_mouse_events();
            }
            WM_LBUTTONUP => {
                // SAFETY: Releases capture previously taken on mouse down.
                unsafe { ReleaseCapture() };
                set_left_button_down(false);
                set_left_button_clicked(false);
                handle_mouse_events();
            }
            WM_RBUTTONDOWN => {
                // SAFETY: `hwnd` is live.
                unsafe { SetCapture(hwnd) };
                set_right_button_down(true);
                set_right_button_clicked(true);
                handle_mouse_events();
            }
            WM_RBUTTONUP => {
                // SAFETY: Releases capture previously taken on mouse down.
                unsafe { ReleaseCapture() };
                set_right_button_down(false);
                handle_mouse_events();
            }
            WM_MOUSELEAVE => {
                undraw_mouse_cursor();
                cursor().in_window.set(false);
                if !left_button_down() && !right_button_down() {
                    my_show_cursor(true, false);
                }
            }
            WM_MOUSEMOVE => return Some(handle_wm_mousemove(hwnd, lparam)),
            WM_MOUSEWHEEL => {
                let delta = i32::from(hiword(wparam).cast_signed());
                let (step, dv) =
                    vertical_wheel_delta(delta, settings_client().gui.scrollwheel_multiplier.get());
                if step != 0 {
                    cursor().wheel.set(cursor().wheel.get().wrapping_add(step));
                }
                cursor().v_wheel.set(cursor().v_wheel.get() + dv);
                cursor().wheel_moved.set(true);
                handle_mouse_events();
            }
            WM_MOUSEHWHEEL => {
                let delta = i32::from(hiword(wparam).cast_signed());
                let dh = horizontal_wheel_delta(
                    delta,
                    settings_client().gui.scrollwheel_multiplier.get(),
                );
                cursor().h_wheel.set(cursor().h_wheel.get() + dh);
                cursor().wheel_moved.set(true);
                handle_mouse_events();
            }
            _ => return None,
        }
        Some(0)
    }

    /// Handle IME and keyboard messages. Returns `Some(result)` when handled without falling
    /// through to `DefWindowProcW`.
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "handles Win32 IME and keyboard messages on the main thread"
    )]
    fn handle_wm_key_or_ime(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        target: Option<&WndProcTarget>,
    ) -> Option<LRESULT> {
        match msg {
            WM_INPUTLANGCHANGE => {
                // SAFETY: Queries IME properties of the active keyboard layout.
                set_imm_props(unsafe { ImmGetProperty(GetKeyboardLayout(0), IGP_PROPERTY) });
            }
            WM_IME_SETCONTEXT => {
                // Don't show the composition window if we draw the string ourself.
                let lparam = if draw_ime_composition_string() {
                    (lparam.cast_unsigned() & !(ISC_SHOWUICOMPOSITIONWINDOW as usize)).cast_signed()
                } else {
                    lparam
                };
                // SAFETY: Forwards message to default window procedure.
                return Some(unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
            }
            WM_IME_STARTCOMPOSITION => {
                set_composition_pos(hwnd);
                if draw_ime_composition_string() {
                    return Some(0);
                }
            }
            WM_IME_COMPOSITION => return Some(handle_ime_composition(hwnd, wparam, lparam)),
            WM_IME_ENDCOMPOSITION => {
                // Clear any pending composition string.
                handle_text_input(b"", true, None);
                if draw_ime_composition_string() {
                    return Some(0);
                }
            }
            WM_IME_NOTIFY => {
                if wparam == IMN_OPENCANDIDATE as usize {
                    set_candidate_pos(hwnd);
                }
            }
            WM_DEADCHAR => {
                let console = gb(lparam.cast_unsigned() as u32, 16, 8) == 41;
                // SAFETY: The module's contract: accessed on the main thread only.
                unsafe { &*WNDPROC_CONSOLE.get() }.set(console);
                return Some(0);
            }
            WM_CHAR => {
                let scancode = gb(lparam.cast_unsigned() as u32, 16, 8);
                let charcode = wparam as u32;
                // SAFETY: The module's contract: accessed on the main thread only.
                let console_cell = unsafe { &*WNDPROC_CONSOLE.get() };
                // If the console key is a dead-key, we need to press it twice to get a WM_CHAR message.
                // But we then get two WM_CHAR messages, so ignore the first one
                if console_cell.get() && scancode == 41 {
                    console_cell.set(false);
                    return Some(0);
                }
                // IMEs and other input methods sometimes send a WM_CHAR without a WM_KEYDOWN,
                // clear the keycode so a previous WM_KEYDOWN doesn't become 'stuck'.
                // SAFETY: The module's contract: accessed on the main thread only.
                let cur_keycode = unsafe { &*WNDPROC_KEYCODE.get() }.replace(0);
                return Some(handle_char_msg(cur_keycode, charcode));
            }
            WM_KEYDOWN => return Some(handle_wm_keydown(wparam, lparam)),
            WM_SYSKEYDOWN => {
                // user presses F10 or Alt, both activating the title-menu
                match wparam as u16 {
                    VK_RETURN | 0x46 /* 'F' */ => {
                        // Full Screen on ALT + ENTER/F
                        if let Some(target) = target {
                            let _ =
                                toggle_full_screen(!(target.state)().fullscreen.load(Ordering::Relaxed));
                        }
                        return Some(0);
                    }
                    VK_MENU => {
                        // Just ALT: do nothing
                        return Some(0);
                    }
                    VK_F10 => {
                        // F10, ignore activation of menu
                        handle_keypress(map_windows_key(wparam as u32), 0);
                        return Some(0);
                    }
                    _ => {
                        // ALT in combination with something else
                        handle_keypress(map_windows_key(wparam as u32), 0);
                    }
                }
            }
            _ => {}
        }
        None
    }

    /// Handle `WM_PAINT`, `WM_PALETTECHANGED`, `WM_QUERYNEWPALETTE`, `WM_SIZE`, `WM_SIZING`, and
    /// `WM_DPICHANGED`.
    #[expect(
        unsafe_code,
        reason = "Win32 window-procedure handlers reading message LPARAM pointers"
    )]
    fn handle_wm_paint_or_size(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        target: Option<&'static WndProcTarget>,
    ) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                // SAFETY: `RECT` is POD.
                let mut r: RECT = unsafe { zeroed() };
                // SAFETY: `hwnd` is live and `r` is writable.
                unsafe { GetUpdateRect(hwnd, &raw mut r, 0) };
                if let Some(target) = target {
                    (target.state)().make_dirty(
                        r.left,
                        r.top,
                        r.right.wrapping_sub(r.left),
                        r.bottom.wrapping_sub(r.top),
                    );
                }
                // SAFETY: `hwnd` is live.
                unsafe { ValidateRect(hwnd, null()) };
                Some(0)
            }
            WM_PALETTECHANGED => {
                if std::ptr::with_exposed_provenance_mut::<c_void>(wparam) == hwnd {
                    return Some(0);
                }
                if let Some(target) = target {
                    target.backend.palette_changed(hwnd);
                }
                Some(0)
            }
            WM_QUERYNEWPALETTE => {
                if let Some(target) = target {
                    target.backend.palette_changed(hwnd);
                }
                Some(0)
            }
            WM_SIZE => {
                if wparam != SIZE_MINIMIZED as usize {
                    // Set maximized flag when we maximize (obviously), but also when we
                    // switched to fullscreen from a maximized state
                    let maximized =
                        wparam == SIZE_MAXIMIZED as usize || (window_maximize() && fullscreen());
                    set_window_maximize(maximized);
                    if maximized || fullscreen() {
                        set_bck_resolution(cur_resolution());
                    }
                    if let Some(target) = target {
                        Win32VideoState::client_size_changed(
                            target.backend,
                            i32::from(loword(lparam.cast_unsigned())),
                            i32::from(hiword(lparam.cast_unsigned())),
                            false,
                        );
                    }
                }
                Some(0)
            }
            WM_SIZING => Some(handle_wm_sizing(hwnd, wparam, lparam)),
            WM_DPICHANGED => {
                let did_adjust = adjust_gui_zoom(true);
                // Resize the window to match the new DPI setting.
                let prc_new_window =
                    std::ptr::with_exposed_provenance::<RECT>(lparam.cast_unsigned());
                // SAFETY: `WM_DPICHANGED` passes a live `RECT *` in `lparam` and `hwnd` is live.
                unsafe {
                    let r = *prc_new_window;
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right.wrapping_sub(r.left),
                        r.bottom.wrapping_sub(r.top),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if did_adjust {
                    re_init_all_windows(true);
                }
                Some(0)
            }
            _ => None,
        }
    }

    /// `WndProcGdi`: main Win32 window procedure shared by GDI and OpenGL video drivers.
    #[expect(
        unsafe_code,
        reason = "Win32 WNDPROC callback invoked by user32.dll with message-specific WPARAM/LPARAM"
    )]
    unsafe extern "system" fn wnd_proc_gdi(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: `GetWindowLongPtrW` returns either 0 (before `WM_CREATE`) or the static
        // `*const WndProcTarget` stored on `WM_CREATE`.
        let target_ptr = std::ptr::with_exposed_provenance::<WndProcTarget>(
            unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) }.cast_unsigned(),
        );
        // SAFETY: Non-null `target_ptr` points to a `'static` `WndProcTarget` stored on `WM_CREATE`.
        let target = (!target_ptr.is_null()).then(|| unsafe { &*target_ptr });

        if let Some(res) = handle_wm_mouse(hwnd, msg, wparam, lparam) {
            return res;
        }
        if let Some(res) = handle_wm_key_or_ime(hwnd, msg, wparam, lparam, target) {
            return res;
        }
        if let Some(res) = handle_wm_paint_or_size(hwnd, msg, wparam, lparam, target) {
            return res;
        }

        match msg {
            WM_CREATE => {
                let create_struct =
                    std::ptr::with_exposed_provenance::<CREATESTRUCTW>(lparam.cast_unsigned());
                // SAFETY: `WM_CREATE` passes a valid `CREATESTRUCTW` pointer in `lparam`.
                let create_params = unsafe { (*create_struct).lpCreateParams };
                // SAFETY: Stores the static `WndProcTarget` pointer into `GWLP_USERDATA`.
                unsafe {
                    SetWindowLongPtrW(
                        hwnd,
                        GWLP_USERDATA,
                        create_params.expose_provenance().cast_signed(),
                    );
                }
                cursor().in_window.set(false); // Win32 has mouse tracking.
                set_composition_pos(hwnd);
                // SAFETY: `GetKeyboardLayout(0)` queries the current thread's layout.
                set_imm_props(unsafe { ImmGetProperty(GetKeyboardLayout(0), IGP_PROPERTY) });
                // Enable dark mode theming for window chrome.
                set_dark_mode_for_window(hwnd, is_dark_mode_enabled());
            }
            WM_SETTINGCHANGE => {
                // Synchronize dark mode theming state.
                set_dark_mode_for_window(hwnd, is_dark_mode_enabled());
            }
            WM_CLOSE => {
                handle_exit_game_request();
                return 0;
            }
            WM_DESTROY => {
                if window_maximize() {
                    set_cur_resolution(bck_resolution());
                }
                return 0;
            }
            WM_SETFOCUS => {
                if let Some(target) = target {
                    (target.state)().has_focus.set(true);
                }
                set_composition_pos(hwnd);
            }
            WM_KILLFOCUS => {
                if let Some(target) = target {
                    (target.state)().has_focus.set(false);
                }
            }
            WM_ACTIVATE => handle_wm_activate(hwnd, wparam, target),
            _ => {}
        }

        // SAFETY: Forwards unhandled messages to Win32 default window procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// `RegisterWndClass`: register the `"OTTD"` Win32 window class once per process.
    #[expect(unsafe_code, reason = "registers the OTTD Win32 window class")]
    pub(crate) fn register_wnd_class() {
        // SAFETY: The module's contract: accessed on the main thread only.
        let registered_cell = unsafe { &*WND_CLASS_REGISTERED.get() };
        if registered_cell.get() {
            return;
        }

        // SAFETY: Standard Win32 class registration with static `"OTTD"` class name.
        let ok = unsafe {
            let hinst = GetModuleHandleW(null());
            let wnd = WNDCLASSW {
                style: CS_OWNDC,
                lpfnWndProc: Some(wnd_proc_gdi),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: LoadIconW(hinst, std::ptr::without_provenance(100)),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: w!("OTTD"),
            };

            registered_cell.set(true);
            RegisterClassW(&raw const wnd) != 0
        };
        if !ok {
            user_error(b"RegisterClass failed");
        }
    }

    /// `FindResolutions`: enumerate Win32 display modes matching `bpp` and update `_resolutions`.
    #[expect(unsafe_code, reason = "enumerates Win32 display settings")]
    pub(crate) fn find_resolutions(bpp: u8) {
        let mut resolutions = Vec::new();

        // SAFETY: `DEVMODEW` is a POD C struct; `EnumDisplaySettingsW` fills it.
        let mut dm: DEVMODEW = unsafe { zeroed() };
        let mut i = 0u32;
        // SAFETY: `dm` is writable.
        while unsafe { EnumDisplaySettingsW(null(), i, &raw mut dm) } != 0 {
            i = i.wrapping_add(1);
            if dm.dmBitsPerPel != u32::from(bpp) || dm.dmPelsWidth < 640 || dm.dmPelsHeight < 480 {
                continue;
            }
            let dim = Dimension {
                width: dm.dmPelsWidth,
                height: dm.dmPelsHeight,
            };
            if resolutions.contains(&dim) {
                continue;
            }
            resolutions.push(dim);
        }

        // We have found no resolutions, show the default list
        if resolutions.is_empty() {
            resolutions.extend_from_slice(&DEFAULT_RESOLUTIONS);
        }

        set_resolutions(&resolutions);
    }

    /// `MonitorEnumProc`: collect each monitor's current refresh rate into `Vec<i32>`.
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        reason = "Win32 EnumDisplayMonitors callback querying monitor refresh rate"
    )]
    unsafe extern "system" fn monitor_enum_proc(
        h_monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = std::ptr::with_exposed_provenance_mut::<Vec<i32>>(data.cast_unsigned());

        // SAFETY: `MONITORINFOEXW` and `DEVMODEW` are POD C structs.
        let freq = unsafe {
            let mut monitor_info: MONITORINFOEXW = zeroed();
            monitor_info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            GetMonitorInfoW(h_monitor, (&raw mut monitor_info.monitorInfo).cast());

            let mut dev_mode: DEVMODEW = zeroed();
            dev_mode.dmSize = size_of::<DEVMODEW>() as u16;
            dev_mode.dmDriverExtra = 0;
            EnumDisplaySettingsW(
                monitor_info.szDevice.as_ptr(),
                ENUM_CURRENT_SETTINGS,
                &raw mut dev_mode,
            );
            dev_mode.dmDisplayFrequency
        };

        if freq != 0 {
            // SAFETY: `get_list_of_monitor_refresh_rates` passes its own live local `Vec<i32>`.
            unsafe { (*list).push(freq.cast_signed()) };
        }
        1
    }

    /// `VideoDriver_Win32Base` per-driver state, instantiated once per concrete Win32 backend.
    pub(crate) struct Win32VideoState {
        /// Shared `VideoDriver` loop, timing, and game-thread state.
        pub(crate) base: GameState<VideoDriverBase>,
        /// Handle to system window (`main_wnd`), atomic so any-thread fatal-error `Stop` reads it
        /// without a data race.
        pub(crate) main_wnd: AtomicPtr<c_void>,
        /// Whether to use (true) fullscreen mode (`fullscreen`), atomic so any-thread `Stop` reads
        /// it without a data race.
        pub(crate) fullscreen: AtomicBool,
        /// Does our window have system focus? (`has_focus`).
        pub(crate) has_focus: Cell<bool>,
        /// Region of the screen that needs redrawing (`dirty_rect`).
        pub(crate) dirty_rect: Cell<Rect>,
        /// Width in pixels of our display surface (`width`).
        pub(crate) width: Cell<i32>,
        /// Height in pixels of our display surface (`height`).
        pub(crate) height: Cell<i32>,
        /// Original monitor resolution width, before we changed it (`width_org`).
        pub(crate) width_org: Cell<i32>,
        /// Original monitor resolution height, before we changed it (`height_org`).
        pub(crate) height_org: Cell<i32>,
        /// Video buffer was locked by the main thread (`buffer_locked`).
        pub(crate) buffer_locked: Cell<bool>,
    }

    impl Win32VideoState {
        /// Construct initial state matching `VideoDriver_Win32Base`'s constructor.
        pub(crate) const fn new(uses_hardware_acceleration: bool) -> Self {
            Self {
                base: GameState::new(VideoDriverBase::new_with_accel(uses_hardware_acceleration)),
                main_wnd: AtomicPtr::new(null_mut()),
                fullscreen: AtomicBool::new(false),
                has_focus: Cell::new(false),
                dirty_rect: Cell::new(Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                }),
                width: Cell::new(0),
                height: Cell::new(0),
                width_org: Cell::new(0),
                height_org: Cell::new(0),
                buffer_locked: Cell::new(false),
            }
        }

        /// Borrow the driver's [`VideoDriverBase`].
        #[expect(unsafe_code, reason = "borrows the driver's VideoDriverBase")]
        pub(crate) fn base(&'static self) -> &'static VideoDriverBase {
            // SAFETY: The module's contract and `video_driver`'s contract.
            unsafe { &*self.base.get() }
        }

        /// Reset all base fields on `Start`, matching a fresh `VideoDriver_Win32Base` instance.
        pub(crate) fn reset(&'static self) {
            self.base().reset();
            self.main_wnd.store(null_mut(), Ordering::Relaxed);
            self.fullscreen.store(false, Ordering::Relaxed);
            self.has_focus.set(false);
            self.dirty_rect.set(Rect::default());
            self.width.set(0);
            self.height.set(0);
            self.width_org.set(0);
            self.height_org.set(0);
            self.buffer_locked.set(false);
        }

        /// `VideoDriver_Win32Base::ClaimMousePointer`.
        pub(crate) fn claim_mouse_pointer() -> bool {
            my_show_cursor(false, true);
            true
        }

        /// `VideoDriver_Win32Base::GetFullscreenBpp`: colour depth to use for fullscreen display
        /// modes.
        pub(crate) fn default_fullscreen_bpp() -> u8 {
            // Check modes for the relevant fullscreen bpp
            if support8bpp() == Support8bpp::S8BPP_HARDWARE {
                current_blitter().screen_depth()
            } else {
                32
            }
        }

        /// Switch fullscreen display settings or restore the desktop display mode for
        /// [`Self::make_window`]. Returns `Some(result)` to return early from `make_window`.
        #[expect(
            unsafe_code,
            clippy::cast_possible_truncation,
            reason = "calls ChangeDisplaySettingsW and GetWindowRect; sizeof(DEVMODEW) fits in u16"
        )]
        fn apply_display_mode(
            &self,
            backend: &dyn Win32Backend,
            full_screen: bool,
            resize: bool,
        ) -> Option<bool> {
            if full_screen {
                // SAFETY: `DEVMODEW` is a POD C struct.
                let mut settings: DEVMODEW = unsafe { zeroed() };
                settings.dmSize = size_of::<DEVMODEW>() as u16;
                settings.dmFields = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT;
                settings.dmBitsPerPel = u32::from(backend.get_fullscreen_bpp());
                settings.dmPelsWidth = self.width_org.get().cast_unsigned();
                settings.dmPelsHeight = self.height_org.get().cast_unsigned();

                // Check for 8 bpp support.
                if settings.dmBitsPerPel == 8
                    // SAFETY: `settings` is a live initialized `DEVMODEW`.
                    && unsafe {
                        ChangeDisplaySettingsW(&raw const settings, CDS_FULLSCREEN | CDS_TEST)
                    } != DISP_CHANGE_SUCCESSFUL
                {
                    settings.dmBitsPerPel = 32;
                }

                // Test fullscreen with current resolution, if it fails use desktop resolution.
                // SAFETY: `settings` is a live initialized `DEVMODEW`.
                if unsafe { ChangeDisplaySettingsW(&raw const settings, CDS_FULLSCREEN | CDS_TEST) }
                    != DISP_CHANGE_SUCCESSFUL
                {
                    // SAFETY: `GetDesktopWindow` and `GetWindowRect` write into local `r`.
                    let mut r: RECT = unsafe { zeroed() };
                    unsafe { GetWindowRect(GetDesktopWindow(), &raw mut r) };
                    // Guard against recursion. If we already failed here once, just fall through to
                    // the next ChangeDisplaySettings call which will fail and error out appropriately.
                    let desk_w = r.right.wrapping_sub(r.left);
                    let desk_h = r.bottom.wrapping_sub(r.top);
                    if settings.dmPelsWidth.cast_signed() != desk_w
                        || settings.dmPelsHeight.cast_signed() != desk_h
                    {
                        return Some(self.change_resolution(backend, desk_w, desk_h));
                    }
                }

                // SAFETY: `settings` is a live initialized `DEVMODEW`.
                if unsafe { ChangeDisplaySettingsW(&raw const settings, CDS_FULLSCREEN) }
                    != DISP_CHANGE_SUCCESSFUL
                {
                    self.make_window(backend, false, resize); // don't care about the result
                    return Some(false); // the request failed
                }
            } else if self.fullscreen.load(Ordering::Relaxed) {
                // restore display?
                // SAFETY: Null restores the default display settings.
                unsafe { ChangeDisplaySettingsW(null(), 0) };
                // restore the resolution
                let bck = bck_resolution();
                self.width.set(bck.width.cast_signed());
                self.height.set(bck.height.cast_signed());
            }
            None
        }

        /// `VideoDriver_Win32Base::MakeWindow`: instantiate a new window.
        #[expect(
            unsafe_code,
            clippy::cast_possible_truncation,
            reason = "calls Win32 window creation and positioning APIs; sizeof(MONITORINFO) fits in u32"
        )]
        pub(crate) fn make_window(
            &self,
            backend: &dyn Win32Backend,
            full_screen: bool,
            resize: bool,
        ) -> bool {
            // full_screen is whether the new window should be fullscreen,
            // this->fullscreen is whether the current window is.
            set_fullscreen(full_screen);

            // recreate window?
            if full_screen != self.fullscreen.load(Ordering::Relaxed)
                && !self.main_wnd.load(Ordering::Relaxed).is_null()
            {
                let wnd = self.main_wnd.swap(null_mut(), Ordering::Relaxed);
                // SAFETY: `wnd` is a live window created by this driver.
                unsafe { DestroyWindow(wnd) };
            }

            if let Some(early) = self.apply_display_mode(backend, full_screen, resize) {
                return early;
            }

            // SAFETY: `RECT` is a POD C struct; zero-initialization is valid.
            let mut rect: RECT = unsafe { zeroed() };
            let mut showstyle = SW_SHOWNORMAL;
            self.fullscreen.store(full_screen, Ordering::Relaxed);
            let style = if full_screen {
                // SAFETY: `rect` is writable.
                unsafe {
                    SetRect(
                        &raw mut rect,
                        0,
                        0,
                        self.width_org.get(),
                        self.height_org.get(),
                    )
                };
                WS_POPUP
            } else {
                // On window creation, check if we were in maximize mode before
                if window_maximize() {
                    showstyle = SW_SHOWMAXIMIZED;
                }
                // SAFETY: `rect` is writable.
                unsafe { SetRect(&raw mut rect, 0, 0, self.width.get(), self.height.get()) };
                WS_OVERLAPPEDWINDOW
            };

            // SAFETY: `rect` is writable.
            unsafe { AdjustWindowRect(&raw mut rect, style, 0) };
            let win_w = rect.right.wrapping_sub(rect.left);
            let win_h = rect.bottom.wrapping_sub(rect.top);

            if self.main_wnd.load(Ordering::Relaxed).is_null() {
                let mut x = 0;
                let mut y = 0;

                // For windowed mode, center on the workspace of the primary display.
                if !self.fullscreen.load(Ordering::Relaxed) {
                    // SAFETY: `MONITORINFO` is a POD C struct; zero-initialization is valid.
                    let mut mi: MONITORINFO = unsafe { zeroed() };
                    mi.cbSize = size_of::<MONITORINFO>() as u32;
                    // SAFETY: `mi` is writable.
                    unsafe {
                        GetMonitorInfoW(
                            MonitorFromWindow(null_mut(), MONITOR_DEFAULTTOPRIMARY),
                            &raw mut mi,
                        );
                    }

                    x = mi
                        .rcWork
                        .right
                        .wrapping_sub(mi.rcWork.left)
                        .wrapping_sub(win_w)
                        / 2;
                    y = mi
                        .rcWork
                        .bottom
                        .wrapping_sub(mi.rcWork.top)
                        .wrapping_sub(win_h)
                        / 2;
                }

                let caption = ottd2fs_terminated(&get_caption());
                let target = backend.wnd_proc_target();
                // SAFETY: `"OTTD"` and `caption` are NUL-terminated; `target` is a `'static`
                // dispatch descriptor stored in `GWLP_USERDATA` on `WM_CREATE`.
                let wnd = unsafe {
                    CreateWindowExW(
                        0,
                        w!("OTTD"),
                        caption.as_ptr(),
                        style,
                        x,
                        y,
                        win_w,
                        win_h,
                        null_mut(),
                        null_mut(),
                        GetModuleHandleW(null()),
                        std::ptr::from_ref(target).cast(),
                    )
                };
                self.main_wnd.store(wnd, Ordering::Relaxed);
                if wnd.is_null() {
                    user_error(b"CreateWindow failed");
                }
                // SAFETY: `wnd` is non-null.
                unsafe { ShowWindow(wnd, showstyle) };
            } else if !window_maximize() && resize {
                // SAFETY: `main_wnd` is live.
                unsafe {
                    SetWindowPos(
                        self.main_wnd.load(Ordering::Relaxed),
                        null_mut(),
                        0,
                        0,
                        win_w,
                        win_h,
                        SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOMOVE,
                    );
                }
            }

            current_blitter().post_resize();

            game_size_changed();
            true
        }

        /// `VideoDriver_Win32Base::Initialize`.
        pub(crate) fn initialize(&self, backend: &dyn Win32Backend) {
            update_auto_resolution(Self::get_screen_size);

            register_wnd_class();
            find_resolutions(backend.get_fullscreen_bpp());

            // fullscreen uses those
            let cur_w = cur_resolution_width().cast_signed();
            let cur_h = cur_resolution_height().cast_signed();
            self.width.set(cur_w);
            self.width_org.set(cur_w);
            self.height.set(cur_h);
            self.height_org.set(cur_h);

            debug!(
                driver,
                2,
                "Resolution for display: {}x{}",
                cur_resolution_width(),
                cur_resolution_height()
            );
        }

        /// `VideoDriver_Win32Base::Stop`: may also be reached from any thread via `user_error` ->
        /// `driver::stop_video_driver`, so it only performs relaxed atomic reads of `main_wnd` and
        /// `fullscreen` matching the original read-only teardown.
        #[expect(
            unsafe_code,
            reason = "destroys Win32 window and restores display mode"
        )]
        pub(crate) fn stop(&self) {
            let wnd = self.main_wnd.load(Ordering::Relaxed);
            // SAFETY: `DestroyWindow(nullptr)` is a safe Win32 no-op.
            unsafe { DestroyWindow(wnd) };

            if self.fullscreen.load(Ordering::Relaxed) {
                // SAFETY: Null restores the default display settings.
                unsafe { ChangeDisplaySettingsW(null(), 0) };
            }
            my_show_cursor(true, false);
        }

        /// `VideoDriver_Win32Base::MakeDirty`.
        pub(crate) fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
            let r = Rect {
                left,
                top,
                right: left.wrapping_add(width),
                bottom: top.wrapping_add(height),
            };
            self.dirty_rect.set(bounding_rect(self.dirty_rect.get(), r));
        }

        /// `VideoDriver_Win32Base::CheckPaletteAnim`.
        pub(crate) fn check_palette_anim(&self) {
            if !with_local_palette(|pal| copy_palette(pal, false)) {
                return;
            }
            let (width, height) = screen_size();
            self.make_dirty(0, 0, width, height);
        }

        /// `VideoDriver_Win32Base::InputLoop`.
        #[expect(unsafe_code, reason = "queries Win32 async keyboard state")]
        pub(crate) fn input_loop(&'static self) {
            let old_ctrl_pressed = ctrl_pressed();
            let focused = self.has_focus.get();

            // SAFETY: `GetAsyncKeyState` takes virtual-key constants with no preconditions.
            set_ctrl_pressed(focused && unsafe { GetAsyncKeyState(i32::from(VK_CONTROL)) } < 0);
            // SAFETY: `GetAsyncKeyState` takes virtual-key constants with no preconditions.
            set_shift_pressed(focused && unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) } < 0);

            // Speedup when pressing tab, except when using ALT+TAB
            // to switch to another application.
            self.base().fast_forward_key_pressed.set(
                focused
                    // SAFETY: `GetAsyncKeyState` takes virtual-key constants with no preconditions.
                    && unsafe { GetAsyncKeyState(i32::from(VK_TAB)) } < 0
                    // SAFETY: `GetAsyncKeyState` takes virtual-key constants with no preconditions.
                    && unsafe { GetAsyncKeyState(i32::from(VK_MENU)) } >= 0,
            );

            // Determine which directional keys are down.
            if focused {
                // SAFETY: `GetAsyncKeyState` takes virtual-key constants with no preconditions.
                let dirkeys = unsafe {
                    u8::from(GetAsyncKeyState(i32::from(VK_LEFT)) < 0)
                        + (u8::from(GetAsyncKeyState(i32::from(VK_UP)) < 0) << 1)
                        + (u8::from(GetAsyncKeyState(i32::from(VK_RIGHT)) < 0) << 2)
                        + (u8::from(GetAsyncKeyState(i32::from(VK_DOWN)) < 0) << 3)
                };
                set_dirkeys(dirkeys);
            } else {
                set_dirkeys(0);
            }

            if old_ctrl_pressed != ctrl_pressed() {
                handle_ctrl_changed();
            }
        }

        /// `VideoDriver_Win32Base::PollEvent`.
        #[expect(unsafe_code, reason = "pumps one Win32 message on the main thread")]
        pub(crate) fn poll_event() -> bool {
            // SAFETY: `MSG` is a POD C struct; `PeekMessageW` initializes it when returning nonzero.
            let mut mesg: MSG = unsafe { zeroed() };

            // SAFETY: `mesg` is writable.
            if unsafe { PeekMessageW(&raw mut mesg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                return false;
            }

            // Convert key messages to char messages if we want text input.
            if edit_box_in_global_focus() {
                // SAFETY: `mesg` was initialized by `PeekMessageW`.
                unsafe { TranslateMessage(&raw const mesg) };
            }
            // SAFETY: `mesg` was initialized by `PeekMessageW`.
            unsafe { DispatchMessageW(&raw const mesg) };

            true
        }

        /// `VideoDriver_Win32Base::MainLoop`.
        pub(crate) fn main_loop(
            &'static self,
            session: &Session<'_>,
            driver: &impl GuiTick,
        ) -> Outcome {
            VideoDriverBase::start_game_thread(&self.base);

            while !crate::openttd::exit_game() {
                self.base().tick_gui(session, driver)?;
                self.base().sleep_till_next_tick();
            }

            self.base().stop_game_thread();
            Ok(())
        }

        /// `VideoDriver_Win32Base::ClientSizeChanged`.
        pub(crate) fn client_size_changed(backend: &dyn Win32Backend, w: i32, h: i32, force: bool) {
            // Allocate backing store of the new size.
            if backend.allocate_backing_store(w, h, force) {
                with_local_palette(|pal| copy_palette(pal, true));

                current_blitter().post_resize();

                game_size_changed();
            }
        }

        /// `VideoDriver_Win32Base::ChangeResolution`.
        #[expect(
            unsafe_code,
            reason = "restores maximized window before changing resolution"
        )]
        pub(crate) fn change_resolution(&self, backend: &dyn Win32Backend, w: i32, h: i32) -> bool {
            if window_maximize() {
                // SAFETY: `main_wnd` is the driver's window handle.
                unsafe { ShowWindow(self.main_wnd.load(Ordering::Relaxed), SW_SHOWNORMAL) };
            }

            self.width.set(w);
            self.width_org.set(w);
            self.height.set(h);
            self.height_org.set(h);

            // `this->fullscreen` screws up ingame resolution switching
            self.make_window(backend, fullscreen(), true)
        }

        /// `VideoDriver_Win32Base::ToggleFullscreen`.
        pub(crate) fn toggle_fullscreen(
            &self,
            backend: &dyn Win32Backend,
            full_screen: bool,
        ) -> bool {
            let res = self.make_window(backend, full_screen, true);

            invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 3, false);
            res
        }

        /// `VideoDriver_Win32Base::EditBoxLostFocus`.
        pub(crate) fn edit_box_lost_focus(&self) {
            let wnd = self.main_wnd.load(Ordering::Relaxed);
            cancel_ime_composition(wnd);
            set_composition_pos(wnd);
            set_candidate_pos(wnd);
        }

        /// `VideoDriver_Win32Base::GetListOfMonitorRefreshRates`.
        #[expect(unsafe_code, reason = "enumerates Win32 display monitors")]
        pub(crate) fn get_list_of_monitor_refresh_rates() -> Vec<i32> {
            let mut rates = Vec::new();
            // SAFETY: `rates` outlives the synchronous `EnumDisplayMonitors` call.
            unsafe {
                EnumDisplayMonitors(
                    null_mut(),
                    null(),
                    Some(monitor_enum_proc),
                    (&raw mut rates).expose_provenance().cast_signed(),
                );
            }
            rates
        }

        /// `VideoDriver_Win32Base::GetScreenSize`.
        #[expect(unsafe_code, reason = "queries Win32 primary screen metrics")]
        pub(crate) fn get_screen_size() -> Dimension {
            // SAFETY: `GetSystemMetrics` takes integer constants with no preconditions.
            unsafe {
                Dimension {
                    width: GetSystemMetrics(SM_CXSCREEN).cast_unsigned(),
                    height: GetSystemMetrics(SM_CYSCREEN).cast_unsigned(),
                }
            }
        }

        /// `VideoDriver_Win32Base::LockVideoBuffer`.
        #[expect(unsafe_code, reason = "writes `_screen.dst_ptr` on the main thread")]
        pub(crate) fn lock_video_buffer(&self, backend: &dyn Win32Backend) -> bool {
            if self.buffer_locked.get() {
                return false;
            }
            self.buffer_locked.set(true);

            let ptr = backend.get_video_pointer();
            write_field!(screen_address(), dst_ptr, ptr);
            native_assert!(!ptr.is_null());

            true
        }

        /// `VideoDriver_Win32Base::UnlockVideoBuffer`.
        #[expect(unsafe_code, reason = "clears `_screen.dst_ptr` on the main thread")]
        pub(crate) fn unlock_video_buffer(&self, backend: &dyn Win32Backend) {
            native_assert!(!screen_dst_ptr().is_null());
            if !screen_dst_ptr().is_null() {
                // Hand video buffer back to the drawing backend.
                backend.release_video_pointer();
                write_field!(screen_address(), dst_ptr, null_mut());
            }

            self.buffer_locked.set(false);
        }
    }

    /// Operations that [`Win32VideoState`] calls on each concrete Win32 backend (`win32_gdi_v`
    /// and `win32_opengl_v`).
    pub(crate) trait Win32Backend: VideoDriver {
        /// Get screen depth to use for fullscreen mode (`GetFullscreenBpp`).
        fn get_fullscreen_bpp(&self) -> u8 {
            Win32VideoState::default_fullscreen_bpp()
        }
        /// `(Re-)create the backing store.`
        fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool;
        /// Get a pointer to the video buffer.
        fn get_video_pointer(&self) -> *mut c_void;
        /// Hand video buffer back to the painting backend.
        fn release_video_pointer(&self) {}
        /// Palette of the window has changed.
        fn palette_changed(&self, hwnd: HWND);
        /// Static target descriptor stored in `GWLP_USERDATA` for `WndProcGdi`.
        fn wnd_proc_target(&self) -> &'static WndProcTarget;
    }
}

#[cfg(windows)]
pub(crate) use platform::{
    Win32Backend, Win32VideoState, WndProcTarget, with_local_palette, with_local_palette_ref,
};
#[cfg(all(windows, test))]
pub(crate) use platform::{find_resolutions, register_wnd_class};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_windows_key_covers_ranges_punctuation_and_modifiers() {
        let wkc = |k: WindowKeyCodes| u32::from(k.to_underlying());
        // Navigation range VK_PRIOR..=VK_DOWN
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_PRIOR), false, false, false),
            wkc(WindowKeyCodes::WKC_PAGEUP)
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_DOWN), false, false, false),
            wkc(WindowKeyCodes::WKC_DOWN)
        );
        // Letters & digits
        assert_eq!(
            map_windows_key_with_mods(u32::from(b'A'), false, false, false),
            u32::from(b'A')
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(b'Z'), false, false, false),
            u32::from(b'Z')
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(b'0'), false, false, false),
            u32::from(b'0')
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(b'9'), false, false, false),
            u32::from(b'9')
        );
        // Function keys & numpad
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_F1), false, false, false),
            wkc(WindowKeyCodes::WKC_F1)
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_F12), false, false, false),
            wkc(WindowKeyCodes::WKC_F12)
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_NUMPAD0), false, false, false),
            u32::from(b'0')
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_NUMPAD9), false, false, false),
            u32::from(b'9')
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_DIVIDE), false, false, false),
            wkc(WindowKeyCodes::WKC_NUM_DIV)
        );
        assert_eq!(
            map_windows_key_with_mods(u32::from(VK_DECIMAL), false, false, false),
            wkc(WindowKeyCodes::WKC_NUM_DECIMAL)
        );
        // Punctuation & unmapped
        assert_eq!(
            map_windows_key_with_mods(0xBF, false, false, false),
            wkc(WindowKeyCodes::WKC_SLASH)
        );
        assert_eq!(
            map_windows_key_with_mods(0xBE, false, false, false),
            wkc(WindowKeyCodes::WKC_PERIOD)
        );
        assert_eq!(map_windows_key_with_mods(0xFF, false, false, false), 0);
        // Modifier bits
        assert_eq!(
            map_windows_key_with_mods(u32::from(b'K'), true, true, true),
            u32::from(b'K')
                | wkc(WindowKeyCodes::WKC_SHIFT)
                | wkc(WindowKeyCodes::WKC_CTRL)
                | wkc(WindowKeyCodes::WKC_ALT)
        );
    }

    #[test]
    fn utf16_surrogate_state_machine_matches_original() {
        let mut prev = 0;
        // BMP passes straight through.
        assert_eq!(resolve_utf16_char(&mut prev, u32::from('A')), Some(0x41));
        assert_eq!(prev, 0);

        // Lead + trail combines to U+1F600 (0xD83D, 0xDE00).
        assert_eq!(resolve_utf16_char(&mut prev, 0xD83D), None);
        assert_eq!(prev, 0xD83D);
        assert_eq!(resolve_utf16_char(&mut prev, 0xDE00), Some(0x1F600));
        assert_eq!(prev, 0);

        // Double lead drops the first and keeps the second.
        assert_eq!(resolve_utf16_char(&mut prev, 0xD800), None);
        assert_eq!(resolve_utf16_char(&mut prev, 0xD83D), None);
        assert_eq!(prev, 0xD83D);
        assert_eq!(resolve_utf16_char(&mut prev, 0xDE00), Some(0x1F600));
        assert_eq!(prev, 0);

        // Lone lead followed by non-trail drops the lead and forwards the non-trail.
        assert_eq!(resolve_utf16_char(&mut prev, 0xD800), None);
        assert_eq!(
            resolve_utf16_char(&mut prev, u32::from('x')),
            Some(u32::from('x'))
        );
        assert_eq!(prev, 0);

        // Lone trail passes through unchanged.
        assert_eq!(resolve_utf16_char(&mut prev, 0xDC00), Some(0xDC00));
        assert_eq!(prev, 0);
    }

    #[test]
    fn wm_sizing_clamps_minimum_client_area_on_all_eight_edges() {
        let frame_w = 16;
        let frame_h = 39;
        let base = SizingRect {
            left: 100,
            top: 200,
            right: 140,
            bottom: 260,
        };
        let (cw, ch) = clamped_client_size(base, frame_w, frame_h);
        assert_eq!((cw, ch), (64, 64));
        let outer_w = cw + frame_w;
        let outer_h = ch + frame_h;

        let check = |edge, expected: SizingRect| {
            let mut r = base;
            apply_sizing_edge(edge, &mut r, outer_w, outer_h);
            assert_eq!(r, expected, "edge {edge}");
        };
        check(
            WMSZ_BOTTOM,
            SizingRect {
                bottom: 200 + outer_h,
                ..base
            },
        );
        check(
            WMSZ_BOTTOMLEFT,
            SizingRect {
                left: 140 - outer_w,
                bottom: 200 + outer_h,
                ..base
            },
        );
        check(
            WMSZ_BOTTOMRIGHT,
            SizingRect {
                right: 100 + outer_w,
                bottom: 200 + outer_h,
                ..base
            },
        );
        check(
            WMSZ_LEFT,
            SizingRect {
                left: 140 - outer_w,
                ..base
            },
        );
        check(
            WMSZ_RIGHT,
            SizingRect {
                right: 100 + outer_w,
                ..base
            },
        );
        check(
            WMSZ_TOP,
            SizingRect {
                top: 260 - outer_h,
                ..base
            },
        );
        check(
            WMSZ_TOPLEFT,
            SizingRect {
                left: 140 - outer_w,
                top: 260 - outer_h,
                ..base
            },
        );
        check(
            WMSZ_TOPRIGHT,
            SizingRect {
                right: 100 + outer_w,
                top: 260 - outer_h,
                ..base
            },
        );
    }

    #[test]
    fn ime_caret_conversion_handles_ascii_cjk_and_surrogate_pairs() {
        // "a😀漢": UTF-16 code units = ['a', 0xD83D, 0xDE00, 0x6F22]
        // UTF-8 byte offsets: 'a' = 0..1, '😀' = 1..5, '漢' = 5..8
        let s = "a\u{1F600}\u{6F22}";
        let utf16: Vec<u16> = s.encode_utf16().collect();
        let utf8_bytes = s.as_bytes();

        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, 0), 0);
        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, -1), 0);
        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, 1), 1);
        // Surrogate pair consumes 2 UTF-16 code units and advances 4 UTF-8 bytes.
        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, 3), 5);
        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, 4), 8);
        assert_eq!(ime_caret_utf8_offset(&utf16, utf8_bytes, 99), 8);
    }

    #[test]
    fn dark_mode_foreground_luminance_threshold() {
        assert!(is_foreground_light(255, 255, 255));
        assert!(!is_foreground_light(0, 0, 0));
        // Exact boundary: 5*128 + 2*128 + 128 == 8*128 (not strictly greater -> light mode).
        assert!(!is_foreground_light(128, 128, 128));
        assert!(is_foreground_light(128, 128, 129));
        // Green carries weight 5.
        assert!(is_foreground_light(0, 205, 0));
        assert!(!is_foreground_light(0, 204, 0));
    }

    #[test]
    fn winrt_activation_retries_once_after_co_e_notinitialized() {
        // First call returns CO_E_NOTINITIALIZED; invoking CoIncrementMTAUsage retries once.
        let mut attempts = 0;
        let mut mta_calls = 0;
        let res = activate_with_mta_retry(
            || {
                attempts += 1;
                if attempts == 1 {
                    Err(CO_E_NOTINITIALIZED)
                } else {
                    Ok(42_u32)
                }
            },
            Some(|| {
                mta_calls += 1;
            }),
        );
        assert_eq!(res, Ok(42));
        assert_eq!(attempts, 2);
        assert_eq!(mta_calls, 1);

        // Even when CoIncrementMTAUsage itself fails/is a no-op, C++/WinRT still retries once
        // and surfaces the second activation's error.
        let mut attempts = 0;
        let mut mta_calls = 0;
        let res: Result<u32, i32> = activate_with_mta_retry(
            || {
                attempts += 1;
                Err(if attempts == 1 {
                    CO_E_NOTINITIALIZED
                } else {
                    -1
                })
            },
            Some(|| {
                mta_calls += 1;
            }),
        );
        assert_eq!(res, Err(-1));
        assert_eq!(attempts, 2);
        assert_eq!(mta_calls, 1);

        // If CoIncrementMTAUsage is unavailable, no second activation attempt is made.
        let mut attempts = 0;
        let res: Result<u32, i32> = activate_with_mta_retry(
            || {
                attempts += 1;
                Err(CO_E_NOTINITIALIZED)
            },
            None::<fn()>,
        );
        assert_eq!(res, Err(CO_E_NOTINITIALIZED));
        assert_eq!(attempts, 1);

        // Direct success never requests MTA usage.
        let mut mta_calls = 0;
        let res = activate_with_mta_retry(
            || Ok(7_u32),
            Some(|| {
                mta_calls += 1;
            }),
        );
        assert_eq!(res, Ok(7));
        assert_eq!(mta_calls, 0);
    }

    #[test]
    fn wheel_multiplier_math_matches_original() {
        let (step_up, dv_up) = vertical_wheel_delta(120, 5);
        assert_eq!(step_up, -1);
        assert!((dv_up - (-70.0)).abs() < 1e-4);

        let (step_down, dv_down) = vertical_wheel_delta(-120, 5);
        assert_eq!(step_down, 1);
        assert!((dv_down - 70.0).abs() < 1e-4);

        let (step_zero, dv_zero) = vertical_wheel_delta(0, 5);
        assert_eq!(step_zero, 0);
        assert_eq!(dv_zero, 0.0);

        let dh = horizontal_wheel_delta(120, 5);
        assert!((dh - 70.0).abs() < 1e-4);
    }

    #[test]
    fn wgl_context_attribs_match_profile_debug_and_version_fallback() {
        // Production 4.5 -> 3.2 fallback when 4.5 fails.
        let mut attempts = Vec::new();
        let chosen = try_create_wgl_context(8, false, |attribs| {
            attempts.push(*attribs);
            (attribs[1] == 3 && attribs[3] == 2).then_some("ctx-3.2")
        });
        assert_eq!(chosen, Some("ctx-3.2"));
        assert_eq!(
            attempts,
            vec![
                [
                    WGL_CONTEXT_MAJOR_VERSION_ARB,
                    4,
                    WGL_CONTEXT_MINOR_VERSION_ARB,
                    5,
                    WGL_CONTEXT_FLAGS_ARB,
                    WGL_CONTEXT_DEBUG_BIT_ARB,
                    0,
                    WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
                    0,
                ],
                [
                    WGL_CONTEXT_MAJOR_VERSION_ARB,
                    3,
                    WGL_CONTEXT_MINOR_VERSION_ARB,
                    2,
                    WGL_CONTEXT_FLAGS_ARB,
                    WGL_CONTEXT_DEBUG_BIT_ARB,
                    0,
                    WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
                    0,
                ],
            ]
        );

        // Production path stops after 4.5 when 4.5 succeeds, requesting core profile when present.
        let mut first_only = Vec::new();
        let chosen = try_create_wgl_context(0, true, |attribs| {
            first_only.push(*attribs);
            Some("ctx-4.5")
        });
        assert_eq!(chosen, Some("ctx-4.5"));
        assert_eq!(
            first_only,
            vec![[
                WGL_CONTEXT_MAJOR_VERSION_ARB,
                4,
                WGL_CONTEXT_MINOR_VERSION_ARB,
                5,
                WGL_CONTEXT_FLAGS_ARB,
                0,
                WGL_CONTEXT_PROFILE_MASK_ARB,
                WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
                0,
            ]]
        );
    }
}
