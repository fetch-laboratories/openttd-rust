/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The commands of `goal.cpp`, `story.cpp` and `league_cmd.cpp`, with
//! `Goal::IsValidGoalDestination`, `VerifyElementContentParameters`, `UpdateElement` and
//! `IsValidLink`.
//!
//! Goals, story pages, their elements, league tables and their elements are the records of
//! their pools (`goal_base.rs`, `story_base.rs`, `league_base.rs`), read and written in place.
//! Contract: a command runs with the game-state mutex held; a record is live from the lookup or
//! allocation that returns it until its deletion. Rust loads and stores at the original's point
//! and holds no reference across a call. A command's text is a span of the caller's encoded
//! string, readable for the call.
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::goal_base::{GOAL_POOL, Goal, GoalRef};
use crate::goal_type::{
    GOAL_QUESTION_BUTTON_COUNT, GoalID, GoalQuestionType, GoalType, GoalTypeID,
};
use crate::league_base::{
    LEAGUE_TABLE_ELEMENT_POOL, LEAGUE_TABLE_POOL, LeagueTable, LeagueTableElement,
    LeagueTableElementRef, league_table_index,
};
use crate::league_type::{LeagueTableElementID, LeagueTableID, Link, LinkTargetID, LinkType};
use crate::map_func::World;
use crate::network_connection::ClientInfo;
use crate::network_type::ClientID;
use crate::owned_bytes;
use crate::script_event_types::ScriptEvent;
use crate::script_goal::QuestionButton;
use crate::services::ByteSpan;
use crate::story_base::{
    STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL, StoryPage, StoryPageButtonData, StoryPageElement,
    StoryPageElementRef, StoryPageElementType, StoryPageRef, iterate_story_page_elements,
    set_story_page_element_next_sort_value, set_story_page_next_sort_value,
    story_page_element_next_sort_value, story_page_next_sort_value,
};
use crate::story_type::{StoryPageElementID, StoryPageID};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::vehicle_type::VehicleID;
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
};
use crate::window_type::{WindowClass, WindowNumber};

/// The native operations the objectives commands use.
#[repr(C)]
pub struct Services {
    /// The company table: `_networking` and `_network_server`.
    pub company: &'static crate::company::Services,
    /// The road command table, for its `Town::IsValidID`.
    pub road_commands: &'static crate::road_cmd::RoadCommandServices,
    /// The vehicle scheduler's table, for the vehicle pool.
    pub scheduler: &'static crate::vehicle::scheduler::SchedulerServices,
    /// The shared table.
    pub shared: &'static crate::services::Services,
    /// `Industry::IsValidID(index)`, with the full `uint32_t` the callers pass.
    pub industry_valid: extern "C" fn(u32) -> bool,
    /// `ShowGoalQuestion(id, type, button_mask, question)`.
    pub question_show: extern "C" fn(u16, GoalQuestionType, u32, ByteSpan),
    /// `ShowStoryBook(company, page_id, true)`.
    pub story_show: extern "C" fn(CompanyID, StoryPageID),
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDObjectivesServices" ["probe"] => Services {
        company,
        road_commands,
        scheduler,
        shared,
        industry_valid,
        question_show,
        story_show,
    };
}

crate::abi::shared_records! {
    fn abi_record;
    /// Arguments of `CmdGoalQuestion`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdGoalQuestion" ["objectives"] => pub struct CmdGoalQuestion<T = ByteSpan> {
        /// Unique ID to use for this question.
        pub uniqueid: u16,
        /// Company or client for which this question is.
        pub target: u32,
        /// Question target: false - company, true - client.
        pub is_client: bool,
        /// Buttons of the question.
        pub button_mask: u32,
        /// Question type.
        pub r#type: GoalQuestionType,
        /// Text of the question.
        pub text: T => "OpenTTDByteSpan",
    }
    /// Arguments of `CmdCreateStoryPageElement`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdCreateStoryPageElement" ["objectives"] => pub struct CmdCreateStoryPageElement<T = ByteSpan> {
        /// Tile location if it is a location page element, otherwise unused.
        pub tile: TileIndex,
        /// The page which the element belongs to.
        pub page_id: StoryPageID,
        /// Page element type
        pub r#type: StoryPageElementType,
        /// Id of referenced object
        pub reference: u32,
        /// Text content in case it is a text or location page element
        pub text: T => "OpenTTDByteSpan",
    }
    /// Arguments of `CmdCreateLeagueTableElement`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdCreateLeagueTableElement" ["objectives"] => pub struct CmdCreateLeagueTableElement<T = ByteSpan> {
        /// Id of the league table this element belongs to
        pub table: LeagueTableID,
        /// Value that elements are ordered by
        pub rating: i64,
        /// Company to show the colour blob for or `CompanyID::Invalid()`
        pub company: CompanyID,
        /// Text of the element
        pub text: T => "OpenTTDByteSpan",
        /// String representation of the score associated with the element
        pub score: T => "OpenTTDByteSpan",
        /// Type of the referenced object
        pub link_type: LinkType,
        /// Id of the referenced object (`LinkTargetID`)
        pub link_target: u32,
    }
}

/// `_current_company`.
fn current_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.shared.current_company)())
}

/// `_local_company`.
fn local_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.shared.local_company)())
}

/// `Company::IsValidID(index)`.
fn company_is_valid_id(s: &Services, index: CompanyID) -> bool {
    crate::company_base::is_valid_id(s.shared, index)
}

/// `Company::IsValidID(dest)` of a `uint32_t` destination. The binding takes the pool's
/// `uint8_t` ID; an ID past that width is past the pool.
fn company_is_valid_u32(s: &Services, index: u32) -> bool {
    u8::try_from(index).is_ok_and(|id| company_is_valid_id(s, CompanyID::from_base(id)))
}

/// `Town::IsValidID(dest)` of a `uint32_t` destination. The binding takes the pool's
/// `uint16_t` ID; an ID past that width is past the pool.
fn town_is_valid_u32(s: &Services, index: u32) -> bool {
    u16::try_from(index).is_ok_and(|id| (s.road_commands.town_valid)(id))
}

/// `IsValidTile(tile)`.
fn is_valid_tile(s: &Services, tile: TileIndex) -> bool {
    // Commands hold the mutex and cannot reset or yield the map.
    World::new(s.shared).is_valid_tile(tile)
}

/// `InvalidateWindowClassesData(WC_GOALS_LIST)` for a global goal, else
/// `InvalidateWindowData(WC_GOALS_LIST, company)`.
fn invalidate_goals_list(company: CompanyID) {
    if company == CompanyID::Invalid {
        invalidate_window_classes_data(WindowClass::WC_GOALS_LIST, 0, false);
    } else {
        invalidate_window_data(
            WindowClass::WC_GOALS_LIST,
            WindowNumber::from(company),
            0,
            false,
        );
    }
}

/// `Goal::IsValidGoalDestination` (`goal.cpp`).
pub(crate) fn is_valid_goal_destination(
    s: &Services,
    company: CompanyID,
    r#type: GoalType,
    dest: GoalTypeID,
) -> bool {
    match r#type {
        GoalType::GT_NONE => {
            if dest != 0 {
                return false;
            }
        }

        GoalType::GT_TILE => {
            if !is_valid_tile(s, TileIndex::from_base(dest)) {
                return false;
            }
        }

        GoalType::GT_INDUSTRY => {
            if !(s.industry_valid)(dest) {
                return false;
            }
        }

        GoalType::GT_TOWN => {
            if !town_is_valid_u32(s, dest) {
                return false;
            }
        }

        GoalType::GT_COMPANY => {
            if !company_is_valid_u32(s, dest) {
                return false;
            }
        }

        GoalType::GT_STORY_PAGE => {
            let Some(page) = StoryPageRef::get_if_valid(dest) else {
                return false;
            };
            let story_company = page.company();
            if if company == CompanyID::Invalid {
                story_company != CompanyID::Invalid
            } else {
                story_company != CompanyID::Invalid && story_company != company
            } {
                return false;
            }
        }

        _ => return false,
    }
    true
}

/// Arguments of `CmdCreateGoal`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateGoal<T = ByteSpan> {
    /// Company for which this goal is.
    pub company: CompanyID,
    /// `GoalType` of destination.
    pub r#type: GoalType,
    /// `GoalTypeID` of destination.
    pub dest: GoalTypeID,
    /// Text of the goal.
    pub text: T,
}

/// `CmdCreateGoal`: create a new goal. Returns whether it succeeded and the new goal.
#[expect(unsafe_code, reason = "copies the command's text")]
pub(crate) fn cmd_create_goal(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateGoal,
) -> (bool, GoalID) {
    let CmdCreateGoal {
        company,
        r#type,
        dest,
        text,
    } = cmd;
    if !GOAL_POOL.can_allocate(1) {
        return (false, GoalID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, GoalID::Invalid);
    }
    if text.size == 0 {
        return (false, GoalID::Invalid);
    }
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return (false, GoalID::Invalid);
    }
    if !is_valid_goal_destination(s, company, r#type, dest) {
        return (false, GoalID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        let g = GoalRef(GOAL_POOL.allocate(s.shared, |index| Goal {
            company,
            r#type,
            dst: dest,
            // SAFETY: The module's contract: the text is readable for the call.
            text: unsafe { owned_bytes::copy(text) },
            ..Goal::new(index)
        }));

        invalidate_goals_list(g.company());
        if GOAL_POOL.num_items() == 1 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }
        return (true, g.index());
    }

    (true, GoalID::Invalid)
}

/// Arguments of `CmdRemoveGoal`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveGoal {
    /// `GoalID` to remove.
    pub goal: GoalID,
}

/// `CmdRemoveGoal`: remove a goal.
pub(crate) fn cmd_remove_goal(s: &Services, flags: DoCommandFlags, cmd: CmdRemoveGoal) -> bool {
    let CmdRemoveGoal { goal } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = GoalRef::get_if_valid(goal) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        let c = g.company();
        g.delete();

        invalidate_goals_list(c);
        if GOAL_POOL.num_items() == 0 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }
    }

    true
}

/// Arguments of `CmdSetGoalDestination`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalDestination {
    /// `GoalID` to update.
    pub goal: GoalID,
    /// `GoalType` of destination.
    pub r#type: GoalType,
    /// `GoalTypeID` of destination.
    pub dest: GoalTypeID,
}

/// `CmdSetGoalDestination`: update goal destination of a goal.
pub(crate) fn cmd_set_goal_destination(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdSetGoalDestination,
) -> bool {
    let CmdSetGoalDestination { goal, r#type, dest } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = GoalRef::get_if_valid(goal) else {
        return false;
    };
    if !is_valid_goal_destination(s, g.company(), r#type, dest) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        g.set_type(r#type);
        g.set_dst(dest);
    }

    true
}

/// Arguments of `CmdSetGoalText`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalText<T = ByteSpan> {
    /// `GoalID` to update.
    pub goal: GoalID,
    /// Text of the goal.
    pub text: T,
}

/// `CmdSetGoalText`: update goal text of a goal.
pub(crate) fn cmd_set_goal_text(s: &Services, flags: DoCommandFlags, cmd: CmdSetGoalText) -> bool {
    let CmdSetGoalText { goal, text } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = GoalRef::get_if_valid(goal) else {
        return false;
    };
    if text.size == 0 {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        g.set_text(text);

        invalidate_goals_list(g.company());
    }

    true
}

/// Arguments of `CmdSetGoalProgress`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalProgress<T = ByteSpan> {
    /// `GoalID` to update.
    pub goal: GoalID,
    /// Progress text of the goal.
    pub text: T,
}

/// `CmdSetGoalProgress`: update progress text of a goal.
pub(crate) fn cmd_set_goal_progress(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdSetGoalProgress,
) -> bool {
    let CmdSetGoalProgress { goal, text } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = GoalRef::get_if_valid(goal) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        g.set_progress(text);

        invalidate_goals_list(g.company());
    }

    true
}

/// Arguments of `CmdSetGoalCompleted`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalCompleted {
    /// `GoalID` to update.
    pub goal: GoalID,
    /// completed state of goal.
    pub completed: bool,
}

/// `CmdSetGoalCompleted`: update completed state of a goal.
pub(crate) fn cmd_set_goal_completed(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdSetGoalCompleted,
) -> bool {
    let CmdSetGoalCompleted { goal, completed } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = GoalRef::get_if_valid(goal) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        g.set_completed(completed);

        invalidate_goals_list(g.company());
    }

    true
}

// The original's static_asserts beside `CmdGoalQuestion`'s casts and mask, as unsigned
// differences that fail constant evaluation when negative: `sizeof(uint32_t) >=
// sizeof(CompanyID)`, `sizeof(uint32_t) >= sizeof(ClientID)` and
// `GOAL_QUESTION_BUTTON_COUNT < 29`.
const _: usize = std::mem::size_of::<u32>() - std::mem::size_of::<CompanyID>();
const _: usize = std::mem::size_of::<u32>() - std::mem::size_of::<ClientID>();
const _: u32 = 28 - GOAL_QUESTION_BUTTON_COUNT;

/// `CmdGoalQuestion`: ask a goal related question.
#[allow(
    unsafe_code,
    reason = "the network frame table, read through the command post table"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "`CompanyID company = (CompanyID)target` in `CmdGoalQuestion`"
)]
pub(crate) fn cmd_goal_question(s: &Services, flags: DoCommandFlags, cmd: CmdGoalQuestion) -> bool {
    let CmdGoalQuestion {
        uniqueid,
        target,
        is_client,
        mut button_mask,
        r#type,
        text,
    } = cmd;
    let company = CompanyID::from_base(target as u8);
    let client = ClientID::from_underlying(target);

    button_mask &= (1_u32 << GOAL_QUESTION_BUTTON_COUNT) - 1;

    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    if text.size == 0 {
        return false;
    }
    if is_client {
        /* Only check during pre-flight; the client might have left between
         * testing and executing. In that case it is fine to just ignore the
         * fact the client is no longer here. */
        if !flags.test(DoCommandFlag::Execute)
            && (s.company.network_server)()
            && ClientInfo::get_by_client_id(s.shared, client).is_null()
        {
            return false;
        }
    } else if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return false;
    }
    let min_buttons = u32::from(r#type == GoalQuestionType::GQT_QUESTION);
    if button_mask.count_ones() < min_buttons || button_mask.count_ones() > 3 {
        return false;
    }
    if r#type >= GoalQuestionType::GQT_END {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        if is_client {
            // SAFETY: The command post table's session table names the network frame table.
            let network = unsafe { &*((s.shared.command_post)().session)().network };
            if client != crate::network_client::own_client_id(network.client) {
                return true;
            }
        } else {
            if company == CompanyID::Invalid && !company_is_valid_id(s, local_company(s)) {
                return true;
            }
            if company != CompanyID::Invalid && company != local_company(s) {
                return true;
            }
        }
        (s.question_show)(uniqueid, r#type, button_mask, text);
    }

    true
}

/// Arguments of `CmdGoalQuestionAnswer`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdGoalQuestionAnswer {
    /// Unique ID to use for this question.
    pub uniqueid: u16,
    /// Button the company pressed
    pub button: u8,
}

/// `CmdGoalQuestionAnswer`: reply to a goal question.
pub(crate) fn cmd_goal_question_answer(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdGoalQuestionAnswer,
) -> bool {
    let CmdGoalQuestionAnswer { uniqueid, button } = cmd;
    if u32::from(button) >= GOAL_QUESTION_BUTTON_COUNT {
        return false;
    }

    if current_company(s) == Owner::OWNER_DEITY {
        /* It has been requested to close this specific question on all clients */
        if flags.test(DoCommandFlag::Execute) {
            close_window_by_id(
                WindowClass::WC_GOAL_QUESTION,
                WindowNumber::from_base(i32::from(uniqueid)),
                true,
                0,
            );
        }
        return true;
    }

    if (s.company.finance.networking)() && local_company(s) == current_company(s) {
        /* Somebody in the same company answered the question. Close the window */
        if flags.test(DoCommandFlag::Execute) {
            close_window_by_id(
                WindowClass::WC_GOAL_QUESTION,
                WindowNumber::from_base(i32::from(uniqueid)),
                true,
                0,
            );
        }
        if !(s.company.network_server)() {
            return true;
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        crate::game::new_event(&ScriptEvent::goal_question_answer(
            uniqueid,
            current_company(s),
            QuestionButton::from_underlying(1 << button),
        ));
    }

    true
}

/// `VerifyElementContentParameters` (`story.cpp`): this helper for the create and update
/// page element command procedures verifies if the page element parameters are correct for
/// the given page element type.
#[allow(
    clippy::cast_possible_truncation,
    reason = "`(GoalID)reference` in `VerifyElementContentParameters`"
)]
fn verify_element_content_parameters(
    s: &Services,
    page_id: StoryPageID,
    r#type: StoryPageElementType,
    tile: TileIndex,
    reference: u32,
    text: ByteSpan,
) -> bool {
    let button_data = StoryPageButtonData {
        referenced_id: reference,
    };

    match r#type {
        StoryPageElementType::SPET_TEXT => {
            if text.size == 0 {
                return false;
            }
        }
        StoryPageElementType::SPET_LOCATION => {
            if text.size == 0 {
                return false;
            }
            if !is_valid_tile(s, tile) {
                return false;
            }
        }
        StoryPageElementType::SPET_GOAL => {
            let goal = GoalID::from_base(reference as u16);
            let Some(g) = GoalRef::get_if_valid(goal) else {
                return false;
            };
            /* Reject company specific goals on global pages */
            if StoryPageRef::get(page_id).company() == CompanyID::Invalid
                && g.company() != CompanyID::Invalid
            {
                return false;
            }
        }
        StoryPageElementType::SPET_BUTTON_PUSH => {
            if !button_data.validate_colour() {
                return false;
            }
            if !button_data.validate_flags() {
                return false;
            }
            return true;
        }
        StoryPageElementType::SPET_BUTTON_TILE => {
            if !button_data.validate_colour() {
                return false;
            }
            if !button_data.validate_flags() {
                return false;
            }
            if !button_data.validate_cursor() {
                return false;
            }
            return true;
        }
        StoryPageElementType::SPET_BUTTON_VEHICLE => {
            if !button_data.validate_colour() {
                return false;
            }
            if !button_data.validate_flags() {
                return false;
            }
            if !button_data.validate_cursor() {
                return false;
            }
            if !button_data.validate_vehicle_type() {
                return false;
            }
            return true;
        }
        _ => return false,
    }

    true
}

/// `UpdateElement` (`story.cpp`): this helper for the create and update page element command
/// procedures updates a page element with new content data.
fn update_element(pe: StoryPageElementRef, tile: TileIndex, reference: u32, text: ByteSpan) {
    match pe.r#type() {
        StoryPageElementType::SPET_TEXT => {
            pe.set_text(text);
        }
        StoryPageElementType::SPET_LOCATION => {
            pe.set_text(text);
            pe.set_referenced_id(tile.base());
        }
        StoryPageElementType::SPET_GOAL => {
            pe.set_referenced_id(reference);
        }
        StoryPageElementType::SPET_BUTTON_PUSH
        | StoryPageElementType::SPET_BUTTON_TILE
        | StoryPageElementType::SPET_BUTTON_VEHICLE => {
            pe.set_text(text);
            pe.set_referenced_id(reference);
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// Arguments of `CmdCreateStoryPage`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateStoryPage<T = ByteSpan> {
    /// Company for which this story page belongs to.
    pub company: CompanyID,
    /// Title of the story page. Null is allowed in which case a generic page title is
    /// provided by `OpenTTD`.
    pub text: T,
}

/// `CmdCreateStoryPage`: create a new story page.
#[expect(unsafe_code, reason = "copies the command's text")]
pub(crate) fn cmd_create_story_page(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateStoryPage,
) -> (bool, StoryPageID) {
    let CmdCreateStoryPage { company, text } = cmd;
    if !STORY_PAGE_POOL.can_allocate(1) {
        return (false, StoryPageID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, StoryPageID::Invalid);
    }
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return (false, StoryPageID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        if STORY_PAGE_POOL.num_items() == 0 {
            /* Initialize the next sort value variable. */
            set_story_page_next_sort_value(0);
        }

        let p = StoryPageRef(STORY_PAGE_POOL.allocate(s.shared, |index| StoryPage {
            sort_value: story_page_next_sort_value(),
            date: crate::timer_game_common::calendar_date(),
            company,
            // SAFETY: The module's contract: the text is readable for the call.
            title: unsafe { owned_bytes::copy(text) },
            ..StoryPage::new(index)
        }));

        invalidate_window_classes_data(WindowClass::WC_STORY_BOOK, -1, false);
        if STORY_PAGE_POOL.num_items() == 1 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }

        set_story_page_next_sort_value(story_page_next_sort_value().wrapping_add(1));
        return (true, p.index());
    }

    (true, StoryPageID::Invalid)
}

/// `CmdCreateStoryPageElement`: create a new story page element.
pub(crate) fn cmd_create_story_page_element(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateStoryPageElement,
) -> (bool, StoryPageElementID) {
    let CmdCreateStoryPageElement {
        tile,
        page_id,
        r#type,
        reference,
        text,
    } = cmd;
    if !STORY_PAGE_ELEMENT_POOL.can_allocate(1) {
        return (false, StoryPageElementID::Invalid);
    }

    /* Allow at most 128 elements per page. */
    let mut element_count = 0_u16;
    for iter in iterate_story_page_elements() {
        if iter.page() == page_id {
            element_count = element_count.wrapping_add(1);
        }
    }
    if element_count >= 128 {
        return (false, StoryPageElementID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, StoryPageElementID::Invalid);
    }
    if StoryPageRef::get_if_valid(u32::from(page_id.base())).is_none() {
        return (false, StoryPageElementID::Invalid);
    }
    if !verify_element_content_parameters(s, page_id, r#type, tile, reference, text) {
        return (false, StoryPageElementID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        if STORY_PAGE_ELEMENT_POOL.num_items() == 0 {
            /* Initialize the next sort value variable. */
            set_story_page_element_next_sort_value(0);
        }

        let pe = StoryPageElementRef(STORY_PAGE_ELEMENT_POOL.allocate(s.shared, |index| {
            StoryPageElement {
                sort_value: story_page_element_next_sort_value(),
                r#type,
                page: page_id,
                ..StoryPageElement::new(index)
            }
        }));
        update_element(pe, tile, reference, text);

        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(page_id.base()),
            false,
        );

        set_story_page_element_next_sort_value(
            story_page_element_next_sort_value().wrapping_add(1),
        );
        return (true, pe.index());
    }

    (true, StoryPageElementID::Invalid)
}

/// Arguments of `CmdUpdateStoryPageElement`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateStoryPageElement<T = ByteSpan> {
    /// Tile location if it is a location page element, otherwise unused.
    pub tile: TileIndex,
    /// The page element to update.
    pub page_element_id: StoryPageElementID,
    /// Id of referenced object
    pub reference: u32,
    /// Text content in case it is a text or location page element
    pub text: T,
}

/// `CmdUpdateStoryPageElement`: update a new story page element.
pub(crate) fn cmd_update_story_page_element(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdUpdateStoryPageElement,
) -> bool {
    let CmdUpdateStoryPageElement {
        tile,
        page_element_id,
        reference,
        text,
    } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(pe) = StoryPageElementRef::get_if_valid(page_element_id) else {
        return false;
    };

    let page_id = pe.page();
    let r#type = pe.r#type();

    if !verify_element_content_parameters(s, page_id, r#type, tile, reference, text) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        update_element(pe, tile, reference, text);
        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(pe.page().base()),
            false,
        );
    }

    true
}

/// Arguments of `CmdSetStoryPageTitle`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetStoryPageTitle<T = ByteSpan> {
    /// `StoryPageID` to update.
    pub page_id: StoryPageID,
    /// title text of the story page.
    pub text: T,
}

/// `CmdSetStoryPageTitle`: update title of a story page.
pub(crate) fn cmd_set_story_page_title(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdSetStoryPageTitle,
) -> bool {
    let CmdSetStoryPageTitle { page_id, text } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(p) = StoryPageRef::get_if_valid(u32::from(page_id.base())) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        p.set_title(text);

        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(page_id.base()),
            false,
        );
    }

    true
}

/// Arguments of `CmdSetStoryPageDate`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetStoryPageDate {
    /// `StoryPageID` to update.
    pub page_id: StoryPageID,
    /// date
    pub date: CalendarDate,
}

/// `CmdSetStoryPageDate`: update date of a story page.
pub(crate) fn cmd_set_story_page_date(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdSetStoryPageDate,
) -> bool {
    let CmdSetStoryPageDate { page_id, date } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(p) = StoryPageRef::get_if_valid(u32::from(page_id.base())) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        p.set_date(date);

        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(page_id.base()),
            false,
        );
    }

    true
}

/// Arguments of `CmdShowStoryPage`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdShowStoryPage {
    /// `StoryPageID` to show.
    pub page_id: StoryPageID,
}

/// `CmdShowStoryPage`: display a story page for all clients that are allowed to view the
/// story page.
pub(crate) fn cmd_show_story_page(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdShowStoryPage,
) -> bool {
    let CmdShowStoryPage { page_id } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(g) = StoryPageRef::get_if_valid(u32::from(page_id.base())) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        let company = g.company();
        if (company != CompanyID::Invalid && company == local_company(s))
            || (company == CompanyID::Invalid && company_is_valid_id(s, local_company(s)))
        {
            (s.story_show)(local_company(s), page_id);
        }
    }

    true
}

/// Arguments of `CmdRemoveStoryPage`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveStoryPage {
    /// `StoryPageID` to remove.
    pub page_id: StoryPageID,
}

/// `CmdRemoveStoryPage`: remove a story page and associated story page elements.
pub(crate) fn cmd_remove_story_page(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdRemoveStoryPage,
) -> bool {
    let CmdRemoveStoryPage { page_id } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(p) = StoryPageRef::get_if_valid(u32::from(page_id.base())) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        // The original deletes the page's elements here, then finds none in `~StoryPage`.
        p.delete();

        invalidate_window_classes_data(WindowClass::WC_STORY_BOOK, -1, false);
        if STORY_PAGE_POOL.num_items() == 0 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }
    }

    true
}

/// Arguments of `CmdRemoveStoryPageElement`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveStoryPageElement {
    /// `StoryPageElementID` to remove.
    pub page_element_id: StoryPageElementID,
}

/// `CmdRemoveStoryPageElement`: remove a story page element.
pub(crate) fn cmd_remove_story_page_element(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdRemoveStoryPageElement,
) -> bool {
    let CmdRemoveStoryPageElement { page_element_id } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(pe) = StoryPageElementRef::get_if_valid(page_element_id) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        let page_id = pe.page();

        pe.delete();

        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(page_id.base()),
            false,
        );
    }

    true
}

/// Arguments of `CmdStoryPageButton`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdStoryPageButton {
    /// Tile selected, for tile selection buttons, otherwise unused.
    pub tile: TileIndex,
    /// story page element id of button.
    pub page_element_id: StoryPageElementID,
    /// ID of selected item for buttons that select an item (e.g. vehicle), otherwise unused.
    pub reference: VehicleID,
}

/// `CmdStoryPageButton`: clicked/used a button on a story page.
pub(crate) fn cmd_story_page_button(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdStoryPageButton,
) -> bool {
    let CmdStoryPageButton {
        tile,
        page_element_id,
        reference,
    } = cmd;
    let Some(pe) = StoryPageElementRef::get_if_valid(page_element_id) else {
        return false;
    };

    /* Check the player belongs to the company that owns the page. */
    let sp = StoryPageRef::get(pe.page());
    let sp_company = sp.company();
    if sp_company != CompanyID::Invalid && sp_company != current_company(s) {
        return false;
    }

    match pe.r#type() {
        StoryPageElementType::SPET_BUTTON_PUSH => {
            /* No validation required */
            if flags.test(DoCommandFlag::Execute) {
                crate::game::new_event(&ScriptEvent::story_page_button_click(
                    current_company(s),
                    pe.page(),
                    page_element_id,
                ));
            }
        }
        StoryPageElementType::SPET_BUTTON_TILE => {
            if !is_valid_tile(s, tile) {
                return false;
            }
            if flags.test(DoCommandFlag::Execute) {
                crate::game::new_event(&ScriptEvent::story_page_tile_select(
                    current_company(s),
                    pe.page(),
                    page_element_id,
                    tile,
                ));
            }
        }
        StoryPageElementType::SPET_BUTTON_VEHICLE => {
            if crate::vehicle_base::get_if_valid(s.scheduler.pool(), reference).is_none() {
                return false;
            }
            if flags.test(DoCommandFlag::Execute) {
                crate::game::new_event(&ScriptEvent::story_page_vehicle_select(
                    current_company(s),
                    pe.page(),
                    page_element_id,
                    reference,
                ));
            }
        }
        _ => {
            /* Invalid page element type, not a button. */
            return false;
        }
    }

    true
}

/// `IsValidLink` (`league_cmd.cpp`): checks whether a link is valid, i.e. has a valid target.
pub(crate) fn is_valid_link(s: &Services, link: Link) -> bool {
    match link.r#type {
        LinkType::LT_NONE => link.target == 0,
        LinkType::LT_TILE => is_valid_tile(s, TileIndex::from_base(link.target)),
        LinkType::LT_INDUSTRY => (s.industry_valid)(link.target),
        LinkType::LT_TOWN => town_is_valid_u32(s, link.target),
        LinkType::LT_COMPANY => company_is_valid_u32(s, link.target),
        LinkType::LT_STORY_PAGE => StoryPageRef::get_if_valid(link.target).is_some(),
        _ => false,
    }
}

/// Arguments of `CmdCreateLeagueTable`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateLeagueTable<T = ByteSpan> {
    /// Title of the league table
    pub title: T,
    /// Text to show above the table
    pub header: T,
    /// Text to show below the table
    pub footer: T,
}

/// `CmdCreateLeagueTable`: create a new league table.
#[expect(unsafe_code, reason = "copies the command's texts")]
pub(crate) fn cmd_create_league_table(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateLeagueTable,
) -> (bool, LeagueTableID) {
    let CmdCreateLeagueTable {
        title,
        header,
        footer,
    } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return (false, LeagueTableID::Invalid);
    }
    if !LEAGUE_TABLE_POOL.can_allocate(1) {
        return (false, LeagueTableID::Invalid);
    }
    if title.size == 0 {
        return (false, LeagueTableID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The module's contract: the texts are readable for the call.
        let lt = LEAGUE_TABLE_POOL.allocate(s.shared, |index| unsafe {
            LeagueTable {
                index,
                title: owned_bytes::copy(title),
                header: owned_bytes::copy(header),
                footer: owned_bytes::copy(footer),
            }
        });
        return (true, league_table_index(lt));
    }

    (true, LeagueTableID::Invalid)
}

/// `CmdCreateLeagueTableElement`: create a new element in a league table.
#[expect(unsafe_code, reason = "copies the command's texts")]
pub(crate) fn cmd_create_league_table_element(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateLeagueTableElement,
) -> (bool, LeagueTableElementID) {
    let CmdCreateLeagueTableElement {
        table,
        rating,
        company,
        text,
        score,
        link_type,
        link_target,
    } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return (false, LeagueTableElementID::Invalid);
    }
    if !LEAGUE_TABLE_ELEMENT_POOL.can_allocate(1) {
        return (false, LeagueTableElementID::Invalid);
    }
    let link = Link {
        r#type: link_type,
        target: link_target,
    };
    if !is_valid_link(s, link) {
        return (false, LeagueTableElementID::Invalid);
    }
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return (false, LeagueTableElementID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The module's contract: the texts are readable for the call.
        let lte = LEAGUE_TABLE_ELEMENT_POOL.allocate(s.shared, |index| unsafe {
            LeagueTableElement {
                index,
                table,
                rating,
                company,
                text: owned_bytes::copy(text),
                score: owned_bytes::copy(score),
                link,
            }
        });
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(table),
            0,
            false,
        );
        return (true, LeagueTableElementRef(lte).index());
    }
    (true, LeagueTableElementID::Invalid)
}

/// Arguments of `CmdUpdateLeagueTableElementData`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateLeagueTableElementData<T = ByteSpan> {
    /// Id of the element to update
    pub element: LeagueTableElementID,
    /// Company to show the colour blob for or `CompanyID::Invalid()`
    pub company: CompanyID,
    /// Text of the element
    pub text: T,
    /// Type of the referenced object
    pub link_type: LinkType,
    /// Id of the referenced object
    pub link_target: LinkTargetID,
}

/// `CmdUpdateLeagueTableElementData`: update the attributes of a league table element.
pub(crate) fn cmd_update_league_table_element_data(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdUpdateLeagueTableElementData,
) -> bool {
    let CmdUpdateLeagueTableElementData {
        element,
        company,
        text,
        link_type,
        link_target,
    } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(lte) = LeagueTableElementRef::get_if_valid(element) else {
        return false;
    };
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return false;
    }
    let link = Link {
        r#type: link_type,
        target: link_target,
    };
    if !is_valid_link(s, link) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        lte.set_company(company);
        lte.set_text(text);
        lte.set_link(link);
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(lte.table()),
            0,
            false,
        );
    }
    true
}

/// Arguments of `CmdUpdateLeagueTableElementScore`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateLeagueTableElementScore<T = ByteSpan> {
    /// Id of the element to update
    pub element: LeagueTableElementID,
    /// Value that elements are ordered by
    pub rating: i64,
    /// String representation of the score associated with the element
    pub score: T,
}

/// `CmdUpdateLeagueTableElementScore`: update the score of a league table element.
pub(crate) fn cmd_update_league_table_element_score(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdUpdateLeagueTableElementScore,
) -> bool {
    let CmdUpdateLeagueTableElementScore {
        element,
        rating,
        score,
    } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(lte) = LeagueTableElementRef::get_if_valid(element) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        lte.set_rating(rating);
        lte.set_score(score);
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(lte.table()),
            0,
            false,
        );
    }
    true
}

/// Arguments of `CmdRemoveLeagueTableElement`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveLeagueTableElement {
    /// Id of the element to remove
    pub element: LeagueTableElementID,
}

/// `CmdRemoveLeagueTableElement`: remove a league table element.
pub(crate) fn cmd_remove_league_table_element(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdRemoveLeagueTableElement,
) -> bool {
    let CmdRemoveLeagueTableElement { element } = cmd;
    if current_company(s) != Owner::OWNER_DEITY {
        return false;
    }
    let Some(lte) = LeagueTableElementRef::get_if_valid(element) else {
        return false;
    };

    if flags.test(DoCommandFlag::Execute) {
        let table = lte.table();
        lte.delete();
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(table),
            0,
            false,
        );
    }
    true
}

// The exports below are the command facades' shims: each builds its command's argument
// struct from the facade's base integers, or reads the facade's argument record, and writes
// the result ID to the facade's slot. The facades pass live tables, records and slots for
// the synchronous call.

/// `CmdCreateGoal`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and its result slot")]
pub extern "C" fn openttd_rust_create_goal_abi(
    s: &Services,
    flags: u16,
    company: CompanyID,
    r#type: GoalType,
    dest: GoalTypeID,
    text: ByteSpan,
    result: *mut GoalID,
) -> u8 {
    let cmd = CmdCreateGoal {
        company,
        r#type,
        dest,
        text,
    };
    let (success, id) = cmd_create_goal(s, DoCommandFlags::from_base(flags), cmd);
    // SAFETY: The facade's result slot.
    unsafe { result.write(id) };
    u8::from(success)
}

/// `CmdRemoveGoal`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_remove_goal_abi(s: &Services, flags: u16, goal: GoalID) -> u8 {
    u8::from(cmd_remove_goal(
        s,
        DoCommandFlags::from_base(flags),
        CmdRemoveGoal { goal },
    ))
}

/// `CmdSetGoalDestination`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_goal_destination_abi(
    s: &Services,
    flags: u16,
    goal: GoalID,
    r#type: GoalType,
    dest: GoalTypeID,
) -> u8 {
    let cmd = CmdSetGoalDestination { goal, r#type, dest };
    u8::from(cmd_set_goal_destination(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdSetGoalText`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_goal_text_abi(
    s: &Services,
    flags: u16,
    goal: GoalID,
    text: ByteSpan,
) -> u8 {
    let cmd = CmdSetGoalText { goal, text };
    u8::from(cmd_set_goal_text(s, DoCommandFlags::from_base(flags), cmd))
}

/// `CmdSetGoalProgress`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_goal_progress_abi(
    s: &Services,
    flags: u16,
    goal: GoalID,
    text: ByteSpan,
) -> u8 {
    let cmd = CmdSetGoalProgress { goal, text };
    u8::from(cmd_set_goal_progress(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdSetGoalCompleted`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_goal_completed_abi(
    s: &Services,
    flags: u16,
    goal: GoalID,
    completed: bool,
) -> u8 {
    let cmd = CmdSetGoalCompleted { goal, completed };
    u8::from(cmd_set_goal_completed(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdGoalQuestion`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and its argument record")]
pub extern "C" fn openttd_rust_goal_question_abi(
    s: &Services,
    flags: u16,
    args: *const CmdGoalQuestion,
) -> u8 {
    // SAFETY: The facade's argument record.
    let cmd = unsafe { args.read() };
    u8::from(cmd_goal_question(s, DoCommandFlags::from_base(flags), cmd))
}

/// `CmdGoalQuestionAnswer`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_goal_question_answer_abi(
    s: &Services,
    flags: u16,
    uniqueid: u16,
    button: u8,
) -> u8 {
    let cmd = CmdGoalQuestionAnswer { uniqueid, button };
    u8::from(cmd_goal_question_answer(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdCreateStoryPage`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and its result slot")]
pub extern "C" fn openttd_rust_create_story_page_abi(
    s: &Services,
    flags: u16,
    company: CompanyID,
    text: ByteSpan,
    result: *mut StoryPageID,
) -> u8 {
    let cmd = CmdCreateStoryPage { company, text };
    let (success, id) = cmd_create_story_page(s, DoCommandFlags::from_base(flags), cmd);
    // SAFETY: The facade's result slot.
    unsafe { result.write(id) };
    u8::from(success)
}

/// `CmdCreateStoryPageElement`.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol, its argument record and its result slot"
)]
pub extern "C" fn openttd_rust_create_story_page_element_abi(
    s: &Services,
    flags: u16,
    args: *const CmdCreateStoryPageElement,
    result: *mut StoryPageElementID,
) -> u8 {
    // SAFETY: The facade's argument record.
    let cmd = unsafe { args.read() };
    let (success, id) = cmd_create_story_page_element(s, DoCommandFlags::from_base(flags), cmd);
    // SAFETY: The facade's result slot.
    unsafe { result.write(id) };
    u8::from(success)
}

/// `CmdUpdateStoryPageElement`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_update_story_page_element_abi(
    s: &Services,
    flags: u16,
    tile: TileIndex,
    page_element_id: StoryPageElementID,
    reference: u32,
    text: ByteSpan,
) -> u8 {
    let cmd = CmdUpdateStoryPageElement {
        tile,
        page_element_id,
        reference,
        text,
    };
    u8::from(cmd_update_story_page_element(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdSetStoryPageTitle`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_story_page_title_abi(
    s: &Services,
    flags: u16,
    page_id: StoryPageID,
    text: ByteSpan,
) -> u8 {
    let cmd = CmdSetStoryPageTitle { page_id, text };
    u8::from(cmd_set_story_page_title(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdSetStoryPageDate`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_set_story_page_date_abi(
    s: &Services,
    flags: u16,
    page_id: StoryPageID,
    date: CalendarDate,
) -> u8 {
    let cmd = CmdSetStoryPageDate { page_id, date };
    u8::from(cmd_set_story_page_date(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdShowStoryPage`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_show_story_page_abi(
    s: &Services,
    flags: u16,
    page_id: StoryPageID,
) -> u8 {
    u8::from(cmd_show_story_page(
        s,
        DoCommandFlags::from_base(flags),
        CmdShowStoryPage { page_id },
    ))
}

/// `CmdRemoveStoryPage`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_remove_story_page_abi(
    s: &Services,
    flags: u16,
    page_id: StoryPageID,
) -> u8 {
    u8::from(cmd_remove_story_page(
        s,
        DoCommandFlags::from_base(flags),
        CmdRemoveStoryPage { page_id },
    ))
}

/// `CmdRemoveStoryPageElement`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_remove_story_page_element_abi(
    s: &Services,
    flags: u16,
    page_element_id: StoryPageElementID,
) -> u8 {
    u8::from(cmd_remove_story_page_element(
        s,
        DoCommandFlags::from_base(flags),
        CmdRemoveStoryPageElement { page_element_id },
    ))
}

/// `CmdStoryPageButton`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_page_button_abi(
    s: &Services,
    flags: u16,
    tile: TileIndex,
    page_element_id: StoryPageElementID,
    reference: VehicleID,
) -> u8 {
    let cmd = CmdStoryPageButton {
        tile,
        page_element_id,
        reference,
    };
    u8::from(cmd_story_page_button(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdCreateLeagueTable`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and its result slot")]
pub extern "C" fn openttd_rust_create_league_table_abi(
    s: &Services,
    flags: u16,
    title: ByteSpan,
    header: ByteSpan,
    footer: ByteSpan,
    result: *mut LeagueTableID,
) -> u8 {
    let cmd = CmdCreateLeagueTable {
        title,
        header,
        footer,
    };
    let (success, id) = cmd_create_league_table(s, DoCommandFlags::from_base(flags), cmd);
    // SAFETY: The facade's result slot.
    unsafe { result.write(id) };
    u8::from(success)
}

/// `CmdCreateLeagueTableElement`.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "the exported symbol, its argument record and its result slot"
)]
pub extern "C" fn openttd_rust_create_league_table_element_abi(
    s: &Services,
    flags: u16,
    args: *const CmdCreateLeagueTableElement,
    result: *mut LeagueTableElementID,
) -> u8 {
    // SAFETY: The facade's argument record.
    let cmd = unsafe { args.read() };
    let (success, id) = cmd_create_league_table_element(s, DoCommandFlags::from_base(flags), cmd);
    // SAFETY: The facade's result slot.
    unsafe { result.write(id) };
    u8::from(success)
}

/// `CmdUpdateLeagueTableElementData`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_update_league_table_element_data_abi(
    s: &Services,
    flags: u16,
    element: LeagueTableElementID,
    company: CompanyID,
    text: ByteSpan,
    link_type: LinkType,
    link_target: LinkTargetID,
) -> u8 {
    let cmd = CmdUpdateLeagueTableElementData {
        element,
        company,
        text,
        link_type,
        link_target,
    };
    u8::from(cmd_update_league_table_element_data(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdUpdateLeagueTableElementScore`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_update_league_table_element_score_abi(
    s: &Services,
    flags: u16,
    element: LeagueTableElementID,
    rating: i64,
    score: ByteSpan,
) -> u8 {
    let cmd = CmdUpdateLeagueTableElementScore {
        element,
        rating,
        score,
    };
    u8::from(cmd_update_league_table_element_score(
        s,
        DoCommandFlags::from_base(flags),
        cmd,
    ))
}

/// `CmdRemoveLeagueTableElement`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_remove_league_table_element_abi(
    s: &Services,
    flags: u16,
    element: LeagueTableElementID,
) -> u8 {
    u8::from(cmd_remove_league_table_element(
        s,
        DoCommandFlags::from_base(flags),
        CmdRemoveLeagueTableElement { element },
    ))
}

/// The packing of each command a script wraps, as `EndianBufferWriter::FromValue` gives the
/// command's argument tuple: each parameter at its native width, in the command's order, and
/// each `EncodedString` as its bytes and a `'\0'`. A command with a text packs its `&[u8]`
/// form, which the script wrapper builds from its own encoding.
mod packing {
    use super::{
        CmdCreateGoal, CmdCreateLeagueTable, CmdCreateLeagueTableElement, CmdCreateStoryPage,
        CmdCreateStoryPageElement, CmdGoalQuestion, CmdGoalQuestionAnswer, CmdRemoveGoal,
        CmdRemoveLeagueTableElement, CmdRemoveStoryPage, CmdRemoveStoryPageElement,
        CmdSetGoalCompleted, CmdSetGoalDestination, CmdSetGoalProgress, CmdSetGoalText,
        CmdSetStoryPageDate, CmdSetStoryPageTitle, CmdShowStoryPage,
        CmdUpdateLeagueTableElementData, CmdUpdateLeagueTableElementScore,
        CmdUpdateStoryPageElement,
    };
    use crate::endian_buffer::{Destination, EndianBufferWriter};
    use crate::script_object::PackCommand;

    impl PackCommand for CmdCreateGoal<&[u8]> {
        const PACKED_SIZE: usize = 7;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u8(self.company.base())
                .write_u8(self.r#type.to_underlying())
                .write_u32(self.dest)
                .write_string(self.text);
        }
    }

    impl PackCommand for CmdRemoveGoal {
        const PACKED_SIZE: usize = 2;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.goal.base());
        }
    }

    impl PackCommand for CmdSetGoalDestination {
        const PACKED_SIZE: usize = 7;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.goal.base())
                .write_u8(self.r#type.to_underlying())
                .write_u32(self.dest);
        }
    }

    impl PackCommand for CmdSetGoalText<&[u8]> {
        const PACKED_SIZE: usize = 3;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.goal.base()).write_string(self.text);
        }
    }

    impl PackCommand for CmdSetGoalProgress<&[u8]> {
        const PACKED_SIZE: usize = 3;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.goal.base()).write_string(self.text);
        }
    }

    impl PackCommand for CmdSetGoalCompleted {
        const PACKED_SIZE: usize = 3;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.goal.base()).write_bool(self.completed);
        }
    }

    impl PackCommand for CmdGoalQuestion<&[u8]> {
        const PACKED_SIZE: usize = 13;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.uniqueid)
                .write_u32(self.target)
                .write_bool(self.is_client)
                .write_u32(self.button_mask)
                .write_u8(self.r#type.to_underlying())
                .write_string(self.text);
        }
    }

    impl PackCommand for CmdGoalQuestionAnswer {
        const PACKED_SIZE: usize = 3;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.uniqueid).write_u8(self.button);
        }
    }

    impl PackCommand for CmdCreateStoryPage<&[u8]> {
        const PACKED_SIZE: usize = 2;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u8(self.company.base()).write_string(self.text);
        }
    }

    impl PackCommand for CmdCreateStoryPageElement<&[u8]> {
        const PACKED_SIZE: usize = 12;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u32(self.tile.base())
                .write_u16(self.page_id.base())
                .write_u8(self.r#type.to_underlying())
                .write_u32(self.reference)
                .write_string(self.text);
        }
    }

    impl PackCommand for CmdUpdateStoryPageElement<&[u8]> {
        const PACKED_SIZE: usize = 11;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u32(self.tile.base())
                .write_u16(self.page_element_id.base())
                .write_u32(self.reference)
                .write_string(self.text);
        }
    }

    impl PackCommand for CmdSetStoryPageTitle<&[u8]> {
        const PACKED_SIZE: usize = 3;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.page_id.base()).write_string(self.text);
        }
    }

    impl PackCommand for CmdSetStoryPageDate {
        const PACKED_SIZE: usize = 6;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.page_id.base())
                .write_u32(self.date.base().cast_unsigned());
        }
    }

    impl PackCommand for CmdShowStoryPage {
        const PACKED_SIZE: usize = 2;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.page_id.base());
        }
    }

    impl PackCommand for CmdRemoveStoryPage {
        const PACKED_SIZE: usize = 2;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.page_id.base());
        }
    }

    impl PackCommand for CmdRemoveStoryPageElement {
        const PACKED_SIZE: usize = 2;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.page_element_id.base());
        }
    }

    impl PackCommand for CmdCreateLeagueTable<&[u8]> {
        const PACKED_SIZE: usize = 3;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_string(self.title)
                .write_string(self.header)
                .write_string(self.footer);
        }
    }

    impl PackCommand for CmdCreateLeagueTableElement<&[u8]> {
        const PACKED_SIZE: usize = 17;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u8(self.table.base())
                .write_u64(self.rating.cast_unsigned())
                .write_u8(self.company.base())
                .write_string(self.text)
                .write_string(self.score)
                .write_u8(self.link_type.to_underlying())
                .write_u32(self.link_target);
        }
    }

    impl PackCommand for CmdUpdateLeagueTableElementData<&[u8]> {
        const PACKED_SIZE: usize = 9;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.element.base())
                .write_u8(self.company.base())
                .write_string(self.text)
                .write_u8(self.link_type.to_underlying())
                .write_u32(self.link_target);
        }
    }

    impl PackCommand for CmdUpdateLeagueTableElementScore<&[u8]> {
        const PACKED_SIZE: usize = 11;
        const HAS_STRINGS: bool = true;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.element.base())
                .write_u64(self.rating.cast_unsigned())
                .write_string(self.score);
        }
    }

    impl PackCommand for CmdRemoveLeagueTableElement {
        const PACKED_SIZE: usize = 2;
        fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
            w.write_u16(self.element.base());
        }
    }
}

/// The production pools of the objectives in a test.
#[cfg(test)]
pub(crate) mod fixture {
    use crate::company_type::CompanyID;
    use crate::goal_base::{GOAL_POOL, Goal};
    use crate::industrytype::NativeVec;
    use crate::league_base::{LEAGUE_TABLE_ELEMENT_POOL, LEAGUE_TABLE_POOL};
    use crate::story_base::{
        STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL, StoryPage, StoryPageElement, StoryPageRef,
        set_story_page_element_next_sort_value, set_story_page_next_sort_value,
        story_page_element_next_sort_value, story_page_next_sort_value,
    };
    use std::sync::{MutexGuard, PoisonError};

    /// The lock of the process-wide state over the five empty pools, which are cleaned, and
    /// the two story counters restored, when this is dropped.
    pub(crate) struct TestObjectives {
        counters: (u32, u32),
        _lock: MutexGuard<'static, ()>,
    }

    impl TestObjectives {
        pub(crate) fn new() -> Self {
            let lock = crate::town::tests::GLOBAL_LOCK
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            Self {
                counters: (
                    story_page_next_sort_value(),
                    story_page_element_next_sort_value(),
                ),
                _lock: lock,
            }
        }

        /// A goal of `company` in the lowest free slot.
        pub(crate) fn add_goal(&self, company: CompanyID) {
            assert!(GOAL_POOL.can_allocate(1));
            GOAL_POOL.allocate(&crate::test_tables::SHARED, |index| Goal {
                company,
                ..Goal::new(index)
            });
        }

        /// A page of `company` with a one-byte title, in the lowest free slot.
        pub(crate) fn add_page(&self, company: CompanyID) -> StoryPageRef {
            assert!(STORY_PAGE_POOL.can_allocate(1));
            StoryPageRef(
                STORY_PAGE_POOL.allocate(&crate::test_tables::SHARED, |index| StoryPage {
                    company,
                    title: NativeVec::from_vec(vec![b't']),
                    ..StoryPage::new(index)
                }),
            )
        }

        /// An element of `page` in the lowest free slot.
        pub(crate) fn add_element(&self, page: StoryPageRef) {
            assert!(STORY_PAGE_ELEMENT_POOL.can_allocate(1));
            STORY_PAGE_ELEMENT_POOL.allocate(&crate::test_tables::SHARED, |index| {
                StoryPageElement {
                    page: page.index(),
                    ..StoryPageElement::new(index)
                }
            });
        }
    }

    impl Drop for TestObjectives {
        fn drop(&mut self) {
            GOAL_POOL.clean();
            STORY_PAGE_ELEMENT_POOL.clean();
            STORY_PAGE_POOL.clean();
            LEAGUE_TABLE_ELEMENT_POOL.clean();
            LEAGUE_TABLE_POOL.clean();
            set_story_page_next_sort_value(self.counters.0);
            set_story_page_element_next_sort_value(self.counters.1);
        }
    }
}

#[cfg(test)]
mod evidence_tests;
