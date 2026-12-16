/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `depot_type.h`.

/// Type for the unique identifier of depots.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepotID(u16);
crate::strong_typedef_type::impl_base!(DepotID, u16);

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (depot_type.h)"
)]
impl DepotID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}

/// Opaque native `Depot`; valid only while its native pool shell lives.
#[repr(C)]
pub struct Depot {
    _private: [u8; 0],
}
/// Native `MAX_LENGTH_DEPOT_NAME_CHARS`.
pub const MAX_LENGTH_DEPOT_NAME_CHARS: usize = 32;
