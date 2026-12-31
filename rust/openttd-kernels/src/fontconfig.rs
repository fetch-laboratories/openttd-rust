/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed Fontconfig library, through its C functions.
//!
//! The feature `fontconfig` builds this module, and `CMake` sets it where it finds the library.
//!
//! Safety contract: a type of this module that owns a handle has it from its constructor to its
//! drop, and only the type passes it to Fontconfig. A null configuration is the current one.

use crate::services::ffi_slice;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};

/// `FC_FAMILY`.
pub(crate) const FC_FAMILY: &CStr = c"family";
/// `FC_STYLE`.
pub(crate) const FC_STYLE: &CStr = c"style";
/// `FC_SLANT`.
pub(crate) const FC_SLANT: &CStr = c"slant";
/// `FC_WEIGHT`.
pub(crate) const FC_WEIGHT: &CStr = c"weight";
/// `FC_SPACING`.
pub(crate) const FC_SPACING: &CStr = c"spacing";
/// `FC_FILE`.
pub(crate) const FC_FILE: &CStr = c"file";
/// `FC_INDEX`.
pub(crate) const FC_INDEX: &CStr = c"index";

/// `FC_WEIGHT_NORMAL`.
pub(crate) const FC_WEIGHT_NORMAL: i32 = 80;
/// `FC_WEIGHT_MEDIUM`.
pub(crate) const FC_WEIGHT_MEDIUM: i32 = 100;
/// `FC_DUAL`.
pub(crate) const FC_DUAL: i32 = 90;
/// `FC_MONO`.
pub(crate) const FC_MONO: i32 = 100;

/// `FcResultMatch`, of `FcResult`.
const FC_RESULT_MATCH: c_int = 0;
/// `FcMatchPattern`, of `FcMatchKind`.
const FC_MATCH_PATTERN: c_int = 0;

/// `FcFontSet`.
#[repr(C)]
struct FcFontSet {
    nfont: c_int,
    _sfont: c_int,
    fonts: *const *mut c_void,
}

// `services_constants.cpp` checks the same numbers against the library's header.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
const _: [(); 1] = [(); (std::mem::offset_of!(FcFontSet, nfont) == 0
    && std::mem::offset_of!(FcFontSet, fonts) == 8) as usize];

/// The library's functions.
macro_rules! fontconfig_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the Fontconfig library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

fontconfig_functions! {
    fn FcConfigDestroy(config: *mut c_void);
    fn FcConfigReference(config: *mut c_void) -> *mut c_void;
    fn FcConfigSubstitute(config: *mut c_void, p: *mut c_void, kind: c_int) -> c_int;
    fn FcDefaultSubstitute(pattern: *mut c_void);
    fn FcFontList(config: *mut c_void, p: *mut c_void, os: *mut c_void) -> *mut FcFontSet;
    fn FcFontMatch(config: *mut c_void, p: *mut c_void, result: *mut c_int) -> *mut c_void;
    fn FcFontSetDestroy(s: *mut FcFontSet);
    fn FcGetVersion() -> c_int;
    fn FcInit() -> c_int;
    fn FcNameParse(name: *const c_char) -> *mut c_void;
    fn FcObjectSetAdd(os: *mut c_void, object: *const c_char) -> c_int;
    fn FcObjectSetCreate() -> *mut c_void;
    fn FcObjectSetDestroy(os: *mut c_void);
    fn FcPatternAddString(p: *mut c_void, object: *const c_char, s: *const c_char) -> c_int;
    fn FcPatternCreate() -> *mut c_void;
    fn FcPatternDestroy(p: *mut c_void);
    fn FcPatternGetInteger(
        p: *const c_void,
        object: *const c_char,
        n: c_int,
        i: *mut c_int,
    ) -> c_int;
    fn FcPatternGetString(
        p: *const c_void,
        object: *const c_char,
        n: c_int,
        s: *mut *const c_char,
    ) -> c_int;
}

/// `FcInit`: load the configuration, unless it is loaded. Returns whether there is one.
#[expect(unsafe_code, reason = "a Fontconfig call without arguments")]
pub(crate) fn init() -> bool {
    // SAFETY: `FcInit` has no precondition.
    unsafe { FcInit() != 0 }
}

/// `FcGetVersion`: the version of the installed library, as one number.
#[expect(unsafe_code, reason = "a Fontconfig call without arguments")]
pub(crate) fn version() -> c_int {
    // SAFETY: `FcGetVersion` has no precondition.
    unsafe { FcGetVersion() }
}

/// A reference to the current configuration, which keeps it.
#[derive(Debug)]
pub(crate) struct Config(NonNull<c_void>);

impl Config {
    /// `FcConfigReference(nullptr)`.
    #[expect(unsafe_code, reason = "a Fontconfig call without a handle")]
    pub(crate) fn reference() -> Option<Self> {
        // SAFETY: The module's contract.
        NonNull::new(unsafe { FcConfigReference(ptr::null_mut()) }).map(Self)
    }
}

impl Drop for Config {
    #[expect(unsafe_code, reason = "drops the reference this holds")]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe { FcConfigDestroy(self.0.as_ptr()) };
    }
}

/// `FcPattern`, owned.
#[derive(Debug)]
pub(crate) struct Pattern(NonNull<c_void>);

impl Pattern {
    /// `FcPatternCreate`.
    #[expect(unsafe_code, reason = "a Fontconfig call without arguments")]
    pub(crate) fn create() -> Self {
        // SAFETY: `FcPatternCreate` has no precondition.
        Self(NonNull::new(unsafe { FcPatternCreate() }).expect("Fontconfig has memory"))
    }

    /// `FcNameParse`.
    #[expect(unsafe_code, reason = "a Fontconfig call on a terminated name")]
    pub(crate) fn parse(name: &CStr) -> Self {
        // SAFETY: The name is terminated and lives for the call.
        let pattern = unsafe { FcNameParse(name.as_ptr()) };
        Self(NonNull::new(pattern).expect("Fontconfig parses `:lang=`"))
    }

    /// `FcPatternAddString`.
    #[expect(unsafe_code, reason = "a Fontconfig call on an owned pattern")]
    pub(crate) fn add_string(&mut self, object: &CStr, text: &CStr) {
        // SAFETY: The module's contract; Fontconfig copies both texts.
        unsafe { FcPatternAddString(self.0.as_ptr(), object.as_ptr(), text.as_ptr()) };
    }

    /// `FcConfigSubstitute(nullptr, pattern, FcMatchPattern)`, then `FcDefaultSubstitute`.
    #[expect(unsafe_code, reason = "Fontconfig calls on an owned pattern")]
    pub(crate) fn substitute(&mut self) {
        // SAFETY: The module's contract.
        unsafe {
            FcConfigSubstitute(ptr::null_mut(), self.0.as_ptr(), FC_MATCH_PATTERN);
            FcDefaultSubstitute(self.0.as_ptr());
        }
    }

    /// `FcFontMatch(nullptr, pattern, &result)`: the font that is the closest.
    #[expect(unsafe_code, reason = "a Fontconfig call on an owned pattern")]
    pub(crate) fn font_match(&self) -> Option<Self> {
        let mut result = FC_RESULT_MATCH;
        // SAFETY: The module's contract; the font returned is the caller's.
        let font = unsafe { FcFontMatch(ptr::null_mut(), self.0.as_ptr(), &raw mut result) };
        NonNull::new(font).map(Self)
    }

    /// `FcFontList(nullptr, pattern, os)`: the fonts that match, with these properties only.
    #[expect(unsafe_code, reason = "Fontconfig calls on owned handles")]
    pub(crate) fn font_list(&self, objects: &[&CStr]) -> Option<FontSet> {
        // SAFETY: The module's contract; the object set is destroyed once, after its last use, and
        // copies the names.
        let fonts = unsafe {
            let os = FcObjectSetCreate();
            for object in objects {
                FcObjectSetAdd(os, object.as_ptr());
            }
            let fonts = FcFontList(ptr::null_mut(), self.0.as_ptr(), os);
            FcObjectSetDestroy(os);
            fonts
        };
        NonNull::new(fonts).map(FontSet)
    }

    /// The properties of this pattern.
    pub(crate) const fn font(&self) -> Font<'_> {
        Font(self.0.as_ptr(), PhantomData)
    }
}

impl Drop for Pattern {
    #[expect(unsafe_code, reason = "destroys the pattern this owns")]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe { FcPatternDestroy(self.0.as_ptr()) };
    }
}

/// `FcFontSet`, owned with its fonts.
#[derive(Debug)]
pub(crate) struct FontSet(NonNull<FcFontSet>);

impl FontSet {
    /// The fonts, in Fontconfig's order.
    #[expect(unsafe_code, reason = "a view of the owned set's fonts")]
    pub(crate) fn fonts(&self) -> impl Iterator<Item = Font<'_>> {
        // SAFETY: The module's contract: the set has this many fonts, which live as long as it.
        let fonts = unsafe {
            let set = self.0.as_ref();
            ffi_slice(set.fonts, usize::try_from(set.nfont).unwrap_or(0))
        };
        fonts.iter().map(|&font| Font(font, PhantomData))
    }
}

impl Drop for FontSet {
    #[expect(unsafe_code, reason = "destroys the set this owns")]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe { FcFontSetDestroy(self.0.as_ptr()) };
    }
}

/// `FcPattern` of a font, whose owner lives for `'a`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Font<'a>(*const c_void, PhantomData<&'a c_void>);

impl<'a> Font<'a> {
    /// `FcPatternGetString(font, object, 0, &s) == FcResultMatch`: the text, if it did.
    #[expect(unsafe_code, reason = "a Fontconfig call on a live pattern")]
    pub(crate) fn get_string(self, object: &CStr) -> Option<&'a CStr> {
        let mut s = ptr::null();
        // SAFETY: The pattern is live; the text is the pattern's, terminated, and lives as long.
        unsafe {
            let result = FcPatternGetString(self.0, object.as_ptr(), 0, &raw mut s);
            (result == FC_RESULT_MATCH && !s.is_null()).then(|| CStr::from_ptr(s))
        }
    }

    /// `FcPatternGetInteger(font, object, 0, value) == FcResultMatch`; without a match `value`
    /// stays as it is.
    #[expect(unsafe_code, reason = "a Fontconfig call on a live pattern")]
    pub(crate) fn get_integer(self, object: &CStr, value: &mut i32) -> bool {
        // SAFETY: The pattern is live, and `value` is writable.
        unsafe { FcPatternGetInteger(self.0, object.as_ptr(), 0, value) == FC_RESULT_MATCH }
    }
}
