/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The company loops' values that no save the harness loads holds. Expectations are
//! `afterload.cpp`'s.

use super::*;
use crate::company_base::Company;
use crate::company_type::CompanyID;
use crate::saveload::test_codec::TestCodec;
use crate::test_kit::{TestCompanies, leak};
use crate::timer_game_common::set_economy_year;
use crate::timer_game_economy::EconomyYear;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The company table of this thread's test.
    static COMPANY: std::cell::Cell<*const crate::company::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
}

extern "C" fn company_table() -> *const crate::company::Services {
    COMPANY.get()
}

extern "C" fn command() -> &'static crate::services::CommandServices {
    leak(crate::services::CommandServices {
        company: company_table,
        ..crate::test_tables::COMMANDS
    })
}

extern "C" fn command_post() -> &'static crate::command_post::Services {
    static POST: crate::command_post::Services = crate::command_post::Services {
        command,
        ..crate::test_tables::COMMAND_POST
    };
    &POST
}

/// The shared table over a pool holding `companies` at the IDs 0, 1 and so on.
#[expect(unsafe_code, reason = "reads the thread's leaked identity table")]
fn fixture(companies: Vec<Company>) -> (&'static Services, Vec<CompanyRef>) {
    let pool = TestCompanies::new().leak();
    let refs = (0..)
        .zip(companies)
        .map(|(id, company)| {
            pool.add(CompanyID::from_base(id), |c| {
                *c = Company {
                    shell: c.shell,
                    index: c.index,
                    ..company
                };
            })
        })
        .collect();
    crate::test_kit::set_company_identity(pool.identity(&crate::test_tables::COMPANY_IDENTITY));
    COMPANY.set(leak(crate::company::Services {
        // SAFETY: The identity table set above, leaked for the thread.
        identity: unsafe { &*crate::test_kit::company_identity() },
        ..crate::test_tables::COMPANY
    }));
    crate::command_post::bind(command_post());
    let shared = leak(Services {
        company_identity: crate::test_kit::company_identity,
        ..crate::test_tables::SHARED
    });
    (shared, refs)
}

/// A headquarters at 0 is none in every savegame before `SLV_106`, and one at 0xFFFF only
/// before `SLV_4`.
#[test]
#[expect(unsafe_code, reason = "reads the test's records")]
fn a_missing_headquarters_is_an_invalid_tile() {
    for (version, last) in [
        (SaveLoadVersion::SLV_3, TileIndex::INVALID_TILE),
        (SaveLoadVersion::SLV_4, TileIndex::from_base(0xFFFF)),
    ] {
        let _codec = TestCodec::new(version);
        let tiles = [0, 0xFFFF, 77].map(TileIndex::from_base);
        let (s, companies) = fixture(
            tiles
                .map(|location_of_hq| Company {
                    location_of_hq,
                    ..Company::default()
                })
                .into(),
        );
        company_headquarters(s);
        let found: Vec<_> = companies
            .iter()
            .map(|c| read_field!(c.record(), location_of_hq))
            .collect();
        assert_eq!(found, [TileIndex::INVALID_TILE, last, tiles[2]]);
    }
}

/// Only an offer to all eight old companies grows to all, 100 quarters of bankruptcy are 300
/// months in 8 bits, and a scenario's company in use starts in the current year.
#[test]
#[expect(unsafe_code, reason = "reads and writes the test's records")]
fn each_loop_converts_only_the_values_the_original_does() {
    let _codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let (s, companies) = fixture(vec![Company::default(), Company::default()]);
    let saved = economy_year();
    let year = EconomyYear::from_base(1987);
    set_economy_year(year);
    for (&c, asked, quarters, inaugurated) in [
        (&companies[0], 0xFF, 100, 0),
        (&companies[1], 0xFE, 2, year.base() + 5),
    ] {
        write_field!(c.finances(), bankrupt_asked, CompanyMask::from_base(asked));
        write_field!(c.finances(), months_of_bankruptcy, quarters);
        c.set_inaugurated_year(EconomyYear::from_base(inaugurated));
    }
    company_bankrupt_asked(s);
    company_months_of_bankruptcy(s);
    scenario_company_years(s);
    set_economy_year(saved);
    let found: Vec<_> = companies
        .iter()
        .map(|c| {
            (
                read_field!(c.finances(), bankrupt_asked).base(),
                read_field!(c.finances(), months_of_bankruptcy),
                c.inaugurated_year(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [(0xFFFF, 44, EconomyTime::MIN_YEAR), (0xFE, 6, year)]
    );
}

/// Company settings whose every member differs from `SLV_16`'s and from the zeros.
fn settings(base: u16) -> CompanySettings {
    CompanySettings {
        engine_renew: true,
        engine_renew_months: base.cast_signed(),
        engine_renew_money: u32::from(base) + 1,
        renew_keep_length: true,
        vehicle: VehicleDefaultSettings {
            servint_ispercent: true,
            servint_trains: base + 2,
            servint_roadveh: base + 3,
            servint_aircraft: base + 4,
            servint_ships: base + 5,
        },
    }
}

/// `SLV_16` resets the renewal list and its three settings of each company; the first company
/// a player can take then gets every client setting, unless the server is dedicated.
#[test]
#[expect(unsafe_code, reason = "reads the test's records")]
fn only_the_first_playable_company_takes_the_client_settings() {
    let _codec = TestCodec::new(SaveLoadVersion::SLV_6);
    let client = settings(1000);
    for dedicated in [false, true] {
        let (s, companies) = fixture(
            [(10, true), (20, false), (30, false)]
                .map(|(base, is_ai)| Company {
                    is_ai,
                    settings: settings(base),
                    renewal_head: std::ptr::without_provenance_mut(8),
                    ..Company::default()
                })
                .into(),
        );
        company_renewal(s, (!dedicated).then_some(client));
        for (c, base) in companies.iter().zip([10, 20, 30]) {
            assert!(read_field!(c.record(), renewal_head).is_null());
            let expected = if base == 20 && !dedicated {
                settings(1000)
            } else {
                CompanySettings {
                    engine_renew: false,
                    engine_renew_months: 6,
                    engine_renew_money: 100_000,
                    ..settings(base)
                }
            };
            // SAFETY: A company of this test's pool, whose records are leaked.
            let found = unsafe { &*c.settings() };
            assert_eq!(format!("{found:?}"), format!("{expected:?}"));
        }
    }
}
