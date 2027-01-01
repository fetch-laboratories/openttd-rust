/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared SDL2 library declarations (`SDL.h`) for the sound driver ([`crate::sdl2_s`]), the video
//! drivers ([`crate::sdl2_v`], [`crate::sdl2_default_v`], [`crate::sdl2_opengl_v`]), the Unix
//! clipboard ([`crate::unix`]), and the library survey ([`crate::survey`]).
//!
//! The feature `sdl2` builds this module, and `CMake` sets it where it finds the library.
//! `src/rust/services_constants.cpp` checks the constants and record layouts here against `SDL.h`.
//!
//! Every SDL call uses the library's own symbol so the preloaded `openttd-gui-input` harness
//! library intercepts it at the same boundary as the original C++ drivers.

use std::ffi::{CStr, c_char, c_int, c_void};

/// `SDL_INIT_AUDIO`.
pub(crate) const SDL_INIT_AUDIO: u32 = 0x10;
/// `SDL_INIT_VIDEO`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_INIT_VIDEO: u32 = 0x20;
/// `SDL_INIT_EVERYTHING`.
pub(crate) const SDL_INIT_EVERYTHING: u32 = 0xF231;

/// `AUDIO_S16SYS`.
pub(crate) const AUDIO_S16SYS: u16 = if cfg!(target_endian = "little") {
    0x8010
} else {
    0x9010
};
/// `SDL_AUDIO_ALLOW_FREQUENCY_CHANGE`.
pub(crate) const SDL_AUDIO_ALLOW_FREQUENCY_CHANGE: c_int = 1;

#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_FALSE: c_int = 0;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_TRUE: c_int = 1;

/// `SDL_WindowFlags`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOW_FULLSCREEN: u32 = 0x1;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_WINDOW_OPENGL: u32 = 0x2;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOW_SHOWN: u32 = 0x4;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOW_RESIZABLE: u32 = 0x20;

/// `SDL_WINDOWPOS_UNDEFINED`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWPOS_UNDEFINED: c_int = 0x1FFF_0000;

/// `SDL_HINT_APP_NAME`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_HINT_APP_NAME: &CStr = c"SDL_APP_NAME";
/// `SDL_HINT_MOUSE_AUTO_CAPTURE`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_HINT_MOUSE_AUTO_CAPTURE: &CStr = c"SDL_MOUSE_AUTO_CAPTURE";

/// `SDL_EventType`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_QUIT: u32 = 0x100;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWEVENT: u32 = 0x200;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_KEYDOWN: u32 = 0x300;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_TEXTINPUT: u32 = 0x303;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_MOUSEMOTION: u32 = 0x400;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_MOUSEBUTTONUP: u32 = 0x402;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_MOUSEWHEEL: u32 = 0x403;

/// `SDL_WindowEventID`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWEVENT_EXPOSED: u8 = 3;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWEVENT_SIZE_CHANGED: u8 = 6;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWEVENT_ENTER: u8 = 10;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_WINDOWEVENT_LEAVE: u8 = 11;

/// `SDL_eventaction::SDL_GETEVENT`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_GETEVENT: c_int = 2;

/// `SDL_BUTTON_*`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_BUTTON_LEFT: u8 = 1;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_BUTTON_RIGHT: u8 = 3;

/// `SDL_Keymod`.
#[cfg(not(openttd_dedicated))]
pub(crate) const KMOD_SHIFT: u32 = 0x0003;
#[cfg(not(openttd_dedicated))]
pub(crate) const KMOD_CTRL: u32 = 0x00C0;
#[cfg(not(openttd_dedicated))]
pub(crate) const KMOD_ALT: u32 = 0x0300;
#[cfg(not(openttd_dedicated))]
pub(crate) const KMOD_GUI: u32 = 0x0C00;

/// `SDL_Scancode`.
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_TAB: usize = 43;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_GRAVE: c_int = 53;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_RIGHT: usize = 79;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_LEFT: usize = 80;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_DOWN: usize = 81;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDL_SCANCODE_UP: usize = 82;

/// `SDL_Keycode` (`SDLK_*`).
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_RETURN: i32 = 0x0D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_ESCAPE: i32 = 0x1B;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_BACKSPACE: i32 = 0x08;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_TAB: i32 = 0x09;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_SPACE: i32 = 0x20;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_QUOTE: i32 = 0x27;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_COMMA: i32 = 0x2C;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_MINUS: i32 = 0x2D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_PERIOD: i32 = 0x2E;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_SLASH: i32 = 0x2F;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_0: i32 = 0x30;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_9: i32 = 0x39;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_SEMICOLON: i32 = 0x3B;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_EQUALS: i32 = 0x3D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_LEFTBRACKET: i32 = 0x5B;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_BACKSLASH: i32 = 0x5C;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_RIGHTBRACKET: i32 = 0x5D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_A: i32 = 0x61;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_F: i32 = 0x66;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_Z: i32 = 0x7A;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_DELETE: i32 = 0x7F;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_F1: i32 = 0x4000_003A;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_F12: i32 = 0x4000_0045;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_PAUSE: i32 = 0x4000_0048;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_INSERT: i32 = 0x4000_0049;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_HOME: i32 = 0x4000_004A;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_PAGEUP: i32 = 0x4000_004B;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_END: i32 = 0x4000_004D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_PAGEDOWN: i32 = 0x4000_004E;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_RIGHT: i32 = 0x4000_004F;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_LEFT: i32 = 0x4000_0050;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_DOWN: i32 = 0x4000_0051;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_UP: i32 = 0x4000_0052;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_DIVIDE: i32 = 0x4000_0054;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_MULTIPLY: i32 = 0x4000_0055;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_MINUS: i32 = 0x4000_0056;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_PLUS: i32 = 0x4000_0057;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_ENTER: i32 = 0x4000_0058;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_1: i32 = 0x4000_0059;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_2: i32 = 0x4000_005A;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_3: i32 = 0x4000_005B;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_4: i32 = 0x4000_005C;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_5: i32 = 0x4000_005D;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_6: i32 = 0x4000_005E;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_7: i32 = 0x4000_005F;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_8: i32 = 0x4000_0060;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_9: i32 = 0x4000_0061;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_0: i32 = 0x4000_0062;
#[cfg(not(openttd_dedicated))]
pub(crate) const SDLK_KP_PERIOD: i32 = 0x4000_0063;

/// `SDL_GLattr` and `SDL_GLprofile` / `SDL_GLcontextFlag`.
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_RED_SIZE: c_int = 0;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_GREEN_SIZE: c_int = 1;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_BLUE_SIZE: c_int = 2;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_DEPTH_SIZE: c_int = 6;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_ACCELERATED_VISUAL: c_int = 15;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_CONTEXT_FLAGS: c_int = 20;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_CONTEXT_PROFILE_MASK: c_int = 21;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_CONTEXT_PROFILE_CORE: c_int = 0x1;
#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
pub(crate) const SDL_GL_CONTEXT_DEBUG_FLAG: c_int = 0x1;

/// `(SDL_MAJOR_VERSION << 16) | (SDL_MINOR_VERSION << 8) | SDL_PATCHLEVEL` of the header the
/// game is built with, which `CMake` reads. A check that links nothing has 0.
#[cfg(not(openttd_dedicated))]
const HEADER_VERSION: u32 =
    if let Ok(version) = u32::from_str_radix(env!("OPENTTD_SDL2_VERSION"), 10) {
        version
    } else {
        const fn invalid_sdl2_version(i: usize) -> u32 {
            [0][i]
        }
        invalid_sdl2_version(1)
    };

/// Compare a packed `(major << 16) | (minor << 8) | patch` header version against `(major, minor, patch)`.
#[cfg(not(openttd_dedicated))]
const fn packed_version_at_least(packed: u32, major: u8, minor: u8, patch: u8) -> bool {
    packed >= (((major as u32) << 16) | ((minor as u32) << 8) | (patch as u32))
}

/// `SDL_VERSION_ATLEAST(major, minor, patch)` against the build's `SDL_version.h`.
#[cfg(not(openttd_dedicated))]
pub(crate) const fn version_at_least(major: u8, minor: u8, patch: u8) -> bool {
    packed_version_at_least(HEADER_VERSION, major, minor, patch)
}

/// Whether `SDL_HINT_APP_NAME` was defined in the build's `SDL_hints.h`.
#[cfg(not(openttd_dedicated))]
pub(crate) const HAS_HINT_APP_NAME: bool =
    matches!(env!("OPENTTD_SDL2_HAS_HINT_APP_NAME").as_bytes(), b"1");

/// Whether `SDL_HINT_MOUSE_AUTO_CAPTURE` was defined in the build's `SDL_hints.h`.
#[cfg(not(openttd_dedicated))]
pub(crate) const HAS_HINT_MOUSE_AUTO_CAPTURE: bool = matches!(
    env!("OPENTTD_SDL2_HAS_HINT_MOUSE_AUTO_CAPTURE").as_bytes(),
    b"1"
);

/// Whether the runtime SDL2 library (`SDL_GetVersion`) is at least `(major, minor, patch)`.
#[cfg(not(openttd_dedicated))]
pub(crate) fn runtime_version_at_least(major: u8, minor: u8, patch: u8) -> bool {
    let [rt_major, rt_minor, rt_patch] = version();
    let packed = (u32::from(rt_major) << 16) | (u32::from(rt_minor) << 8) | u32::from(rt_patch);
    packed_version_at_least(packed, major, minor, patch)
}

/// `SDL_AudioCallback`.
pub(crate) type AudioCallback = unsafe extern "C" fn(*mut c_void, *mut u8, c_int);

/// `SDL_AudioSpec`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct AudioSpec {
    pub(crate) freq: c_int,
    pub(crate) format: u16,
    pub(crate) channels: u8,
    pub(crate) silence: u8,
    pub(crate) samples: u16,
    pub(crate) padding: u16,
    pub(crate) size: u32,
    pub(crate) callback: Option<AudioCallback>,
    pub(crate) userdata: *mut c_void,
}

/// Opaque `SDL_Window`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) struct Window {
    _private: [u8; 0],
}

/// Opaque `SDL_PixelFormat`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) struct PixelFormat {
    _private: [u8; 0],
}

/// Opaque `SDL_Palette`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) struct Palette {
    _private: [u8; 0],
}

/// Opaque `SDL_RWops`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) struct RWops {
    _private: [u8; 0],
}

/// Leading accessed fields of `SDL_Surface` (allocated and owned by SDL).
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) struct Surface {
    /// `SDL_Surface::flags` (unread).
    _reserved: u32,
    pub(crate) format: *const PixelFormat,
    pub(crate) w: c_int,
    pub(crate) h: c_int,
    pub(crate) pitch: c_int,
    pub(crate) pixels: *mut c_void,
}

/// `SDL_Color`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Color {
    pub(crate) r: u8,
    pub(crate) g: u8,
    pub(crate) b: u8,
    pub(crate) a: u8,
}

/// `SDL_Rect`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Rect {
    pub(crate) x: c_int,
    pub(crate) y: c_int,
    pub(crate) w: c_int,
    pub(crate) h: c_int,
}

/// `SDL_DisplayMode`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct DisplayMode {
    pub(crate) format: u32,
    pub(crate) w: c_int,
    pub(crate) h: c_int,
    pub(crate) refresh_rate: c_int,
    pub(crate) driverdata: *mut c_void,
}

#[cfg(not(openttd_dedicated))]
impl Default for DisplayMode {
    fn default() -> Self {
        Self {
            format: 0,
            w: 0,
            h: 0,
            refresh_rate: 0,
            driverdata: std::ptr::null_mut(),
        }
    }
}

/// `SDL_Keysym`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Keysym {
    pub(crate) scancode: c_int,
    pub(crate) sym: i32,
    pub(crate) mod_: u16,
    pub(crate) unused: u32,
}

/// `SDL_WindowEvent`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WindowEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) event: u8,
    pub(crate) padding1: u8,
    pub(crate) padding2: u8,
    pub(crate) padding3: u8,
    pub(crate) data1: i32,
    pub(crate) data2: i32,
}

/// `SDL_KeyboardEvent`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct KeyboardEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) state: u8,
    pub(crate) repeat: u8,
    pub(crate) padding2: u8,
    pub(crate) padding3: u8,
    pub(crate) keysym: Keysym,
}

/// `SDL_TextInputEvent`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct TextInputEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) text: [c_char; 32],
}

/// `SDL_MouseMotionEvent`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MouseMotionEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) which: u32,
    pub(crate) state: u32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) xrel: i32,
    pub(crate) yrel: i32,
}

/// `SDL_MouseButtonEvent`.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MouseButtonEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) which: u32,
    pub(crate) button: u8,
    pub(crate) state: u8,
    pub(crate) clicks: u8,
    pub(crate) padding1: u8,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

/// `SDL_MouseWheelEvent` (through `preciseX`/`preciseY`, added in SDL 2.0.18).
#[cfg(not(openttd_dedicated))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MouseWheelEvent {
    pub(crate) r#type: u32,
    pub(crate) timestamp: u32,
    pub(crate) window_id: u32,
    pub(crate) which: u32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    _wheel_direction: u32,
    pub(crate) precise_x: f32,
    pub(crate) precise_y: f32,
}

/// `SDL_Event`: pointer-aligned 56-byte union matching SDL 2's ABI.
#[cfg(not(openttd_dedicated))]
#[repr(C)]
pub(crate) union Event {
    pub(crate) r#type: u32,
    pub(crate) window: WindowEvent,
    pub(crate) key: KeyboardEvent,
    pub(crate) text: TextInputEvent,
    pub(crate) motion: MouseMotionEvent,
    pub(crate) button: MouseButtonEvent,
    pub(crate) wheel: MouseWheelEvent,
    _align: *mut c_void,
    padding: [u8; 56],
}

// `services_constants.cpp` checks the same numbers against the library's header.
#[cfg(not(openttd_dedicated))]
const _: [(); 1] = [(); (size_of::<Color>() == 4
    && align_of::<Color>() == 1
    && std::mem::offset_of!(Color, r) == 0
    && std::mem::offset_of!(Color, g) == 1
    && std::mem::offset_of!(Color, b) == 2
    && std::mem::offset_of!(Color, a) == 3
    && size_of::<Rect>() == 16
    && align_of::<Rect>() == 4
    && std::mem::offset_of!(Rect, x) == 0
    && std::mem::offset_of!(Rect, y) == 4
    && std::mem::offset_of!(Rect, w) == 8
    && std::mem::offset_of!(Rect, h) == 12
    && size_of::<Event>() == 56
    && align_of::<Event>() == align_of::<*mut c_void>()
    && std::mem::offset_of!(WindowEvent, event) == 12
    && std::mem::offset_of!(WindowEvent, data1) == 16
    && std::mem::offset_of!(WindowEvent, data2) == 20
    && std::mem::offset_of!(KeyboardEvent, repeat) == 13
    && std::mem::offset_of!(KeyboardEvent, keysym) == 16
    && std::mem::offset_of!(Keysym, scancode) == 0
    && std::mem::offset_of!(Keysym, sym) == 4
    && std::mem::offset_of!(Keysym, mod_) == 8
    && std::mem::offset_of!(TextInputEvent, text) == 12
    && std::mem::offset_of!(MouseMotionEvent, x) == 20
    && std::mem::offset_of!(MouseMotionEvent, y) == 24
    && std::mem::offset_of!(MouseButtonEvent, button) == 16
    && std::mem::offset_of!(MouseWheelEvent, x) == 16
    && std::mem::offset_of!(MouseWheelEvent, y) == 20
    && std::mem::offset_of!(MouseWheelEvent, precise_x) == 28
    && std::mem::offset_of!(MouseWheelEvent, precise_y) == 32) as usize];

#[cfg(target_pointer_width = "64")]
const _: [(); 1] = [(); (size_of::<AudioSpec>() == 32
    && align_of::<AudioSpec>() == 8
    && std::mem::offset_of!(AudioSpec, freq) == 0
    && std::mem::offset_of!(AudioSpec, format) == 4
    && std::mem::offset_of!(AudioSpec, channels) == 6
    && std::mem::offset_of!(AudioSpec, samples) == 8
    && std::mem::offset_of!(AudioSpec, size) == 12
    && std::mem::offset_of!(AudioSpec, callback) == 16
    && std::mem::offset_of!(AudioSpec, userdata) == 24) as usize];

#[cfg(target_pointer_width = "32")]
const _: [(); 1] = [(); (size_of::<AudioSpec>() == 24
    && align_of::<AudioSpec>() == 4
    && std::mem::offset_of!(AudioSpec, freq) == 0
    && std::mem::offset_of!(AudioSpec, format) == 4
    && std::mem::offset_of!(AudioSpec, channels) == 6
    && std::mem::offset_of!(AudioSpec, samples) == 8
    && std::mem::offset_of!(AudioSpec, size) == 12
    && std::mem::offset_of!(AudioSpec, callback) == 16
    && std::mem::offset_of!(AudioSpec, userdata) == 20) as usize];

#[cfg(all(target_pointer_width = "64", not(openttd_dedicated)))]
const _: [(); 1] = [(); (size_of::<DisplayMode>() == 24
    && align_of::<DisplayMode>() == 8
    && std::mem::offset_of!(DisplayMode, format) == 0
    && std::mem::offset_of!(DisplayMode, w) == 4
    && std::mem::offset_of!(DisplayMode, h) == 8
    && std::mem::offset_of!(DisplayMode, refresh_rate) == 12
    && std::mem::offset_of!(DisplayMode, driverdata) == 16
    && std::mem::offset_of!(Surface, format) == 8
    && std::mem::offset_of!(Surface, w) == 16
    && std::mem::offset_of!(Surface, h) == 20
    && std::mem::offset_of!(Surface, pitch) == 24
    && std::mem::offset_of!(Surface, pixels) == 32) as usize];

#[cfg(all(target_pointer_width = "32", not(openttd_dedicated)))]
const _: [(); 1] = [(); (size_of::<DisplayMode>() == 20
    && align_of::<DisplayMode>() == 4
    && std::mem::offset_of!(DisplayMode, format) == 0
    && std::mem::offset_of!(DisplayMode, w) == 4
    && std::mem::offset_of!(DisplayMode, h) == 8
    && std::mem::offset_of!(DisplayMode, refresh_rate) == 12
    && std::mem::offset_of!(DisplayMode, driverdata) == 16
    && std::mem::offset_of!(Surface, format) == 4
    && std::mem::offset_of!(Surface, w) == 8
    && std::mem::offset_of!(Surface, h) == 12
    && std::mem::offset_of!(Surface, pitch) == 16
    && std::mem::offset_of!(Surface, pixels) == 20) as usize];

/// The library's functions.
macro_rules! sdl_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the SDL library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

sdl_functions! {
    pub(crate) fn SDL_CloseAudio();
    pub(crate) fn SDL_GetError() -> *const c_char;
    pub(crate) fn SDL_GetVersion(ver: *mut [u8; 3]);
    pub(crate) fn SDL_Init(flags: u32) -> c_int;
    pub(crate) fn SDL_InitSubSystem(flags: u32) -> c_int;
    pub(crate) fn SDL_OpenAudioDevice(
        device: *const c_char,
        iscapture: c_int,
        desired: *const AudioSpec,
        obtained: *mut AudioSpec,
        allowed_changes: c_int,
    ) -> u32;
    pub(crate) fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int);
    pub(crate) fn SDL_Quit();
    pub(crate) fn SDL_QuitSubSystem(flags: u32);
    pub(crate) fn SDL_WasInit(flags: u32) -> u32;
}

#[cfg(unix)]
sdl_functions! {
    pub(crate) fn SDL_HasClipboardText() -> c_int;
    pub(crate) fn SDL_GetClipboardText() -> *mut c_char;
    pub(crate) fn SDL_free(mem: *mut c_void);
}

#[cfg(not(openttd_dedicated))]
sdl_functions! {
    pub(crate) fn SDL_AllocPalette(ncolors: c_int) -> *mut Palette;
    pub(crate) fn SDL_CreateRGBSurface(
        flags: u32,
        width: c_int,
        height: c_int,
        depth: c_int,
        rmask: u32,
        gmask: u32,
        bmask: u32,
        amask: u32,
    ) -> *mut Surface;
    pub(crate) fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut Window;
    pub(crate) fn SDL_FreeSurface(surface: *mut Surface);
    pub(crate) fn SDL_GetCurrentDisplayMode(
        display_index: c_int,
        mode: *mut DisplayMode,
    ) -> c_int;
    pub(crate) fn SDL_GetCurrentVideoDriver() -> *const c_char;
    pub(crate) fn SDL_GetDisplayBounds(display_index: c_int, rect: *mut Rect) -> c_int;
    pub(crate) fn SDL_GetDisplayMode(
        display_index: c_int,
        mode_index: c_int,
        mode: *mut DisplayMode,
    ) -> c_int;
    pub(crate) fn SDL_GetGlobalMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    pub(crate) fn SDL_GetKeyFromName(name: *const c_char) -> i32;
    pub(crate) fn SDL_GetKeyboardState(numkeys: *mut c_int) -> *const u8;
    pub(crate) fn SDL_GetModState() -> u32;
    pub(crate) fn SDL_GetNumDisplayModes(display_index: c_int) -> c_int;
    pub(crate) fn SDL_GetNumVideoDisplays() -> c_int;
    pub(crate) fn SDL_GetScancodeFromKey(key: i32) -> c_int;
    pub(crate) fn SDL_GetWindowDisplayIndex(window: *mut Window) -> c_int;
    pub(crate) fn SDL_GetWindowSize(window: *mut Window, w: *mut c_int, h: *mut c_int);
    pub(crate) fn SDL_GetWindowSurface(window: *mut Window) -> *mut Surface;
    pub(crate) fn SDL_LoadBMP_RW(src: *mut RWops, freesrc: c_int) -> *mut Surface;
    pub(crate) fn SDL_MapRGB(format: *const PixelFormat, r: u8, g: u8, b: u8) -> u32;
    pub(crate) fn SDL_PeepEvents(
        events: *mut Event,
        numevents: c_int,
        action: c_int,
        min_type: u32,
        max_type: u32,
    ) -> c_int;
    pub(crate) fn SDL_PollEvent(event: *mut Event) -> c_int;
    pub(crate) fn SDL_RWFromFile(file: *const c_char, mode: *const c_char) -> *mut RWops;
    pub(crate) fn SDL_SetColorKey(surface: *mut Surface, flag: c_int, key: u32) -> c_int;
    pub(crate) fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    pub(crate) fn SDL_SetPaletteColors(
        palette: *mut Palette,
        colors: *const Color,
        firstcolor: c_int,
        ncolors: c_int,
    ) -> c_int;
    pub(crate) fn SDL_SetRelativeMouseMode(enabled: c_int) -> c_int;
    pub(crate) fn SDL_SetSurfacePalette(surface: *mut Surface, palette: *mut Palette) -> c_int;
    pub(crate) fn SDL_SetWindowFullscreen(window: *mut Window, flags: u32) -> c_int;
    pub(crate) fn SDL_SetWindowIcon(window: *mut Window, icon: *mut Surface);
    pub(crate) fn SDL_SetWindowSize(window: *mut Window, w: c_int, h: c_int);
    pub(crate) fn SDL_ShowCursor(toggle: c_int) -> c_int;
    pub(crate) fn SDL_StartTextInput();
    pub(crate) fn SDL_StopTextInput();
    pub(crate) fn SDL_UpdateWindowSurfaceRects(
        window: *mut Window,
        rects: *const Rect,
        numrects: c_int,
    ) -> c_int;
    pub(crate) fn SDL_UpperBlit(
        src: *mut Surface,
        srcrect: *const Rect,
        dst: *mut Surface,
        dstrect: *mut Rect,
    ) -> c_int;
    pub(crate) fn SDL_WarpMouseInWindow(window: *mut Window, x: c_int, y: c_int);
}

#[cfg(all(feature = "opengl", not(openttd_dedicated)))]
sdl_functions! {
    pub(crate) fn SDL_GL_CreateContext(window: *mut Window) -> *mut c_void;
    pub(crate) fn SDL_GL_DeleteContext(context: *mut c_void);
    pub(crate) fn SDL_GL_GetProcAddress(proc: *const c_char) -> *mut c_void;
    pub(crate) fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    pub(crate) fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int;
    pub(crate) fn SDL_GL_SwapWindow(window: *mut Window);
}

/// `SDL_GetVersion`: the version of the installed library, the members of `SDL_version`.
#[expect(unsafe_code, reason = "an SDL call over a local record")]
pub(crate) fn version() -> [u8; 3] {
    let mut sdl2_v = [0; 3];
    // SAFETY: The record is three bytes, which the call fills.
    unsafe { SDL_GetVersion(&raw mut sdl2_v) };
    sdl2_v
}

/// `SDL_GetError`: copy the library's current thread-local error message.
#[expect(unsafe_code, reason = "copies SDL's current error string")]
pub(crate) fn get_error() -> Vec<u8> {
    // SAFETY: `SDL_GetError` always returns a valid NUL-terminated string until the next SDL error.
    unsafe { CStr::from_ptr(SDL_GetError()) }
        .to_bytes()
        .to_vec()
}

/// `SDL_LoadBMP(file)` macro (`SDL_surface.h`): `SDL_LoadBMP_RW(SDL_RWFromFile(file, "rb"), 1)`.
///
/// # Safety
/// `file` is a valid NUL-terminated C string.
#[cfg(not(openttd_dedicated))]
#[expect(unsafe_code, reason = "calls the SDL_LoadBMP macro expansion")]
pub(crate) unsafe fn load_bmp(file: *const c_char) -> *mut Surface {
    // SAFETY: `file` is NUL-terminated and `"rb"` is a static NUL-terminated mode string.
    unsafe { SDL_LoadBMP_RW(SDL_RWFromFile(file, c"rb".as_ptr()), 1) }
}
