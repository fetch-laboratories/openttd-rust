/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The vocabulary of the admin protocol from `network/core/tcp_admin.h` that Rust uses. The
//! protocol itself is C++ until #1199.

/// `AdminUpdateFrequency`: update frequencies an admin can register, retaining every underlying
/// `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminUpdateFrequency(u8);
crate::enum_type::impl_underlying!(AdminUpdateFrequency, u8; to_underlying);

impl AdminUpdateFrequency {
    /// The admin can poll this.
    pub const Poll: Self = Self(0);
    /// The admin gets information about this on a daily basis.
    pub const Daily: Self = Self(1);
    /// The admin gets information about this on a weekly basis.
    pub const Weekly: Self = Self(2);
    /// The admin gets information about this on a monthly basis.
    pub const Monthly: Self = Self(3);
    /// The admin gets information about this on a quarterly basis.
    pub const Quarterly: Self = Self(4);
    /// The admin gets information about this on a yearly basis.
    pub const Annually: Self = Self(5);
    /// The admin gets information about this when it changes.
    pub const Automatic: Self = Self(6);
}
