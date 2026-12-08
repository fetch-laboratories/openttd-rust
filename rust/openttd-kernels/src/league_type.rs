/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `league_type.h`.
#![allow(missing_docs)]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeagueTableID(pub u8);
impl LeagueTableID {
    /// Native `INVALID`.
    pub const INVALID: Self = Self(u8::MAX);
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeagueTableElementID(pub u16);
impl LeagueTableElementID {
    /// Native `INVALID`.
    pub const INVALID: Self = Self(u16::MAX);
}
#[repr(C)]
pub struct LeagueTableElement {
    _private: [u8; 0],
}
/// Types of the possible link targets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkType(pub u8);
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

impl LeagueTableID {
    /// Native `PoolID::Begin()`.
    pub const BEGIN: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const END: Self = Self(255);
}

impl LeagueTableElementID {
    /// Native `PoolID::Begin()`.
    pub const BEGIN: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const END: Self = Self(64000);
}
