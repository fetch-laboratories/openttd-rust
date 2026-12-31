/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `autoreplace_func.h`: a company's engine replacement lookups, over `fleet`'s
//! `EngineReplacement`. The company is a live record of the serialized game state.

use crate::company::CompanyRef;
use crate::engine_type::EngineID;
use crate::group_type::GroupID;

/// `EngineReplacementForCompany`: retrieve the engine replacement for the given company and
/// original engine type.
///
/// `group` is the group related to this replacement;
/// `replace_when_old` is set to true if the replacement should be done when old. Returns the
/// engine type to replace with, or `EngineID::Invalid` if no replacement is in the list.
#[allow(unsafe_code, reason = "the renewal list head crosses as a pointer")]
#[must_use]
pub fn engine_replacement_for_company(
    c: CompanyRef,
    engine: EngineID,
    group: GroupID,
    replace_when_old: Option<&mut bool>,
) -> EngineID {
    // SAFETY: `c->RenewalList()`: the live company record's list head, read in place.
    let erl = unsafe { c.renewal_head().read() };
    crate::fleet::engine_replacement(erl, engine, group, replace_when_old)
}

/// `EngineHasReplacementForCompany`: check if a company has a replacement set up for the given
/// engine. `group` is the group related to this replacement.
#[must_use]
pub fn engine_has_replacement_for_company(c: CompanyRef, engine: EngineID, group: GroupID) -> bool {
    engine_replacement_for_company(c, engine, group, None) != EngineID::Invalid
}

/// `EngineHasReplacementWhenOldForCompany`: check if a company has a replacement set up for the
/// given engine when it gets old. `group` is the group related to this replacement.
#[must_use]
pub fn engine_has_replacement_when_old_for_company(
    c: CompanyRef,
    engine: EngineID,
    group: GroupID,
) -> bool {
    let mut replace_when_old = false;
    let _ = engine_replacement_for_company(c, engine, group, Some(&mut replace_when_old));
    replace_when_old
}

/// `EngineReplacement` over a two-rule renewal list: a group's own rule, the `ALL_GROUP`
/// fallback that a group's replace protection refuses, and `replace_when_old`. Expectations
/// are `autoreplace.cpp`'s.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::Renew;
    use crate::group::fixture::TestGroups;
    use crate::group::{GroupFlag, GroupFlags};
    use std::ptr;

    const OLD: EngineID = EngineID::from_base(7);
    const NEW: EngineID = EngineID::from_base(9);
    const PLAIN: GroupID = GroupID::from_base(0);
    const OTHER: GroupID = GroupID::from_base(1);
    const PROTECTED: GroupID = GroupID::from_base(2);

    thread_local! {
        /// Rule one replaces `OLD` by `NEW` in `PLAIN`, when old by setting; rule two replaces
        /// `OLD` by itself in `ALL_GROUP`, with the setting off.
        static RULES: *mut Renew = {
            let second = Box::leak(Box::new(Renew {
                from: OLD.base(),
                to: OLD.base(),
                group_id: GroupID::ALL_GROUP.base(),
                ..Renew::default()
            }));
            ptr::from_mut(Box::leak(Box::new(Renew {
                from: OLD.base(),
                to: NEW.base(),
                next: second,
                group_id: PLAIN.base(),
                replace_when_old: true,
                ..Renew::default()
            })))
        };
    }

    fn lookup(engine: EngineID, group: GroupID) -> (EngineID, bool) {
        // The company record, whose renewal list head is the two rules.
        let c = crate::test_kit::TestCompanies::new().leak().add(
            crate::company_type::CompanyID::from_base(0),
            |c| {
                c.renewal_head = RULES.with(|r| *r);
            },
        );
        let mut when_old = false;
        let to = engine_replacement_for_company(c, engine, group, Some(&mut when_old));
        assert_eq!(
            engine_has_replacement_for_company(c, engine, group),
            to != EngineID::Invalid
        );
        (to, when_old)
    }

    /// `EngineReplacement` over a two-rule renewal list: a group's own rule, the `ALL_GROUP`
    /// fallback that a group's replace protection refuses, and `replace_when_old`.
    /// Expectations are `autoreplace.cpp`'s.
    #[test]
    fn group_rule_then_all_group_unless_protected() {
        // `PLAIN`, `OTHER` and `PROTECTED`, the last with replace protection.
        let groups = TestGroups::new();
        groups.add(|_| {});
        groups.add(|_| {});
        groups.add(|g| g.flags = GroupFlags::from_element(GroupFlag::ReplaceProtection));
        // The group's own rule, with the player's setting.
        assert_eq!(lookup(OLD, PLAIN), (NEW, true));
        // No rule of its own: the `ALL_GROUP` rule, same model so only when old.
        assert_eq!(lookup(OLD, OTHER), (OLD, true));
        assert_eq!(lookup(OLD, GroupID::DEFAULT_GROUP), (OLD, true));
        // Replace protection refuses the fallback: not replacing.
        assert_eq!(lookup(OLD, PROTECTED), (EngineID::Invalid, false));
        // A group that is not valid takes no fallback either.
        assert_eq!(
            lookup(OLD, GroupID::from_base(40)),
            (EngineID::Invalid, false)
        );
        // No rule for the engine at all.
        assert_eq!(lookup(NEW, PLAIN), (EngineID::Invalid, false));
    }
}
