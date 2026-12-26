/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The descriptions of windows (`WindowDesc` in `window_gui.h`): the list of them, the default
//! size of a window, and what the player keeps of each in `windows.cfg`.
//!
//! A description is a static of C++, which its constructor enters in the list and its destructor
//! takes out again. The safety contract is that of `window_gui.rs`; the constructors run before
//! `main`, one after the other.

use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::hotkeys::HotkeyListRecord;
use crate::industrytype::NativeVec;
use crate::ini::save_to_disk;
use crate::ini_type::IniLoadFile;
use crate::raw_field::record_accessors;
use crate::services::{ByteSpan, ffi_slice};
use crate::settings::{load_window_settings, save_window_settings};
use crate::settings_internal::WindowPreferences;
use crate::widget_type::NWidgetPart;
use crate::window_type::WindowClass;
use crate::zoom_func::scale_gui_trad;
use openttd_core::impl_enum_bitset;
use std::ptr::NonNull;

/// `WindowPosition`: how to position a newly opened window.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPosition(u8);

impl WindowPosition {
    /// Find a place automatically
    pub const WDP_AUTO: Self = Self(1);
    /// Center the window
    pub const WDP_CENTER: Self = Self(2);
    /// Align toward the toolbar
    pub const WDP_ALIGN_TOOLBAR: Self = Self(3);
    /// Manually align the window (so no automatic location finding)
    pub const WDP_MANUAL: Self = Self(0);
}

/// `WindowDefaultFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowDefaultFlags(u8);
impl_enum_bitset!(WindowDefaultFlags, WindowDefaultFlag, u8; test);

#[cfg(test)]
impl WindowDefaultFlags {
    /// No flag.
    pub(crate) const NONE: Self = Self(0);
}

/// `WindowDefaultFlag`: window default widget/window handling flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowDefaultFlag(u8);

impl WindowDefaultFlag {
    /// This window is used for construction; close it whenever changing company.
    pub const Construction: Self = Self(0);
    /// The window is a modal child of some other window, meaning the parent is 'inactive'
    pub const Modal: Self = Self(1);
    /// This window won't get focus/make any other window lose focus when click
    pub const NoFocus: Self = Self(2);
    /// This window can't be interactively closed
    pub const NoClose: Self = Self(3);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `WindowDesc`: high level window description.
    #[derive(Debug)]
    "OpenTTDWindowDesc" ["window_desc"] => pub struct WindowDesc {
        /// What the player keeps of the window.
        pub preferences: WindowPreferences => "OpenTTDWindowPreferences",
        /// Preferred position of the window.
        pub default_pos: WindowPosition => "WindowPosition",
        /// Flags.
        pub flags: WindowDefaultFlags => "WindowDefaultFlags",
        /// Class of the window
        pub cls: WindowClass => "WindowClass",
        /// Class of the parent window.
        pub parent_cls: WindowClass => "WindowClass",
        /// Preferred initial width of the window (pixels at 1x zoom).
        pub default_width_trad: i16,
        /// Preferred initial height of the window (pixels at 1x zoom).
        pub default_height_trad: i16,
        /// Key to store window defaults in `windows.cfg`. An empty string if nothing shall be
        /// stored.
        pub ini_key: ByteSpan => "OpenTTDByteSpan",
        /// Nested widget parts describing the window.
        pub nwid_parts: *const NWidgetPart => "const NWidgetPart *",
        /// How many parts there are.
        pub nwid_part_count: usize => "size_t",
        /// Hotkeys for the window.
        pub hotkeys: *const HotkeyListRecord => "const OpenTTDHotkeyList *",
    }
}

/// `_window_descs`: list of all descriptions.
static WINDOW_DESCS: GameState<NativeVec<WindowDescRef>> = GameState::new(NativeVec::new());

/// `_windows_file`: config file to store the descriptions.
static WINDOWS_FILE: GameState<Vec<u8>> = GameState::new(Vec::new());

/// A live description. It is a plain address, and each access is one field-sized load or store.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowDescRef(NonNull<WindowDesc>);

impl WindowDescRef {
    /// The description at an address, or none for null.
    pub(crate) const fn from_ptr(desc: *mut WindowDesc) -> Option<Self> {
        match NonNull::new(desc) {
            Some(desc) => Some(Self(desc)),
            None => None,
        }
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// Preferred position of the window.
        get default_pos: WindowPosition;
        /// Flags.
        get flags: WindowDefaultFlags;
        /// Class of the window
        get cls: WindowClass;
        /// Class of the parent window.
        get parent_cls: WindowClass;
        @private get hotkeys: *const HotkeyListRecord;
        @private get default_width_trad: i16;
        @private get default_height_trad: i16;
        @private get ini_key: ByteSpan;
        @private get nwid_parts: *const NWidgetPart;
        @private get nwid_part_count: usize;
    }

    record_accessors! {
        self => self.0.as_ptr(), preferences;
        /// Preferred stickyness.
        both pref_sticky, set_pref_sticky: bool;
        @private get pref_width: i16;
        /// Preferred width of the window. Zero if unset.
        set pref_width, set_pref_width: i16;
        @private get pref_height: i16;
        /// Preferred height of the window. Zero if unset.
        set pref_height, set_pref_height: i16;
    }

    /// `GetDefaultWidth`: determine default width of window, in pixels. This is either a stored
    /// user preferred size, or the built-in default.
    pub(crate) fn get_default_width(self) -> i16 {
        default_size(self.pref_width(), self.default_width_trad())
    }

    /// `GetDefaultHeight`: determine default height of window, in pixels. This is either a stored
    /// user preferred size, or the built-in default.
    pub(crate) fn get_default_height(self) -> i16 {
        default_size(self.pref_height(), self.default_height_trad())
    }

    /// The nested widget parts describing the window.
    #[expect(unsafe_code, reason = "borrows the parts of a description")]
    pub(crate) fn parts(self) -> &'static [NWidgetPart] {
        // SAFETY: The constructor stored the span of a static table.
        unsafe { ffi_slice(self.nwid_parts(), self.nwid_part_count()) }
    }

    /// `w->window_desc->hotkeys->CheckMatch(keycode)`: the hotkey of the window that a keycode
    /// matches, or -1, also for a window without hotkeys.
    #[expect(unsafe_code, reason = "borrows the list of a description")]
    pub(crate) fn check_match(self, keycode: u16) -> i32 {
        // SAFETY: The constructor stored null or the address of a static.
        unsafe { self.hotkeys().as_ref() }.map_or(-1, |hotkeys| hotkeys.check_match(keycode))
    }

    /// The key to store window defaults, or an empty string if nothing shall be stored.
    #[expect(unsafe_code, reason = "borrows the key of a description")]
    fn key(self) -> &'static [u8] {
        // SAFETY: The constructor stored the bytes of a string literal.
        unsafe { self.ini_key().bytes() }
    }

    /// The members that `windows.cfg` keeps.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    fn preferences(self) -> *mut WindowPreferences {
        // SAFETY: The module's contract; naming the member forms no reference.
        unsafe { &raw mut (*self.0.as_ptr()).preferences }
    }
}

/// The size that the user prefers, or else the scaled built-in default, as an `int16_t` holds it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original returns the scaled int as int16_t"
)]
fn default_size(preferred: i16, traditional: i16) -> i16 {
    if preferred == 0 {
        scale_gui_trad(traditional.into()) as i16
    } else {
        preferred
    }
}

/// The descriptions with a key, in the order of the list.
#[expect(unsafe_code, reason = "copies the module's list")]
fn stored_descs() -> Vec<WindowDescRef> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    let descs = unsafe { &*WINDOW_DESCS.get() }.iter().copied();
    descs.filter(|wd| !wd.key().is_empty()).collect()
}

/// `_windows_file`.
#[expect(unsafe_code, reason = "copies the module's static")]
fn windows_file() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*WINDOWS_FILE.get() }.clone()
}

/// Name `_windows_file`.
#[expect(unsafe_code, reason = "stores to the module's static")]
pub(crate) fn set_windows_file(name: Vec<u8>) {
    // SAFETY: The module's contract; the borrow ends with the store.
    unsafe { *WINDOWS_FILE.get() = name };
}

/// `WindowDesc::LoadFromConfig`: load all settings of descriptions from `_windows_file`.
fn load_from_config() {
    let ini = IniLoadFile::from_disk(&windows_file(), Subdirectory::NO_DIRECTORY);
    for wd in stored_descs() {
        load_window_settings(&ini, wd.key(), wd.preferences());
    }
}

/// `WindowDesc::SaveToConfig`: save all settings of descriptions to `_windows_file`.
#[expect(unsafe_code, reason = "sorts the module's list")]
fn save_to_config() {
    // Sort the stuff to get a nice ini file on first write
    // SAFETY: The module's contract; the borrow ends with the call.
    unsafe { &mut *WINDOW_DESCS.get() }.sort_by_key(|wd| wd.key());

    let file = windows_file();
    let mut ini = IniLoadFile::from_disk(&file, Subdirectory::NO_DIRECTORY);
    for wd in stored_descs() {
        save_window_settings(&mut ini, wd.key(), wd.preferences());
    }
    save_to_disk(&ini, &file);
}

/// The end of the constructor of `WindowDesc`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that changes the module's list")]
pub extern "C" fn openttd_rust_window_desc_register(desc: WindowDescRef) {
    // SAFETY: The module's contract; the borrow ends with the call.
    unsafe { &mut *WINDOW_DESCS.get() }.push(desc);
}

/// The destructor of `WindowDesc`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that changes the module's list")]
pub extern "C" fn openttd_rust_window_desc_unregister(desc: WindowDescRef) {
    // SAFETY: The module's contract; the borrow ends with the call.
    unsafe { &mut *WINDOW_DESCS.get() }.edit(|descs| descs.retain(|wd| *wd != desc));
}

/// `*_window_descs`, for the tests of the descriptions.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_descs() -> *const NativeVec<WindowDescRef> {
    WINDOW_DESCS.get()
}

/// `WindowDesc::GetDefaultWidth`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_desc_get_default_width(desc: WindowDescRef) -> i16 {
    desc.get_default_width()
}

/// `WindowDesc::GetDefaultHeight`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_desc_get_default_height(desc: WindowDescRef) -> i16 {
    desc.get_default_height()
}

/// `WindowDesc::LoadFromConfig`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_desc_load_from_config() {
    load_from_config();
}

/// `WindowDesc::SaveToConfig`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_desc_save_to_config() {
    save_to_config();
}
