/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `textbuf_gui.h`: the flags of the window that asks for a text, the questions, and the layouts of
//! the on-screen keyboard. The windows are in `misc_gui.rs` and `osk_gui.rs` of `openttd-gui`.
//!
//! The game-state mutex serializes every access to the layouts, and a view of a string ends before
//! the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::strings_type::EncodedString;
use crate::window::installed::rust_windows;
use crate::window_gui::WindowRef;
use crate::window_openers::openers;
use openttd_core::impl_enum_bitset;
use std::ffi::c_void;
use std::ptr::NonNull;

/// `QueryStringFlag`: flags used in `ShowQueryString()` call.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryStringFlag(u8);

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
impl_enum_bitset!(QueryStringFlags, QueryStringFlag, u8; EMPTY, set, test);

/// What a question calls when it closes, with its parent and whether the player said yes. Its owner
/// declares it in a `static`, as [`QueryCallbackProc`] tells two by their addresses.
#[derive(Debug)]
pub struct QueryCallback(pub fn(WindowRef, bool));

/// The address of a `QueryCallbackProc` of C++, which can be called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeQueryCallback(NonNull<c_void>);

impl NativeQueryCallback {
    /// The callback that C++ passes, or `None` for null.
    ///
    /// # Safety
    /// `proc` is null, or the address of a function of the type `QueryCallbackProc`.
    #[expect(unsafe_code, reason = "the caller vouches for the function's type")]
    #[must_use]
    pub const unsafe fn from_ptr(proc: *mut c_void) -> Option<Self> {
        match NonNull::new(proc) {
            Some(proc) => Some(Self(proc)),
            None => None,
        }
    }
}

/// `QueryCallbackProc *`: callback procedure for the [`show_query`] method.
#[derive(Clone, Copy, Debug)]
pub enum QueryCallbackProc {
    /// That of a C++ window.
    Native(NativeQueryCallback),
    /// That of a Rust window, or of the core.
    Rust(&'static QueryCallback),
}

impl PartialEq for QueryCallbackProc {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Native(a), Self::Native(b)) => a == b,
            (Self::Rust(a), Self::Rust(b)) => std::ptr::eq(a, b),
            _ => false,
        }
    }
}

impl QueryCallbackProc {
    /// Call it.
    pub fn call(self, parent: WindowRef, confirmed: bool) {
        match self {
            Self::Native(proc) => {
                // `NativeQueryCallback::from_ptr` had a function of this type.
                (openers().query_callback)(proc.0.as_ptr(), parent.as_ptr(), confirmed);
            }
            Self::Rust(callback) => (callback.0)(parent, confirmed),
        }
    }
}

/// `ShowQuery`: show a confirmation window with standard 'yes' and 'no' buttons. The window is
/// aligned to the centre of its parent.
///
/// `caption` is the string shown as window caption, and `message` the one that will be shown for the
/// window. `parent` is the parent window; if there is none the parent becomes the main window.
/// `callback` gets the answer, and `focus` is whether the window should be focussed.
pub fn show_query(
    caption: EncodedString,
    message: EncodedString,
    parent: Option<WindowRef>,
    callback: Option<QueryCallbackProc>,
    focus: bool,
) {
    (rust_windows().show_query)(caption, message, parent, callback, focus);
}

/// The number of 'characters' on the on-screen keyboard.
pub const OSK_KEYBOARD_ENTRIES: usize = 50;

/// `_keyboard_opt`: the characters of the keyboard, without and with caps lock.
///
/// The number of characters has to be [`OSK_KEYBOARD_ENTRIES`]. However, these have to be UTF-8
/// encoded, which means up to 4 bytes per character.
pub(crate) static KEYBOARD_OPT: GameState<[NativeVec<u8>; 2]> =
    GameState::new([NativeVec::new(), NativeVec::new()]);

/// `_keyboard_opt`: a copy of both layouts.
#[expect(unsafe_code, reason = "reads the module's static")]
#[must_use]
pub fn keyboard_opt() -> [Vec<u8>; 2] {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*KEYBOARD_OPT.get() }
        .each_ref()
        .map(|layout| layout.to_vec())
}
