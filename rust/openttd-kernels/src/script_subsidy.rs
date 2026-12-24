/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all subsidy related functions (`script/api/script_subsidy.cpp`).
//!
//! Contract: the script API runs under the game-state mutex, and the subsidies are read in
//! place in their pool. The native wrapper passes the clock table, which says whether the economy
//! follows the calendar.

use crate::cargo_type::CargoType;
use crate::industry_type::IndustryID;
use crate::script_cargo::is_valid_cargo;
use crate::script_company::{self, CompanyID};
use crate::script_date::Date;
use crate::script_error::{enforce_deity_mode, enforce_precondition};
use crate::script_host::Services;
use crate::script_industry::is_valid_industry;
use crate::script_object::CommandPlan;
use crate::script_town::is_valid_town;
use crate::source_type::{Source, SourceID, SourceType};
use crate::subsidy::CmdCreateSubsidy;
use crate::subsidy_base::{SUBSIDY_POOL, Subsidy};
use crate::subsidy_type::SubsidyID;
use crate::timer_game_common::{ClockServices, economy_date};
use crate::timer_game_economy::{convert_date_to_ymd, convert_ymd_to_date};
use crate::town_type::TownID;

/// `ScriptSubsidy::SubsidyParticipantType`: enumeration for source and destination of a
/// subsidy.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubsidyParticipantType(u32);
impl SubsidyParticipantType {
    /* Values are important, as they represent the internal state of the game.
     *  It is originally named SourceType. SourceType::Headquarters is intentionally
     *  left out, as it cannot be used for Subsidies. */
    /// Subsidy participant is an industry
    pub const SPT_INDUSTRY: Self = Self(0);
    /// Subsidy participant is a town
    pub const SPT_TOWN: Self = Self(1);
    /// Invalid/unknown participant type
    pub const SPT_INVALID: Self = Self(0xFF);

    /// `static_cast<SubsidyParticipantType>(type)`.
    fn of(source_type: SourceType) -> Self {
        Self(u32::from(source_type.to_underlying()))
    }
}

/// What `read` reads of the subsidy, or `None` when the index is not valid. `read` calls
/// nothing that can reach a subsidy, so the borrow is the only one.
#[expect(unsafe_code, reason = "a short borrow of the live subsidy")]
fn read_subsidy<T>(subsidy_id: SubsidyID, read: impl FnOnce(&Subsidy) -> T) -> Option<T> {
    // SAFETY: The module's contract: a live subsidy, borrowed only for `read`.
    SUBSIDY_POOL
        .get_if_valid(subsidy_id)
        .map(|s| unsafe { read(&*s) })
}

/// `ScriptSubsidy::IsValidSubsidy`: check whether this is a valid `SubsidyID`.
pub(crate) fn is_valid_subsidy(subsidy_id: SubsidyID) -> bool {
    SUBSIDY_POOL.get_if_valid(subsidy_id).is_some()
}

/// `ScriptSubsidy::IsAwarded`: checks whether this subsidy is already awarded to some company.
pub(crate) fn is_awarded(subsidy_id: SubsidyID) -> bool {
    read_subsidy(subsidy_id, Subsidy::is_awarded).unwrap_or(false)
}

/// One side of a new subsidy: its type and the ID the script gives for it.
#[derive(Clone, Copy)]
pub(crate) struct Participant {
    /// The type of the subsidy on this side.
    pub(crate) r#type: SubsidyParticipantType,
    /// The ID of this side.
    pub(crate) id: i64,
}
impl Participant {
    /// `static_cast<SourceID>(id)`, and the same narrowing to an industry's or a town's ID.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ScriptSubsidy::Create narrows the SQInteger to the uint16_t ID"
    )]
    const fn source_id(self) -> u16 {
        self.id as u16
    }

    /// Whether the type is one a subsidy can have.
    fn has_valid_type(self) -> bool {
        self.r#type == SubsidyParticipantType::SPT_INDUSTRY
            || self.r#type == SubsidyParticipantType::SPT_TOWN
    }

    /// Whether the ID names a valid industry or town of the type.
    fn is_valid(self) -> bool {
        (self.r#type == SubsidyParticipantType::SPT_INDUSTRY
            && is_valid_industry(IndustryID::from_base(self.source_id())))
            || (self.r#type == SubsidyParticipantType::SPT_TOWN
                && is_valid_town(TownID::from_base(self.source_id())))
    }

    /// The game's source of a valid participant.
    fn source(self) -> Source {
        Source {
            id: SourceID::from_base(self.source_id()),
            r#type: if self.r#type == SubsidyParticipantType::SPT_INDUSTRY {
                SourceType::Industry
            } else {
                SourceType::Town
            },
        }
    }
}

/// `ScriptSubsidy::Create`: create a new subsidy.
pub(crate) fn create(
    cargo_type: CargoType,
    from: Participant,
    to: Participant,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_cargo(cargo_type)) {
        return false;
    }
    if !enforce_precondition(from.has_valid_type()) {
        return false;
    }
    if !enforce_precondition(to.has_valid_type()) {
        return false;
    }
    if !enforce_precondition(from.is_valid()) {
        return false;
    }
    if !enforce_precondition(to.is_valid()) {
        return false;
    }

    plan.write(&CmdCreateSubsidy {
        cargo_type,
        src: from.source(),
        dst: to.source(),
    });
    true
}

/// `ScriptSubsidy::GetAwardedTo`: get the company index of the company this subsidy is awarded
/// to.
pub(crate) fn get_awarded_to(subsidy_id: SubsidyID) -> CompanyID {
    read_subsidy(subsidy_id, |s| s.is_awarded().then_some(s.awarded))
        .flatten()
        .map_or(
            CompanyID::COMPANY_INVALID,
            script_company::to_script_company_id,
        )
}

/// `ScriptSubsidy::GetExpireDate`: get the date this subsidy expires. In case the subsidy is
/// already awarded, return the date the subsidy expires, else, return the date the offer
/// expires.
pub(crate) fn get_expire_date(clock: &ClockServices, subsidy_id: SubsidyID) -> Date {
    let Some(remaining) = read_subsidy(subsidy_id, |s| s.remaining) else {
        return Date::DATE_INVALID;
    };

    let mut ymd = convert_date_to_ymd(clock, economy_date());
    ymd.day = 1;
    let m = u32::from(ymd.month) + u32::from(remaining);
    ymd.month = (m % 12) as u8;
    ymd.year += crate::timer_game_economy::EconomyYear::from_base((m / 12).cast_signed());

    Date::from_underlying(convert_ymd_to_date(clock, ymd.year, ymd.month, ymd.day).base())
}

/// `ScriptSubsidy::GetCargoType`: get the cargo type that has to be transported in order to be
/// awarded this subsidy.
pub(crate) fn get_cargo_type(subsidy_id: SubsidyID) -> CargoType {
    read_subsidy(subsidy_id, |s| s.cargo_type).unwrap_or(CargoType::INVALID_CARGO)
}

/// `ScriptSubsidy::GetSourceType`: returns the type of source of subsidy.
pub(crate) fn get_source_type(subsidy_id: SubsidyID) -> SubsidyParticipantType {
    read_subsidy(subsidy_id, |s| SubsidyParticipantType::of(s.src.r#type))
        .unwrap_or(SubsidyParticipantType::SPT_INVALID)
}

/// `ScriptSubsidy::GetSourceIndex`: return the source `IndustryID/TownID` the subsidy is for.
pub(crate) fn get_source_index(subsidy_id: SubsidyID) -> i64 {
    i64::from(
        read_subsidy(subsidy_id, |s| s.src.id)
            .unwrap_or(Source::Invalid)
            .base(),
    )
}

/// `ScriptSubsidy::GetDestinationType`: returns the type of destination of subsidy.
pub(crate) fn get_destination_type(subsidy_id: SubsidyID) -> SubsidyParticipantType {
    read_subsidy(subsidy_id, |s| SubsidyParticipantType::of(s.dst.r#type))
        .unwrap_or(SubsidyParticipantType::SPT_INVALID)
}

/// `ScriptSubsidy::GetDestinationIndex`: return the destination `IndustryID/TownID` the subsidy
/// is for.
pub(crate) fn get_destination_index(subsidy_id: SubsidyID) -> i64 {
    i64::from(
        read_subsidy(subsidy_id, |s| s.dst.id)
            .unwrap_or(Source::Invalid)
            .base(),
    )
}

/// `ScriptSubsidy::IsValidSubsidy`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_is_valid_subsidy(subsidy_id: SubsidyID) -> u8 {
    u8::from(is_valid_subsidy(subsidy_id))
}

/// `ScriptSubsidy::IsAwarded`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_is_awarded(subsidy_id: SubsidyID) -> u8 {
    u8::from(is_awarded(subsidy_id))
}

/// `ScriptSubsidy::Create`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_create(
    plan: &mut CommandPlan,
    _s: &Services,
    cargo_type: CargoType,
    from_type: SubsidyParticipantType,
    from_id: i64,
    to_type: SubsidyParticipantType,
    to_id: i64,
) -> u8 {
    let from = Participant {
        r#type: from_type,
        id: from_id,
    };
    let to = Participant {
        r#type: to_type,
        id: to_id,
    };
    u8::from(create(cargo_type, from, to, plan))
}

/// `ScriptSubsidy::GetAwardedTo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_awarded_to(subsidy_id: SubsidyID) -> CompanyID {
    get_awarded_to(subsidy_id)
}

/// `ScriptSubsidy::GetExpireDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_expire_date(
    clock: &ClockServices,
    subsidy_id: SubsidyID,
) -> Date {
    get_expire_date(clock, subsidy_id)
}

/// `ScriptSubsidy::GetCargoType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_cargo_type(subsidy_id: SubsidyID) -> CargoType {
    get_cargo_type(subsidy_id)
}

/// `ScriptSubsidy::GetSourceType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_source_type(
    subsidy_id: SubsidyID,
) -> SubsidyParticipantType {
    get_source_type(subsidy_id)
}

/// `ScriptSubsidy::GetSourceIndex`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_source_index(subsidy_id: SubsidyID) -> i64 {
    get_source_index(subsidy_id)
}

/// `ScriptSubsidy::GetDestinationType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_destination_type(
    subsidy_id: SubsidyID,
) -> SubsidyParticipantType {
    get_destination_type(subsidy_id)
}

/// `ScriptSubsidy::GetDestinationIndex`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_subsidy_get_destination_index(subsidy_id: SubsidyID) -> i64 {
    get_destination_index(subsidy_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_object::packed;

    /// `CmdCreateSubsidy(flags, CargoType cargo_type, Source src, Source dst)`: the cargo, then
    /// each source as its ID and type.
    #[test]
    fn create_subsidy_packs_each_source_as_id_and_type() {
        let side = |r#type, id| Participant { r#type, id }.source();
        assert_eq!(
            packed(&CmdCreateSubsidy {
                cargo_type: CargoType::from_base(9),
                src: side(SubsidyParticipantType::SPT_INDUSTRY, 0x1_0203),
                dst: side(SubsidyParticipantType::SPT_TOWN, 0x0405),
            }),
            [9, 0x03, 0x02, 0, 0x05, 0x04, 1]
        );
    }
}
