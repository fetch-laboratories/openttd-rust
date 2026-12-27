/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptCompany` where no scenario shows it: the delivered cargo at the limit of `int32_t`,
//! the bank balance with infinite money, and the packed arguments of the company and object
//! commands. Expectations are `script_company.cpp`'s and those of
//! `company_cmd.h`, `misc_cmd.h` and `object_cmd.h`.

use super::*;
use crate::raw_field::write_field;
use crate::script_host::test_support::with_active_host;
use crate::script_object::test_support::{COMPANY, Fixture};
use crate::test_kit::{ScopedTls, leak};
use std::cell::Cell;
use std::ptr;

const COMPANY_0: CompanyID = CompanyID(0);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static COMPANIES: Cell<*const company::Services> = const { Cell::new(ptr::null()) };
}
extern "C" fn companies() -> *const company::Services {
    COMPANIES.get()
}

/// Run `body` over a host table whose only company is [`COMPANY`], with infinite money as
/// given, and that company's finances.
#[expect(unsafe_code, reason = "the fixture's leaked company identity table")]
fn with_company(
    infinite_money: bool,
    body: impl FnOnce(&script_host::Services, *mut company::Finances),
) {
    let fixture = Fixture::new();
    settings_game()
        .difficulty
        .infinite_money
        .set(infinite_money);
    let shared = leak(Services { ..*fixture.shared });
    // SAFETY: The fixture's table is leaked.
    let identity = unsafe { &*(shared.company_identity)() };
    let _companies = ScopedTls::set(
        &COMPANIES,
        ptr::from_ref(leak(company::Services {
            finance: leak(company::FinanceServices {
                pool: identity.pool,
                ..crate::test_tables::FINANCE
            }),
            identity,
            shared,
            ..crate::test_tables::COMPANY
        })),
    );
    let s = script_host::Services {
        command: leak(crate::services::CommandServices {
            company: companies,
            shared,
            ..crate::test_tables::COMMANDS
        }),
    };
    let finances = CompanyRef::get(shared, COMPANY).finances();
    with_active_host(COMPANY, || body(&s, finances));
}

/// The delivered cargo is the true total, held at `i32::MAX`. The original, built with
/// libstdc++, gets the last three wrong (docs/adr/0002-original-game-is-the-specification.md).
#[test]
#[expect(unsafe_code, reason = "writes the fixture's live finances")]
fn the_delivered_cargo_saturates_at_the_limit() {
    const MAX: u32 = i32::MAX as u32;
    with_company(false, |s, finances| {
        let shared = s.command.shared;
        for (amounts, expected) in [
            (&[(0, 1), (1, 2), (5, 3), (63, 4)][..], 10),
            (&[(0, MAX - 1), (4, 1)][..], i64::from(i32::MAX)),
            (&[(0, MAX), (4, 1)][..], i64::from(i32::MAX)),
            (&[(0, MAX), (2, 1)][..], i64::from(i32::MAX)),
            (&[(0, MAX), (1, 1)][..], i64::from(i32::MAX)),
            (&[(0, u32::MAX), (1, 3)][..], i64::from(i32::MAX)),
            (&[(0, MAX + 1)][..], i64::from(i32::MAX)),
        ] {
            let mut delivered = [0; 64];
            for &(cargo, amount) in amounts {
                delivered[cargo] = amount;
            }
            write_field!(finances, old_economy[23].delivered_cargo, delivered);
            assert_eq!(
                get_quarterly_cargo_delivered(shared, COMPANY_0, EARLIEST_QUARTER),
                expected,
                "{amounts:?}"
            );
        }
        assert_eq!(get_quarterly_cargo_delivered(shared, COMPANY_0, 23), 0);
        assert_eq!(get_quarterly_cargo_delivered(shared, COMPANY_0, 25), -1);
    });
}

/// Infinite money gives `INT32_MAX`, not `GetAvailableMoney`'s `INT64_MAX`; an invalid company
/// has none.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's live finances")]
fn infinite_money_is_a_smaller_balance() {
    for (infinite, expected) in [(false, -7), (true, i64::from(i32::MAX))] {
        with_company(infinite, |s, finances| {
            write_field!(finances, money, -7);
            assert_eq!(get_bank_balance(s, COMPANY_0), expected);
            assert_eq!(get_bank_balance(s, CompanyID(1)), -1);
        });
    }
}
