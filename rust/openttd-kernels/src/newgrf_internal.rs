/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_internal.h`: the property parser results and limits Rust uses.

/// `ChangeInfoResult`: possible return values for the `GrfChangeInfoHandler` functions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeInfoResult(u8);
crate::enum_type::impl_underlying!(ChangeInfoResult, u8; to_underlying);

impl ChangeInfoResult {
    /// Variable was parsed and read.
    pub const CIR_SUCCESS: Self = Self(0);
    /// GRF was disabled due to error.
    pub const CIR_DISABLED: Self = Self(1);
    /// Variable was parsed but unread.
    pub const CIR_UNHANDLED: Self = Self(2);
    /// Variable is unknown.
    pub const CIR_UNKNOWN: Self = Self(3);
    /// Attempt to modify an invalid ID.
    pub const CIR_INVALID_ID: Self = Self(4);
}

/// `MAX_SPRITEGROUP`: maximum GRF-local ID for a spritegroup.
pub const MAX_SPRITEGROUP: u32 = u8::MAX as u32;
