/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `strings_type.h` values. `services.cpp` asserts every value.

/// `MAX_LANG`: maximum number of languages supported by the game, and the `NewGRF` specs.
pub const MAX_LANG: u32 = 0x7F;

/// `BUILTIN_TOWNNAME_GENERATOR_COUNT`: the number of builtin generators for town names.
pub const BUILTIN_TOWNNAME_GENERATOR_COUNT: u32 = 21;

/// `SPECSTR_TOWNNAME_START`: special strings for town names. The town name is generated
/// dynamically on request.
pub const SPECSTR_TOWNNAME_START: StringID = StringID(0x20C0);
/// `SPECSTR_TOWNNAME_END`.
pub const SPECSTR_TOWNNAME_END: StringID =
    StringID(SPECSTR_TOWNNAME_START.0 + BUILTIN_TOWNNAME_GENERATOR_COUNT);

/// `SPECSTR_COMPANY_NAME_START`: special strings for company names on the form "`TownName`
/// transport".
pub const SPECSTR_COMPANY_NAME_START: StringID = StringID(0x70EA);

/// `SPECSTR_COMPANY_NAME_END`.
pub const SPECSTR_COMPANY_NAME_END: StringID =
    StringID(SPECSTR_COMPANY_NAME_START.0 + BUILTIN_TOWNNAME_GENERATOR_COUNT);

/// `SPECSTR_SILLY_NAME`: special string for silly company names.
pub const SPECSTR_SILLY_NAME: StringID = StringID(0x70E5);
/// `SPECSTR_ANDCO_NAME`: special string for Surname & Co company names.
pub const SPECSTR_ANDCO_NAME: StringID = StringID(0x70E6);
/// `SPECSTR_PRESIDENT_NAME`: special string for the president's name.
pub const SPECSTR_PRESIDENT_NAME: StringID = StringID(0x70E7);

/// `MAX_CHAR_LENGTH`: max. length of UTF-8 encoded unicode character.
pub const MAX_CHAR_LENGTH: usize = 4;

/// `TAB_SIZE_BITS`: the number of bits for the string index within a string tab.
pub const TAB_SIZE_BITS: u32 = openttd_core::strings_type::TAB_SIZE_BITS;
/// `TAB_SIZE`: the number of strings per string tab.
pub const TAB_SIZE: u32 = openttd_core::strings_type::TAB_SIZE;
/// `TAB_SIZE_GAMESCRIPT`: the number of strings for `GameScripts`.
pub const TAB_SIZE_GAMESCRIPT: u32 = TAB_SIZE * 32;
/// `TAB_SIZE_NEWGRF`: the number of strings for `NewGRFs`.
pub const TAB_SIZE_NEWGRF: u32 = TAB_SIZE * 256;

/// Native `StringID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringID(u32);
crate::strong_typedef_type::impl_base!(StringID, u32);

/// Native `StringIndexInTab`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringIndexInTab(u32);
crate::strong_typedef_type::impl_base!(StringIndexInTab, u32);
crate::strong_typedef_type::impl_base_compare!(StringIndexInTab, u32);

impl StringID {
    /// Invalid string ID.
    pub const INVALID_STRING_ID: Self = Self(0xFFFF);
}

/// Native `StringTab`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringTab(u8);
crate::enum_type::impl_underlying!(StringTab, u8);

impl StringTab {
    /// Native `TEXT_TAB_TOWN`.
    pub const TEXT_TAB_TOWN: Self = Self(4);
    /// Native `TEXT_TAB_INDUSTRY`.
    pub const TEXT_TAB_INDUSTRY: Self = Self(9);
    /// Native `TEXT_TAB_STATION`.
    pub const TEXT_TAB_STATION: Self = Self(12);
    /// Native `TEXT_TAB_SPECIAL`.
    pub const TEXT_TAB_SPECIAL: Self = Self(14);
    /// Native `TEXT_TAB_OLD_CUSTOM`.
    pub const TEXT_TAB_OLD_CUSTOM: Self = Self(15);
    /// Native `TEXT_TAB_VEHICLE`.
    pub const TEXT_TAB_VEHICLE: Self = Self(16);
    /// Native `TEXT_TAB_OLD_NEWGRF`.
    pub const TEXT_TAB_OLD_NEWGRF: Self = Self(26);
    /// End of language files.
    pub const TEXT_TAB_END: Self = Self(openttd_core::strings_type::TEXT_TAB_END);
    /// Start of `GameScript` supplied strings.
    pub const TEXT_TAB_GAMESCRIPT_START: Self = Self(32);
    /// Start of `NewGRF` supplied strings.
    pub const TEXT_TAB_NEWGRF_START: Self = Self(64);
}

/// Call-local borrowed projection of `StringParameterData` from `strings_type.h`.
/// Native parameter owners retain their strings throughout synchronous encoding.
#[derive(Clone, Copy, Debug)]
pub enum StringParameterData<'a> {
    /// `std::monostate`.
    Empty,
    /// Unsigned numeric parameter.
    Integer(u64),
    /// The parameter's native string bytes.
    String(&'a [u8]),
}

/// Bytes kept in place by the pinned build's `std::string`: libstdc++'s 15-byte local buffer.
pub(crate) const INLINE_CAPACITY: usize = 15;

/// The bytes of an `EncodedString`, stored as the pinned build's `std::string` stores them: up
/// to 15 bytes in place, so that a short encoding allocates nothing, and longer ones on the
/// heap. A string that has grown past the local buffer stays on the heap.
#[derive(Clone)]
pub(crate) enum EncodedBytes {
    /// The first `length` bytes of `bytes`.
    Inline {
        length: usize,
        bytes: [u8; INLINE_CAPACITY],
    },
    /// A heap buffer.
    Heap(Vec<u8>),
}

impl Default for EncodedBytes {
    fn default() -> Self {
        Self::Inline {
            length: 0,
            bytes: [0; INLINE_CAPACITY],
        }
    }
}

impl EncodedBytes {
    /// The stored bytes.
    pub(crate) fn as_slice(&self) -> &[u8] {
        match self {
            Self::Inline { length, bytes } => &bytes[..*length],
            Self::Heap(bytes) => bytes,
        }
    }
    /// `std::string::append`: add `more` after the stored bytes, moving to the heap when they
    /// no longer fit in place.
    pub(crate) fn extend_from_slice(&mut self, more: &[u8]) {
        match self {
            Self::Inline { length, bytes } => {
                let total = *length + more.len();
                if total <= INLINE_CAPACITY {
                    bytes[*length..total].copy_from_slice(more);
                    *length = total;
                } else {
                    let mut heap = Vec::with_capacity(total);
                    heap.extend_from_slice(&bytes[..*length]);
                    heap.extend_from_slice(more);
                    *self = Self::Heap(heap);
                }
            }
            Self::Heap(bytes) => bytes.extend_from_slice(more),
        }
    }
}

impl From<Vec<u8>> for EncodedBytes {
    /// Bytes built elsewhere, kept in place when they fit.
    fn from(bytes: Vec<u8>) -> Self {
        if bytes.len() <= INLINE_CAPACITY {
            let mut result = Self::default();
            result.extend_from_slice(&bytes);
            result
        } else {
            Self::Heap(bytes)
        }
    }
}

impl From<&[u8]> for EncodedBytes {
    /// A copy, which allocates only when the bytes do not fit in place.
    fn from(bytes: &[u8]) -> Self {
        let mut result = Self::default();
        result.extend_from_slice(bytes);
        result
    }
}

impl std::fmt::Debug for EncodedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}

impl PartialEq for EncodedBytes {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for EncodedBytes {}

/// The bytes of an `EncodedString`, borrowed. A command's argument of this type is not a
/// `std::string`, whose control codes the network removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EncodedStr<'a>(pub(crate) &'a [u8]);

impl EncodedStr<'_> {
    /// `EncodedString::GetDecodedString` (`strings.cpp`): decode the encoded string.
    pub(crate) fn get_decoded_string(self) -> Vec<u8> {
        crate::strings_func::get_string(
            crate::table::strings::STR_JUST_RAW_STRING,
            [StringParameterData::String(self.0)],
        )
    }
}

/// Native `EncodedString`: a string with its parameters encoded, which can be stored and
/// decoded later without storing the parameters separately.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EncodedString {
    /// The encoded string.
    string: EncodedBytes,
}

impl EncodedString {
    /// An `EncodedString` can only be created by `GetEncodedStringWithArgs()`.
    pub(crate) fn from_encoded(string: impl Into<EncodedBytes>) -> Self {
        Self {
            string: string.into(),
        }
    }
    /// A copy of the bytes of an `EncodedString` that C++ passes.
    #[must_use]
    pub fn from_native(string: &[u8]) -> Self {
        Self::from_encoded(string)
    }
    /// The encoded bytes.
    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.string.as_slice()
    }
    /// Take ownership of the encoded byte storage.
    pub(crate) fn into_bytes(self) -> EncodedBytes {
        self.string
    }
    /// The string, borrowed as a command's argument.
    pub(crate) fn as_encoded_str(&self) -> EncodedStr<'_> {
        EncodedStr(self.as_bytes())
    }
    /// `EncodedString::empty`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_bytes().is_empty()
    }
    /// `EncodedString::GetDecodedString` (`strings.cpp`): decode the encoded string.
    #[must_use]
    pub fn get_decoded_string(&self) -> Vec<u8> {
        self.as_encoded_str().get_decoded_string()
    }
    /// `EncodedString::ReplaceParam` (`strings.cpp`): return a new `EncodedString` with parameter
    /// `param` replaced by `data`, or an empty `EncodedString` if decoding fails.
    #[must_use]
    pub(crate) fn replace_param(&self, param: usize, data: StringParameterData<'_>) -> Self {
        Self::from_encoded(crate::encoded::replace_param_encoded(
            self.as_bytes(),
            param,
            data,
        ))
    }
    /// The encoded bytes, borrowed as a span for a synchronous native call.
    #[cfg(test)]
    pub(crate) fn span(&self) -> crate::services::ByteSpan {
        let bytes = self.as_bytes();
        crate::services::ByteSpan {
            data: bytes.as_ptr(),
            size: bytes.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EncodedBytes, EncodedString};

    /// A 15-byte encoding is stored in place and a 16-byte one is not, whether built by
    /// appending or given whole, and both return their bytes.
    #[test]
    fn short_encodings_are_stored_in_place() {
        let fifteen: Vec<u8> = (1..=15).collect();
        let sixteen: Vec<u8> = (1..=16).collect();
        let mut built = EncodedBytes::default();
        built.extend_from_slice(&fifteen[..7]);
        built.extend_from_slice(&fifteen[7..]);
        assert!(matches!(built, EncodedBytes::Inline { length: 15, .. }));
        assert_eq!(built.as_slice(), fifteen);
        built.extend_from_slice(&[16]);
        assert!(matches!(built, EncodedBytes::Heap(_)));
        assert_eq!(built.as_slice(), sixteen);

        let inline = EncodedString::from_encoded(fifteen.clone());
        assert!(matches!(
            inline.string,
            EncodedBytes::Inline { length: 15, .. }
        ));
        assert_eq!(inline.as_bytes(), fifteen);
        let copied = EncodedString::from_native(&fifteen);
        assert!(matches!(
            copied.string,
            EncodedBytes::Inline { length: 15, .. }
        ));
        assert_eq!(copied, inline);
        assert_eq!(EncodedString::from_native(&sixteen).as_bytes(), sixteen);
        let heap = EncodedString::from_encoded(sixteen.clone());
        assert!(matches!(heap.string, EncodedBytes::Heap(_)));
        assert_eq!(heap.as_bytes(), sixteen);
        assert_eq!(heap.span().size, 16);
    }

    #[test]
    fn replace_param_positive_and_negative() {
        use crate::strings_func::get_encoded_string;
        use crate::strings_type::StringParameterData;
        use crate::table::strings::STR_NULL;

        let s1 = get_encoded_string(
            STR_NULL,
            &[
                StringParameterData::String(b"Foo"),
                StringParameterData::Integer(10),
                StringParameterData::String(b"Bar"),
            ],
        );
        let s2 = get_encoded_string(
            STR_NULL,
            &[
                StringParameterData::String(b"Foo"),
                StringParameterData::Integer(15),
                StringParameterData::String(b"Bar"),
            ],
        );
        assert_ne!(s1, s2);
        assert_eq!(s1.replace_param(1, StringParameterData::Integer(15)), s2);

        let n1 = get_encoded_string(
            STR_NULL,
            &[
                StringParameterData::String(b"Foo"),
                StringParameterData::Integer((-1_i64).cast_unsigned()),
                StringParameterData::String(b"Bar"),
            ],
        );
        let n2 = get_encoded_string(
            STR_NULL,
            &[
                StringParameterData::String(b"Foo"),
                StringParameterData::Integer((-2_i64).cast_unsigned()),
                StringParameterData::String(b"Bar"),
            ],
        );
        let n3 = get_encoded_string(
            STR_NULL,
            &[
                StringParameterData::String(b"Foo"),
                StringParameterData::Integer(u64::MAX),
                StringParameterData::String(b"Bar"),
            ],
        );
        assert_ne!(n1, n2);
        assert_eq!(n1, n3);
        assert_eq!(
            n1.replace_param(1, StringParameterData::Integer((-2_i64).cast_unsigned())),
            n2
        );
    }
}
