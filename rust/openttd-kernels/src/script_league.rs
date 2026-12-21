/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles league table related functions (`script/api/script_league.cpp`).
//!
//! League tables and their elements stay in their native pools, read through the objectives
//! table ([`Objectives`]) under its contract. A wrapper keeps a native holder for each text it
//! takes and hands their inputs to the body, which encodes them at the original's points; a
//! fatal error of the encoder reaches `ScriptObject::DoPlanned`, which throws it once no Rust
//! frame is on the stack.

use crate::league_type::{LeagueTableElementID, LeagueTableID, Link};
use crate::objectives::{
    CmdCreateLeagueTable, CmdCreateLeagueTableElement, CmdRemoveLeagueTableElement,
    CmdUpdateLeagueTableElementData, CmdUpdateLeagueTableElementScore, Services as Objectives,
    is_valid_link,
};
use crate::script_company::{self, CompanyID};
use crate::script_error::{
    enforce_deity_mode, enforce_precondition, enforce_precondition_encoded_text,
};
use crate::script_host::{self, Services};
use crate::script_object::{CommandPlan, FatalError};
use crate::script_text::{self, TextInput};

/// `ScriptLeagueTable::LinkType`: the type of a link; part of the in-game `LinkType` values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkType(u8);
impl LinkType {
    /// `(::LinkType)link_type`.
    fn link_type(self) -> crate::league_type::LinkType {
        crate::league_type::LinkType::from_underlying(self.0)
    }
}

/// `(::LinkTargetID)link_target` of a script integer.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptLeagueTable's (::LinkTargetID)link_target and Link's LinkTargetID parameter"
)]
const fn link_target_id(link_target: i64) -> u32 {
    link_target as u32
}

/// `Link((::LinkType)link_type, link_target)`.
fn link(link_type: LinkType, link_target: i64) -> Link {
    Link {
        r#type: link_type.link_type(),
        target: link_target_id(link_target),
    }
}

/// `company == ScriptCompany::COMPANY_INVALID || ResolveCompanyID(company) !=
/// COMPANY_INVALID`.
fn is_company_or_invalid(s: &Services, company: CompanyID) -> bool {
    company == CompanyID::COMPANY_INVALID
        || script_company::resolve_company_id(s.command.shared, company)
            != CompanyID::COMPANY_INVALID
}

/// `ScriptLeagueTable::IsValidLeagueTable`: checks whether the given league table is valid.
pub(crate) fn is_valid_league_table(o: &Objectives, table_id: LeagueTableID) -> bool {
    (o.table_valid)(table_id)
}

/// `ScriptLeagueTable::IsValidLeagueTableElement`: checks whether the given league table
/// element is valid.
pub(crate) fn is_valid_league_table_element(
    o: &Objectives,
    element_id: LeagueTableElementID,
) -> bool {
    !(o.entry)(element_id).is_null()
}

/// The texts of `ScriptLeagueTable::New`, in the original's order.
pub(crate) struct New<'a> {
    /// The title of the table.
    pub(crate) title: &'a TextInput,
    /// Text to show above the table.
    pub(crate) header: &'a TextInput,
    /// Text to show below the table.
    pub(crate) footer: &'a TextInput,
}

/// `ScriptLeagueTable::New`: create a new league table.
pub(crate) fn new(args: &New<'_>, plan: &mut CommandPlan) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(!args.title.is_null()) {
        return Ok(false);
    }
    let encoded_title = script_text::encode(args.title)?;
    if !enforce_precondition_encoded_text(encoded_title.as_bytes()) {
        return Ok(false);
    }

    let encoded_header = script_text::encode_optional(args.header)?;
    let encoded_footer = script_text::encode_optional(args.footer)?;

    plan.write_with_callback(&CmdCreateLeagueTable {
        title: encoded_title.as_bytes(),
        header: encoded_header.as_bytes(),
        footer: encoded_footer.as_bytes(),
    });
    Ok(true)
}

/// The arguments of `ScriptLeagueTable::NewElement`, in the original's order.
pub(crate) struct NewElement<'a> {
    /// The table to add the element to.
    pub(crate) table: LeagueTableID,
    /// The value that elements are ordered by.
    pub(crate) rating: i64,
    /// The company to show the colour blob for, or `COMPANY_INVALID`.
    pub(crate) company: CompanyID,
    /// The text of the element.
    pub(crate) text: &'a TextInput,
    /// The text representation of the score.
    pub(crate) score: &'a TextInput,
    /// The type of the referenced object.
    pub(crate) link_type: LinkType,
    /// The ID of the referenced object.
    pub(crate) link_target: i64,
}

/// `ScriptLeagueTable::NewElement`: create a new league table element.
pub(crate) fn new_element(
    s: &Services,
    args: &NewElement<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let o = script_host::objectives(s);
    if !enforce_deity_mode() {
        return Ok(false);
    }

    if !enforce_precondition(is_valid_league_table(o, args.table)) {
        return Ok(false);
    }

    if !enforce_precondition(is_company_or_invalid(s, args.company)) {
        return Ok(false);
    }
    let c = script_company::from_script_company_id(args.company);

    if !enforce_precondition(!args.text.is_null()) {
        return Ok(false);
    }
    let encoded_text = script_text::encode(args.text)?;
    if !enforce_precondition_encoded_text(encoded_text.as_bytes()) {
        return Ok(false);
    }

    if !enforce_precondition(!args.score.is_null()) {
        return Ok(false);
    }
    let encoded_score = script_text::encode(args.score)?;
    if !enforce_precondition_encoded_text(encoded_score.as_bytes()) {
        return Ok(false);
    }

    if !enforce_precondition(is_valid_link(o, link(args.link_type, args.link_target))) {
        return Ok(false);
    }

    plan.write_with_callback(&CmdCreateLeagueTableElement {
        table: args.table,
        rating: args.rating,
        company: c,
        text: encoded_text.as_bytes(),
        score: encoded_score.as_bytes(),
        link_type: args.link_type.link_type(),
        link_target: link_target_id(args.link_target),
    });
    Ok(true)
}

/// The arguments of `ScriptLeagueTable::UpdateElementData`, in the original's order.
pub(crate) struct UpdateElementData<'a> {
    /// The element to update.
    pub(crate) element: LeagueTableElementID,
    /// The company to show the colour blob for, or `COMPANY_INVALID`.
    pub(crate) company: CompanyID,
    /// The new text of the element.
    pub(crate) text: &'a TextInput,
    /// The type of the referenced object.
    pub(crate) link_type: LinkType,
    /// The ID of the referenced object.
    pub(crate) link_target: i64,
}

/// `ScriptLeagueTable::UpdateElementData`: update the attributes of a league table element.
pub(crate) fn update_element_data(
    s: &Services,
    args: &UpdateElementData<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    let o = script_host::objectives(s);
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_league_table_element(o, args.element)) {
        return Ok(false);
    }

    if !enforce_precondition(is_company_or_invalid(s, args.company)) {
        return Ok(false);
    }
    let c = script_company::from_script_company_id(args.company);

    if !enforce_precondition(!args.text.is_null()) {
        return Ok(false);
    }
    let encoded_text = script_text::encode(args.text)?;
    if !enforce_precondition_encoded_text(encoded_text.as_bytes()) {
        return Ok(false);
    }

    if !enforce_precondition(is_valid_link(o, link(args.link_type, args.link_target))) {
        return Ok(false);
    }

    plan.write(&CmdUpdateLeagueTableElementData {
        element: args.element,
        company: c,
        text: encoded_text.as_bytes(),
        link_type: args.link_type.link_type(),
        link_target: link_target_id(args.link_target),
    });
    Ok(true)
}

/// `ScriptLeagueTable::UpdateElementScore`: update the score of a league table element.
pub(crate) fn update_element_score(
    s: &Services,
    element: LeagueTableElementID,
    rating: i64,
    score: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_league_table_element(
        script_host::objectives(s),
        element,
    )) {
        return Ok(false);
    }

    if !enforce_precondition(!score.is_null()) {
        return Ok(false);
    }
    let encoded_score = script_text::encode(score)?;
    if !enforce_precondition_encoded_text(encoded_score.as_bytes()) {
        return Ok(false);
    }

    plan.write(&CmdUpdateLeagueTableElementScore {
        element,
        rating,
        score: encoded_score.as_bytes(),
    });
    Ok(true)
}

/// `ScriptLeagueTable::RemoveElement`: remove a league table element.
pub(crate) fn remove_element(
    s: &Services,
    element: LeagueTableElementID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_league_table_element(
        script_host::objectives(s),
        element,
    )) {
        return false;
    }

    plan.write(&CmdRemoveLeagueTableElement { element });
    true
}

/// `ScriptLeagueTable::IsValidLeagueTable`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_league_is_valid_league_table(
    s: &Services,
    table_id: LeagueTableID,
) -> u8 {
    u8::from(is_valid_league_table(script_host::objectives(s), table_id))
}

/// `ScriptLeagueTable::New`.
///
/// # Safety
/// The three texts are the wrapper's live inputs.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_league_new(
    plan: &mut CommandPlan,
    _s: &Services,
    title: *const TextInput,
    header: *const TextInput,
    footer: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let args = unsafe {
        New {
            title: &*title,
            header: &*header,
            footer: &*footer,
        }
    };
    let result = new(&args, plan);
    plan.status(result).base()
}

/// `ScriptLeagueTable::IsValidLeagueTableElement`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_league_is_valid_league_table_element(
    s: &Services,
    element_id: LeagueTableElementID,
) -> u8 {
    u8::from(is_valid_league_table_element(
        script_host::objectives(s),
        element_id,
    ))
}

/// `ScriptLeagueTable::NewElement`.
///
/// # Safety
/// `text` and `score` are the wrapper's live inputs.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_league_new_element(
    plan: &mut CommandPlan,
    s: &Services,
    table: LeagueTableID,
    rating: i64,
    company: CompanyID,
    text: *const TextInput,
    score: *const TextInput,
    link_type: LinkType,
    link_target: i64,
) -> u8 {
    // SAFETY: This function's contract.
    let (text, score) = unsafe { (&*text, &*score) };
    let args = NewElement {
        table,
        rating,
        company,
        text,
        score,
        link_type,
        link_target,
    };
    let result = new_element(s, &args, plan);
    plan.status(result).base()
}

/// `ScriptLeagueTable::UpdateElementData`.
///
/// # Safety
/// `text` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_league_update_element_data(
    plan: &mut CommandPlan,
    s: &Services,
    element: LeagueTableElementID,
    company: CompanyID,
    text: *const TextInput,
    link_type: LinkType,
    link_target: i64,
) -> u8 {
    let args = UpdateElementData {
        element,
        company,
        // SAFETY: This function's contract.
        text: unsafe { &*text },
        link_type,
        link_target,
    };
    let result = update_element_data(s, &args, plan);
    plan.status(result).base()
}

/// `ScriptLeagueTable::UpdateElementScore`.
///
/// # Safety
/// `score` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_league_update_element_score(
    plan: &mut CommandPlan,
    s: &Services,
    element: LeagueTableElementID,
    rating: i64,
    score: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = update_element_score(s, element, rating, unsafe { &*score }, plan);
    plan.status(result).base()
}

/// `ScriptLeagueTable::RemoveElement`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_league_remove_element(
    plan: &mut CommandPlan,
    s: &Services,
    element: LeagueTableElementID,
) -> u8 {
    u8::from(remove_element(s, element, plan))
}
