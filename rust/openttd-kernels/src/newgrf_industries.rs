/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Industry trigger and availability vocabulary from `newgrf_industries.h`.

use crate::industry_type::IndustryType;

/// Native `newgrf_industries.h::IndustryTrigger`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryTrigger(u8);
impl IndustryTrigger {
    /// Triggered each tile loop.
    pub const INDUSTRY_TRIGGER_TILELOOP_PROCESS: Self = Self(1);
    /// Triggered for the whole industry each 256 ticks.
    pub const INDUSTRY_TRIGGER_256_TICKS: Self = Self(2);
    /// Triggered on cargo delivery.
    pub const INDUSTRY_TRIGGER_CARGO_DELIVERY: Self = Self(4);
}

/// Native `newgrf_industries.h::IndustryAvailabilityCallType`, retaining the full underlying integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryAvailabilityCallType(u8);
crate::enum_type::impl_underlying!(IndustryAvailabilityCallType, u8);
impl IndustryAvailabilityCallType {
    /// during random map generation
    pub const IACT_MAPGENERATION: Self = Self(0);
    /// during creation of random ingame industry
    pub const IACT_RANDOMCREATION: Self = Self(1);
    /// from the Fund/build window
    pub const IACT_USERCREATION: Self = Self(2);
    /// from the Fund/build using prospecting
    pub const IACT_PROSPECTCREATION: Self = Self(3);
}

/// `GetIndustryProbabilityCallback`: check with callback `CBID_INDUSTRY_PROBABILITY` whether the
/// industry `type` can be built, for the reason `creation_type`.
///
/// `default_prob` is the probability
/// without that callback. For a caller without a table of services.
#[must_use]
pub fn get_industry_probability_callback(
    r#type: IndustryType,
    creation_type: IndustryAvailabilityCallType,
    default_prob: u32,
) -> u32 {
    let services = crate::industry::industry_services().resolver();
    crate::industry::resolver::get_industry_probability_callback(
        r#type,
        creation_type,
        default_prob,
        services,
    )
}
