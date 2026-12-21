/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all story pages (`script/api/script_storypagelist.cpp`): the `ScriptStoryPageList`
//! constructor. Story pages stay in their native pool, read under the objectives table's
//! contract; the native constructor passes the list it is building, which no other reference
//! reaches during the call.

use crate::company::pool_items;
use crate::objectives::load;
use crate::script_company::{self, CompanyID};
use crate::script_host::{self, Services};
use crate::script_list::List;

/// `ScriptStoryPageList::ScriptStoryPageList`: the global story pages and those of `company`.
pub(crate) fn script_story_page_list(s: &Services, list: &mut List, company: CompanyID) {
    let c = script_company::from_script_company_id(company);

    let companies = script_host::company_services(s);
    let o = (companies.objectives)();
    pool_items(companies.next_story_page, |p| {
        let page_company = load((o.page_company)(p.item.cast()));
        if page_company == c || page_company == crate::company_type::CompanyID::Invalid {
            list.add_item(i64::from(p.index), 0);
        }
    });
}

/// `ScriptStoryPageList::ScriptStoryPageList`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_story_page_list(
    s: &Services,
    owner: *mut List,
    company: CompanyID,
) {
    // SAFETY: This function's contract.
    script_story_page_list(s, unsafe { &mut *owner }, company);
}
