/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `league_type.h`.

/// ID of a league table
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeagueTableID(u8);
crate::strong_typedef_type::impl_base!(LeagueTableID, u8);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (league_type.h)"
)]
impl LeagueTableID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(255);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u8::MAX);
}
/// ID of a league table element
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeagueTableElementID(u16);
crate::strong_typedef_type::impl_base!(LeagueTableElementID, u16);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (league_type.h)"
)]
impl LeagueTableElementID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u16::MAX);
}
/// Opaque native `LeagueTableElement`; valid only while its native pool shell lives.
#[repr(C)]
pub struct LeagueTableElement {
    _private: [u8; 0],
}
/// Types of the possible link targets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkType(u8);
crate::enum_type::impl_underlying!(LinkType, u8);
impl LinkType {
    /// No link
    pub const LT_NONE: Self = Self(0);
    /// Link a tile
    pub const LT_TILE: Self = Self(1);
    /// Link an industry
    pub const LT_INDUSTRY: Self = Self(2);
    /// Link a town
    pub const LT_TOWN: Self = Self(3);
    /// Link a company
    pub const LT_COMPANY: Self = Self(4);
    /// Link a story page
    pub const LT_STORY_PAGE: Self = Self(5);
}

/// Contains either tile, industry ID, town ID, story page ID or company ID
pub type LinkTargetID = u32;

/// `Link`: a link type and its target, in the native member order.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// `type`.
    pub r#type: LinkType,
    /// `target`.
    pub target: LinkTargetID,
}
