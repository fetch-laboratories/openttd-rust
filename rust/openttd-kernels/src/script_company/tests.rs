/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptCompany` where no scenario shows it: the delivered cargo at the limit of `int32_t`,
//! the bank balance with infinite money, and the packed arguments of the company and object
//! commands. Expectations are `script_company.cpp`'s, `cargo_type.h`'s and those of
//! `company_cmd.h`, `misc_cmd.h` and `object_cmd.h`.

use super::*;
use crate::raw_field::write_field;
use crate::script_host::test_support::with_active_host;
use crate::script_object::test_support::{COMPANY, Fixture};
use crate::script_object::{packed, planned};
use crate::settings_type::SettingAddresses;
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
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let fixture = Fixture::new();
    let shared = leak(Services {
        settings: leak(SettingAddresses {
            infinite_money: leak(infinite_money),
            ..SettingAddresses::NULL
        }),
        ..*fixture.shared
    });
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

/// `GetSum<OverflowSafeInt32>` saturates between its groups of four amounts and wraps inside a
/// pair, as libstdc++'s `std::reduce` adds `uint` amounts.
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
            (&[(0, MAX), (1, 1)][..], i64::from(i32::MIN)),
            (&[(0, u32::MAX), (1, 3)][..], 2),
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

/// Each command's arguments pack in the order of its `CMD_*` parameters and in the size its plan
/// counts on.
#[test]
fn the_company_commands_pack_their_parameters_in_order() {
    let company = crate::company_type::CompanyID::from_base(9);
    let amount = [0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
    assert_eq!(
        packed(&CmdSetCompanyManagerFace {
            style: 3,
            bits: 0x0102_0304,
        }),
        [3, 0, 0, 0, 4, 3, 2, 1]
    );
    assert_eq!(
        packed(&CmdSetCompanyColour {
            scheme: GameLiveryScheme::LS_DIESEL,
            primary: true,
            colour: GameColours::COLOUR_WHITE,
        }),
        [2, 1, 15]
    );
    assert_eq!(
        packed(&CmdLoan {
            cmd: LoanCommand::Amount,
            amount: -2,
        }),
        [&[2][..], &amount].concat()
    );
    assert_eq!(
        packed(&CmdSetCompanyMaxLoan {
            company,
            amount: -2,
        }),
        [&[9][..], &amount].concat()
    );
    assert_eq!(
        packed(&CmdChangeBankBalance {
            tile: TileIndex::from_base(0x0001_0203),
            delta: -2,
            company,
            expenses_type: ExpensesType::EXPENSES_OTHER,
        }),
        [&[3, 2, 1, 0][..], &amount, &[9, 12]].concat()
    );
    assert_eq!(
        packed(&CmdBuildObject {
            tile: TileIndex::from_base(0x0001_0203),
            r#type: ObjectType::from_base(0x0405),
            view: 6,
        }),
        [3, 2, 1, 0, 5, 4, 6]
    );
    // The longest name still fits the plan's inline bytes, or spills whole.
    let name = [b'n'; MAX_LENGTH_COMPANY_NAME_CHARS - 1];
    let expected = [&name[..], &[0]].concat();
    assert_eq!(planned(&CmdRenameCompany { text: &name }), expected);
    assert_eq!(planned(&CmdRenamePresident { text: &name }), expected);
}
