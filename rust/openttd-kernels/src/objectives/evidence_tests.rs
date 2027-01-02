/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Component-local replacements for the selected objectives fixture observations.
//! Expectations below come from the unchanged original, never from candidate output.

use super::fixture::TestObjectives;
use super::is_valid_goal_destination;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::goal_type::{GoalQuestionType, GoalType};
use crate::league_type::LeagueTableID;
use crate::saveload::SaveLoadVersion;
use crate::saveload::test_codec::TestCodec;
use crate::story_base::{
    STORY_PAGE_POOL, iterate_story_page_elements, set_story_page_element_next_sort_value,
    set_story_page_next_sort_value, story_page_element_next_sort_value, story_page_next_sort_value,
};

#[test]
fn goal_none_destination_matches_original_matrix_without_callbacks() {
    // Original 14ec60f248547d4d062a1160f0fc26d742319888, src/goal.cpp,
    // Goal::IsValidGoalDestination's GT_NONE branch accepts exactly dest == 0.
    // These are the existing objectives-console.cpp kind-0 destination inputs:
    // valid (0), UINT32_MAX and valid + 0x10000, in their original order.
    // The complete destination command matrix remains on its native dispatch route.
    let services = crate::test_tables::OBJECTIVES;
    for (destination, expected) in [(0, true), (u32::MAX, false), (0x1_0000, false)] {
        // This source branch inspects no native record or service. Every callback is an
        // aborting default, so any unexpected observation fails.
        let actual = is_valid_goal_destination(
            &services,
            CompanyID::Invalid,
            GoalType::GT_NONE,
            destination,
        );
        assert_eq!(actual, expected, "destination {destination}");
    }
}

#[test]
fn goal_question_matrix_matches_original_without_side_effects() {
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    let services = crate::test_tables::OBJECTIVES;
    let oracle = crate::oracle::parse(include_str!("question-oracle.txt"));
    let mut actual = Vec::new();
    // Keep the original fixture's kind/button order, global company and test flags.
    // CommandCost encoding and the real client/window/event routes remain in the scenario.
    for kind in 0..=4 {
        for buttons in [0, 1, 7, 15, u32::MAX] {
            // Every other callback aborts, so test mode must not publish a question or an
            // event.
            let cmd = super::CmdGoalQuestion {
                uniqueid: 42,
                target: u32::from(CompanyID::Invalid.base()),
                is_client: false,
                button_mask: buttons,
                r#type: GoalQuestionType::from_underlying(kind),
                text: crate::services::ByteSpan::of(b"question"),
            };
            let result = u8::from(super::cmd_goal_question(
                &services,
                crate::command_type::DoCommandFlags::EMPTY,
                cmd,
            ));
            actual.push((format!("kind={kind},buttons={buttons}"), result.to_string()));
        }
    }
    assert_eq!(crate::oracle::check(&oracle, "question", actual), 25);
}

/// The slot and page of each element.
fn elements() -> Vec<(u16, u16)> {
    iterate_story_page_elements()
        .map(|pe| (pe.index().base(), pe.page().base()))
        .collect()
}

/// `delete sp`, as `ChangeOwnershipOfCompanyItems` deletes a page, takes the page's elements and
/// no others; cleaning the page pool alone takes no element; `AfterLoadStoryBook` empties both
/// pools. None touches the counters.
#[test]
fn story_page_deletion_cascades_except_while_cleaning() {
    let _pools = TestObjectives::new();
    set_story_page_next_sort_value(50);
    set_story_page_element_next_sort_value(60);
    let kept = TestObjectives::add_page(CompanyID::Invalid);
    let deleted = TestObjectives::add_page(CompanyID::from_base(1));
    for page in [deleted, kept, deleted, kept] {
        TestObjectives::add_element(page);
    }
    deleted.delete();
    assert_eq!(elements(), [(1, 0), (3, 0)]);
    assert_eq!(STORY_PAGE_POOL.num_items(), 1);

    STORY_PAGE_POOL.clean();
    assert_eq!(STORY_PAGE_POOL.num_items(), 0);
    assert_eq!(elements(), [(1, 0), (3, 0)]);

    TestObjectives::add_page(CompanyID::Invalid);
    let codec = TestCodec::new(SaveLoadVersion::SLV_184);
    crate::afterload::after_load_story_book();
    drop(codec);
    assert_eq!(STORY_PAGE_POOL.num_items(), 0);
    assert_eq!(elements(), []);
    assert_eq!(story_page_next_sort_value(), 50);
    assert_eq!(story_page_element_next_sort_value(), 60);
}

/// `LeagueTableID::End()` is 255, so 255 tables are created and the next is refused.
#[test]
fn league_tables_fill_their_pool() {
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    let _pools = TestObjectives::new();
    let text = crate::services::ByteSpan::of(b"table");
    let create = || {
        super::cmd_create_league_table(
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            super::CmdCreateLeagueTable {
                title: text,
                header: text,
                footer: crate::services::ByteSpan::EMPTY,
            },
        )
    };
    for index in 0..255 {
        assert_eq!(create(), (true, LeagueTableID::from_base(index)));
    }
    assert_eq!(create(), (false, LeagueTableID::Invalid));
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static RECORDED_EVENTS: std::cell::RefCell<Vec<crate::script_event_types::ScriptEvent>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static LOCAL_COMPANY: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static GOAL_QUESTIONS_SHOWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COMPANY_IDENTITY: std::cell::Cell<*const crate::company_identity::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
}

extern "C" fn test_company_identity() -> *const crate::company_identity::Services {
    COMPANY_IDENTITY.get()
}

extern "C" fn event_noop(_: *mut crate::script_host::ScriptEvent) {}
#[expect(
    unsafe_code,
    reason = "reads the event record passed by script_event::create"
)]
extern "C" fn event_record(
    event: *const crate::script_event_types::ScriptEvent,
) -> *mut crate::script_host::ScriptEvent {
    // SAFETY: `script_event::create` passes a live stack record for this call.
    RECORDED_EVENTS.with_borrow_mut(|events| events.push(unsafe { *event }));
    std::ptr::dangling_mut()
}
static EVENT_SERVICES: crate::script_event::Services =
    crate::script_event::Services::new(event_noop, event_record, event_noop);

extern "C" fn test_local_company() -> u8 {
    LOCAL_COMPANY.get()
}
fn record_goal_question(
    _: u16,
    _: GoalQuestionType,
    _: u32,
    _: crate::strings_type::EncodedString,
) {
    GOAL_QUESTIONS_SHOWN.set(GOAL_QUESTIONS_SHOWN.get() + 1);
}
static OBJ_WINDOWS: crate::window::installed::RustWindows = crate::window::installed::RustWindows {
    show_goal_question: record_goal_question,
    ..crate::window::installed::NO_WINDOWS
};

/// Story sort counters wrap cleanly across `u32::MAX -> 0` while the pools are non-empty,
/// reset to `0 -> 1` when creating into an empty pool, and `CmdCreateStoryPageElement` caps
/// each page independently at 128 elements.
#[test]
fn story_sort_counters_wrap_reset_on_empty_pool_and_cap_elements_at_128() {
    use crate::services::ByteSpan;
    use crate::story_base::{StoryPageElementRef, StoryPageElementType, StoryPageRef};
    use crate::story_type::StoryPageElementID;
    use crate::tile_type::TileIndex;

    let _pools = TestObjectives::new();
    let s = crate::test_tables::OBJECTIVES;
    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let text = ByteSpan::of(b"story");
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    let make_page = || {
        let cmd = super::CmdCreateStoryPage {
            company: CompanyID::Invalid,
            text,
        };
        let (ok, id) = super::cmd_create_story_page(&s, exec, cmd);
        assert!(ok);
        id
    };
    let make_elem = |page_id, flags| {
        let cmd = super::CmdCreateStoryPageElement {
            tile: TileIndex::from_base(0),
            page_id,
            r#type: StoryPageElementType::SPET_TEXT,
            reference: 0,
            text,
        };
        super::cmd_create_story_page_element(&s, flags, cmd)
    };

    let first_page = TestObjectives::add_page(CompanyID::Invalid);
    TestObjectives::add_element(first_page);
    set_story_page_next_sort_value(u32::MAX);
    set_story_page_element_next_sort_value(u32::MAX);

    let (p1, p2) = (make_page(), make_page());
    assert_eq!(
        (
            StoryPageRef::get(p1).sort_value(),
            StoryPageRef::get(p2).sort_value()
        ),
        (u32::MAX, 0)
    );
    assert_eq!(story_page_next_sort_value(), 1);
    let ((ok1, e1), (ok2, e2)) = (make_elem(p1, exec), make_elem(p1, exec));
    assert!(ok1 && ok2);
    assert_eq!(
        (
            StoryPageElementRef::get_if_valid(e1).unwrap().sort_value(),
            StoryPageElementRef::get_if_valid(e2).unwrap().sort_value(),
            story_page_element_next_sort_value(),
        ),
        (u32::MAX, 0, 1)
    );

    // Emptying both pools resets both sort counters to 0 -> 1 on next creation.
    for page_id in [first_page.index(), p1, p2] {
        assert!(super::cmd_remove_story_page(
            exec,
            super::CmdRemoveStoryPage { page_id }
        ));
    }
    set_story_page_next_sort_value(77);
    set_story_page_element_next_sort_value(88);
    let (pa, pb) = (make_page(), make_page());
    assert_eq!(
        (
            StoryPageRef::get(pa).sort_value(),
            story_page_next_sort_value()
        ),
        (0, 2)
    );
    for i in 0..128 {
        let (created, eid) = make_elem(pa, exec);
        assert!(created, "element {i}");
        if i == 0 {
            assert_eq!(
                StoryPageElementRef::get_if_valid(eid).unwrap().sort_value(),
                0
            );
        }
    }
    assert_eq!(
        make_elem(pa, DoCommandFlags::EMPTY),
        (false, StoryPageElementID::Invalid)
    );
    assert_eq!(make_elem(pa, exec), (false, StoryPageElementID::Invalid));
    // A second page is unaffected by page A reaching 128 elements.
    assert!(make_elem(pb, exec).0);
}

/// Goal destination matrix (including high-word truncation guards and global-vs-private story
/// pages), `CmdGoalQuestion` missing-client test-vs-execute rules, `CmdGoalQuestionAnswer`
/// button cap and network-role event gating, and `CmdStoryPageButton` validation/events.
#[test]
#[expect(
    unsafe_code,
    reason = "initializes the test vehicle record's pool index"
)]
fn goal_destinations_questions_answers_and_story_buttons_enforce_boundaries() {
    use crate::industry::record::fixture::TestIndustries;
    use crate::map_func::fixture::TestMap;
    use crate::network::{network_server, networking, set_network_server, set_networking};
    use crate::services::ByteSpan;
    use crate::test_kit::{TestCompanies, TestVehicles, leak};
    use crate::town::record::fixture::TestTowns;

    let saved_net = (networking(), network_server());
    let _pools = TestObjectives::new();
    let mut companies = TestCompanies::new();
    companies.add(CompanyID::from_base(0), |_| {});
    companies.add(CompanyID::from_base(1), |_| {});
    let towns = TestTowns::new();
    towns.add_at(2, |_| {});
    let industries = TestIndustries::new();
    industries.add_at(3, |_| {});
    COMPANY_IDENTITY.set(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
    let map = TestMap::new(6, 6).with_shared(|sh| {
        sh.local_company = test_local_company;
        sh.company_identity = test_company_identity;
    });
    let mut vehicles = TestVehicles::new();
    let v_rec = crate::vehicle_base::VehicleRecord::new(
        std::ptr::without_provenance_mut(6),
        crate::vehicle_type::VehicleType::VEH_ROAD,
    );
    let veh = crate::vehicle::VehicleRef::of(v_rec.cast());
    veh.set_owner(CompanyID::from_base(0));
    crate::raw_field::write_field!(v_rec, index, crate::vehicle_base::pool_id(5));
    vehicles.put(veh);
    let scheduler = leak(crate::vehicle::scheduler::SchedulerServices {
        pool: vehicles.slot(),
        ..*crate::test_tables::OBJECTIVES.scheduler
    });
    let s = super::Services {
        shared: leak(*map.shared()),
        scheduler,
        ..crate::test_tables::OBJECTIVES
    };
    crate::script_event::bind(&EVENT_SERVICES);
    crate::window::installed::install(&OBJ_WINDOWS);
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    let text = ByteSpan::of(b"g");

    let global_page = TestObjectives::add_page(CompanyID::Invalid);
    let c0_page = TestObjectives::add_page(CompanyID::from_base(0));
    let c1_page = TestObjectives::add_page(CompanyID::from_base(1));
    assert_goal_destinations(&s, global_page, c0_page, c1_page, text);
    assert_goal_questions(&s, text);
    assert_story_page_buttons(&s, c0_page, text);

    set_networking(saved_net.0);
    set_network_server(saved_net.1);
}

/// Helper: check the goal destination matrix including high-word truncation guards and story page
/// visibility.
fn assert_goal_destinations(
    s: &super::Services,
    global_page: crate::story_base::StoryPageRef,
    c0_page: crate::story_base::StoryPageRef,
    c1_page: crate::story_base::StoryPageRef,
    text: crate::services::ByteSpan,
) {
    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let cmd = super::CmdCreateGoal {
        company: CompanyID::Invalid,
        r#type: GoalType::GT_NONE,
        dest: 0,
        text,
    };
    let (ok, goal) = super::cmd_create_goal(s, exec, cmd);
    assert!(ok);
    let global_id = u32::from(global_page.index().base());
    for (r#type, valid) in [
        (GoalType::GT_NONE, 0_u32),
        (GoalType::GT_TILE, 7),
        (GoalType::GT_INDUSTRY, 3),
        (GoalType::GT_TOWN, 2),
        (GoalType::GT_COMPANY, 0),
        (GoalType::GT_STORY_PAGE, global_id),
        (GoalType::from_underlying(6), 0),
    ] {
        let ok_valid = r#type != GoalType::from_underlying(6);
        for (dest, expected) in [
            (valid, ok_valid),
            (u32::MAX, false),
            (valid + 0x1_0000, false),
        ] {
            for flags in [DoCommandFlags::EMPTY, exec] {
                let set = super::CmdSetGoalDestination { goal, r#type, dest };
                assert_eq!(super::cmd_set_goal_destination(s, flags, set), expected);
            }
        }
    }
    let (c0_id, c1_id) = (
        u32::from(c0_page.index().base()),
        u32::from(c1_page.index().base()),
    );
    assert!(!super::is_valid_goal_destination(
        s,
        CompanyID::Invalid,
        GoalType::GT_STORY_PAGE,
        c0_id
    ));
    assert!(super::is_valid_goal_destination(
        s,
        CompanyID::from_base(0),
        GoalType::GT_STORY_PAGE,
        global_id
    ));
    assert!(super::is_valid_goal_destination(
        s,
        CompanyID::from_base(0),
        GoalType::GT_STORY_PAGE,
        c0_id
    ));
    assert!(!super::is_valid_goal_destination(
        s,
        CompanyID::from_base(0),
        GoalType::GT_STORY_PAGE,
        c1_id
    ));
}

/// Helper: check `CmdGoalQuestion` missing-client rules and `CmdGoalQuestionAnswer` boundary/gating.
fn assert_goal_questions(s: &super::Services, text: crate::services::ByteSpan) {
    use crate::network::{set_network_server, set_networking};
    use crate::script_event::ScriptEventType;

    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    set_networking(true);
    set_network_server(true);
    GOAL_QUESTIONS_SHOWN.set(0);
    let q_cmd = super::CmdGoalQuestion {
        uniqueid: 9,
        target: 99,
        is_client: true,
        button_mask: 1,
        r#type: GoalQuestionType::GQT_QUESTION,
        text,
    };
    assert!(!super::cmd_goal_question(s, DoCommandFlags::EMPTY, q_cmd));
    assert!(super::cmd_goal_question(s, exec, q_cmd));
    assert_eq!(GOAL_QUESTIONS_SHOWN.get(), 0);

    crate::company_func::set_current_company(CompanyID::from_base(0));
    LOCAL_COMPANY.set(0);
    let ans = |button| super::CmdGoalQuestionAnswer {
        uniqueid: 9,
        button,
    };
    assert!(!super::cmd_goal_question_answer(s, exec, ans(18)));
    for (net, srv, expect_event) in [
        (false, false, true),
        (true, false, false),
        (true, true, true),
    ] {
        set_networking(net);
        set_network_server(srv);
        RECORDED_EVENTS.with_borrow_mut(Vec::clear);
        assert!(super::cmd_goal_question_answer(s, exec, ans(17)));
        let events = RECORDED_EVENTS.with_borrow_mut(std::mem::take);
        assert_eq!(
            events.len(),
            usize::from(expect_event),
            "net={net} srv={srv}"
        );
        if expect_event {
            assert_eq!(events[0].r#type, ScriptEventType::ET_GOAL_QUESTION_ANSWER);
            assert_eq!((events[0].unique_id, events[0].button), (9, 1 << 17));
        }
    }
}

/// Helper: verify `CmdStoryPageButton` validation and script-event payloads across push, tile,
/// vehicle, wrong company, and non-button elements.
fn assert_story_page_buttons(
    s: &super::Services,
    c0_page: crate::story_base::StoryPageRef,
    text: crate::services::ByteSpan,
) {
    use crate::script_event::ScriptEventType;
    use crate::story_base::StoryPageElementType;
    use crate::tile_type::TileIndex;
    use crate::vehicle_type::VehicleID;

    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);
    let mk = |r#type| {
        let cmd = super::CmdCreateStoryPageElement {
            tile: TileIndex::from_base(0),
            page_id: c0_page.index(),
            r#type,
            reference: 0,
            text,
        };
        let (ok, id) = super::cmd_create_story_page_element(s, exec, cmd);
        assert!(ok);
        id
    };
    let click = |tile, page_element_id, reference| {
        let cmd = super::CmdStoryPageButton {
            tile,
            page_element_id,
            reference,
        };
        super::cmd_story_page_button(s, exec, cmd)
    };
    let push_id = mk(StoryPageElementType::SPET_BUTTON_PUSH);
    let tile_id = mk(StoryPageElementType::SPET_BUTTON_TILE);
    let veh_id = mk(StoryPageElementType::SPET_BUTTON_VEHICLE);
    let text_id = mk(StoryPageElementType::SPET_TEXT);
    let zero = TileIndex::from_base(0);

    crate::company_func::set_current_company(CompanyID::from_base(1));
    assert!(!click(zero, push_id, VehicleID::Invalid));

    crate::company_func::set_current_company(CompanyID::from_base(0));
    assert!(!click(zero, text_id, VehicleID::Invalid));
    assert!(!click(TileIndex::INVALID_TILE, tile_id, VehicleID::Invalid));
    assert!(!click(zero, veh_id, VehicleID::from_base(999)));

    RECORDED_EVENTS.with_borrow_mut(Vec::clear);
    assert!(click(zero, push_id, VehicleID::Invalid));
    assert!(click(TileIndex::from_base(11), tile_id, VehicleID::Invalid));
    assert!(click(zero, veh_id, VehicleID::from_base(5)));
    let events = RECORDED_EVENTS.with_borrow_mut(std::mem::take);
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].r#type, ScriptEventType::ET_STORYPAGE_BUTTON_CLICK);
    assert_eq!(
        (events[1].r#type, events[1].tile),
        (ScriptEventType::ET_STORYPAGE_TILE_SELECT, 11)
    );
    assert_eq!(
        (events[2].r#type, events[2].vehicle),
        (ScriptEventType::ET_STORYPAGE_VEHICLE_SELECT, 5)
    );
}

/// League table elements preserve `i64::MIN`/`i64::MAX`/duplicate ratings and validate every
/// `LinkType` target including high-word truncation guards on create and update.
#[test]
fn league_table_elements_handle_extreme_scores_duplicates_and_link_validation() {
    use crate::industry::record::fixture::TestIndustries;
    use crate::league_base::LeagueTableElementRef;
    use crate::league_type::{LeagueTableElementID, LinkType};
    use crate::map_func::fixture::TestMap;
    use crate::services::ByteSpan;
    use crate::test_kit::{TestCompanies, leak};
    use crate::town::record::fixture::TestTowns;

    let _pools = TestObjectives::new();
    let mut companies = TestCompanies::new();
    companies.add(CompanyID::from_base(0), |_| {});
    let towns = TestTowns::new();
    towns.add_at(4, |_| {});
    let industries = TestIndustries::new();
    industries.add_at(6, |_| {});
    let page = TestObjectives::add_page(CompanyID::Invalid);
    COMPANY_IDENTITY.set(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
    let map = TestMap::new(6, 6).with_shared(|sh| {
        sh.company_identity = test_company_identity;
    });
    let s = super::Services {
        shared: leak(*map.shared()),
        ..crate::test_tables::OBJECTIVES
    };
    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let text = ByteSpan::of(b"row");
    crate::company_func::set_current_company(CompanyID::OWNER_DEITY);

    let (ok, table) = super::cmd_create_league_table(
        exec,
        super::CmdCreateLeagueTable {
            title: text,
            header: ByteSpan::EMPTY,
            footer: ByteSpan::EMPTY,
        },
    );
    assert!(ok);
    let mut ids = Vec::new();
    for rating in [i64::MIN, i64::MAX, i64::MAX] {
        let cmd = super::CmdCreateLeagueTableElement {
            table,
            rating,
            company: CompanyID::from_base(0),
            text,
            score: text,
            link_type: LinkType::LT_NONE,
            link_target: 0,
        };
        let (created, id) = super::cmd_create_league_table_element(&s, exec, cmd);
        assert!(created);
        assert_eq!(
            LeagueTableElementRef::get_if_valid(id).unwrap().rating(),
            rating
        );
        ids.push(id);
    }

    assert_league_link_matrix(&s, ids[0], u32::from(page.index().base()), text);
    let bad_company = super::CmdCreateLeagueTableElement {
        table,
        rating: 0,
        company: CompanyID::from_base(9),
        text,
        score: text,
        link_type: LinkType::LT_NONE,
        link_target: 0,
    };
    assert_eq!(
        super::cmd_create_league_table_element(&s, exec, bad_company),
        (false, LeagueTableElementID::Invalid)
    );
    let score_cmd = super::CmdUpdateLeagueTableElementScore {
        element: ids[0],
        rating: -1,
        score: text,
    };
    assert!(super::cmd_update_league_table_element_score(
        exec, score_cmd
    ));
    assert_eq!(
        LeagueTableElementRef::get_if_valid(ids[0])
            .unwrap()
            .rating(),
        -1
    );
    let rm = super::CmdRemoveLeagueTableElement { element: ids[0] };
    assert!(super::cmd_remove_league_table_element(exec, rm));
    assert!(LeagueTableElementRef::get_if_valid(ids[0]).is_none());
}

/// Helper: check every `LinkType` target including high-word truncation guards on update.
fn assert_league_link_matrix(
    s: &super::Services,
    element: crate::league_type::LeagueTableElementID,
    page_id: u32,
    text: crate::services::ByteSpan,
) {
    use crate::league_type::LinkType;

    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    for (link_type, valid) in [
        (LinkType::LT_NONE, 0_u32),
        (LinkType::LT_TILE, 5),
        (LinkType::LT_INDUSTRY, 6),
        (LinkType::LT_TOWN, 4),
        (LinkType::LT_COMPANY, 0),
        (LinkType::LT_STORY_PAGE, page_id),
        (LinkType::from_underlying(6), 0),
    ] {
        let ok_valid = link_type != LinkType::from_underlying(6);
        for (link_target, expected) in [
            (valid, ok_valid),
            (u32::MAX, false),
            (valid + 0x1_0000, false),
        ] {
            let upd = super::CmdUpdateLeagueTableElementData {
                element,
                company: CompanyID::Invalid,
                text,
                link_type,
                link_target,
            };
            assert_eq!(
                super::cmd_update_league_table_element_data(s, exec, upd),
                expected
            );
        }
    }
}
