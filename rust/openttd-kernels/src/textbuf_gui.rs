/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `textbuf_gui.h`: the layouts of the on-screen keyboard, which `osk_gui.cpp` reads.
//!
//! C++ reads and writes them in place. The game-state mutex serializes every access, and a view of
//! a string ends before the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use crate::string_type::CharSetFilter;
use crate::strings_type::StringID;
use crate::window_gui::WindowRef;
use crate::window_openers::openers;
use openttd_core::impl_enum_bitset;

/// `QueryStringFlag`: flags used in `ShowQueryString()` call.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(dead_code, reason = "#1508 to #1519: the windows that ask for a text")]
pub struct QueryStringFlag(u8);

#[expect(dead_code, reason = "#1508 to #1519: the windows that ask for a text")]
impl QueryStringFlag {
    /// return success even when the text didn't change
    pub const AcceptUnchanged: Self = Self(0);
    /// enable the 'Default' button ("\0" is returned)
    pub const EnableDefault: Self = Self(1);
    /// the length of the string is counted in characters
    pub const LengthIsInChars: Self = Self(2);
    /// enable the 'Move' button
    pub const EnableMove: Self = Self(3);
}

/// `QueryStringFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryStringFlags(u8);
impl_enum_bitset!(QueryStringFlags, QueryStringFlag, u8; EMPTY, set);

/// `ShowQueryString`: show a query popup window with a textbox in it. `parent` gets the text as
/// `on_query_text_finished(Some(text))`, or `None` if the player cancels.
///
/// `str` is the text shown in the textbox, `caption` the text shown in the caption of the window,
/// `maxsize` the maximum size in bytes or characters (including terminating '\0') depending on the
/// flags, and `afilter` filters out unwanted character input.
#[expect(dead_code, reason = "#1508 to #1519: the windows that ask for a text")]
pub(crate) fn show_query_string(
    str: &[u8],
    caption: StringID,
    maxsize: u32,
    parent: WindowRef,
    afilter: CharSetFilter,
    flags: QueryStringFlags,
) {
    let str = ByteSpan::of(str);
    (openers().show_query_string)(str, caption, maxsize, parent.as_ptr(), afilter, flags);
}

/// `_keyboard_opt`: the characters of the keyboard, without and with caps lock.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_keyboard_opt")]
pub(crate) static KEYBOARD_OPT: GameState<[NativeVec<u8>; 2]> =
    GameState::new([NativeVec::new(), NativeVec::new()]);
