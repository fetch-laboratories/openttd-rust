/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Inline cargo-source representation from `source_type.h`.

use crate::strings_type::StringID;
use crate::table::strings::{STR_INDUSTRY_NAME, STR_TOWN_NAME};
/// `Source`: a location from where cargo can come from (or go to). Specifically industries,
/// towns and headquarters. Padding carries no state.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Source {
    /// Index of industry/town/HQ, `Source::Invalid` if unknown/invalid.
    pub id: SourceID,
    /// Type of `id`.
    pub r#type: SourceType,
}
impl Source {
    /// Invalid/unknown index of source.
    #[allow(non_upper_case_globals, reason = "the original's `Source::Invalid`")]
    pub const Invalid: SourceID = SourceID(0xFFFF);
    /// `Source(TownID, SourceType::Town)`: a town source.
    #[must_use]
    pub const fn town(id: crate::town_type::TownID) -> Self {
        Self {
            id: SourceID(id.base()),
            r#type: SourceType::Town,
        }
    }
    /// `Source(IndustryID, SourceType::Industry)`: an industry source.
    #[must_use]
    pub const fn industry(id: crate::industry_type::IndustryID) -> Self {
        Self {
            id: SourceID(id.base()),
            r#type: SourceType::Industry,
        }
    }
    /// `Source::ToIndustryID`, with its assertion that the source is an industry.
    #[must_use]
    pub fn to_industry_id(self) -> crate::industry_type::IndustryID {
        crate::services_assert::assert_with(|| self.r#type == SourceType::Industry);
        crate::industry_type::IndustryID::from_base(self.id.0)
    }
    /// `Source::ToTownID`, with its assertion that the source is a town.
    #[must_use]
    pub fn to_town_id(self) -> crate::town_type::TownID {
        crate::services_assert::assert_with(|| self.r#type == SourceType::Town);
        crate::town_type::TownID::from_base(self.id.0)
    }
    /// `Source::MakeInvalid`.
    pub const fn make_invalid(&mut self) {
        self.id = Self::Invalid;
    }
    /// `Source::IsValid`.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.id.0 != Self::Invalid.0
    }
    /// `Source::GetNewsReference`: get the `NewsReference` for a subsidy Source.
    #[must_use]
    pub fn get_news_reference(self) -> crate::news_type::NewsReference {
        match self.r#type {
            SourceType::Industry => crate::news_type::NewsReference::Industry(
                crate::industry_type::IndustryID::from_base(self.id.0),
            ),
            SourceType::Town => crate::news_type::NewsReference::Town(
                crate::town_type::TownID::from_base(self.id.0),
            ),
            _ => crate::services_assert::not_reached(),
        }
    }
    /// `Source::GetFormat`: get the format string for a subsidy Source.
    #[must_use]
    pub fn get_format(self) -> StringID {
        match self.r#type {
            SourceType::Industry => STR_INDUSTRY_NAME,
            SourceType::Town => STR_TOWN_NAME,
            _ => crate::services_assert::not_reached(),
        }
    }
}

/// Native `SourceType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceType(pub u8);
crate::enum_type::impl_underlying!(SourceType, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class SourceType` (source_type.h)"
)]
impl SourceType {
    /// Source/destination is an industry
    pub const Industry: Self = Self(0);
    /// Source/destination is a town
    pub const Town: Self = Self(1);
    /// Source/destination are company headquarters
    pub const Headquarters: Self = Self(2);
}

/// Native `SourceID`: either industry ID, town ID or company ID (or `Source::Invalid`), retaining
/// every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceID(pub u16);
crate::strong_typedef_type::impl_base!(SourceID, u16);
