/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `story_type.h`.

/// ID of a story page element
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageElementID(u16);
crate::strong_typedef_type::impl_base!(StoryPageElementID, u16);
impl StoryPageElementID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u16::MAX);
}
/// ID of a story page
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoryPageID(u16);
crate::strong_typedef_type::impl_base!(StoryPageID, u16);
impl StoryPageID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u16::MAX);
}
