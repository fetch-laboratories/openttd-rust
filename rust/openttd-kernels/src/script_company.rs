/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query a company's financials and statistics or build company related
//! buildings (`script_company.cpp`): the conversions between the script's and the game's
//! company, the company queries and the preconditions of the command wrappers.
//!
//! `COMPANY_SELF`, [`is_mine`] and the two livery getters mean `_current_company`; the script's
//! company mode decides only whether a command may run. Each query resolves its company once,
//! through [`resolve`]: the original's repeated `Company::Get` calls have no write between
//! them. A record a lookup returns is live, and the caller holds the game-state mutex.
//!
//! Money saturates as `OverflowSafeInt64` does, because a script may pass any `int64_t`.

use crate::cargo_type::get_sum_i32;
use crate::company::{
    self, CmdChangeBankBalance, CmdLoan, CmdSetCompanyMaxLoan, CompanyEconomyEntry, CompanyRef,
    economy,
};
use crate::company_base::COMPANY_MAX_LOAN_DEFAULT;
use crate::company_identity::{
    CmdRenameCompany, CmdRenamePresident, CmdSetCompanyColour, CmdSetCompanyManagerFace,
};
use crate::company_manager_face::{
    get_company_manager_face_vars, get_num_company_manager_face_styles,
    randomise_company_manager_face_bits,
};
use crate::company_type::{
    CompanyManagerFace, MAX_HISTORY_QUARTERS, MAX_LENGTH_COMPANY_NAME_CHARS,
    MAX_LENGTH_PRESIDENT_NAME_CHARS,
};
use crate::economy_type::{ExpensesType, LOAN_INTERVAL, MAX_LOAN_LIMIT};
use crate::gfx_type::Colours as GameColours;
use crate::livery::{Livery, LiveryScheme as GameLiveryScheme};
use crate::math::clamp;
use crate::misc_cmd::LoanCommand;
use crate::object_type::ObjectType;
use crate::objects::CmdBuildObject;
use crate::raw_field::read_field;
use crate::script_companymode;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_mode, enforce_precondition,
    enforce_precondition_custom_error, enforce_precondition_encoded_text,
};
use crate::script_host;
use crate::script_object::{self, CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::services::{ByteSpan, Services};
use crate::services_assert::{native_assert, native_check};
use crate::settings_table::CmdChangeCompanySetting;
use crate::signs_cmd::utf8_string_length;
use crate::tile_type::TileIndex;

/// `ScriptCompany::CompanyID`: different constants related to `CompanyID`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanyID(i32);
crate::enum_type::impl_underlying!(CompanyID, i32; to_underlying);
impl CompanyID {
    /// An invalid company.
    pub const COMPANY_INVALID: Self = Self(-1);
    /// Constant that gets resolved to the correct company index for your company.
    pub const COMPANY_SELF: Self = Self(254);
    /// Constant indicating that player is spectating (gets resolved to `COMPANY_INVALID`).
    pub const COMPANY_SPECTATOR: Self = Self(255);
}

/// `ScriptCompany::FromScriptCompanyID`: internal helper to convert from the script's company
/// to the game's internal company.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptCompany::FromScriptCompanyID's static_cast<::CompanyID>(company)"
)]
pub(crate) fn from_script_company_id(company: CompanyID) -> crate::company_type::CompanyID {
    /* If this assert gets triggered, then ScriptCompany::ResolveCompanyID needed to be called before. */
    native_check!(company != CompanyID::COMPANY_SELF && company != CompanyID::COMPANY_SPECTATOR);

    if company == CompanyID::COMPANY_INVALID {
        return crate::company_type::CompanyID::Invalid;
    }
    crate::company_type::CompanyID::from_base(company.0 as u8)
}

/// `ScriptCompany::ToScriptCompanyID`: internal helper to convert from the game's internal
/// company to the script's company.
pub(crate) fn to_script_company_id(company: crate::company_type::CompanyID) -> CompanyID {
    if company == crate::company_type::CompanyID::Invalid {
        return CompanyID::COMPANY_INVALID;
    }
    CompanyID(i32::from(company.base()))
}

/// `ScriptCompany::ResolveCompanyID`: resolved the given company index to the correct index
/// for the company. If the company index was `COMPANY_SELF` it will be resolved to the index
/// of your company. If the company with the given index does not exist it will return
/// `COMPANY_INVALID`. `_current_company` is read here, not the script's company mode.
pub(crate) fn resolve_company_id(shared: &Services, company: CompanyID) -> CompanyID {
    if company == CompanyID::COMPANY_SELF {
        let current = crate::company_type::CompanyID::from_base((shared.current_company)());
        if !crate::company_base::is_valid_id(shared, current) {
            return CompanyID::COMPANY_INVALID;
        }
        return to_script_company_id(current);
    }

    if crate::company_base::is_valid_id(
        shared,
        crate::company_type::CompanyID::from_base(from_script_company_id(company).base()),
    ) {
        company
    } else {
        CompanyID::COMPANY_INVALID
    }
}

/// `ScriptCompany::Gender`: possible genders for company presidents.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gender(i32);
impl Gender {
    /// A male person.
    pub const GENDER_MALE: Self = Self(0);
    /// A female person.
    pub const GENDER_FEMALE: Self = Self(1);
    /// An invalid gender.
    pub const GENDER_INVALID: Self = Self(-1);
}

/// `ScriptCompany::LiveryScheme`: list of different livery schemes. Its values are those of the
/// game's, and a script may pass any integer.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveryScheme(i32);
impl LiveryScheme {
    /// `(::LiveryScheme)scheme`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ScriptCompany's (::LiveryScheme) casts of the script LiveryScheme"
    )]
    const fn game_livery_scheme(self) -> GameLiveryScheme {
        GameLiveryScheme::from_underlying(self.0 as u8)
    }
}

/// `ScriptCompany::Colours`: list of colours. Its values are those of the game's, and a script
/// may pass any integer.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours(u32);
impl Colours {
    /// `::INVALID_COLOUR`.
    pub const COLOUR_INVALID: Self = Self(0xFF);

    /// `(::Colours)colour`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the script API's (::Colours) casts of the script Colours"
    )]
    pub(crate) const fn game_colours(self) -> GameColours {
        GameColours::from_underlying(self.0 as u8)
    }
    /// `(ScriptCompany::Colours)colour`.
    pub(crate) fn from_game(colour: GameColours) -> Self {
        Self(u32::from(colour.to_underlying()))
    }
}

/// `ScriptCompany::CURRENT_QUARTER`: the current quarter.
const CURRENT_QUARTER: i64 = 0;
/// `ScriptCompany::EARLIEST_QUARTER`: the earliest quarter company information is available for.
#[expect(clippy::cast_possible_wrap, reason = "the enumerator's 24")]
const EARLIEST_QUARTER: i64 = MAX_HISTORY_QUARTERS as i64;

/// `ResolveCompanyID(company)` and the live company it names, or `None` for `COMPANY_INVALID`.
fn resolve(shared: &Services, company: CompanyID) -> Option<CompanyRef> {
    let company = resolve_company_id(shared, company);
    (company != CompanyID::COMPANY_INVALID)
        .then(|| CompanyRef::get(shared, from_script_company_id(company)))
}

/// `ScriptCompany::IsMine`: check if a `CompanyID` is your `CompanyID`, to ease up checks.
pub(crate) fn is_mine(shared: &Services, company: CompanyID) -> bool {
    enforce_company_mode_valid(shared)
        && resolve_company_id(shared, company)
            == resolve_company_id(shared, CompanyID::COMPANY_SELF)
}

/// The preconditions `SetName` and `SetPresidentName` share after the company mode: the decoded
/// text, or `None` where one failed.
fn enforce_name(
    shared: &Services,
    name: &TextInput,
    max_chars: usize,
) -> Result<Option<Vec<u8>>, FatalError> {
    if !enforce_precondition(!name.is_null()) {
        return Ok(None);
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_encoded_text(&text) {
        return Ok(None);
    }
    if !enforce_precondition_custom_error(
        utf8_string_length(shared, ByteSpan::of(&text)) < max_chars,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(None);
    }
    Ok(Some(text))
}

/// `ScriptCompany::SetName`: set the name of your company.
pub(crate) fn set_name(
    shared: &Services,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_company_mode_valid(shared) {
        return Ok(false);
    }
    let Some(text) = enforce_name(shared, name, MAX_LENGTH_COMPANY_NAME_CHARS)? else {
        return Ok(false);
    };

    plan.write(&CmdRenameCompany { text: &text });
    Ok(true)
}

/// `ScriptCompany::SetPresidentName`: set the name of your president.
pub(crate) fn set_president_name(
    shared: &Services,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_company_mode_valid(shared) {
        return Ok(false);
    }
    let Some(text) = enforce_name(shared, name, MAX_LENGTH_PRESIDENT_NAME_CHARS)? else {
        return Ok(false);
    };

    plan.write(&CmdRenamePresident { text: &text });
    Ok(true)
}

/// `HasBit(cmf.style, 0) ? GENDER_FEMALE : GENDER_MALE`.
fn gender_of_style(style: u32) -> Gender {
    if crate::bitmath_func::has_bit(style, 0) {
        Gender::GENDER_FEMALE
    } else {
        Gender::GENDER_MALE
    }
}

/// `ScriptCompany::SetPresidentGender`: set the gender of the president of your company.
#[expect(
    unsafe_code,
    reason = "draws from the script's process-wide randomizer"
)]
pub(crate) fn set_president_gender(
    shared: &Services,
    gender: Gender,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(shared) {
        return false;
    }
    if !enforce_precondition(gender == Gender::GENDER_MALE || gender == Gender::GENDER_FEMALE) {
        return false;
    }
    if !enforce_precondition(get_president_gender(shared, CompanyID::COMPANY_SELF) != gender) {
        return false;
    }

    let num_styles = get_num_company_manager_face_styles();
    native_assert!(num_styles >= 2); /* At least two styles are needed to fake a gender. */

    /* Company faces no longer have a defined gender, so pick a random face style instead. */
    // SAFETY: The randomizer is live process-wide storage under the game-state mutex; nothing
    // below reaches it but through this borrow, which ends with the last draw.
    let randomizer =
        unsafe { &mut *script_object::get_randomizer(script_host::get_root_company()) };
    let mut cmf = CompanyManagerFace::default();
    loop {
        cmf.style = randomizer.next_limited(num_styles);
        if gender_of_style(cmf.style) == gender {
            break;
        }
    }

    let vars = get_company_manager_face_vars(cmf.style);
    randomise_company_manager_face_bits(&mut cmf, vars, randomizer);

    plan.write(&CmdSetCompanyManagerFace {
        style: cmf.style,
        bits: cmf.bits,
    });
    true
}

/// `ScriptCompany::GetPresidentGender`: get the gender of the president of the given company.
#[expect(unsafe_code, reason = "a field-sized load of the live company")]
pub(crate) fn get_president_gender(shared: &Services, company: CompanyID) -> Gender {
    /* Company faces no longer have a defined gender, so fake one based on the style index. This might not match
     * the face appearance. */
    resolve(shared, company).map_or(Gender::GENDER_INVALID, |c| {
        gender_of_style(read_field!(c.record(), face.style))
    })
}

/// The economy entry of a quarter from [`CURRENT_QUARTER`] to [`EARLIEST_QUARTER`], with its
/// company, or `None` for an invalid company or another quarter.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the address of a live entry, of a quarter the checks bound"
)]
fn quarter_economy(
    shared: &Services,
    company: CompanyID,
    quarter: i64,
) -> Option<(CompanyRef, *const CompanyEconomyEntry)> {
    let c = resolve(shared, company)?;
    if quarter > EARLIEST_QUARTER {
        return None;
    }
    if quarter < CURRENT_QUARTER {
        return None;
    }

    let finances = c.finances();
    // SAFETY: The live record's finances; the index is below `MAX_HISTORY_QUARTERS`, and no
    // reference is made.
    let entry = unsafe {
        if quarter == CURRENT_QUARTER {
            &raw const (*finances).cur_economy
        } else {
            (&raw const (*finances).old_economy)
                .cast::<CompanyEconomyEntry>()
                .add((quarter - 1) as usize)
        }
    };
    Some((c, entry))
}

/// `ScriptCompany::GetQuarterlyIncome`: get the income of the company's quarter.
#[expect(unsafe_code, reason = "a field-sized load of the live economy entry")]
pub(crate) fn get_quarterly_income(shared: &Services, company: CompanyID, quarter: i64) -> i64 {
    quarter_economy(shared, company, quarter).map_or(-1, |(_, entry)| read_field!(entry, income))
}

/// `ScriptCompany::GetQuarterlyExpenses`: get the expenses of the company's quarter.
#[expect(unsafe_code, reason = "a field-sized load of the live economy entry")]
pub(crate) fn get_quarterly_expenses(shared: &Services, company: CompanyID, quarter: i64) -> i64 {
    quarter_economy(shared, company, quarter).map_or(-1, |(_, entry)| read_field!(entry, expenses))
}

/// `ScriptCompany::GetQuarterlyCargoDelivered`: get the amount of cargo delivered by the given
/// company in the given quarter.
#[expect(unsafe_code, reason = "loads the live economy entry's amounts")]
pub(crate) fn get_quarterly_cargo_delivered(
    shared: &Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    quarter_economy(shared, company, quarter).map_or(-1, |(_, entry)| {
        i64::from(get_sum_i32(&read_field!(entry, delivered_cargo)))
    })
}

/// `ScriptCompany::GetQuarterlyPerformanceRating`: get the performance rating of the given
/// company in the given quarter, which the current one does not have yet.
#[expect(unsafe_code, reason = "a field-sized load of the live economy entry")]
pub(crate) fn get_quarterly_performance_rating(
    shared: &Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    quarter_economy(shared, company, quarter)
        .filter(|_| quarter != CURRENT_QUARTER)
        .map_or(-1, |(_, entry)| {
            i64::from(read_field!(entry, performance_history))
        })
}

/// `ScriptCompany::GetQuarterlyCompanyValue`: get the value of the company in the given
/// quarter; the current quarter's is calculated now.
#[expect(unsafe_code, reason = "a field-sized load of the live economy entry")]
pub(crate) fn get_quarterly_company_value(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    quarter_economy(s.command.shared, company, quarter).map_or(-1, |(c, entry)| {
        if quarter == CURRENT_QUARTER {
            company::calculate_company_value(script_host::company_services(s), c, true)
        } else {
            read_field!(entry, company_value)
        }
    })
}

/// `ScriptCompany::GetBankBalance`: gets the bank balance: the amount of money available to the
/// given company.
#[expect(unsafe_code, reason = "a field-sized load of a live setting")]
pub(crate) fn get_bank_balance(s: &script_host::Services, company: CompanyID) -> i64 {
    let shared = s.command.shared;
    let company = resolve_company_id(shared, company);
    if company == CompanyID::COMPANY_INVALID {
        return -1;
    }
    /* If we return INT64_MAX as usual, overflows may occur in the script. So return a smaller value. */
    // SAFETY: The catalog's address of a live setting.
    if unsafe { shared.settings().infinite_money.read() } {
        return i64::from(i32::MAX);
    }

    company::get_available_money(
        shared,
        script_host::company_services(s).finance,
        from_script_company_id(company),
    )
}

/// `ScriptCompany::GetLoanAmount`: gets the amount your company have loaned.
#[expect(unsafe_code, reason = "a field-sized load of the live company")]
pub(crate) fn get_loan_amount(shared: &Services) -> i64 {
    resolve(shared, CompanyID::COMPANY_SELF).map_or(-1, |c| read_field!(c.finances(), current_loan))
}

/// `ScriptCompany::GetMaxLoanAmount`: gets the maximum amount your company can loan. In deity
/// mode returns the global max loan.
#[expect(unsafe_code, reason = "a field-sized load of the live economy")]
pub(crate) fn get_max_loan_amount(shared: &Services) -> i64 {
    if script_companymode::is_deity() {
        return read_field!(economy(), max_loan);
    }

    resolve(shared, CompanyID::COMPANY_SELF).map_or(-1, |c| company::get_max_loan(c.finances()))
}

/// `ScriptCompany::SetMaxLoanAmountForCompany`: sets the max amount of money company can loan.
pub(crate) fn set_max_loan_amount_for_company(
    shared: &Services,
    company: CompanyID,
    amount: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition((0..=MAX_LOAN_LIMIT).contains(&amount)) {
        return false;
    }
    plan_max_loan(shared, company, amount, plan)
}

/// `ScriptCompany::ResetMaxLoanAmountForCompany`: makes the max amount of money company can loan
/// follow the global max loan setting.
pub(crate) fn reset_max_loan_amount_for_company(
    shared: &Services,
    company: CompanyID,
    plan: &mut CommandPlan,
) -> bool {
    enforce_deity_mode() && plan_max_loan(shared, company, COMPANY_MAX_LOAN_DEFAULT, plan)
}

/// Resolve the company and plan `CMD_SET_COMPANY_MAX_LOAN`, the end both setters share.
fn plan_max_loan(
    shared: &Services,
    company: CompanyID,
    amount: i64,
    plan: &mut CommandPlan,
) -> bool {
    let company = resolve_company_id(shared, company);
    if !enforce_precondition(company != CompanyID::COMPANY_INVALID) {
        return false;
    }

    plan.write(&CmdSetCompanyMaxLoan {
        company: from_script_company_id(company),
        amount,
    });
    true
}

/// `ScriptCompany::GetLoanInterval`: gets the interval/loan step.
const fn get_loan_interval() -> i64 {
    LOAN_INTERVAL as i64
}

/// Which command [`set_loan_amount`] planned; the native wrapper names it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoanPlan(u8);
impl LoanPlan {
    /// A precondition failed: the body set the error.
    pub const REFUSED: Self = Self(0);
    /// `CMD_INCREASE_LOAN`.
    pub const INCREASE_LOAN: Self = Self(1);
    /// `CMD_DECREASE_LOAN`.
    pub const DECREASE_LOAN: Self = Self(2);
    /// The loan has the amount already: true without a command.
    pub const NOTHING_TO_DO: Self = Self(3);
}

/// `ScriptCompany::SetLoanAmount`: sets the amount to loan.
pub(crate) fn set_loan_amount(
    s: &script_host::Services,
    loan: i64,
    plan: &mut CommandPlan,
) -> LoanPlan {
    let shared = s.command.shared;
    if !enforce_company_mode_valid(shared) {
        return LoanPlan::REFUSED;
    }
    if !enforce_precondition(loan >= 0) {
        return LoanPlan::REFUSED;
    }
    if !enforce_precondition(loan % get_loan_interval() == 0) {
        return LoanPlan::REFUSED;
    }
    if !enforce_precondition(loan <= get_max_loan_amount(shared)) {
        return LoanPlan::REFUSED;
    }
    let difference = loan.saturating_sub(get_loan_amount(shared));
    if !enforce_precondition(
        difference.saturating_add(get_bank_balance(s, CompanyID::COMPANY_SELF)) >= 0,
    ) {
        return LoanPlan::REFUSED;
    }

    if difference == 0 {
        return LoanPlan::NOTHING_TO_DO;
    }

    plan.write(&CmdLoan {
        cmd: LoanCommand::Amount,
        amount: difference.saturating_abs(),
    });
    if difference > 0 {
        LoanPlan::INCREASE_LOAN
    } else {
        LoanPlan::DECREASE_LOAN
    }
}

/// `ScriptCompany::SetMinimumLoanAmount` up to its `SetLoanAmount` call: the loan rounded up to
/// the interval, or `None` where a precondition failed. The native wrapper then sets the loan,
/// which may throw to suspend the script, and compares it.
pub(crate) fn minimum_loan_amount(shared: &Services, loan: i64) -> Option<i64> {
    if !enforce_company_mode_valid(shared) {
        return None;
    }
    if !enforce_precondition(loan >= 0) {
        return None;
    }

    let over_interval = loan % get_loan_interval();
    let loan = if over_interval == 0 {
        loan
    } else {
        loan.saturating_add(get_loan_interval() - over_interval)
    };

    enforce_precondition(loan <= get_max_loan_amount(shared)).then_some(loan)
}

/// `ScriptCompany::ChangeBankBalance`: gives or takes money from any company.
pub(crate) fn change_bank_balance(
    s: &script_host::Services,
    company: CompanyID,
    delta: i64,
    expenses_type: ExpensesType,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(expenses_type < ExpensesType::EXPENSES_END) {
        return false;
    }
    if !enforce_precondition(
        tile == TileIndex::INVALID_TILE || script_host::world(s).is_valid_tile(tile),
    ) {
        return false;
    }

    let company = resolve_company_id(s.command.shared, company);
    if !enforce_precondition(company != CompanyID::COMPANY_INVALID) {
        return false;
    }

    plan.write(&CmdChangeBankBalance {
        /* Network commands only allow 0 to indicate invalid tiles, not INVALID_TILE */
        tile: if tile == TileIndex::INVALID_TILE {
            TileIndex::from_base(0)
        } else {
            tile
        },
        delta,
        company: from_script_company_id(company),
        expenses_type,
    });
    true
}

/// `ScriptCompany::BuildCompanyHQ`: build your company's HQ on the given tile.
pub(crate) fn build_company_hq(
    s: &script_host::Services,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdBuildObject {
        tile,
        r#type: ObjectType::OBJECT_HQ,
        view: 0,
    });
    true
}

/// `ScriptCompany::GetCompanyHQ`: return the location of a company's HQ.
#[expect(
    unsafe_code,
    reason = "a field-sized load through the live company's member address"
)]
pub(crate) fn get_company_hq(shared: &Services, company: CompanyID) -> TileIndex {
    resolve(shared, company)
        .map(|c| {
            // SAFETY: The member address of a live company.
            unsafe { c.location_of_hq().read() }
        })
        .filter(|loc| loc.base() != 0)
        .unwrap_or(TileIndex::INVALID_TILE)
}

/// Check the company mode and plan `CMD_CHANGE_COMPANY_SETTING` of the setting `name`.
fn change_company_setting(
    shared: &Services,
    name: &[u8],
    value: i32,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(shared) {
        return false;
    }

    plan.write(&CmdChangeCompanySetting { name, value });
    true
}

/// `ScriptCompany::SetAutoRenewStatus`: set whether autorenew is enabled for your company.
pub(crate) fn set_auto_renew_status(
    shared: &Services,
    autorenew: bool,
    plan: &mut CommandPlan,
) -> bool {
    change_company_setting(shared, b"company.engine_renew", i32::from(autorenew), plan)
}

/// `ScriptCompany::GetAutoRenewStatus`: return whether autorenew is enabled for a company.
pub(crate) fn get_auto_renew_status(shared: &Services, company: CompanyID) -> bool {
    resolve(shared, company).is_some_and(CompanyRef::engine_renew)
}

/// `ScriptCompany::SetAutoRenewMonths`: set the number of months before/after max age to
/// autorenew an engine for your company.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the clamped months converted to the command's int32_t"
)]
pub(crate) fn set_auto_renew_months(
    shared: &Services,
    months: i64,
    plan: &mut CommandPlan,
) -> bool {
    let months = clamp(months, i64::from(i16::MIN), i64::from(i16::MAX));
    change_company_setting(shared, b"company.engine_renew_months", months as i32, plan)
}

/// `ScriptCompany::GetAutoRenewMonths`: return the number of months before/after max age to
/// autorenew an engine for a company.
pub(crate) fn get_auto_renew_months(shared: &Services, company: CompanyID) -> i64 {
    resolve(shared, company).map_or(0, |c| i64::from(c.engine_renew_months()))
}

/// `ScriptCompany::SetAutoRenewMoney`: set the minimum money needed to autorenew an engine for
/// your company.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Money converted to the command's int32_t, negative from 2^31 up"
)]
pub(crate) fn set_auto_renew_money(shared: &Services, money: i64, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(shared) {
        return false;
    }
    if !enforce_precondition(money >= 0) {
        return false;
    }
    if !enforce_precondition(money <= i64::from(u32::MAX)) {
        return false;
    }

    plan.write(&CmdChangeCompanySetting {
        name: &b"company.engine_renew_money"[..],
        value: money as i32,
    });
    true
}

/// `ScriptCompany::GetAutoRenewMoney`: return the minimum money needed to autorenew an engine
/// for a company.
pub(crate) fn get_auto_renew_money(shared: &Services, company: CompanyID) -> i64 {
    resolve(shared, company).map_or(0, |c| i64::from(c.engine_renew_money()))
}

/// `ScriptCompany::SetPrimaryLiveryColour` with `primary`, `ScriptCompany::SetSecondaryLiveryColour`
/// without: set a livery colour of your company.
fn set_livery_colour(
    shared: &Services,
    scheme: LiveryScheme,
    primary: bool,
    colour: Colours,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(shared) {
        return false;
    }

    plan.write(&CmdSetCompanyColour {
        scheme: scheme.game_livery_scheme(),
        primary,
        colour: colour.game_colours(),
    });
    true
}

/// The livery of `scheme` of `_current_company`, or `None` for an unknown scheme or company. The
/// original bounds the scheme as the game's byte and then indexes with the script's integer:
/// another integer with that byte reads past its array, outside its domain.
fn own_livery(shared: &Services, scheme: LiveryScheme) -> Option<*const Livery> {
    let scheme = scheme.game_livery_scheme();
    if scheme >= GameLiveryScheme::LS_END {
        return None;
    }

    CompanyRef::get_if_valid(
        shared,
        crate::company_type::CompanyID::from_base((shared.current_company)()),
    )
    .map(|c| c.livery(scheme).cast_const())
}

/// `ScriptCompany::GetPrimaryLiveryColour`: get primary colour of a livery for your company.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the live company's livery"
)]
pub(crate) fn get_primary_livery_colour(shared: &Services, scheme: LiveryScheme) -> Colours {
    own_livery(shared, scheme).map_or(Colours::COLOUR_INVALID, |livery| {
        Colours::from_game(read_field!(livery, colour1))
    })
}

/// `ScriptCompany::GetSecondaryLiveryColour`: get secondary colour of a livery for your company.
#[expect(
    unsafe_code,
    reason = "a field-sized load of the live company's livery"
)]
pub(crate) fn get_secondary_livery_colour(shared: &Services, scheme: LiveryScheme) -> Colours {
    own_livery(shared, scheme).map_or(Colours::COLOUR_INVALID, |livery| {
        Colours::from_game(read_field!(livery, colour2))
    })
}

/// `ScriptCompany::FromScriptCompanyID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_from_script(company: CompanyID) -> u8 {
    from_script_company_id(company).base()
}

/// `ScriptCompany::ToScriptCompanyID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_to_script(company: u8) -> CompanyID {
    to_script_company_id(crate::company_type::CompanyID::from_base(company))
}

/// `ScriptCompany::ResolveCompanyID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_resolve(
    s: &script_host::Services,
    company: CompanyID,
) -> CompanyID {
    resolve_company_id(s.command.shared, company)
}

/// `ScriptCompany::IsMine`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_is_mine(
    s: &script_host::Services,
    company: CompanyID,
) -> u8 {
    u8::from(is_mine(s.command.shared, company))
}

/// `ScriptCompany::SetName`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_name(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    name: &TextInput,
) -> u8 {
    let result = set_name(s.command.shared, name, plan);
    plan.status(result).base()
}

/// `ScriptCompany::SetPresidentName`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_president_name(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    name: &TextInput,
) -> u8 {
    let result = set_president_name(s.command.shared, name, plan);
    plan.status(result).base()
}

/// `ScriptCompany::SetPresidentGender`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_president_gender(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    gender: Gender,
) -> u8 {
    u8::from(set_president_gender(s.command.shared, gender, plan))
}

/// `ScriptCompany::GetPresidentGender`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_president_gender(
    s: &script_host::Services,
    company: CompanyID,
) -> Gender {
    get_president_gender(s.command.shared, company)
}

/// `ScriptCompany::SetLoanAmount`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_loan_amount(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    loan: i64,
) -> u8 {
    set_loan_amount(s, loan, plan).0
}

/// `ScriptCompany::GetLoanAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_loan_amount(s: &script_host::Services) -> i64 {
    get_loan_amount(s.command.shared)
}

/// `ScriptCompany::GetMaxLoanAmount`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_max_loan_amount(s: &script_host::Services) -> i64 {
    get_max_loan_amount(s.command.shared)
}

/// `ScriptCompany::SetMaxLoanAmountForCompany`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_max_loan(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    company: CompanyID,
    amount: i64,
) -> u8 {
    u8::from(set_max_loan_amount_for_company(
        s.command.shared,
        company,
        amount,
        plan,
    ))
}

/// `ScriptCompany::ResetMaxLoanAmountForCompany`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_reset_max_loan(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    company: CompanyID,
) -> u8 {
    u8::from(reset_max_loan_amount_for_company(
        s.command.shared,
        company,
        plan,
    ))
}

/// `ScriptCompany::GetBankBalance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_bank_balance(
    s: &script_host::Services,
    company: CompanyID,
) -> i64 {
    get_bank_balance(s, company)
}

/// `ScriptCompany::ChangeBankBalance`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_change_bank_balance(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    company: CompanyID,
    delta: i64,
    expenses_type: ExpensesType,
    tile: u32,
) -> u8 {
    u8::from(change_bank_balance(
        s,
        company,
        delta,
        expenses_type,
        TileIndex::from_base(tile),
        plan,
    ))
}

/// `ScriptCompany::GetQuarterlyIncome`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_quarterly_income(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    get_quarterly_income(s.command.shared, company, quarter)
}

/// `ScriptCompany::GetQuarterlyExpenses`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_quarterly_expenses(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    get_quarterly_expenses(s.command.shared, company, quarter)
}

/// `ScriptCompany::GetQuarterlyCargoDelivered`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_quarterly_cargo_delivered(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    get_quarterly_cargo_delivered(s.command.shared, company, quarter)
}

/// `ScriptCompany::GetQuarterlyPerformanceRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_quarterly_performance_rating(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    get_quarterly_performance_rating(s.command.shared, company, quarter)
}

/// `ScriptCompany::GetQuarterlyCompanyValue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_quarterly_company_value(
    s: &script_host::Services,
    company: CompanyID,
    quarter: i64,
) -> i64 {
    get_quarterly_company_value(s, company, quarter)
}

/// `ScriptCompany::BuildCompanyHQ`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_build_hq(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    tile: u32,
) -> u8 {
    u8::from(build_company_hq(s, TileIndex::from_base(tile), plan))
}

/// `ScriptCompany::GetCompanyHQ`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_hq(
    s: &script_host::Services,
    company: CompanyID,
) -> u32 {
    get_company_hq(s.command.shared, company).base()
}

/// `ScriptCompany::SetAutoRenewStatus`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_auto_renew_status(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    autorenew: bool,
) -> u8 {
    u8::from(set_auto_renew_status(s.command.shared, autorenew, plan))
}

/// `ScriptCompany::GetAutoRenewStatus`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_auto_renew_status(
    s: &script_host::Services,
    company: CompanyID,
) -> u8 {
    u8::from(get_auto_renew_status(s.command.shared, company))
}

/// `ScriptCompany::SetAutoRenewMonths`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_auto_renew_months(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    months: i64,
) -> u8 {
    u8::from(set_auto_renew_months(s.command.shared, months, plan))
}

/// `ScriptCompany::GetAutoRenewMonths`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_auto_renew_months(
    s: &script_host::Services,
    company: CompanyID,
) -> i64 {
    get_auto_renew_months(s.command.shared, company)
}

/// `ScriptCompany::SetAutoRenewMoney`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_auto_renew_money(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    money: i64,
) -> u8 {
    u8::from(set_auto_renew_money(s.command.shared, money, plan))
}

/// `ScriptCompany::GetAutoRenewMoney`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_auto_renew_money(
    s: &script_host::Services,
    company: CompanyID,
) -> i64 {
    get_auto_renew_money(s.command.shared, company)
}

/// `ScriptCompany::GetPrimaryLiveryColour`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_primary_livery_colour(
    s: &script_host::Services,
    scheme: LiveryScheme,
) -> Colours {
    get_primary_livery_colour(s.command.shared, scheme)
}

/// `ScriptCompany::GetSecondaryLiveryColour`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_secondary_livery_colour(
    s: &script_host::Services,
    scheme: LiveryScheme,
) -> Colours {
    get_secondary_livery_colour(s.command.shared, scheme)
}

/// `ScriptCompany::SetPrimaryLiveryColour`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_primary_livery_colour(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    scheme: LiveryScheme,
    colour: Colours,
) -> u8 {
    u8::from(set_livery_colour(
        s.command.shared,
        scheme,
        true,
        colour,
        plan,
    ))
}

/// `ScriptCompany::SetSecondaryLiveryColour`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_set_secondary_livery_colour(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    scheme: LiveryScheme,
    colour: Colours,
) -> u8 {
    u8::from(set_livery_colour(
        s.command.shared,
        scheme,
        false,
        colour,
        plan,
    ))
}

/// `ScriptCompany::SetMinimumLoanAmount`'s checks: 1 with the rounded loan in `loan`, or 0 where
/// one failed.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_company_minimum_loan_amount(
    s: &script_host::Services,
    loan: &mut i64,
) -> u8 {
    minimum_loan_amount(s.command.shared, *loan).map_or(0, |rounded| {
        *loan = rounded;
        1
    })
}

#[cfg(test)]
mod tests;
