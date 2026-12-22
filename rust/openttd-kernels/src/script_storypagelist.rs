/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all story pages (`script/api/script_storypagelist.cpp`): the `ScriptStoryPageList`
//! constructor. Story pages are read in place in their pool
//! (`story_base.rs`); the native constructor passes the list it is building, which no other reference
//! reaches during the call.

use crate::script_company::{self, CompanyID};
use crate::script_list::List;
use crate::story_base::iterate_story_pages;

/// `ScriptStoryPageList::ScriptStoryPageList`: the global story pages and those of `company`.
pub(crate) fn script_story_page_list(list: &mut List, company: CompanyID) {
    let c = script_company::from_script_company_id(company);

    for p in iterate_story_pages() {
        let page_company = p.company();
        if page_company == c || page_company == crate::company_type::CompanyID::Invalid {
            list.add_item(i64::from(p.index().base()), 0);
        }
    }
}

/// `ScriptStoryPageList::ScriptStoryPageList`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_list(owner: *mut List, company: CompanyID) {
    // SAFETY: This function's contract.
    script_story_page_list(unsafe { &mut *owner }, company);
}
