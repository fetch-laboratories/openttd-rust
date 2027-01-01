/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to textfiles (`textfile_type.h`).

/// `TextfileType`: additional text files accompanying Tar archives.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextfileType(u8);
crate::enum_type::impl_underlying!(TextfileType, u8; to_underlying, from_underlying);

impl TextfileType {
    /// First content textfile type
    pub const TFT_CONTENT_BEGIN: Self = Self(0);
    /// Content readme
    pub const TFT_README: Self = Self(0);
    /// Content changelog
    pub const TFT_CHANGELOG: Self = Self(1);
    /// Content license
    pub const TFT_LICENSE: Self = Self(2);
    /// The number of the types before it, readme, changelog and license, which various windows have
    /// a row of buttons for.
    pub const TFT_CONTENT_END: Self = Self(3);
    /// Survey result (preview)
    pub const TFT_SURVEY_RESULT: Self = Self::TFT_CONTENT_END;
    /// Game manual/documentation file
    pub const TFT_GAME_MANUAL: Self = Self(4);
}
