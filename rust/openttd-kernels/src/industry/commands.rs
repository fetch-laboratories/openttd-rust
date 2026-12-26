/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Industry metadata commands and tile ownership changes. Lookups resolve once; command checks
//! and writes follow the native source order.
use super::{INDUSTRY_POOL, Industry, IndustryControlFlag, IndustryControlFlags};
use super::{PRODLEVEL_MAXIMUM, PRODLEVEL_MINIMUM};
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::command_args;
use crate::industry_type::IndustryID;
use crate::news_func::add_industry_news_item;
use crate::services::ByteSpan;
use crate::services::Cost;
use crate::services::Services as Shared;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedStr, EncodedString, StringID, StringParameterData::Integer};
use crate::table::strings::{STR_LAST_STRINGID, STR_TOWN_NAME};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

/// `_current_company == OWNER_DEITY`.
fn deity() -> bool {
    current_company() == Owner::OWNER_DEITY
}
/// `CmdIndustrySetFlags`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetFlags {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// `IndustryControlFlags`.
    pub(crate) ctlflags: IndustryControlFlags,
}
command_args!(CMD_INDUSTRY_SET_FLAGS: CmdIndustrySetFlags { ind_id, ctlflags });

impl PostedCommand for CmdIndustrySetFlags {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_industry_set_flags(flags, *self));
    }
}

/// Original `CmdIndustrySetFlags`: set industry control flags. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_flags(flags: DoCommandFlags, args: CmdIndustrySetFlags) -> bool {
    if !deity() {
        return false;
    }
    let Some(i) = INDUSTRY_POOL.get_if_valid(args.ind_id) else {
        return false;
    };
    if !args.ctlflags.is_valid() {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            (*i).ctlflags = args.ctlflags;
        }
    }
    true
}
/// # Safety
/// Live shared table; the industry is resolved once per
/// command and no reference to its fields survives a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_flags_command_abi(
    id: u16,
    flags: u16,
    value: u8,
) -> u8 {
    u8::from(cmd_industry_set_flags(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetFlags {
            ind_id: IndustryID::from_base(id),
            ctlflags: IndustryControlFlags::from_base(value),
        },
    ))
}
/// `CmdIndustrySetProduction`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdIndustrySetProduction<T = ByteSpan> {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// Production level.
    pub(crate) prod_level: u8,
    /// Show a news message on production change.
    pub(crate) show_news: bool,
    /// Custom news message text, as its full encoded bytes.
    pub(crate) custom_news: T,
}
command_args!(CMD_INDUSTRY_SET_PRODUCTION: for<'a> CmdIndustrySetProduction<EncodedStr<'a>> {
    ind_id, prod_level, show_news, custom_news,
});

impl PostedCommand for CmdIndustrySetProduction<EncodedStr<'_>> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let args = CmdIndustrySetProduction {
            ind_id: self.ind_id,
            prod_level: self.prod_level,
            show_news: self.show_news,
            custom_news: ByteSpan::of(self.custom_news.0),
        };
        out.succeed_if(cmd_industry_set_production(
            flags,
            args,
            super::production(),
        ));
    }
}

/// Original `CmdIndustrySetProduction`: set industry production. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_production(
    flags: DoCommandFlags,
    args: CmdIndustrySetProduction,
    production: &super::Services,
) -> bool {
    if !deity() {
        return false;
    }
    if args.prod_level < PRODLEVEL_MINIMUM || args.prod_level > PRODLEVEL_MAXIMUM {
        return false;
    }
    let Some(i) = INDUSTRY_POOL.get_if_valid(args.ind_id) else {
        return false;
    };
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            let ctlflags = (*i).ctlflags;
            (*i).ctlflags = ctlflags.with(IndustryControlFlags::from_element(
                IndustryControlFlag::ExternalProdLevel,
            ));
            (*i).prod_level = args.prod_level;
        }
        super::recompute_production_multipliers(i, production);

        /* Show news message if requested. */
        // SAFETY: A live industry under the game-state mutex; one field-sized load.
        let current = unsafe { (*i).prod_level };
        if args.show_news && args.prod_level != current {
            let nt = super::servicing_news_type(super::policy::servicing(i, production));

            /* Set parameters of news string */
            // SAFETY: The command's text argument lives through the synchronous command.
            let custom_news = unsafe { args.custom_news.bytes() };
            let index = super::industry_index(i);
            let headline = if custom_news.is_empty() {
                let spec = super::spec_of(i);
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
                            Integer(u64::from(super::town_index(i).base())),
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
command_args!(CMD_INDUSTRY_SET_EXCLUSIVITY: CmdIndustrySetExclusivity {
    ind_id, company_id, consumer,
});

impl PostedCommand for CmdIndustrySetExclusivity {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_industry_set_exclusivity(
            flags,
            *self,
            crate::command_post::shared(),
        ));
    }
}

/// Original `CmdIndustrySetExclusivity`: change exclusive consumer or supplier for the
/// industry. Returns false for `CMD_ERROR`.
pub(crate) fn cmd_industry_set_exclusivity(
    flags: DoCommandFlags,
    args: CmdIndustrySetExclusivity,
    s: &Shared,
) -> bool {
    if !deity() {
        return false;
    }
    let Some(i) = INDUSTRY_POOL.get_if_valid(args.ind_id) else {
        return false;
    };
    let company_id = args.company_id;
    if company_id != Owner::OWNER_NONE
        && company_id != Owner::INVALID_OWNER
        && company_id != Owner::OWNER_DEITY
        && !crate::company_base::is_valid_id(s, company_id)
    {
        return false;
    }
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: A live industry under the game-state mutex; no reference spans a call.
        unsafe {
            if args.consumer {
                (*i).exclusive_consumer = company_id;
            } else {
                (*i).exclusive_supplier = company_id;
            }
        }
    }
    true
}
/// # Safety
/// Synchronous native company lookup; the mutation has no reentry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_exclusivity_command_abi(
    id: u16,
    flags: u16,
    company: u8,
    consumer: bool,
    services: *const Shared,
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
pub(crate) struct CmdIndustrySetText<T = ByteSpan> {
    /// `IndustryID`.
    pub(crate) ind_id: IndustryID,
    /// Additional industry text, as its full encoded bytes.
    pub(crate) text: T,
}
command_args!(CMD_INDUSTRY_SET_TEXT: for<'a> CmdIndustrySetText<EncodedStr<'a>> { ind_id, text });

impl PostedCommand for CmdIndustrySetText<EncodedStr<'_>> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        let args = CmdIndustrySetText {
            ind_id: self.ind_id,
            text: ByteSpan::of(self.text.0),
        };
        out.succeed_if(cmd_industry_set_text(flags, args));
    }
}

/// Original `CmdIndustrySetText`: change additional industry text. Returns false for
/// `CMD_ERROR`.
pub(crate) fn cmd_industry_set_text(flags: DoCommandFlags, args: CmdIndustrySetText) -> bool {
    if !deity() {
        return false;
    }
    let Some(i) = INDUSTRY_POOL.get_if_valid(args.ind_id) else {
        return false;
    };
    if flags.test(DoCommandFlag::Execute) {
        // SAFETY: The caller's live tables and industry, to which no reference is held.
        unsafe {
            super::set_text(i, args.text);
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
/// Native UI invalidation runs only after the text mutation ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_set_text_command_abi(
    id: u16,
    flags: u16,
    text: ByteSpan,
) -> u8 {
    u8::from(cmd_industry_set_text(
        DoCommandFlags::from_base(flags),
        CmdIndustrySetText {
            ind_id: IndustryID::from_base(id),
            text,
        },
    ))
}
/// Original `ChangeTileOwner_Industry`, after its `Industry::GetByTile` lookup.
///
/// # Safety
/// Live industry, with no callbacks or surviving reference to metadata.
pub(crate) unsafe fn change_tile_owner_industry(
    i: *mut Industry,
    old_owner: Owner,
    new_owner: Owner,
) {
    // SAFETY: A live industry under the game-state mutex; no reference spans a call.
    unsafe {
        // If the founder merges, the industry was created by the merged company
        if (*i).founder == old_owner {
            (*i).founder = if new_owner == Owner::INVALID_OWNER {
                Owner::OWNER_NONE
            } else {
                new_owner
            };
        }
        if (*i).exclusive_supplier == old_owner {
            (*i).exclusive_supplier = new_owner;
        }
        if (*i).exclusive_consumer == old_owner {
            (*i).exclusive_consumer = new_owner;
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
