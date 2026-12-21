/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles some goal related functions (`script/api/script_goal.cpp`).
//!
//! Goals and story pages stay in their native pools, read through the objectives table
//! ([`crate::objectives::Services`]) under its contract. A wrapper that takes a text keeps a
//! native holder for it and hands its input to the body, which encodes it at the original's
//! point; a fatal error of the encoder reaches `ScriptObject::DoPlanned`, which throws it once
//! no Rust frame is on the stack.

use crate::goal_type::{GOAL_QUESTION_BUTTON_COUNT, GoalID, GoalQuestionType};
use crate::industry_type::IndustryID;
use crate::objectives::{
    CmdCreateGoal, CmdGoalQuestion, CmdGoalQuestionAnswer, CmdRemoveGoal, CmdSetGoalCompleted,
    CmdSetGoalDestination, CmdSetGoalProgress, CmdSetGoalText, load,
};
use crate::script_client::{self, ClientID};
use crate::script_company::{self, CompanyID};
use crate::script_error::{
    enforce_deity_mode, enforce_precondition, enforce_precondition_encoded_text,
};
use crate::script_host::{self, Services};
use crate::script_industry::is_valid_industry;
use crate::script_map::is_valid_tile;
use crate::script_object::{CommandPlan, FatalError};
use crate::script_story_page::is_valid_story_page;
use crate::script_text::{self, TextInput};
use crate::script_town::is_valid_town;
use crate::story_type::StoryPageID;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;

/// Types of buttons that can be in the question window.
///
/// Uses the `unsigned int` GCC and Clang give the enum. These values represent part of the
/// string list starting with `STR_GOAL_QUESTION_BUTTON_CANCEL`; a mask may combine several.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestionButton(u32);
crate::enum_type::impl_underlying!(QuestionButton, u32);
impl QuestionButton {
    /// Cancel button.
    pub const BUTTON_CANCEL: Self = Self(1 << 0);
    /// OK button.
    pub const BUTTON_OK: Self = Self(1 << 1);
    /// No button.
    pub const BUTTON_NO: Self = Self(1 << 2);
    /// Yes button.
    pub const BUTTON_YES: Self = Self(1 << 3);
    /// Decline button.
    pub const BUTTON_DECLINE: Self = Self(1 << 4);
    /// Accept button.
    pub const BUTTON_ACCEPT: Self = Self(1 << 5);
    /// Ignore button.
    pub const BUTTON_IGNORE: Self = Self(1 << 6);
    /// Retry button.
    pub const BUTTON_RETRY: Self = Self(1 << 7);
    /// Previous button.
    pub const BUTTON_PREVIOUS: Self = Self(1 << 8);
    /// Next button.
    pub const BUTTON_NEXT: Self = Self(1 << 9);
    /// Stop button.
    pub const BUTTON_STOP: Self = Self(1 << 10);
    /// Start button.
    pub const BUTTON_START: Self = Self(1 << 11);
    /// Go button.
    pub const BUTTON_GO: Self = Self(1 << 12);
    /// Continue button.
    pub const BUTTON_CONTINUE: Self = Self(1 << 13);
    /// Restart button.
    pub const BUTTON_RESTART: Self = Self(1 << 14);
    /// Postpone button.
    pub const BUTTON_POSTPONE: Self = Self(1 << 15);
    /// Surrender button.
    pub const BUTTON_SURRENDER: Self = Self(1 << 16);
    /// Close button.
    pub const BUTTON_CLOSE: Self = Self(1 << 17);
}

/// `ScriptGoal::GoalType`: goal types that can be given to a goal; part of the in-game
/// `GoalType` values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalType(u8);
impl GoalType {
    /// Destination is not linked.
    pub const GT_NONE: Self = Self(crate::goal_type::GoalType::GT_NONE.to_underlying());
    /// Destination is a tile.
    pub const GT_TILE: Self = Self(crate::goal_type::GoalType::GT_TILE.to_underlying());
    /// Destination is an industry.
    pub const GT_INDUSTRY: Self = Self(crate::goal_type::GoalType::GT_INDUSTRY.to_underlying());
    /// Destination is a town.
    pub const GT_TOWN: Self = Self(crate::goal_type::GoalType::GT_TOWN.to_underlying());
    /// Destination is a company.
    pub const GT_COMPANY: Self = Self(crate::goal_type::GoalType::GT_COMPANY.to_underlying());
    /// Destination is a story page.
    pub const GT_STORY_PAGE: Self = Self(crate::goal_type::GoalType::GT_STORY_PAGE.to_underlying());

    /// `(::GoalType)type`.
    fn goal_type(self) -> crate::goal_type::GoalType {
        crate::goal_type::GoalType::from_underlying(self.0)
    }
}

/// `ScriptGoal::QuestionType`: types of queries we could do to the user. Basically the title
/// of the question window. Uses the `unsigned int` GCC and Clang give the enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestionType(u32);
impl QuestionType {
    /// Asking a simple question; title: Question.
    pub const QT_QUESTION: Self = Self(0);
}

/// `::TileIndex(destination)` and the other 32-bit conversions of a script integer.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptGoal's ::TileIndex(destination) and its GoalTypeID, uint32_t and uint16_t parameters"
)]
const fn u32_of(value: i64) -> u32 {
    value as u32
}

/// `static_cast<...ID>(destination)` of a 16-bit pool ID.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptGoal's static_cast<IndustryID/TownID/StoryPageID>(destination)"
)]
const fn u16_of(value: i64) -> u16 {
    value as u16
}

/// The objectives table.
fn objectives(s: &Services) -> &'static crate::objectives::Services {
    (script_host::company_services(s).objectives)()
}

/// `ScriptGoal::IsValidGoal`: checks whether the given goal index is valid.
pub(crate) fn is_valid_goal(o: &crate::objectives::Services, goal_id: GoalID) -> bool {
    !(o.goal)(goal_id).is_null()
}

/// `ScriptGoal::IsValidGoalDestination`: check whether this is a valid goal destination.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptGoal::IsValidGoalDestination's static_cast<::CompanyID>(destination)"
)]
pub(crate) fn is_valid_goal_destination(
    s: &Services,
    company: CompanyID,
    r#type: GoalType,
    destination: i64,
) -> bool {
    match r#type {
        GoalType::GT_NONE => destination == 0,
        GoalType::GT_TILE => is_valid_tile(
            &script_host::world(s),
            TileIndex::from_base(u32_of(destination)),
        ),
        GoalType::GT_INDUSTRY => is_valid_industry(s, IndustryID::from_base(u16_of(destination))),
        GoalType::GT_TOWN => is_valid_town(s, TownID::from_base(u16_of(destination))),
        GoalType::GT_COMPANY => {
            script_company::resolve_company_id(
                s.command.shared,
                script_company::to_script_company_id(crate::company_type::CompanyID::from_base(
                    destination as u8,
                )),
            ) != CompanyID::COMPANY_INVALID
        }
        GoalType::GT_STORY_PAGE => {
            let o = objectives(s);
            let page_id = StoryPageID::from_base(u16_of(destination));
            if !is_valid_story_page(o, page_id) {
                return false;
            }

            let story_page = (o.page_get)(page_id);
            let page_company = load((o.page_company)(story_page));
            if page_company == crate::company_type::CompanyID::Invalid {
                return true;
            }

            let c = script_company::from_script_company_id(company);
            c != crate::company_type::CompanyID::Invalid && page_company == c
        }

        _ => false,
    }
}

/// The arguments of `ScriptGoal::New`, in the original's order.
pub(crate) struct New<'a> {
    /// The company to create the goal for, or `COMPANY_INVALID` for all.
    pub(crate) company: CompanyID,
    /// The goal to add.
    pub(crate) goal: &'a TextInput,
    /// The type of the goal.
    pub(crate) r#type: GoalType,
    /// The destination of the type.
    pub(crate) destination: i64,
}

/// `ScriptGoal::New`: create a new goal.
pub(crate) fn new(
    s: &Services,
    args: &New<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(!args.goal.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(args.goal)?;
    if !enforce_precondition_encoded_text(text.as_bytes()) {
        return Ok(false);
    }
    if !enforce_precondition(
        args.company == CompanyID::COMPANY_INVALID
            || script_company::resolve_company_id(s.command.shared, args.company)
                != CompanyID::COMPANY_INVALID,
    ) {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_goal_destination(
        s,
        args.company,
        args.r#type,
        args.destination,
    )) {
        return Ok(false);
    }

    plan.write_with_callback(&CmdCreateGoal {
        company: script_company::from_script_company_id(args.company),
        r#type: args.r#type.goal_type(),
        dest: u32_of(args.destination),
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptGoal::Remove`: remove a goal from the list.
pub(crate) fn remove(s: &Services, goal_id: GoalID, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_goal(objectives(s), goal_id)) {
        return false;
    }

    plan.write(&CmdRemoveGoal { goal: goal_id });
    true
}

/// `ScriptGoal::SetDestination`: update goal destination.
pub(crate) fn set_destination(
    s: &Services,
    goal_id: GoalID,
    r#type: GoalType,
    destination: i64,
    plan: &mut CommandPlan,
) -> bool {
    let o = objectives(s);
    if !enforce_deity_mode() {
        return false;
    }
    let g = (o.goal)(goal_id);
    if !enforce_precondition(!g.is_null()) {
        return false;
    }
    let company = script_company::to_script_company_id(load((o.goal_company)(g)));
    if !enforce_precondition(is_valid_goal_destination(s, company, r#type, destination)) {
        return false;
    }

    plan.write(&CmdSetGoalDestination {
        goal: goal_id,
        r#type: r#type.goal_type(),
        dest: u32_of(destination),
    });
    true
}

/// `ScriptGoal::SetText`: update goal text of a goal.
pub(crate) fn set_text(
    s: &Services,
    goal_id: GoalID,
    goal: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_precondition(is_valid_goal(objectives(s), goal_id)) {
        return Ok(false);
    }
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(!goal.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(goal)?;
    if !enforce_precondition_encoded_text(text.as_bytes()) {
        return Ok(false);
    }

    plan.write(&CmdSetGoalText {
        goal: goal_id,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptGoal::SetProgress`: update the progress text of a goal.
pub(crate) fn set_progress(
    s: &Services,
    goal_id: GoalID,
    progress: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_precondition(is_valid_goal(objectives(s), goal_id)) {
        return Ok(false);
    }
    if !enforce_deity_mode() {
        return Ok(false);
    }

    let text = script_text::encode_optional(progress)?;
    plan.write(&CmdSetGoalProgress {
        goal: goal_id,
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptGoal::SetCompleted`: update completed status of goal.
pub(crate) fn set_completed(
    s: &Services,
    goal_id: GoalID,
    completed: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_precondition(is_valid_goal(objectives(s), goal_id)) {
        return false;
    }
    if !enforce_deity_mode() {
        return false;
    }

    plan.write(&CmdSetGoalCompleted {
        goal: goal_id,
        completed,
    });
    true
}

/// `ScriptGoal::IsCompleted`: checks if a given goal is completed.
pub(crate) fn is_completed(s: &Services, goal_id: GoalID) -> bool {
    let o = objectives(s);
    let g = (o.goal)(goal_id);
    if !enforce_precondition(!g.is_null()) {
        return false;
    }
    if !enforce_deity_mode() {
        return false;
    }

    !g.is_null() && load((o.goal_completed)(g))
}

/// The arguments of `ScriptGoal::DoQuestion`, in the original's order.
pub(crate) struct DoQuestion<'a> {
    /// Your unique id to distinguish results of multiple questions in the returning event.
    pub(crate) uniqueid: i64,
    /// Target of the question.
    pub(crate) target: u32,
    /// Whether the target is a client (else a company).
    pub(crate) is_client: bool,
    /// Question to ask.
    pub(crate) question: &'a TextInput,
    /// Type of question that is being asked.
    pub(crate) r#type: QuestionType,
    /// Any combinations (at least 1, up to 3) of buttons defined in `QuestionButton`.
    pub(crate) buttons: i64,
}

/// `ScriptGoal::DoQuestion`: does common checks and asks the question.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "ScriptGoal::DoQuestion's (int)type, (::GoalQuestionType)type and the command's uint16_t and uint32_t parameters"
)]
pub(crate) fn do_question(
    args: &DoQuestion<'_>,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_deity_mode() {
        return Ok(false);
    }
    if !enforce_precondition(!args.question.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(args.question)?;
    if !enforce_precondition_encoded_text(text.as_bytes()) {
        return Ok(false);
    }
    let buttons = args.buttons;
    let min_buttons = u32::from(args.r#type == QuestionType::QT_QUESTION);
    let count = buttons.cast_unsigned().count_ones();
    if !enforce_precondition(count >= min_buttons && count <= 3) {
        return Ok(false);
    }
    if !enforce_precondition((0..(1 << GOAL_QUESTION_BUTTON_COUNT)).contains(&buttons)) {
        return Ok(false);
    }
    if !enforce_precondition(
        (args.r#type.0 as i32) < i32::from(GoalQuestionType::GQT_END.to_underlying()),
    ) {
        return Ok(false);
    }
    if !enforce_precondition((0..=i64::from(u16::MAX)).contains(&args.uniqueid)) {
        return Ok(false);
    }

    plan.write(&CmdGoalQuestion {
        uniqueid: args.uniqueid as u16,
        target: args.target,
        is_client: args.is_client,
        button_mask: buttons as u32,
        r#type: GoalQuestionType::from_underlying(args.r#type.0 as u8),
        text: text.as_bytes(),
    });
    Ok(true)
}

/// `ScriptGoal::Question`'s precondition, before it calls `DoQuestion`.
pub(crate) fn question(s: &Services, company: CompanyID) -> bool {
    enforce_precondition(
        company == CompanyID::COMPANY_INVALID
            || script_company::resolve_company_id(s.command.shared, company)
                != CompanyID::COMPANY_INVALID,
    )
}

/// `ScriptGoal::QuestionClient`'s preconditions, before it calls `DoQuestion`.
pub(crate) fn question_client(s: &Services, client: ClientID) -> bool {
    if !enforce_precondition(crate::script_game::is_multiplayer(s)) {
        return false;
    }
    enforce_precondition(script_client::resolve_client_id(s, client) != ClientID::CLIENT_INVALID)
}

/// `ScriptGoal::CloseQuestion`: close the question on all clients.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptGoal::CloseQuestion's uint16_t uniqueid parameter"
)]
pub(crate) fn close_question(uniqueid: i64, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition((0..=i64::from(u16::MAX)).contains(&uniqueid)) {
        return false;
    }

    plan.write(&CmdGoalQuestionAnswer {
        uniqueid: uniqueid as u16,
        button: 0,
    });
    true
}

/// `ScriptGoal::IsValidGoal`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_is_valid_goal(
    s: &Services,
    goal_id: GoalID,
) -> u8 {
    u8::from(is_valid_goal(objectives(s), goal_id))
}

/// `ScriptGoal::IsValidGoalDestination`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_is_valid_goal_destination(
    s: &Services,
    company: CompanyID,
    r#type: GoalType,
    destination: i64,
) -> u8 {
    u8::from(is_valid_goal_destination(s, company, r#type, destination))
}

/// `ScriptGoal::New`.
///
/// # Safety
/// `goal` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_script_goal_new(
    plan: &mut CommandPlan,
    s: &Services,
    company: CompanyID,
    goal: *const TextInput,
    r#type: GoalType,
    destination: i64,
) -> u8 {
    let args = New {
        company,
        // SAFETY: This function's contract.
        goal: unsafe { &*goal },
        r#type,
        destination,
    };
    let result = new(s, &args, plan);
    plan.status(result).base()
}

/// `ScriptGoal::Remove`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_remove(
    plan: &mut CommandPlan,
    s: &Services,
    goal_id: GoalID,
) -> u8 {
    u8::from(remove(s, goal_id, plan))
}

/// `ScriptGoal::SetDestination`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_set_destination(
    plan: &mut CommandPlan,
    s: &Services,
    goal_id: GoalID,
    r#type: GoalType,
    destination: i64,
) -> u8 {
    u8::from(set_destination(s, goal_id, r#type, destination, plan))
}

/// `ScriptGoal::SetText`.
///
/// # Safety
/// `goal` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_script_goal_set_text(
    plan: &mut CommandPlan,
    s: &Services,
    goal_id: GoalID,
    goal: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_text(s, goal_id, unsafe { &*goal }, plan);
    plan.status(result).base()
}

/// `ScriptGoal::SetProgress`.
///
/// # Safety
/// `progress` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_script_goal_set_progress(
    plan: &mut CommandPlan,
    s: &Services,
    goal_id: GoalID,
    progress: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_progress(s, goal_id, unsafe { &*progress }, plan);
    plan.status(result).base()
}

/// `ScriptGoal::SetCompleted`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_set_completed(
    plan: &mut CommandPlan,
    s: &Services,
    goal_id: GoalID,
    completed: bool,
) -> u8 {
    u8::from(set_completed(s, goal_id, completed, plan))
}

/// `ScriptGoal::IsCompleted`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_is_completed(
    s: &Services,
    goal_id: GoalID,
) -> u8 {
    u8::from(is_completed(s, goal_id))
}

/// `ScriptGoal::DoQuestion`.
///
/// # Safety
/// `question` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_script_goal_do_question(
    plan: &mut CommandPlan,
    _s: &Services,
    uniqueid: i64,
    target: u32,
    is_client: bool,
    question: *const TextInput,
    r#type: QuestionType,
    buttons: i64,
) -> u8 {
    let args = DoQuestion {
        uniqueid,
        target,
        is_client,
        // SAFETY: This function's contract.
        question: unsafe { &*question },
        r#type,
        buttons,
    };
    let result = do_question(&args, plan);
    plan.status(result).base()
}

/// `ScriptGoal::Question`'s precondition.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_question(s: &Services, company: CompanyID) -> u8 {
    u8::from(question(s, company))
}

/// `ScriptGoal::QuestionClient`'s preconditions.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_question_client(
    s: &Services,
    client: ClientID,
) -> u8 {
    u8::from(question_client(s, client))
}

/// `ScriptGoal::CloseQuestion`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn openttd_rust_script_goal_close_question(
    plan: &mut CommandPlan,
    _s: &Services,
    uniqueid: i64,
) -> u8 {
    u8::from(close_question(uniqueid, plan))
}
