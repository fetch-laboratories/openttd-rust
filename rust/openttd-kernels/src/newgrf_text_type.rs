/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `newgrf_text_type.h`.

/// GRF-internal string ID, distinct from an `OpenTTD` string ID.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GRFStringID(pub u32);
crate::strong_typedef_type::impl_base!(GRFStringID, u32);

impl GRFStringID {
    /// Miscellaneous GRF text range.
    pub const GRFSTR_MISC_GRF_TEXT: Self = Self(0xD000);
}
/// `StrongType::Integer`'s `TType + TBaseType`, wrapping as `uint32_t` does.
impl std::ops::Add<u32> for GRFStringID {
    type Output = Self;
    fn add(self, other: u32) -> Self {
        Self(self.0.wrapping_add(other))
    }
}
/// `GRFTextWrapper`: a reference-counted `GRFTextList`, a C++ `std::shared_ptr` opaque to
/// Rust.
#[repr(C)]
pub struct GRFTextWrapper {
    _private: [u8; 0],
}

/// `LanguageMap`: mapping of language data between a `NewGRF` and `OpenTTD`, stored in its
/// `GRFFile`. Opaque to Rust.
#[repr(C)]
pub struct LanguageMap {
    _private: [u8; 0],
}

/// Thorn indicates a Unicode string to NFO.
pub const NFO_UTF8_IDENTIFIER: u32 = 0x00DE;
