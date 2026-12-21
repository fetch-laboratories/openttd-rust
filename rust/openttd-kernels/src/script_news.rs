/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Create a news messages (`script/api/script_news.cpp`).
//!
//! The native wrapper keeps `ScriptObjectRef counter(text)`, which holds the text for the
//! call, and hands its `Text *` as a [`TextInput`]; the body encodes it here, after the deity
//! check, as the original does. A fatal error of the encoder reaches `ScriptObject::DoPlanned`,
//! which throws it once no Rust frame is on the stack.

use crate::company_type::CompanyID as GameCompanyID;
use crate::industry_type::IndustryID;
use crate::news_cmd::CmdCustomNewsItem;
use crate::news_type::NewsReference;
use crate::script_company::{self, CompanyID};
use crate::script_error::{
    enforce_deity_mode, enforce_precondition, enforce_precondition_encoded_text,
};
use crate::script_host::{self, Services};
use crate::script_industry::is_valid_industry;
use crate::script_map::is_valid_tile;
use crate::script_object::{CommandPlan, FatalError};
use crate::script_station::is_valid_station;
use crate::script_text::{self, TextInput};
use crate::script_town::is_valid_town;
use crate::station_type::StationID;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;

/// `ScriptNews::NewsType`: enumeration for the news categories, the in-game `NewsType` values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewsType(u32);
impl NewsType {
    /// Category economy.
    pub const NT_ECONOMY: Self = Self(crate::news_type::NewsType::Economy.to_underlying() as u32);
    /// Category subsidies.
    pub const NT_SUBSIDIES: Self =
        Self(crate::news_type::NewsType::Subsidies.to_underlying() as u32);
    /// Category general.
    pub const NT_GENERAL: Self = Self(crate::news_type::NewsType::General.to_underlying() as u32);
}

impl NewsType {
    /// `(::NewsType)type`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ScriptNews::Create's (::NewsType)type"
    )]
    fn news_type(self) -> crate::news_type::NewsType {
        crate::news_type::NewsType::from_underlying(self.0 as u8)
    }
}

/// `ScriptNews::NewsReferenceType`: reference to a game object.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewsReferenceType(u32);
impl NewsReferenceType {
    /// No reference supplied.
    pub const NR_NONE: Self = Self(0);
    /// Reference location, scroll to the location when clicking on the news.
    pub const NR_TILE: Self = Self(1);
    /// Reference station, scroll to the station when clicking on the news. Delete news when
    /// the station is deleted.
    pub const NR_STATION: Self = Self(2);
    /// Reference industry, scrolls to the industry when clicking on the news. Delete news
    /// when the industry is deleted.
    pub const NR_INDUSTRY: Self = Self(3);
    /// Reference town, scroll to the town when clicking on the news.
    pub const NR_TOWN: Self = Self(4);
}

/// `::TileIndex(reference)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptNews::Create's ::TileIndex(reference)"
)]
fn tile(reference: i64) -> TileIndex {
    TileIndex::from_base(reference as u32)
}

/// `static_cast<...ID>(reference)` of a 16-bit pool ID.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptNews::Create's static_cast<StationID/IndustryID/TownID>(reference)"
)]
fn id16(reference: i64) -> u16 {
    reference as u16
}

/// `CreateReference`: the in-game reference of a script reference.
fn create_reference(ref_type: NewsReferenceType, reference: i64) -> NewsReference {
    match ref_type {
        NewsReferenceType::NR_NONE => NewsReference::None,
        NewsReferenceType::NR_TILE => NewsReference::Tile(tile(reference)),
        NewsReferenceType::NR_STATION => {
            NewsReference::Station(StationID::from_base(id16(reference)))
        }
        NewsReferenceType::NR_INDUSTRY => {
            NewsReference::Industry(IndustryID::from_base(id16(reference)))
        }
        NewsReferenceType::NR_TOWN => NewsReference::Town(TownID::from_base(id16(reference))),
        _ => crate::services_assert::not_reached(),
    }
}

/// The arguments of `ScriptNews::Create`, in the original's order.
pub(crate) struct Create<'a> {
    /// The type of the news.
    pub(crate) r#type: NewsType,
    /// The text message for the news, which may hold no text.
    pub(crate) text: &'a TextInput,
    /// The company, or `COMPANY_INVALID` for all.
    pub(crate) company: CompanyID,
    /// Type of referred game object.
    pub(crate) ref_type: NewsReferenceType,
    /// The referenced game object.
    pub(crate) reference: i64,
}

/// `ScriptNews::Create`: create a news message for everybody, or for one company.
pub(crate) fn create(
    s: &Services,
    args: &Create<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let shared = s.command.shared;
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(!args.text.is_null()) {
        return Ok(false);
    }
    let encoded = script_text::encode(args.text)?;
    if !enforce_precondition_encoded_text(&encoded) {
        return Ok(false);
    }
    if !enforce_precondition(
        args.r#type == NewsType::NT_ECONOMY
            || args.r#type == NewsType::NT_SUBSIDIES
            || args.r#type == NewsType::NT_GENERAL,
    ) {
        return Ok(false);
    }
    if !enforce_precondition(
        args.company == CompanyID::COMPANY_INVALID
            || script_company::resolve_company_id(shared, args.company)
                != CompanyID::COMPANY_INVALID,
    ) {
        return Ok(false);
    }
    let reference = args.reference;
    if !enforce_precondition(
        (args.ref_type == NewsReferenceType::NR_NONE)
            || (args.ref_type == NewsReferenceType::NR_TILE
                && is_valid_tile(&script_host::world(s), tile(reference)))
            || (args.ref_type == NewsReferenceType::NR_STATION
                && is_valid_station(shared, StationID::from_base(id16(reference))))
            || (args.ref_type == NewsReferenceType::NR_INDUSTRY
                && is_valid_industry(s, IndustryID::from_base(id16(reference))))
            || (args.ref_type == NewsReferenceType::NR_TOWN
                && is_valid_town(s, TownID::from_base(id16(reference)))),
    ) {
        return Ok(false);
    }

    let c: GameCompanyID = script_company::from_script_company_id(args.company);

    plan.write(&CmdCustomNewsItem {
        r#type: args.r#type.news_type(),
        company: c,
        reference: create_reference(args.ref_type, reference),
        text: &encoded,
    });
    Ok(true)
}

/// `ScriptNews::Create`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_news_create(
    plan: &mut CommandPlan,
    s: &Services,
    text: *const TextInput,
    r#type: NewsType,
    company: CompanyID,
    ref_type: NewsReferenceType,
    reference: i64,
) -> u8 {
    let args = Create {
        r#type,
        // SAFETY: This function's contract.
        text: unsafe { &*text },
        company,
        ref_type,
        reference,
    };
    let result = create(s, &args, plan);
    plan.status(result).base()
}
