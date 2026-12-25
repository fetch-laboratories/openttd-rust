/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed ICU library: collation, text search and text boundaries (`string.cpp` and
//! `strings.cpp` under `WITH_ICU_I18N`), through its C functions.
//!
//! The feature `icu-i18n` builds this module, and `CMake` sets it with the library's version
//! suffix, because ICU ends each symbol's name with its major version.
//!
//! Safety contract: a handle a type of this module holds is open from its constructor to its
//! drop, and only the type passes it to ICU. Text goes to ICU with its length in ICU's
//! `int32_t`, as the original's conversions to it do. An ICU function leaves its handle alone
//! and does nothing when the status it is given already holds a failure.

use crate::game_state::GameState;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::NonNull;

/// `UErrorCode`: zero is success, a negative value a warning and a positive one a failure.
type UErrorCode = i32;
/// `U_ZERO_ERROR`.
const U_ZERO_ERROR: UErrorCode = 0;
/// `UCOL_SECONDARY`.
const UCOL_SECONDARY: i32 = 1;
/// `UCOL_TERTIARY`.
const UCOL_TERTIARY: i32 = 2;
/// `UCOL_NUMERIC_COLLATION`, of `UColAttribute`.
const UCOL_NUMERIC_COLLATION: i32 = 7;
/// `UCOL_OFF`.
const UCOL_OFF: i32 = 16;
/// `UCOL_ON`.
const UCOL_ON: i32 = 17;
/// `USEARCH_DONE`.
const USEARCH_DONE: i32 = -1;

/// The functions of ICU with these names, whose symbols end in the library's version suffix.
macro_rules! icu_functions {
    ($(fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $result:ty)?;)*) => {
        #[expect(unsafe_code, reason = "the ICU library's C functions")]
        unsafe extern "C" {
            $(
                #[link_name = concat!(stringify!($name), env!("OPENTTD_ICU_SUFFIX"))]
                fn $name($($arg: $type),*) $(-> $result)?;
            )*
        }
    };
}

icu_functions! {
    fn u_strFromUTF8WithSub(
        dest: *mut u16,
        dest_capacity: i32,
        dest_length: *mut i32,
        src: *const u8,
        src_length: i32,
        subchar: i32,
        num_substitutions: *mut i32,
        status: *mut UErrorCode,
    ) -> *mut u16;
    fn ubrk_close(bi: *mut c_void);
    fn ubrk_current(bi: *const c_void) -> i32;
    fn ubrk_first(bi: *mut c_void) -> i32;
    fn ubrk_following(bi: *mut c_void, offset: i32) -> i32;
    fn ubrk_isBoundary(bi: *mut c_void, offset: i32) -> i8;
    fn ubrk_next(bi: *mut c_void) -> i32;
    fn ubrk_open(
        r#type: i32,
        locale: *const c_char,
        text: *const u16,
        text_length: i32,
        status: *mut UErrorCode,
    ) -> *mut c_void;
    fn ubrk_preceding(bi: *mut c_void, offset: i32) -> i32;
    fn ubrk_previous(bi: *mut c_void) -> i32;
    fn ubrk_setText(
        bi: *mut c_void,
        text: *const u16,
        text_length: i32,
        status: *mut UErrorCode,
    );
    fn ucol_close(coll: *mut c_void);
    fn ucol_open(loc: *const c_char, status: *mut UErrorCode) -> *mut c_void;
    fn ucol_safeClone(
        coll: *const c_void,
        stack_buffer: *mut c_void,
        buffer_size: *mut i32,
        status: *mut UErrorCode,
    ) -> *mut c_void;
    fn ucol_setAttribute(coll: *mut c_void, attr: i32, value: i32, status: *mut UErrorCode);
    fn ucol_setStrength(coll: *mut c_void, strength: i32);
    fn ucol_strcollUTF8(
        coll: *const c_void,
        source: *const u8,
        source_length: i32,
        target: *const u8,
        target_length: i32,
        status: *mut UErrorCode,
    ) -> i32;
    fn usearch_close(searcher: *mut c_void);
    fn usearch_first(searcher: *mut c_void, status: *mut UErrorCode) -> i32;
    fn usearch_getMatchedLength(searcher: *const c_void) -> i32;
    fn usearch_openFromCollator(
        pattern: *const u16,
        pattern_length: i32,
        text: *const u16,
        text_length: i32,
        collator: *const c_void,
        break_iterator: *mut c_void,
        status: *mut UErrorCode,
    ) -> *mut c_void;
}

/// A length as ICU takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's conversions of size_t lengths to ICU's int32_t"
)]
const fn length(size: usize) -> i32 {
    size as i32
}

/// `icu::UnicodeString::fromUTF8`: the text in UTF-16, with U+FFFD for each malformed sequence.
#[expect(unsafe_code, reason = "ICU converts into a vector's storage")]
fn from_utf8(text: &[u8]) -> Vec<u16> {
    // No sequence has more UTF-16 units than bytes.
    let mut units = vec![0; text.len()];
    let mut count = 0;
    let mut status = U_ZERO_ERROR;
    // SAFETY: The module's contract: `text` is readable and `units` writable for their lengths.
    unsafe {
        u_strFromUTF8WithSub(
            units.as_mut_ptr(),
            length(units.len()),
            &raw mut count,
            text.as_ptr(),
            length(text.len()),
            0xFFFD,
            std::ptr::null_mut(),
            &raw mut status,
        );
    }
    units.truncate(usize::try_from(count).unwrap_or(0));
    units
}

/// `icu::Collator`.
#[derive(Debug)]
struct Collator(NonNull<c_void>);

/// `_current_collator`: collator for the language currently in use.
static CURRENT_COLLATOR: GameState<Option<Collator>> = GameState::new(None);

impl Collator {
    /// `icu::Collator::createInstance(icu::Locale(isocode), status)`, which then sorts number
    /// substrings by their numerical value; `None` when it is not correctly set.
    #[expect(
        unsafe_code,
        reason = "ICU calls on a terminated name and an open handle"
    )]
    fn open(isocode: &CStr) -> Option<Self> {
        let mut status = U_ZERO_ERROR;
        // SAFETY: The name is terminated and lives for the call.
        let collator = Self(NonNull::new(unsafe {
            ucol_open(isocode.as_ptr(), &raw mut status)
        })?);
        /* Sort number substrings by their numerical value. */
        // SAFETY: The module's contract.
        unsafe {
            ucol_setAttribute(
                collator.0.as_ptr(),
                UCOL_NUMERIC_COLLATION,
                UCOL_ON,
                &raw mut status,
            );
        }
        /* Avoid using the collator if it is not correctly set. */
        (status <= U_ZERO_ERROR).then_some(collator)
    }

    /// `icu::Collator::compareUTF8`; `None` when ICU fails.
    #[expect(unsafe_code, reason = "an ICU call on an open handle and live text")]
    fn compare_utf8(&self, s1: &[u8], s2: &[u8]) -> Option<i32> {
        let mut status = U_ZERO_ERROR;
        // SAFETY: The module's contract; both texts are readable for their lengths.
        let result = unsafe {
            ucol_strcollUTF8(
                self.0.as_ptr(),
                s1.as_ptr(),
                length(s1.len()),
                s2.as_ptr(),
                length(s2.len()),
                &raw mut status,
            )
        };
        (status <= U_ZERO_ERROR).then_some(result)
    }

    /// `icu::Collator::clone`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    fn try_clone(&self) -> Option<Self> {
        let mut status = U_ZERO_ERROR;
        // SAFETY: The module's contract; without a buffer ICU allocates the clone.
        let clone = unsafe {
            ucol_safeClone(
                self.0.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut status,
            )
        };
        NonNull::new(clone).map(Self)
    }

    /// `ICUStringContains` with this collator; `None` when ICU fails.
    #[expect(unsafe_code, reason = "ICU calls on open handles and live text")]
    fn contains(&self, str: &[u8], value: &[u8], case_insensitive: bool) -> Option<bool> {
        let coll = self.try_clone()?;
        let mut status = U_ZERO_ERROR;
        let strength = if case_insensitive {
            UCOL_SECONDARY
        } else {
            UCOL_TERTIARY
        };
        // SAFETY: The module's contract.
        unsafe {
            ucol_setStrength(coll.0.as_ptr(), strength);
            ucol_setAttribute(
                coll.0.as_ptr(),
                UCOL_NUMERIC_COLLATION,
                UCOL_OFF,
                &raw mut status,
            );
        }

        let u_str = from_utf8(str);
        let u_value = from_utf8(value);
        // SAFETY: The module's contract; the collator and both texts, whose addresses the
        // search keeps, outlive the search, which ends below.
        let u_searcher = NonNull::new(unsafe {
            usearch_openFromCollator(
                u_value.as_ptr(),
                length(u_value.len()),
                u_str.as_ptr(),
                length(u_str.len()),
                coll.0.as_ptr(),
                std::ptr::null_mut(),
                &raw mut status,
            )
        })?;
        // SAFETY: The search is open until the last of these calls closes it.
        let (pos, matched) = unsafe {
            let pos = usearch_first(u_searcher.as_ptr(), &raw mut status);
            let matched = usearch_getMatchedLength(u_searcher.as_ptr());
            usearch_close(u_searcher.as_ptr());
            (pos, matched)
        };
        // For a value of ignorable characters alone `usearch_first` gives an empty match, where
        // the original's `icu::StringSearch::first` gives `USEARCH_DONE`.
        (status <= U_ZERO_ERROR).then_some(pos != USEARCH_DONE && matched != 0)
    }
}

impl Drop for Collator {
    #[expect(unsafe_code, reason = "closes the handle the collator owns")]
    fn drop(&mut self) {
        // SAFETY: The module's contract: open until now, and not used afterwards.
        unsafe { ucol_close(self.0.as_ptr()) };
    }
}

/// Create a collator instance for our current locale, and store it in `_current_collator`.
#[expect(unsafe_code, reason = "a store to the static")]
pub(crate) fn open_collator(isocode: &CStr) {
    let collator = Collator::open(isocode);
    // SAFETY: The game-state mutex serialises the static, and no borrow of it is live.
    unsafe { *CURRENT_COLLATOR.get() = collator };
}

/// Compare with `_current_collator`; `None` without one or when ICU fails.
#[expect(unsafe_code, reason = "a borrow of the static that ends with the call")]
pub(crate) fn string_compare(s1: &[u8], s2: &[u8]) -> Option<i32> {
    // SAFETY: The game-state mutex serialises the static; ICU calls nothing of the game.
    unsafe { &*CURRENT_COLLATOR.get() }
        .as_ref()?
        .compare_utf8(s1, s2)
}

/// `ICUStringContains`: search if a string is contained in another string using the current
/// locale. `None` when it is not supported.
#[expect(unsafe_code, reason = "a borrow of the static that ends with the call")]
pub(crate) fn string_contains(str: &[u8], value: &[u8], case_insensitive: bool) -> Option<bool> {
    // SAFETY: As in `string_compare`.
    unsafe { &*CURRENT_COLLATOR.get() }
        .as_ref()?
        .contains(str, value, case_insensitive)
}

/// `UBreakIteratorType`: what a [`BreakIterator`] steps over.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BreakIteratorType(i32);
impl BreakIteratorType {
    /// `UBRK_CHARACTER`.
    pub(crate) const UBRK_CHARACTER: Self = Self(0);
    /// `UBRK_WORD`.
    pub(crate) const UBRK_WORD: Self = Self(1);
}

/// `icu::BreakIterator`. Positions are UTF-16 indices.
#[derive(Debug)]
pub(crate) struct BreakIterator(NonNull<c_void>);

impl BreakIterator {
    /// `icu::BreakIterator::DONE`.
    pub(crate) const DONE: i32 = -1;

    /// `icu::BreakIterator::createCharacterInstance` or `createWordInstance`.
    #[expect(unsafe_code, reason = "an ICU call on a terminated name")]
    pub(crate) fn open(r#type: BreakIteratorType, locale: &CStr) -> Self {
        let mut status = U_ZERO_ERROR;
        // SAFETY: The name is terminated and lives for the call; without a text ICU reads none.
        let handle = unsafe {
            ubrk_open(
                r#type.0,
                locale.as_ptr(),
                std::ptr::null(),
                0,
                &raw mut status,
            )
        };
        Self(NonNull::new(handle).expect("ICU has break rules for every locale"))
    }

    /// `setText`, then `first`.
    ///
    /// # Safety
    /// `text` neither moves nor changes until the next call of this function, or until the
    /// iterator is used no more: ICU keeps its address.
    #[expect(unsafe_code, reason = "ICU keeps the address of the caller's text")]
    pub(crate) unsafe fn set_text(&mut self, text: &[u16]) {
        let mut status = U_ZERO_ERROR;
        // SAFETY: The module's contract and this function's.
        unsafe {
            ubrk_setText(
                self.0.as_ptr(),
                text.as_ptr(),
                length(text.len()),
                &raw mut status,
            );
            ubrk_first(self.0.as_ptr());
        }
    }

    /// `current`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn current(&self) -> i32 {
        // SAFETY: The module's contract.
        unsafe { ubrk_current(self.0.as_ptr()) }
    }

    /// `next`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn next(&mut self) -> i32 {
        // SAFETY: The module's contract.
        unsafe { ubrk_next(self.0.as_ptr()) }
    }

    /// `previous`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn previous(&mut self) -> i32 {
        // SAFETY: The module's contract.
        unsafe { ubrk_previous(self.0.as_ptr()) }
    }

    /// `following(offset)`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn following(&mut self, offset: i32) -> i32 {
        // SAFETY: The module's contract.
        unsafe { ubrk_following(self.0.as_ptr(), offset) }
    }

    /// `preceding(offset)`.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn preceding(&mut self, offset: i32) -> i32 {
        // SAFETY: The module's contract.
        unsafe { ubrk_preceding(self.0.as_ptr(), offset) }
    }

    /// `isBoundary(offset)`, for its documented side effect of setting the current position to
    /// the first valid boundary equal to or greater than the passed value.
    #[expect(unsafe_code, reason = "an ICU call on an open handle")]
    pub(crate) fn move_to_boundary(&mut self, offset: i32) {
        // SAFETY: The module's contract.
        unsafe { ubrk_isBoundary(self.0.as_ptr(), offset) };
    }
}

impl Drop for BreakIterator {
    #[expect(unsafe_code, reason = "closes the handle the iterator owns")]
    fn drop(&mut self) {
        // SAFETY: The module's contract: open until now, and not used afterwards.
        unsafe { ubrk_close(self.0.as_ptr()) };
    }
}
