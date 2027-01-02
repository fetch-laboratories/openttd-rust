/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared Linux x86-64 SDL 2 keyboard and text-input event writers included by both
//! standalone `rustc` preload crates (`openttd-gui-input` and `openttd-net-preload`).

/// Size of a Linux x86-64 `SDL_Event` union in bytes.
pub(crate) const SDL_EVENT_SIZE: usize = 56;
/// `SDL_KEYDOWN` (`SDL_events.h`).
pub(crate) const SDL_KEYDOWN: u32 = 0x300;
/// `SDL_KEYUP` (`SDL_events.h`).
pub(crate) const SDL_KEYUP: u32 = 0x301;
/// `SDL_TEXTINPUT` (`SDL_events.h`).
pub(crate) const SDL_TEXTINPUT: u32 = 0x303;
/// Maximum UTF-8 payload bytes per `SDL_TextInputEvent.text` (`char text[32]`, NUL-terminated).
pub(crate) const SDL_TEXTINPUT_MAX_BYTES: usize = 31;

/// Encode an `SDL_KEYDOWN` (`down = true`) or `SDL_KEYUP` (`down = false`) event.
pub(crate) fn encode_key_event(
    down: bool,
    scancode: u16,
    keycode: i32,
    modifiers: u16,
) -> [u8; SDL_EVENT_SIZE] {
    let mut bytes = [0_u8; SDL_EVENT_SIZE];
    let kind = if down { SDL_KEYDOWN } else { SDL_KEYUP };
    bytes[0..4].copy_from_slice(&kind.to_le_bytes());
    bytes[12] = u8::from(down);
    bytes[16..20].copy_from_slice(&u32::from(scancode).to_le_bytes());
    bytes[20..24].copy_from_slice(&keycode.to_le_bytes());
    bytes[24..26].copy_from_slice(&modifiers.to_le_bytes());
    bytes
}

/// Encode one NUL-terminated `SDL_TEXTINPUT` event (`text.len() <= SDL_TEXTINPUT_MAX_BYTES`).
pub(crate) fn encode_text_input_event(text: &str) -> [u8; SDL_EVENT_SIZE] {
    let mut bytes = [0_u8; SDL_EVENT_SIZE];
    bytes[0..4].copy_from_slice(&SDL_TEXTINPUT.to_le_bytes());
    let slice = text.as_bytes();
    let len = slice.len().min(SDL_TEXTINPUT_MAX_BYTES);
    bytes[12..12 + len].copy_from_slice(&slice[..len]);
    bytes
}
