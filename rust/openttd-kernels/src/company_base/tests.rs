/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The record's member initialisers, the pool statics over a pool with a hole, and the
//! record readers `GetCompanyRecolourOffset` and `GetCompanyInfo`. Expectations follow
//! `company_base.h`, `pool_type.hpp` and `newgrf_commons.cpp`.
use super::*;
use crate::company::CompanyRef;
use crate::test_kit::TestCompanies;
use crate::test_tables::COMPANY_IDENTITY;

/// A livery of the two colours.
fn livery(colour1: u8, colour2: u8) -> Livery {
    Livery {
        colour1: Colours::from_underlying(colour1),
        colour2: Colours::from_underlying(colour2),
        ..Livery::default()
    }
}

/// `CompanyProperties`' member initialisers: unnamed, no HQ, the default loan limit, the
/// first colour, human, no renewals; the record has no shell and the invalid index until
/// the pooled constructor writes them.
#[test]
fn record_default_is_the_member_initialisers() {
    let c = Company::default();
    assert!(c.shell.is_null());
    assert_eq!(c.index, CompanyID::Invalid);
    assert_eq!(c.name_1, StringID::INVALID_STRING_ID);
    assert_eq!(c.president_name_1, StringID::INVALID_STRING_ID);
    assert_eq!((c.name_2, c.president_name_2), (0, 0));
    assert!(c.name.is_empty() && c.president_name.is_empty());
    assert_eq!(c.colour, Colours::COLOUR_BEGIN);
    assert_eq!(c.location_of_hq, TileIndex::INVALID_TILE);
    assert_eq!(c.finances.money, 0);
    assert_eq!(c.finances.current_loan, 0);
    assert_eq!(c.finances.max_loan, COMPANY_MAX_LOAN_DEFAULT);
    assert!(!c.is_ai);
    assert!(c.renewal_head.is_null());
    assert_eq!(c.avail_railtypes, RailTypes::EMPTY);
    assert_eq!(c.avail_roadtypes, RoadTypes::EMPTY);
    assert!(c.livery.iter().all(|l| *l == Livery::default()));
}

/// The statics over companies 0 (human) and 2 (AI) with 1 deleted: the extent counts the
/// hole, the item count does not, validity and iteration skip it, and `IsHumanID` reads the
/// record of a valid company.
#[test]
fn pool_statics_skip_the_hole() {
    let mut companies = TestCompanies::new();
    companies.add(CompanyID::from_base(0), |_| {});
    companies.add(CompanyID::from_base(1), |_| {});
    companies.add(CompanyID::from_base(2), |c| c.is_ai = true);
    companies.remove(CompanyID::from_base(1));
    let s = companies.identity(&COMPANY_IDENTITY);
    let id = CompanyID::from_base;

    assert_eq!((get_pool_size(s), get_num_items(s)), (3, 2));
    assert!(can_allocate_item(s));
    assert_eq!(
        (0..4)
            .map(|i| (
                is_valid_id(s, id(i)),
                is_valid_ai_id(s, id(i)),
                is_valid_human_id(s, id(i))
            ))
            .collect::<Vec<_>>(),
        [
            (true, false, true),
            (false, false, false),
            (true, true, false),
            (false, false, false)
        ]
    );
    assert!(is_human_id(s, id(0)) && !is_human_id(s, id(2)));
    assert!(get_if_valid(s, id(1)).is_none());
    assert_eq!(get_if_valid(s, id(2)), Some(companies.record(id(2))));
    let ids = |from| {
        iterate(s, from)
            .map(|c| CompanyRef(c).index().base())
            .collect::<Vec<_>>()
    };
    assert_eq!((ids(0), ids(1), ids(3)), (vec![0, 2], vec![2], vec![]));
}

/// A full pool refuses one more company.
#[test]
fn a_full_pool_cannot_allocate() {
    let mut companies = TestCompanies::new();
    for i in 0..crate::company_type::MAX_COMPANIES {
        companies.add(CompanyID::from_base(i), |_| {});
    }
    let s = companies.identity(&COMPANY_IDENTITY);
    assert!(!can_allocate_item(s));
    companies.remove(CompanyID::from_base(4));
    assert!(can_allocate_item(s));
}

/// `GetCompanyRecolourOffset`: the scheme's first colour, plus 16 times its second when
/// asked, wrapping as the original's `uint8_t` does.
#[test]
fn recolour_offset_reads_the_schemes_livery() {
    let mut companies = TestCompanies::new();
    let c = companies.add(CompanyID::from_base(0), |c| {
        c.livery[usize::from(LiveryScheme::LS_STEAM.to_underlying())] = livery(3, 15);
    });
    let offset = |scheme, secondary| get_company_recolour_offset(c, scheme, secondary);
    assert_eq!(offset(LiveryScheme::LS_STEAM, false), 3);
    assert_eq!(offset(LiveryScheme::LS_STEAM, true), 3 + 15 * 16);
    assert_eq!(offset(LiveryScheme::LS_DEFAULT, true), 0);
}

/// `GetCompanyInfo`: the owner, `0x10000` for a valid AI, and the colours of the given livery
/// or, without one, a valid company's default livery; an invalid owner without a livery has
/// no colours.
#[test]
fn company_info_packs_owner_ai_and_colours() {
    let mut companies = TestCompanies::new();
    companies.add(CompanyID::from_base(1), |c| {
        c.livery[0] = livery(5, 9);
    });
    companies.add(CompanyID::from_base(2), |c| {
        c.is_ai = true;
        c.livery[0] = livery(1, 2);
    });
    let _identity =
        crate::test_kit::install_company_identity(companies.identity(&COMPANY_IDENTITY));
    let shared = crate::services::Services {
        company_identity: crate::test_kit::company_identity,
        ..crate::test_tables::SHARED
    };
    let info = |owner: u8, l: Option<&Livery>| {
        crate::newgrf_commons::get_company_info(
            &shared,
            CompanyID::from_base(owner),
            l.map_or(std::ptr::null(), std::ptr::from_ref),
        )
    };
    assert_eq!(info(1, None), 1 | (5 << 24) | (9 << 28));
    assert_eq!(info(2, None), 2 | 0x10000 | (1 << 24) | (2 << 28));
    assert_eq!(info(3, None), 3);
    assert_eq!(info(3, Some(&livery(7, 4))), 3 | (7 << 24) | (4 << 28));
    assert_eq!(info(1, Some(&livery(7, 4))), 1 | (7 << 24) | (4 << 28));
}

/// `FreeUnitIDGenerator`: numbers start at 1, the lowest released one comes first, the bitmap
/// grows past its first element, and the invalid numbers 0 and `UINT16_MAX` are returned and
/// ignored.
#[test]
fn free_unit_numbers_reuse_the_lowest() {
    let mut units = FreeUnitIDGenerator::default();
    assert_eq!(units.next_id(), 1);
    assert_eq!((units.use_id(0), units.use_id(u16::MAX)), (0, u16::MAX));
    units.release_id(0);
    units.release_id(u16::MAX);
    assert!(units.used_bitmap.is_empty());
    let word = u16::try_from(usize::BITS).unwrap();
    for number in 1..=word {
        assert_eq!(units.next_id(), number);
        assert_eq!(units.use_id(number), number);
    }
    assert_eq!(units.used_bitmap.len(), 1);
    assert_eq!(units.next_id(), word + 1);
    units.use_id(3 * word);
    assert_eq!(units.used_bitmap.len(), 3);
    assert_eq!(units.next_id(), word + 1);
    units.release_id(word);
    units.release_id(5);
    assert_eq!(units.next_id(), 5);
    units.use_id(5);
    assert_eq!(units.next_id(), word);
}
