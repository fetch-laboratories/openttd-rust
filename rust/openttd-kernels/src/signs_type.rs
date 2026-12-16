/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types and constants from `signs_type.h`.

/// The type of the IDs of signs.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SignID(u16);
crate::strong_typedef_type::impl_base!(SignID, u16; #[cfg(test)] base, from_base);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (signs_type.h)"
)]
impl SignID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `INVALID`.
    pub const Invalid: Self = Self(u16::MAX);
}
/// Opaque native `Sign`; valid only while its native pool shell lives.
#[repr(C)]
pub struct Sign {
    _private: [u8; 0],
}
/// Native `MAX_LENGTH_SIGN_NAME_CHARS`.
pub const MAX_LENGTH_SIGN_NAME_CHARS: usize = 32;
