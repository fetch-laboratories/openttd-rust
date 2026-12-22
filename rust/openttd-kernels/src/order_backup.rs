/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `order_backup.h`. `orders.rs` holds the backups' record, pool and
//! bodies.

/// Unique identifier for an order backup, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderBackupID(u8);
crate::strong_typedef_type::impl_base!(OrderBackupID, u8);
impl crate::pool::PoolId for OrderBackupID {
    fn index(self) -> usize {
        usize::from(self.0)
    }
}

#[expect(
    non_upper_case_globals,
    reason = "`PoolID::Begin` and `End` (order_backup.h)"
)]
impl OrderBackupID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(255);
}
