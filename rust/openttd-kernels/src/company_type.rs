/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `company_type.h` owner values. `services.cpp` asserts every value.

use crate::services::ByteSpan;

/// `MAX_COMPANIES`: `CompanyID::End().base()`.
pub const MAX_COMPANIES: u8 = CompanyID::End.base();
/// The minimum interval (in minutes) between competitors.
pub const MIN_COMPETITORS_INTERVAL: u32 = 0;
/// The maximum interval (in minutes) between competitors.
pub const MAX_COMPETITORS_INTERVAL: u32 = 500;

/// Opaque native `Company`; valid only while its native pool shell lives.
#[repr(C)]
pub struct OpenTTDCompany {
    _private: [u8; 0],
}

crate::abi::shared_records! {
    fn abi_record;
    /// `CompanyManagerFace`: the face of a company's president, which both languages copy by
    /// value.
    #[derive(Clone, Copy, Debug)]
    "CompanyManagerFace" ["company_manager_face"] => pub struct CompanyManagerFace {
        /// Company manager face style.
        pub style: u32,
        /// Company manager face bits, meaning is dependent on style.
        pub bits: u32,
        /// Face style label: a label of the constant style table (`table/company_face.rs`), or
        /// empty.
        pub style_label: ByteSpan => "OpenTTDByteSpan",
    }
}

impl Default for CompanyManagerFace {
    /// The original's member initialisers: style and bits zero and an empty label.
    fn default() -> Self {
        Self {
            style: 0,
            bits: 0,
            style_label: ByteSpan::EMPTY,
        }
    }
}

impl CompanyManagerFace {
    /// The bytes of `style_label`.
    #[expect(unsafe_code, reason = "a slice over a label of the constant table")]
    pub(crate) fn label(&self) -> &'static [u8] {
        // SAFETY: Every writer stores a label of the constant table or the empty span.
        unsafe { self.style_label.bytes() }
    }
}

/// Native `CompanyID` with its full original integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CompanyID(u8);
crate::strong_typedef_type::impl_base!(CompanyID, u8);
crate::enum_type::impl_increment!(CompanyID, u8; increment);
crate::strong_typedef_type::impl_base_compare!(CompanyID, u8);
impl CompanyID {
    /// Native first company ID.
    pub const Begin: Self = Self(0);
    /// `OWNER_BEGIN`: first owner.
    pub const OWNER_BEGIN: Self = Self::Begin;
    /// Native invalid sentinel.
    pub const Invalid: Self = Self(u8::MAX);
    /// `INVALID_OWNER`: an invalid owner.
    pub const INVALID_OWNER: Self = Self::Invalid;
}

/// Native `Owner` is the same type as `CompanyID`.
pub type Owner = CompanyID;

/// `CompanyMask`: a set of companies, one bit per `CompanyID`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompanyMask(u16);
crate::strong_typedef_type::impl_base!(CompanyMask, u16);
crate::base_bitset_type::impl_enum_bitset!(CompanyMask, CompanyID, u16; EMPTY, test);
impl CompanyMask {
    /// `BaseBitSet::MASK` of `CompanyMask`: every bit of its `uint16_t` storage.
    pub const MASK: u16 = u16::MAX;
    /// `BaseBitSet::All`: whether every company is in the set.
    #[must_use]
    pub const fn all(self) -> bool {
        self.0 == Self::MASK
    }
    /// `BaseBitSet::Any`: whether any company is in the set.
    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }
    /// `BaseBitSet::None`: whether no company is in the set.
    #[must_use]
    pub const fn none(self) -> bool {
        self.0 == 0
    }
    /// `BaseBitSet::Set`.
    pub const fn set(&mut self, company: CompanyID) -> &mut Self {
        self.0 = crate::base_bitset_type::set_u16(self.0, company.0);
        self
    }
    /// `BaseBitSet::Reset`.
    pub const fn reset(&mut self, company: CompanyID) -> &mut Self {
        self.0 = crate::base_bitset_type::reset_u16(self.0, company.0);
        self
    }
    /// `BaseBitSet::Flip`.
    pub const fn flip(&mut self, company: CompanyID) -> &mut Self {
        self.0 = crate::base_bitset_type::flip_u16(self.0, company.0);
        self
    }
    /// `BaseBitSet::Set()`: every company.
    pub const fn set_all(&mut self) -> &mut Self {
        self.0 = Self::MASK;
        self
    }
    /// `BaseBitSet::Set(company, set)`: add or remove the company.
    pub const fn set_to(&mut self, company: CompanyID, set: bool) -> &mut Self {
        if set {
            self.set(company)
        } else {
            self.reset(company)
        }
    }
    /// `BaseBitSet::Count`: the number of companies in the set.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }
}
impl CompanyID {
    /// Native `OWNER_TOWN`.
    pub const OWNER_TOWN: Self = Self(0x0F);
    /// Native `OWNER_NONE`.
    pub const OWNER_NONE: Self = Self(0x10);
    /// Native `OWNER_WATER`.
    pub const OWNER_WATER: Self = Self(0x11);
    /// Native `OWNER_DEITY`.
    pub const OWNER_DEITY: Self = Self(0x12);
    /// Native `OWNER_END`: last + 1 owner.
    pub const OWNER_END: Self = Self(0x13);
    /// Native `COMPANY_NEW_COMPANY`: the client wants a new company.
    pub const COMPANY_NEW_COMPANY: Self = Self(254);
    /// Native `COMPANY_SPECTATOR`.
    pub const COMPANY_SPECTATOR: Self = Self(0xFF);
}

/// Native name limits, including the terminating character.
pub const MAX_LENGTH_COMPANY_NAME_CHARS: usize = 32;
/// Native `MAX_LENGTH_PRESIDENT_NAME_CHARS`.
pub const MAX_LENGTH_PRESIDENT_NAME_CHARS: usize = 32;

/// `MAX_HISTORY_QUARTERS`: the maximum number of quarters kept as performance's history. The
/// pin's `uint`, held as `usize` since it is a Rust array length.
pub const MAX_HISTORY_QUARTERS: usize = 24;

/// `CompanyRemoveReason`: the reason why the company was removed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CompanyRemoveReason(u8);
crate::enum_type::impl_underlying!(CompanyRemoveReason, u8; to_underlying, from_underlying);
impl CompanyRemoveReason {
    /// The company is manually removed.
    pub const CRR_MANUAL: Self = Self(0);
    /// The company is removed due to autoclean.
    pub const CRR_AUTOCLEAN: Self = Self(1);
    /// The company went belly-up.
    pub const CRR_BANKRUPT: Self = Self(2);
    /// Sentinel for end.
    pub const CRR_END: Self = Self(3);
    /// Dummy reason for actions that don't need one; the pin defines it as `CRR_MANUAL`
    /// (`company_type.h:67`).
    pub const CRR_NONE: Self = Self::CRR_MANUAL;
}

/// `CompanyCtrlAction`: the action to do with `CMD_COMPANY_CTRL`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanyCtrlAction(u8);
crate::enum_type::impl_underlying!(CompanyCtrlAction, u8);
impl CompanyCtrlAction {
    /// Create a new company.
    pub const CCA_NEW: Self = Self(0);
    /// Create a new AI company.
    pub const CCA_NEW_AI: Self = Self(1);
    /// Delete a company.
    pub const CCA_DELETE: Self = Self(2);
    /// Sentinel for end.
    pub const CCA_END: Self = Self(3);
}

/// `CompanyAllowListCtrlAction`: the action to do with `CMD_COMPANY_ALLOW_LIST_CTRL`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanyAllowListCtrlAction(u8);
crate::enum_type::impl_underlying!(CompanyAllowListCtrlAction, u8);
impl CompanyAllowListCtrlAction {
    /// Create a public key.
    pub const CALCA_ADD: Self = Self(0);
    /// Remove a public key.
    pub const CALCA_REMOVE: Self = Self(1);
    /// Sentinel for end.
    pub const CALCA_END: Self = Self(2);
}

impl CompanyID {
    /// Native `PoolID::End()`.
    pub const End: Self = Self(15);
}
