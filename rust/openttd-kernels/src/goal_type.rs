/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `goal_type.h`.

/// ID of a goal
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoalID(u16);
crate::strong_typedef_type::impl_base!(GoalID, u16);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (goal_type.h)"
)]
impl GoalID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u16::MAX);
}
/// Opaque native `Goal`; valid only while its native pool shell lives.
#[repr(C)]
pub struct Goal {
    _private: [u8; 0],
}
/// Amount of buttons available.
pub const GOAL_QUESTION_BUTTON_COUNT: u32 = 18;

/// `GoalQuestionType`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoalQuestionType(u8);
crate::enum_type::impl_underlying!(GoalQuestionType, u8);
impl GoalQuestionType {
    /// Native `GQT_QUESTION`.
    pub const GQT_QUESTION: Self = Self(0);
    /// Native `GQT_INFORMATION`.
    pub const GQT_INFORMATION: Self = Self(1);
    /// Native `GQT_WARNING`.
    pub const GQT_WARNING: Self = Self(2);
    /// Native `GQT_ERROR`.
    pub const GQT_ERROR: Self = Self(3);
    /// Native `GQT_END`.
    pub const GQT_END: Self = Self(4);
}

/// Types of goal destinations
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoalType(u8);
crate::enum_type::impl_underlying!(GoalType, u8);
impl GoalType {
    /// Destination is not linked
    pub const GT_NONE: Self = Self(0);
    /// Destination is a tile
    pub const GT_TILE: Self = Self(1);
    /// Destination is an industry
    pub const GT_INDUSTRY: Self = Self(2);
    /// Destination is a town
    pub const GT_TOWN: Self = Self(3);
    /// Destination is a company
    pub const GT_COMPANY: Self = Self(4);
    /// Destination is a story page
    pub const GT_STORY_PAGE: Self = Self(5);
}

/// Contains either tile, industry ID, town ID, company ID, or story page ID
pub type GoalTypeID = u32;
