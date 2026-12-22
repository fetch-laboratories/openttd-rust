/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The commands of `goal.cpp`, `story.cpp` and `league_cmd.cpp`, with
//! `Goal::IsValidGoalDestination`, `VerifyElementContentParameters`, `UpdateElement`,
//! `IsValidLink` and the two sort counters of `story.cpp`.
//!
//! Goals, story pages, their elements, league tables and their elements stay in their native
//! pools, and their strings stay native `EncodedString`s. [`Services`] reaches each member a
//! body reads or writes through a leaf that returns the member's address. Contract: a command
//! runs with the game-state mutex held; a record's address is live from the lookup or
//! allocation that returns it until the service that deletes it, and no address is used after
//! that deletion. Rust loads and stores through an address at the original's point and holds
//! no reference across a call.
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::PoolCursor;
use crate::company_type::{CompanyID, Owner};
use crate::goal_type::{
    GOAL_QUESTION_BUTTON_COUNT, Goal, GoalID, GoalQuestionType, GoalType, GoalTypeID,
};
use crate::league_type::{
    LeagueTableElement, LeagueTableElementID, LeagueTableID, Link, LinkTargetID, LinkType,
};
use crate::map_func::World;
use crate::network_connection::ClientInfo;
use crate::network_type::ClientID;
use crate::script_event_types::ScriptEvent;
use crate::script_goal::QuestionButton;
use crate::story_base::{StoryPageButtonData, StoryPageElementType};
use crate::story_type::{StoryPage, StoryPageElement, StoryPageElementID, StoryPageID};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::vehicle_type::VehicleID;
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
};
use crate::window_type::{WindowClass, WindowNumber};

/// A native `EncodedString`, the C++ class holding an encoded string, which stays inside its
/// record or the command's arguments. `strings_type::EncodedString` is a Rust value of its
/// own and cannot stand for a string stored inside a C++ record, so bodies pass this one by
/// address.
#[repr(C)]
pub struct EncodedString {
    _private: [u8; 0],
}

/// The native operations and record members the objectives commands use.
#[repr(C)]
pub struct Services {
    /// The company table: `_networking`, `_network_server` and the two pool deletions.
    pub company: &'static crate::company::Services,
    /// The road command table, for its `Town::IsValidID`.
    pub road_commands: &'static crate::road_cmd::RoadCommandServices,
    /// The vehicle scheduler's table, for the vehicle pool.
    pub scheduler: &'static crate::vehicle::scheduler::SchedulerServices,
    /// The shared table.
    pub shared: &'static crate::services::Services,
    /// `StoryPageElement::GetIfValid(index)`.
    pub element: extern "C" fn(StoryPageElementID) -> *mut StoryPageElement,
    /// `new StoryPageElement(sort_value, type, page)`: the element and its index.
    pub element_allocate: extern "C" fn(u32, StoryPageElementType, StoryPageID) -> PoolCursor,
    /// `StoryPageElement::CanAllocateItem()`.
    pub element_can_allocate: extern "C" fn() -> bool,
    /// `StoryPageElement::GetNumItems()`.
    pub element_count: extern "C" fn() -> u32,
    /// `delete pe`.
    pub element_destroy: extern "C" fn(*mut StoryPageElement),
    /// `StoryPageElement::Iterate(from)`'s next element.
    pub element_next: extern "C" fn(u32) -> PoolCursor,
    /// `&pe->page`.
    pub element_page: extern "C" fn(*mut StoryPageElement) -> *mut StoryPageID,
    /// `&pe->referenced_id`.
    pub element_referenced_id: extern "C" fn(*mut StoryPageElement) -> *mut u32,
    /// `&pe->sort_value`.
    pub element_sort_value: extern "C" fn(*mut StoryPageElement) -> *mut u32,
    /// `&pe->text`.
    pub element_text: extern "C" fn(*mut StoryPageElement) -> *mut EncodedString,
    /// `&pe->type`.
    pub element_type: extern "C" fn(*mut StoryPageElement) -> *mut StoryPageElementType,
    /// `LeagueTableElement::GetIfValid(index)`.
    pub entry: extern "C" fn(LeagueTableElementID) -> *mut LeagueTableElement,
    /// `new LeagueTableElement(table, rating, company, text, score, link)->index`.
    pub entry_allocate: extern "C" fn(
        LeagueTableID,
        i64,
        CompanyID,
        *const EncodedString,
        *const EncodedString,
        Link,
    ) -> LeagueTableElementID,
    /// `LeagueTableElement::CanAllocateItem()`.
    pub entry_can_allocate: extern "C" fn() -> bool,
    /// `&lte->company`.
    pub entry_company: extern "C" fn(*mut LeagueTableElement) -> *mut CompanyID,
    /// `delete lte`.
    pub entry_destroy: extern "C" fn(*mut LeagueTableElement),
    /// `&lte->link`.
    pub entry_link: extern "C" fn(*mut LeagueTableElement) -> *mut Link,
    /// `&lte->rating`.
    pub entry_rating: extern "C" fn(*mut LeagueTableElement) -> *mut i64,
    /// `&lte->score`.
    pub entry_score: extern "C" fn(*mut LeagueTableElement) -> *mut EncodedString,
    /// `&lte->table`.
    pub entry_table: extern "C" fn(*mut LeagueTableElement) -> *mut LeagueTableID,
    /// `&lte->text`.
    pub entry_text: extern "C" fn(*mut LeagueTableElement) -> *mut EncodedString,
    /// `Goal::GetIfValid(index)`.
    pub goal: extern "C" fn(GoalID) -> *mut Goal,
    /// `new Goal(type, dest, company, text)`: the goal and its index.
    pub goal_allocate:
        extern "C" fn(GoalType, GoalTypeID, CompanyID, *const EncodedString) -> PoolCursor,
    /// `Goal::CanAllocateItem()`.
    pub goal_can_allocate: extern "C" fn() -> bool,
    /// `&g->company`.
    pub goal_company: extern "C" fn(*mut Goal) -> *mut CompanyID,
    /// `&g->completed`.
    pub goal_completed: extern "C" fn(*mut Goal) -> *mut bool,
    /// `Goal::GetNumItems()`.
    pub goal_count: extern "C" fn() -> u32,
    /// `&g->dst`.
    pub goal_dst: extern "C" fn(*mut Goal) -> *mut GoalTypeID,
    /// `Goal::Get(index)`, with the `size_t` index and the pool's native assertion.
    pub goal_get: extern "C" fn(usize) -> *mut Goal,
    /// `&g->progress`.
    pub goal_progress: extern "C" fn(*mut Goal) -> *mut EncodedString,
    /// `&g->text`.
    pub goal_text: extern "C" fn(*mut Goal) -> *mut EncodedString,
    /// `&g->type`.
    pub goal_type: extern "C" fn(*mut Goal) -> *mut GoalType,
    /// `Industry::IsValidID(index)`, with the full `uint32_t` the callers pass.
    pub industry_valid: extern "C" fn(u32) -> bool,
    /// `StoryPage::GetIfValid(index)`.
    pub page: extern "C" fn(u32) -> *mut StoryPage,
    /// `new StoryPage(sort_value, date, company, title)->index`.
    pub page_allocate:
        extern "C" fn(u32, CalendarDate, CompanyID, *const EncodedString) -> StoryPageID,
    /// `StoryPage::CanAllocateItem()`.
    pub page_can_allocate: extern "C" fn() -> bool,
    /// `&p->company`.
    pub page_company: extern "C" fn(*mut StoryPage) -> *mut CompanyID,
    /// `StoryPage::GetNumItems()`.
    pub page_count: extern "C" fn() -> u32,
    /// `&p->date`.
    pub page_date: extern "C" fn(*mut StoryPage) -> *mut CalendarDate,
    /// `StoryPage::Get(index)`, with the pool's native assertion.
    pub page_get: extern "C" fn(StoryPageID) -> *mut StoryPage,
    /// `&p->sort_value`.
    pub page_sort_value: extern "C" fn(*mut StoryPage) -> *mut u32,
    /// `&p->title`.
    pub page_title: extern "C" fn(*mut StoryPage) -> *mut EncodedString,
    /// `ShowGoalQuestion(id, type, button_mask, question)`.
    pub question_show: extern "C" fn(u16, GoalQuestionType, u32, *const EncodedString),
    /// `ShowStoryBook(company, page_id, true)`.
    pub story_show: extern "C" fn(CompanyID, StoryPageID),
    /// `new LeagueTable(title, header, footer)->index`.
    pub table_allocate: extern "C" fn(
        *const EncodedString,
        *const EncodedString,
        *const EncodedString,
    ) -> LeagueTableID,
    /// `LeagueTable::CanAllocateItem()`.
    pub table_can_allocate: extern "C" fn() -> bool,
    /// `LeagueTable::IsValidID(index)`.
    pub table_valid: extern "C" fn(LeagueTableID) -> bool,
    /// `*member = text`.
    pub text_assign: extern "C" fn(*mut EncodedString, *const EncodedString),
    /// `text.empty()`.
    pub text_empty: extern "C" fn(*const EncodedString) -> bool,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStoryState" ["probe"] => StoryState {
        page_next_sort,
        element_next_sort,
    };
    "OpenTTDObjectivesServices" ["probe"] => Services {
        company,
        road_commands,
        scheduler,
        shared,
        element,
        element_allocate,
        element_can_allocate,
        element_count,
        element_destroy,
        element_next,
        element_page,
        element_referenced_id,
        element_sort_value,
        element_text,
        element_type,
        entry,
        entry_allocate,
        entry_can_allocate,
        entry_company,
        entry_destroy,
        entry_link,
        entry_rating,
        entry_score,
        entry_table,
        entry_text,
        goal,
        goal_allocate,
        goal_can_allocate,
        goal_company,
        goal_completed,
        goal_count,
        goal_dst,
        goal_get,
        goal_progress,
        goal_text,
        goal_type,
        industry_valid,
        page,
        page_allocate,
        page_can_allocate,
        page_company,
        page_count,
        page_date,
        page_get,
        page_sort_value,
        page_title,
        question_show,
        story_show,
        table_allocate,
        table_can_allocate,
        table_valid,
        text_assign,
        text_empty,
    };
}

crate::abi::shared_records! {
    fn abi_record;
    /// Arguments of `CmdGoalQuestion`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdGoalQuestion" ["objectives"] => pub struct CmdGoalQuestion<T = *const EncodedString> {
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
        pub text: T => class,
    }
    /// Arguments of `CmdCreateStoryPageElement`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdCreateStoryPageElement" ["objectives"] => pub struct CmdCreateStoryPageElement<T = *const EncodedString> {
        /// Tile location if it is a location page element, otherwise unused.
        pub tile: TileIndex,
        /// The page which the element belongs to.
        pub page_id: StoryPageID,
        /// Page element type
        pub r#type: StoryPageElementType,
        /// Id of referenced object
        pub reference: u32,
        /// Text content in case it is a text or location page element
        pub text: T => class,
    }
    /// Arguments of `CmdCreateLeagueTableElement`, in command order.
    #[derive(Clone, Copy)]
    "OpenTTDCmdCreateLeagueTableElement" ["objectives"] => pub struct CmdCreateLeagueTableElement<T = *const EncodedString> {
        /// Id of the league table this element belongs to
        pub table: LeagueTableID,
        /// Value that elements are ordered by
        pub rating: i64,
        /// Company to show the colour blob for or `CompanyID::Invalid()`
        pub company: CompanyID,
        /// Text of the element
        pub text: T => class,
        /// String representation of the score associated with the element
        pub score: T => class,
        /// Type of the referenced object
        pub link_type: LinkType,
        /// Id of the referenced object (`LinkTargetID`)
        pub link_target: u32,
    }
}

/// The value at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized load of a live native member")]
pub(crate) fn load<T: Copy>(member: *mut T) -> T {
    // SAFETY: The module contract: the leaf returned the address of a live record's member.
    unsafe { member.read() }
}

/// Store `value` at a member address a leaf returned.
#[allow(unsafe_code, reason = "a field-sized store to a live native member")]
fn store<T>(member: *mut T, value: T) {
    // SAFETY: The module contract: the leaf returned the address of a live record's member.
    unsafe { member.write(value) }
}

/// `_story_page_next_sort_value` and `_story_page_element_next_sort_value`. Native loader
/// aliases and Rust share this one process-wide allocation under the game-state mutex.
#[repr(C)]
pub struct StoryState {
    /// `_story_page_next_sort_value`.
    pub page_next_sort: u32,
    /// `_story_page_element_next_sort_value`.
    pub element_next_sort: u32,
}
static STORY: crate::game_state::GameState<std::mem::MaybeUninit<StoryState>> =
    crate::game_state::GameState::new(std::mem::MaybeUninit::zeroed());

/// The story counters' process-wide allocation, for the native loader's aliases.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_story_storage() -> *mut StoryState {
    STORY.get().cast()
}

/// `&_story_page_next_sort_value`.
fn story_page_next_sort_value() -> *mut u32 {
    STORY
        .get()
        .cast::<u8>()
        .wrapping_add(std::mem::offset_of!(StoryState, page_next_sort))
        .cast()
}

/// `&_story_page_element_next_sort_value`.
fn story_page_element_next_sort_value() -> *mut u32 {
    STORY
        .get()
        .cast::<u8>()
        .wrapping_add(std::mem::offset_of!(StoryState, element_next_sort))
        .cast()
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
            let page = (s.page)(dest);
            if page.is_null() {
                return false;
            }
            let story_company = load((s.page_company)(page));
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
pub(crate) struct CmdCreateGoal<T = *const EncodedString> {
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
#[allow(
    clippy::cast_possible_truncation,
    reason = "`g->index` is the goal's `GoalID`, a `uint16_t` pool index"
)]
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
    if !(s.goal_can_allocate)() {
        return (false, GoalID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, GoalID::Invalid);
    }
    if (s.text_empty)(text) {
        return (false, GoalID::Invalid);
    }
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return (false, GoalID::Invalid);
    }
    if !is_valid_goal_destination(s, company, r#type, dest) {
        return (false, GoalID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        let g = (s.goal_allocate)(r#type, dest, company, text);
        let goal = g.item.cast::<Goal>();

        invalidate_goals_list(load((s.goal_company)(goal)));
        if (s.goal_count)() == 1 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }
        return (true, GoalID::from_base(g.index as u16));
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
    let g = (s.goal)(goal);
    if g.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        let c = load((s.goal_company)(g));
        (s.company.delete_goal)(g);

        invalidate_goals_list(c);
        if (s.goal_count)() == 0 {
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
    let g = (s.goal)(goal);
    if g.is_null() {
        return false;
    }
    if !is_valid_goal_destination(s, load((s.goal_company)(g)), r#type, dest) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        store((s.goal_type)(g), r#type);
        store((s.goal_dst)(g), dest);
    }

    true
}

/// Arguments of `CmdSetGoalText`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalText<T = *const EncodedString> {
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
    let g = (s.goal)(goal);
    if g.is_null() {
        return false;
    }
    if (s.text_empty)(text) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        (s.text_assign)((s.goal_text)(g), text);

        invalidate_goals_list(load((s.goal_company)(g)));
    }

    true
}

/// Arguments of `CmdSetGoalProgress`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGoalProgress<T = *const EncodedString> {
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
    let g = (s.goal)(goal);
    if g.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        (s.text_assign)((s.goal_progress)(g), text);

        invalidate_goals_list(load((s.goal_company)(g)));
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
    let g = (s.goal)(goal);
    if g.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        store((s.goal_completed)(g), completed);

        invalidate_goals_list(load((s.goal_company)(g)));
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
    if (s.text_empty)(text) {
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
    text: *const EncodedString,
) -> bool {
    let button_data = StoryPageButtonData {
        referenced_id: reference,
    };

    match r#type {
        StoryPageElementType::SPET_TEXT => {
            if (s.text_empty)(text) {
                return false;
            }
        }
        StoryPageElementType::SPET_LOCATION => {
            if (s.text_empty)(text) {
                return false;
            }
            if !is_valid_tile(s, tile) {
                return false;
            }
        }
        StoryPageElementType::SPET_GOAL => {
            let goal = GoalID::from_base(reference as u16);
            let g = (s.goal)(goal);
            if g.is_null() {
                return false;
            }
            /* Reject company specific goals on global pages */
            if load((s.page_company)((s.page_get)(page_id))) == CompanyID::Invalid
                && load((s.goal_company)(g)) != CompanyID::Invalid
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
fn update_element(
    s: &Services,
    pe: *mut StoryPageElement,
    tile: TileIndex,
    reference: u32,
    text: *const EncodedString,
) {
    match load((s.element_type)(pe)) {
        StoryPageElementType::SPET_TEXT => {
            (s.text_assign)((s.element_text)(pe), text);
        }
        StoryPageElementType::SPET_LOCATION => {
            (s.text_assign)((s.element_text)(pe), text);
            store((s.element_referenced_id)(pe), tile.base());
        }
        StoryPageElementType::SPET_GOAL => {
            store((s.element_referenced_id)(pe), reference);
        }
        StoryPageElementType::SPET_BUTTON_PUSH
        | StoryPageElementType::SPET_BUTTON_TILE
        | StoryPageElementType::SPET_BUTTON_VEHICLE => {
            (s.text_assign)((s.element_text)(pe), text);
            store((s.element_referenced_id)(pe), reference);
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// Arguments of `CmdCreateStoryPage`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateStoryPage<T = *const EncodedString> {
    /// Company for which this story page belongs to.
    pub company: CompanyID,
    /// Title of the story page. Null is allowed in which case a generic page title is
    /// provided by `OpenTTD`.
    pub text: T,
}

/// `CmdCreateStoryPage`: create a new story page.
pub(crate) fn cmd_create_story_page(
    s: &Services,
    flags: DoCommandFlags,
    cmd: CmdCreateStoryPage,
) -> (bool, StoryPageID) {
    let CmdCreateStoryPage { company, text } = cmd;
    if !(s.page_can_allocate)() {
        return (false, StoryPageID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, StoryPageID::Invalid);
    }
    if company != CompanyID::Invalid && !company_is_valid_id(s, company) {
        return (false, StoryPageID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        if (s.page_count)() == 0 {
            /* Initialize the next sort value variable. */
            store(story_page_next_sort_value(), 0);
        }

        let index = (s.page_allocate)(
            load(story_page_next_sort_value()),
            crate::timer_game_common::calendar_date(),
            company,
            text,
        );

        invalidate_window_classes_data(WindowClass::WC_STORY_BOOK, -1, false);
        if (s.page_count)() == 1 {
            invalidate_window_data(
                WindowClass::WC_MAIN_TOOLBAR,
                WindowNumber::from_base(0),
                0,
                false,
            );
        }

        store(
            story_page_next_sort_value(),
            load(story_page_next_sort_value()).wrapping_add(1),
        );
        return (true, index);
    }

    (true, StoryPageID::Invalid)
}

/// `CmdCreateStoryPageElement`: create a new story page element.
#[allow(
    clippy::cast_possible_truncation,
    reason = "`pe->index` is the element's `StoryPageElementID`, a `uint16_t` pool index"
)]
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
    if !(s.element_can_allocate)() {
        return (false, StoryPageElementID::Invalid);
    }

    /* Allow at most 128 elements per page. */
    let mut element_count = 0_u16;
    crate::company::pool_items(s.element_next, |iter| {
        if load((s.element_page)(iter.item.cast())) == page_id {
            element_count = element_count.wrapping_add(1);
        }
    });
    if element_count >= 128 {
        return (false, StoryPageElementID::Invalid);
    }

    if current_company(s) != Owner::OWNER_DEITY {
        return (false, StoryPageElementID::Invalid);
    }
    if (s.page)(u32::from(page_id.base())).is_null() {
        return (false, StoryPageElementID::Invalid);
    }
    if !verify_element_content_parameters(s, page_id, r#type, tile, reference, text) {
        return (false, StoryPageElementID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        if (s.element_count)() == 0 {
            /* Initialize the next sort value variable. */
            store(story_page_element_next_sort_value(), 0);
        }

        let pe = (s.element_allocate)(load(story_page_element_next_sort_value()), r#type, page_id);
        update_element(s, pe.item.cast(), tile, reference, text);

        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(page_id.base()),
            false,
        );

        store(
            story_page_element_next_sort_value(),
            load(story_page_element_next_sort_value()).wrapping_add(1),
        );
        return (true, StoryPageElementID::from_base(pe.index as u16));
    }

    (true, StoryPageElementID::Invalid)
}

/// Arguments of `CmdUpdateStoryPageElement`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateStoryPageElement<T = *const EncodedString> {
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
    let pe = (s.element)(page_element_id);
    if pe.is_null() {
        return false;
    }

    let page_id = load((s.element_page)(pe));
    let r#type = load((s.element_type)(pe));

    if !verify_element_content_parameters(s, page_id, r#type, tile, reference, text) {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        update_element(s, pe, tile, reference, text);
        invalidate_window_classes_data(
            WindowClass::WC_STORY_BOOK,
            i32::from(load((s.element_page)(pe)).base()),
            false,
        );
    }

    true
}

/// Arguments of `CmdSetStoryPageTitle`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetStoryPageTitle<T = *const EncodedString> {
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
    let p = (s.page)(u32::from(page_id.base()));
    if p.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        (s.text_assign)((s.page_title)(p), text);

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
    let p = (s.page)(u32::from(page_id.base()));
    if p.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        store((s.page_date)(p), date);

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
    let g = (s.page)(u32::from(page_id.base()));
    if g.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        let company = load((s.page_company)(g));
        if (company != CompanyID::Invalid && company == local_company(s))
            || (company == CompanyID::Invalid && company_is_valid_id(s, local_company(s)))
        {
            (s.story_show)(local_company(s), page_id);
        }
    }

    true
}

/// `for (StoryPageElement *pe : StoryPageElement::Iterate()) if (pe->page == page) delete pe;`,
/// of `CmdRemoveStoryPage` and `StoryPage::~StoryPage`.
pub(crate) fn delete_elements(s: &Services, page: StoryPageID) {
    crate::company::pool_items(s.element_next, |pe| {
        let pe = pe.item.cast::<StoryPageElement>();
        if load((s.element_page)(pe)) == page {
            (s.element_destroy)(pe);
        }
    });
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
    let p = (s.page)(u32::from(page_id.base()));
    if p.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        delete_elements(s, page_id);

        (s.company.delete_story_page)(p);

        invalidate_window_classes_data(WindowClass::WC_STORY_BOOK, -1, false);
        if (s.page_count)() == 0 {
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
    let pe = (s.element)(page_element_id);
    if pe.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        let page_id = load((s.element_page)(pe));

        (s.element_destroy)(pe);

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
    let pe = (s.element)(page_element_id);
    if pe.is_null() {
        return false;
    }

    /* Check the player belongs to the company that owns the page. */
    let sp = (s.page_get)(load((s.element_page)(pe)));
    let sp_company = load((s.page_company)(sp));
    if sp_company != CompanyID::Invalid && sp_company != current_company(s) {
        return false;
    }

    match load((s.element_type)(pe)) {
        StoryPageElementType::SPET_BUTTON_PUSH => {
            /* No validation required */
            if flags.test(DoCommandFlag::Execute) {
                crate::game::new_event(&ScriptEvent::story_page_button_click(
                    current_company(s),
                    load((s.element_page)(pe)),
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
                    load((s.element_page)(pe)),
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
                    load((s.element_page)(pe)),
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
        LinkType::LT_STORY_PAGE => !(s.page)(link.target).is_null(),
        _ => false,
    }
}

/// Arguments of `CmdCreateLeagueTable`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateLeagueTable<T = *const EncodedString> {
    /// Title of the league table
    pub title: T,
    /// Text to show above the table
    pub header: T,
    /// Text to show below the table
    pub footer: T,
}

/// `CmdCreateLeagueTable`: create a new league table.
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
    if !(s.table_can_allocate)() {
        return (false, LeagueTableID::Invalid);
    }
    if (s.text_empty)(title) {
        return (false, LeagueTableID::Invalid);
    }

    if flags.test(DoCommandFlag::Execute) {
        let index = (s.table_allocate)(title, header, footer);
        return (true, index);
    }

    (true, LeagueTableID::Invalid)
}

/// `CmdCreateLeagueTableElement`: create a new element in a league table.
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
    if !(s.entry_can_allocate)() {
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
        let index = (s.entry_allocate)(table, rating, company, text, score, link);
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(table),
            0,
            false,
        );
        return (true, index);
    }
    (true, LeagueTableElementID::Invalid)
}

/// Arguments of `CmdUpdateLeagueTableElementData`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateLeagueTableElementData<T = *const EncodedString> {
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
    let lte = (s.entry)(element);
    if lte.is_null() {
        return false;
    }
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
        store((s.entry_company)(lte), company);
        (s.text_assign)((s.entry_text)(lte), text);
        store((s.entry_link)(lte), link);
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(load((s.entry_table)(lte))),
            0,
            false,
        );
    }
    true
}

/// Arguments of `CmdUpdateLeagueTableElementScore`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdUpdateLeagueTableElementScore<T = *const EncodedString> {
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
    let lte = (s.entry)(element);
    if lte.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        store((s.entry_rating)(lte), rating);
        (s.text_assign)((s.entry_score)(lte), score);
        invalidate_window_data(
            WindowClass::WC_COMPANY_LEAGUE,
            WindowNumber::from(load((s.entry_table)(lte))),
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
    let lte = (s.entry)(element);
    if lte.is_null() {
        return false;
    }

    if flags.test(DoCommandFlag::Execute) {
        let table = load((s.entry_table)(lte));
        (s.entry_destroy)(lte);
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
    text: *const EncodedString,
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
    text: *const EncodedString,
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
    text: *const EncodedString,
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
    text: *const EncodedString,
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
    text: *const EncodedString,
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
    text: *const EncodedString,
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

/// `IsValidLink(Link{type, target})`, for the native callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_valid_link_abi(s: &Services, r#type: LinkType, target: u32) -> u8 {
    u8::from(is_valid_link(s, Link { r#type, target }))
}

/// `CmdCreateLeagueTable`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the exported symbol and its result slot")]
pub extern "C" fn openttd_rust_create_league_table_abi(
    s: &Services,
    flags: u16,
    title: *const EncodedString,
    header: *const EncodedString,
    footer: *const EncodedString,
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
    text: *const EncodedString,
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
    score: *const EncodedString,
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

#[cfg(test)]
mod evidence_tests;

#[cfg(test)]
mod tests {
    use super::openttd_rust_story_storage;

    #[test]
    #[allow(
        unsafe_code,
        reason = "the test reads and writes the process-wide counters in place"
    )]
    fn story_storage_is_shared_between_serialized_threads() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        // SAFETY: The game-state test lock excludes other owners; spawn/join serializes each access.
        unsafe {
            let state = openttd_rust_story_storage();
            let page = std::ptr::addr_of_mut!((*state).page_next_sort);
            let element = std::ptr::addr_of_mut!((*state).element_next_sort);
            let old_page = page.read();
            let old_element = element.read();
            page.write(123);
            element.write(456);
            let address = std::thread::spawn(|| {
                let worker = openttd_rust_story_storage();
                assert_eq!(std::ptr::addr_of!((*worker).page_next_sort).read(), 123);
                assert_eq!(std::ptr::addr_of!((*worker).element_next_sort).read(), 456);
                std::ptr::addr_of_mut!((*worker).element_next_sort).write(789);
                worker as usize
            })
            .join()
            .unwrap();
            assert_eq!(address, state as usize);
            assert_eq!(element.read(), 789);
            page.write(old_page);
            element.write(old_element);
        }
    }
}
