/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared definitions from `group.h`.

use crate::group_type::GroupID;

/// Native `GroupFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupFlag(u8);
crate::enum_type::impl_underlying!(GroupFlag, u8; from_underlying);

impl GroupFlag {
    /// If set, the global autoreplace has no effect on the group
    #[allow(
        non_upper_case_globals,
        reason = "the original enumerator `GroupFlag::ReplaceProtection`"
    )]
    pub const ReplaceProtection: Self = Self(0);
    /// If set, autoreplace will perform wagon removal on vehicles in this group.
    #[allow(
        non_upper_case_globals,
        reason = "the original enumerator `GroupFlag::ReplaceWagonRemoval`"
    )]
    pub const ReplaceWagonRemoval: Self = Self(1);
}

/// Native `GroupFlags`, retaining every underlying `u8` mask.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupFlags(u8);
crate::strong_typedef_type::impl_base!(GroupFlags, u8; from_base);

impl GroupFlags {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: GroupFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native `BaseBitSet::Set` of one element.
    pub fn set(&mut self, element: GroupFlag) {
        self.0 = crate::base_bitset_type::set_u8(self.0, element.0);
    }
    /// Native `BaseBitSet::Reset` of one element.
    pub fn reset(&mut self, element: GroupFlag) {
        self.0 = crate::base_bitset_type::reset_u8(self.0, element.0);
    }
}

crate::base_bitset_type::impl_bitset_ops!(GroupFlags);

/// `IsDefaultGroupID`: checks if a `GroupID` stands for default vehicles of a company.
pub(crate) fn is_default_group_id(index: GroupID) -> bool {
    index == GroupID::DEFAULT_GROUP
}

/// `IsAllGroupID`: checks if a `GroupID` stands for all vehicles of a company.
pub(crate) fn is_all_group_id(id_g: GroupID) -> bool {
    id_g == GroupID::ALL_GROUP
}
