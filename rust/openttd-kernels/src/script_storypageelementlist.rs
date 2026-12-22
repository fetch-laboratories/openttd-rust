/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all story page elements (`script/api/script_storypageelementlist.cpp`): the
//! `ScriptStoryPageElementList` constructor. Story page elements are read in place in
//! their pool (`story_base.rs`); the native constructor passes the list it is
//! building, which no other reference reaches during the call.

use crate::script_list::List;
use crate::script_story_page::is_valid_story_page;
use crate::story_base::iterate_story_page_elements;
use crate::story_type::StoryPageID;

/// `ScriptStoryPageElementList::ScriptStoryPageElementList`: the elements of
/// `story_page_id`.
pub(crate) fn script_story_page_element_list(list: &mut List, story_page_id: StoryPageID) {
    if !is_valid_story_page(story_page_id) {
        return;
    }

    for pe in iterate_story_page_elements() {
        if pe.page() == story_page_id {
            list.add_item(i64::from(pe.index().base()), 0);
        }
    }
}

/// `ScriptStoryPageElementList::ScriptStoryPageElementList`'s shim for the native
/// constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_element_list(
    owner: *mut List,
    story_page_id: StoryPageID,
) {
    // SAFETY: This function's contract.
    script_story_page_element_list(unsafe { &mut *owner }, story_page_id);
}
