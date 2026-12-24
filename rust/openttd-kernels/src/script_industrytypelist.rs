/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all available industry types (`script/api/script_industrytypelist.cpp`). The native
//! constructor passes the list it is building, which no other reference reaches during the call.

use crate::industry_type::IndustryType;
use crate::script_industrytype::is_valid_industry_type;
use crate::script_list::List;

/// `ScriptIndustryTypeList::ScriptIndustryTypeList`: every valid industry type.
pub(crate) fn script_industry_type_list(list: &mut List) {
    for i in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
        if is_valid_industry_type(IndustryType::from_base(i)) {
            list.add_item(i64::from(i), 0);
        }
    }
}

/// `ScriptIndustryTypeList::ScriptIndustryTypeList`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industry_type_list(owner: *mut List) {
    // SAFETY: This function's contract.
    script_industry_type_list(unsafe { &mut *owner });
}
