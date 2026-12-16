/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry metadata commands and native shell ownership changes.
//! Lookups resolve once; command checks and writes follow the native source order.
use super::{Industry, ShellHandle};
use super::{IndustryControlFlag, IndustryControlFlags, PRODLEVEL_MAXIMUM, PRODLEVEL_MINIMUM};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::industry_type::IndustryID;
use crate::news_func::add_industry_news_item;
use crate::services::ByteSpan;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData::Integer};
use crate::table::strings::{STR_LAST_STRINGID, STR_TOWN_NAME};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

#[repr(C)]
pub struct IndustryCommandServices {
    pub shared: *const crate::services::Services,
    pub get: unsafe extern "C" fn(u16) -> *mut ShellHandle,
    pub owner: unsafe extern "C" fn(*mut ShellHandle) -> *mut Industry,
    pub valid_company: unsafe extern "C" fn(u8) -> bool,
}
/// `_current_company == OWNER_DEITY`.
fn deity(s: &IndustryCommandServices) -> bool {
    // SAFETY: The shared table is immutable for the process lifetime.
    crate::company_type::CompanyID::from_base((unsafe { &*s.shared }.current_company)())
        == crate::company_type::Owner::OWNER_DEITY
}
/// `CmdIndustrySetFlags`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetFlags {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// `IndustryControlFlags`.
    pub(crate) ctlflags: IndustryControlFlags,
}
/// Original `CmdIndustrySetFlags`: set industry control flags. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_flags(
    flags: DoCommandFlags,
    args: CmdIndustrySetFlags,
    s: &IndustryCommandServices,
) -> bool {
    if !deity(s) {
        return false;
    }
    let ind = unsafe { (s.get)(args.ind_id.base()) };
    if ind.is_null() {
        return false;
    }
    if !args.ctlflags.is_valid() {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        let owner = unsafe { (s.owner)(ind) };
        unsafe {
            (*owner).fields.ctlflags = args.ctlflags.base();
        }
    }
    true
}
/// # Safety
/// Live synchronous pool services; the owner is resolved only for an executing
/// command and no reference to its fields survives a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_flags_command_abi(
    id: u16,
    flags: u16,
    value: u8,
    services: *const IndustryCommandServices,
) -> u8 {
    u8::from(cmd_industry_set_flags(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetFlags {
            ind_id: IndustryID::from_base(id),
            ctlflags: IndustryControlFlags::from_base(value),
        },
        unsafe { &*services },
    ))
}
/// `CmdIndustrySetProduction`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetProduction {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// Production level.
    pub(crate) prod_level: u8,
    /// Show a news message on production change.
    pub(crate) show_news: bool,
    /// Custom news message text, as its full encoded bytes.
    pub(crate) custom_news: ByteSpan,
}
/// Original `CmdIndustrySetProduction`: set industry production. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_production(
    flags: DoCommandFlags,
    args: CmdIndustrySetProduction,
    s: &IndustryCommandServices,
    production: &super::Services,
) -> bool {
    if !deity(s) {
        return false;
    }
    if args.prod_level < PRODLEVEL_MINIMUM || args.prod_level > PRODLEVEL_MAXIMUM {
        return false;
    }
    let ind = unsafe { (s.get)(args.ind_id.base()) };
    if ind.is_null() {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        let owner = unsafe { (s.owner)(ind) };
        unsafe {
            let ctlflags = IndustryControlFlags::from_base((*owner).fields.ctlflags);
            (*owner).fields.ctlflags = ctlflags
                .with(IndustryControlFlags::from_element(
                    IndustryControlFlag::ExternalProdLevel,
                ))
                .base();
            (*owner).fields.prod_level = args.prod_level;
        }
        super::recompute_production_multipliers(owner, production);

        /* Show news message if requested. */
        let current = unsafe { (*owner).fields.prod_level };
        if args.show_news && args.prod_level != current {
            let nt =
                super::servicing_news_type(super::policy::servicing(ind.cast(), owner, production));

            /* Set parameters of news string */
            // SAFETY: The command's text argument lives through the synchronous command.
            let custom_news = unsafe { args.custom_news.bytes() };
            let index = super::industry_index(ind.cast(), production);
            let headline = if custom_news.is_empty() {
                let spec = super::spec_of(owner);
                let str = StringID::from_base(if args.prod_level > current {
                    unsafe { (*spec).production_up_text }
                } else {
                    unsafe { (*spec).production_down_text }
                });
                if str > STR_LAST_STRINGID {
                    get_encoded_string(
                        str,
                        &[
                            Integer(u64::from(STR_TOWN_NAME.base())),
                            Integer(u64::from(super::town_index(ind.cast(), production).base())),
                            Integer(u64::from(unsafe { (*spec).name })),
                        ],
                    )
                } else {
                    get_encoded_string(str, &[Integer(u64::from(index.base()))])
                }
            } else {
                EncodedString::from_encoded(custom_news.to_vec())
            };

            add_industry_news_item(&headline, nt, index);
        }
    }
    true
}
/// # Safety
/// Live synchronous services and production tables. Production multiplier leaves
/// cannot mutate the requested level.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_production_command_abi(
    id: u16,
    flags: u16,
    level: u8,
    show_news: bool,
    custom_news: ByteSpan,
    services: *const IndustryCommandServices,
    production: *const super::Services,
) -> u8 {
    u8::from(cmd_industry_set_production(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetProduction {
            ind_id: IndustryID::from_base(id),
            prod_level: level,
            show_news,
            custom_news,
        },
        unsafe { &*services },
        unsafe { &*production },
    ))
}
/// `CmdIndustrySetExclusivity`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetExclusivity {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// `CompanyID` to set or `INVALID_OWNER` (available to everyone) or `OWNER_NONE`
    /// (neutral stations only) or `OWNER_DEITY` (no one).
    pub(crate) company_id: Owner,
    /// Set exclusive consumer if true, supplier if false.
    pub(crate) consumer: bool,
}
/// Original `CmdIndustrySetExclusivity`: change exclusive consumer or supplier for the
/// industry. Returns false for `CMD_ERROR`.
pub(crate) fn cmd_industry_set_exclusivity(
    flags: DoCommandFlags,
    args: CmdIndustrySetExclusivity,
    s: &IndustryCommandServices,
) -> bool {
    if !deity(s) {
        return false;
    }
    let ind = unsafe { (s.get)(args.ind_id.base()) };
    if ind.is_null() {
        return false;
    }
    let company_id = args.company_id;
    if company_id != Owner::OWNER_NONE
        && company_id != Owner::INVALID_OWNER
        && company_id != Owner::OWNER_DEITY
        && !unsafe { (s.valid_company)(company_id.base()) }
    {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        let owner = unsafe { (s.owner)(ind) };
        unsafe {
            if args.consumer {
                (*owner).metadata.exclusive_consumer = company_id.base();
            } else {
                (*owner).metadata.exclusive_supplier = company_id.base();
            }
        }
    }
    true
}
/// # Safety
/// Synchronous native pool and company lookup; owner mutation has no reentry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_exclusivity_command_abi(
    id: u16,
    flags: u16,
    company: u8,
    consumer: bool,
    services: *const IndustryCommandServices,
) -> u8 {
    u8::from(cmd_industry_set_exclusivity(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetExclusivity {
            ind_id: IndustryID::from_base(id),
            company_id: CompanyID::from_base(company),
            consumer,
        },
        unsafe { &*services },
    ))
}
/// `CmdIndustrySetText`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetText {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// Additional industry text, as its full encoded bytes.
    pub(crate) text: ByteSpan,
}
/// Original `CmdIndustrySetText`: change additional industry text. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_text(
    flags: DoCommandFlags,
    args: CmdIndustrySetText,
    s: &IndustryCommandServices,
) -> bool {
    if !deity(s) {
        return false;
    }
    let ind = unsafe { (s.get)(args.ind_id.base()) };
    if ind.is_null() {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        let owner = unsafe { (s.owner)(ind) };
        unsafe {
            super::set_text(owner, args.text);
            invalidate_window_data(
                WindowClass::WC_INDUSTRY_VIEW,
                WindowNumber::from(args.ind_id),
                0,
                false,
            );
        }
    }
    true
}
/// # Safety
/// Borrowed full encoded byte span remains live through this synchronous call.
/// Native UI invalidation runs only after the owner text mutation ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_text_command_abi(
    id: u16,
    flags: u16,
    text: ByteSpan,
    services: *const IndustryCommandServices,
) -> u8 {
    u8::from(cmd_industry_set_text(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetText {
            ind_id: IndustryID::from_base(id),
            text,
        },
        unsafe { &*services },
    ))
}
/// Original `ChangeTileOwner_Industry`, after its `Industry::GetByTile` lookup.
///
/// # Safety
/// Live owner, with no callbacks or surviving reference to metadata.
pub(crate) unsafe fn change_tile_owner_industry(
    owner: *mut Industry,
    old_owner: Owner,
    new_owner: Owner,
) {
    unsafe {
        // If the founder merges, the industry was created by the merged company
        if CompanyID::from_base((*owner).metadata.founder) == old_owner {
            (*owner).metadata.founder = if new_owner == Owner::INVALID_OWNER {
                Owner::OWNER_NONE
            } else {
                new_owner
            }
            .base();
        }
        if CompanyID::from_base((*owner).metadata.exclusive_supplier) == old_owner {
            (*owner).metadata.exclusive_supplier = new_owner.base();
        }
        if CompanyID::from_base((*owner).metadata.exclusive_consumer) == old_owner {
            (*owner).metadata.exclusive_consumer = new_owner.base();
        }
    }
}

/// Native-owned stack `CommandCost`.
#[repr(C)]
pub struct IndustryCost {
    _private: [u8; 0],
}
/// Native stack cost operations consumed by industry policy.
#[repr(C)]
pub struct IndustryCostServices {
    pub zero: unsafe extern "C" fn(*mut IndustryCost),
    pub error: unsafe extern "C" fn(*mut IndustryCost, u32),
    pub expense_money: unsafe extern "C" fn(*mut IndustryCost, u8, i64),
    pub success: unsafe extern "C" fn(*const IndustryCost) -> bool,
}
