/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Component-local replacements for the selected objectives fixture observations.
//! Expectations below come from the unchanged original, never from candidate output.

use super::fixture::TestObjectives;
use super::is_valid_goal_destination;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::goal_type::{GoalQuestionType, GoalType};
use crate::industrytype::NativeVec;
use crate::league_type::LeagueTableID;
use crate::story_base::{
    STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL, StoryPage, StoryPageElement, StoryPageRef,
    iterate_story_page_elements, set_story_page_element_next_sort_value,
    set_story_page_next_sort_value, story_page_element_next_sort_value, story_page_next_sort_value,
};
use crate::story_type::StoryPageID;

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
    extern "C" fn deity() -> u8 {
        CompanyID::OWNER_DEITY.base()
    }
    const SHARED: crate::services::Services = crate::services::Services {
        current_company: deity,
        ..crate::test_tables::SHARED
    };
    let services = super::Services {
        shared: &SHARED,
        ..crate::test_tables::OBJECTIVES
    };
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
            // The facade's route: the record by address through the export shim.
            let result = super::openttd_rust_goal_question_abi(&services, 0, &raw const cmd);
            actual.push((format!("kind={kind},buttons={buttons}"), result.to_string()));
        }
    }
    assert_eq!(crate::oracle::check(&oracle, "question", actual), 25);
}

/// A page of `company` with a one-byte title, in the lowest free slot.
fn new_page(company: CompanyID) -> StoryPageRef {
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
fn new_element(page: StoryPageID) {
    assert!(STORY_PAGE_ELEMENT_POOL.can_allocate(1));
    STORY_PAGE_ELEMENT_POOL.allocate(&crate::test_tables::SHARED, |index| StoryPageElement {
        page,
        ..StoryPageElement::new(index)
    });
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
    let kept = new_page(CompanyID::Invalid);
    let deleted = new_page(CompanyID::from_base(1));
    for page in [deleted, kept, deleted, kept] {
        new_element(page.index());
    }
    deleted.delete();
    assert_eq!(elements(), [(1, 0), (3, 0)]);
    assert_eq!(STORY_PAGE_POOL.num_items(), 1);

    STORY_PAGE_POOL.clean();
    assert_eq!(STORY_PAGE_POOL.num_items(), 0);
    assert_eq!(elements(), [(1, 0), (3, 0)]);

    new_page(CompanyID::Invalid);
    crate::afterload::openttd_rust_afterload_trash_story_book();
    assert_eq!(STORY_PAGE_POOL.num_items(), 0);
    assert_eq!(elements(), []);
    assert_eq!(story_page_next_sort_value(), 50);
    assert_eq!(story_page_element_next_sort_value(), 60);
}

/// `LeagueTableID::End()` is 255, so 255 tables are created and the next is refused.
#[test]
fn league_tables_fill_their_pool() {
    extern "C" fn deity() -> u8 {
        CompanyID::OWNER_DEITY.base()
    }
    const SHARED: crate::services::Services = crate::services::Services {
        current_company: deity,
        ..crate::test_tables::SHARED
    };
    let services = super::Services {
        shared: &SHARED,
        ..crate::test_tables::OBJECTIVES
    };
    let _pools = TestObjectives::new();
    let text = crate::services::ByteSpan::of(b"table");
    let create = || {
        super::cmd_create_league_table(
            &services,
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
