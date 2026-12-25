/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The language pack header of `language.h`.

use crate::strings_type::TEXT_TAB_END;

/// The (maximum) length of a case/gender string.
pub const CASE_GENDER_LEN: u8 = 16;
/// Maximum number of supported genders.
pub const MAX_NUM_GENDERS: u8 = 8;
/// Maximum number of supported cases.
pub const MAX_NUM_CASES: u8 = 16;

/// Header of a language file.
///
/// Fields hold the values themselves; [`Self::to_bytes`] writes the file's little endian form.
#[repr(C)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePackHeader {
    /// 32-bits identifier
    pub ident: u32,
    /// 32-bits of auto generated version info which is basically a hash of strings.h
    pub version: u32,
    /// the international name of this language
    pub name: [u8; 32],
    /// the localized name of this language
    pub own_name: [u8; 32],
    /// the ISO code for the language (not country code)
    pub isocode: [u8; 16],
    /// the offsets
    pub offsets: [u16; TEXT_TAB_END as usize],

    /// Thousand separator used for anything not currencies
    pub digit_group_separator: [u8; 8],
    /// Thousand separator used for currencies
    pub digit_group_separator_currency: [u8; 8],
    /// Decimal separator
    pub digit_decimal_separator: [u8; 8],
    /// number of missing strings.
    pub missing: u16,
    /// plural form index
    pub plural_form: u8,
    /// default direction of the text
    pub text_dir: u8,
    /// Windows language ID.
    ///
    /// Windows cannot and will not convert isocodes to something it can use to
    /// determine whether a font can be used for the language or not. As a result
    /// of that we need to pass the language id via strgen to `OpenTTD` to tell
    /// what language it is in "Windows". The ID is the 'locale identifier' on:
    ///   <http://msdn.microsoft.com/en-us/library/ms776294.aspx>
    pub winlangid: u16,
    /// newgrf language id
    pub newgrflangid: u8,
    /// the number of genders of this language
    pub num_genders: u8,
    /// the number of cases of this language
    pub num_cases: u8,
    /// pad header to be a multiple of 4
    pub pad: [u8; 3],

    /// the genders used by this translation
    pub genders: [[u8; CASE_GENDER_LEN as usize]; MAX_NUM_GENDERS as usize],
    /// the cases used by this translation
    pub cases: [[u8; CASE_GENDER_LEN as usize]; MAX_NUM_CASES as usize],
}

/* Make sure the size is right. */
const _: [(); 572] = [(); LanguagePackHeader::SIZE];

/// `N` bytes holding the one character `c` and its terminator.
const fn separator<const N: usize>(c: u8) -> [u8; N] {
    let mut text = [0; N];
    text[0] = c;
    text
}

impl Default for LanguagePackHeader {
    fn default() -> Self {
        Self {
            ident: 0,
            version: 0,
            name: [0; _],
            own_name: [0; _],
            isocode: [0; _],
            offsets: [0; _],
            digit_group_separator: separator(b','),
            digit_group_separator_currency: separator(b','),
            digit_decimal_separator: separator(b'.'),
            missing: 0,
            plural_form: 0,
            text_dir: 0,
            winlangid: 0,
            newgrflangid: 0,
            num_genders: 0,
            num_cases: 0,
            pad: [0; _],
            genders: [[0; _]; _],
            cases: [[0; _]; _],
        }
    }
}

/// `std::ranges::find(names, name)` over NUL-terminated names: the index, or their number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's cast of an index below 17 to uint8_t"
)]
fn find_name(names: &[[u8; CASE_GENDER_LEN as usize]], name: &[u8]) -> u8 {
    names
        .iter()
        .position(|entry| entry.split(|&c| c == 0).next() == Some(name))
        .unwrap_or(names.len()) as u8
}

/// The next `N` bytes of `bytes`, which then starts behind them.
fn take<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    let (field, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(*field)
}

/// The next `N` values of `SIZE` bytes each, converted by `value`.
fn take_each<T: Copy + Default, const SIZE: usize, const N: usize>(
    bytes: &mut &[u8],
    value: impl Fn([u8; SIZE]) -> T,
) -> Option<[T; N]> {
    let mut values = [T::default(); N];
    for item in &mut values {
        *item = value(take(bytes)?);
    }
    Some(values)
}

impl LanguagePackHeader {
    /// Identifier for `OpenTTD` language files, big endian for "LANG"
    pub const IDENT: u32 = 0x474E_414C;
    /// `sizeof(LanguagePackHeader)`.
    pub const SIZE: usize = size_of::<Self>();

    /// `GetGenderIndex`: the index of the gender, or [`MAX_NUM_GENDERS`] when the gender is
    /// unknown.
    #[must_use]
    pub fn get_gender_index(&self, gender_str: &[u8]) -> u8 {
        find_name(&self.genders, gender_str)
    }

    /// `GetCaseIndex`: the index of the case, or [`MAX_NUM_CASES`] when the case is unknown.
    #[must_use]
    pub fn get_case_index(&self, case_str: &[u8]) -> u8 {
        find_name(&self.cases, case_str)
    }

    /// The header as language files hold it: every field in order, multi-byte integers in little
    /// endian format.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::SIZE);
        bytes.extend_from_slice(&self.ident.to_le_bytes());
        bytes.extend_from_slice(&self.version.to_le_bytes());
        bytes.extend_from_slice(&self.name);
        bytes.extend_from_slice(&self.own_name);
        bytes.extend_from_slice(&self.isocode);
        for offset in self.offsets {
            bytes.extend_from_slice(&offset.to_le_bytes());
        }
        bytes.extend_from_slice(&self.digit_group_separator);
        bytes.extend_from_slice(&self.digit_group_separator_currency);
        bytes.extend_from_slice(&self.digit_decimal_separator);
        bytes.extend_from_slice(&self.missing.to_le_bytes());
        bytes.extend_from_slice(&[self.plural_form, self.text_dir]);
        bytes.extend_from_slice(&self.winlangid.to_le_bytes());
        bytes.extend_from_slice(&[self.newgrflangid, self.num_genders, self.num_cases]);
        bytes.extend_from_slice(&self.pad);
        bytes.extend_from_slice(self.genders.as_flattened());
        bytes.extend_from_slice(self.cases.as_flattened());
        bytes
    }

    /// The header at the start of a language file, the inverse of [`Self::to_bytes`]; `None` when
    /// `bytes` is too short to hold one.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.get(..Self::SIZE)?;
        Some(Self {
            ident: u32::from_le_bytes(take(&mut rest)?),
            version: u32::from_le_bytes(take(&mut rest)?),
            name: take(&mut rest)?,
            own_name: take(&mut rest)?,
            isocode: take(&mut rest)?,
            offsets: take_each(&mut rest, u16::from_le_bytes)?,
            digit_group_separator: take(&mut rest)?,
            digit_group_separator_currency: take(&mut rest)?,
            digit_decimal_separator: take(&mut rest)?,
            missing: u16::from_le_bytes(take(&mut rest)?),
            plural_form: u8::from_le_bytes(take(&mut rest)?),
            text_dir: u8::from_le_bytes(take(&mut rest)?),
            winlangid: u16::from_le_bytes(take(&mut rest)?),
            newgrflangid: u8::from_le_bytes(take(&mut rest)?),
            num_genders: u8::from_le_bytes(take(&mut rest)?),
            num_cases: u8::from_le_bytes(take(&mut rest)?),
            pad: take(&mut rest)?,
            genders: take_each(&mut rest, |name| name)?,
            cases: take_each(&mut rest, |name| name)?,
        })
    }
}
