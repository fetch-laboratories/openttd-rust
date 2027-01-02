/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The record's member initialisers, the pool statics over a pool with a hole, and the
//! record readers `GetCompanyRecolourOffset` and `GetCompanyInfo`. Expectations follow
//! `company_base.h`, `pool_type.hpp` and `newgrf_commons.cpp`.
use super::*;
use crate::test_kit::TestCompanies;
use crate::test_tables::COMPANY_IDENTITY;
use std::cell::RefCell;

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
    let id = CompanyID::from_base;

    assert_eq!((get_pool_size(), get_num_items()), (3, 2));
    assert!(can_allocate_item());
    assert_eq!(
        (0..4)
            .map(|i| (
                is_valid_id(id(i)),
                is_valid_ai_id(id(i)),
                is_valid_human_id(id(i))
            ))
            .collect::<Vec<_>>(),
        [
            (true, false, true),
            (false, false, false),
            (true, true, false),
            (false, false, false)
        ]
    );
    assert!(is_human_id(id(0)) && !is_human_id(id(2)));
    assert!(get_if_valid(id(1)).is_none());
    assert_eq!(get_if_valid(id(2)), Some(companies.record(id(2))));
    let ids = |from| {
        iterate(from)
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
    assert!(!can_allocate_item());
    companies.remove(CompanyID::from_base(4));
    assert!(can_allocate_item());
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
    let _identity = crate::test_kit::install_company_identity(&COMPANY_IDENTITY);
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

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static LIFECYCLE_LOG: RefCell<Vec<(String, bool)>> = const { RefCell::new(Vec::new()) };
    static EXPECTED_COMPANY: std::cell::Cell<(CompanyID, StringID)> =
        const { std::cell::Cell::new((CompanyID::Invalid, StringID::from_base(0))) };
}

fn log_lifecycle(label: impl Into<String>, id: CompanyID) {
    LIFECYCLE_LOG.with_borrow_mut(|log| log.push((label.into(), is_valid_id(id))));
}

fn take_lifecycle_log() -> Vec<(String, bool)> {
    LIFECYCLE_LOG.with_borrow_mut(std::mem::take)
}

/// `new_company` and `new_company_at` initialise construction limits from
/// `_settings_game.construction.limits.*_frame_burst << 16`, bind the record in `COMPANY_POOL`,
/// and invalidate `WC_PERFORMANCE_DETAIL` after binding; a duplicate `new_company_at` fails
/// without touching windows.
#[test]
#[expect(unsafe_code, reason = "reads the newly allocated Company record")]
fn new_company_sets_construction_limits_and_invalidates_performance_detail() {
    let _companies = TestCompanies::new();
    let limits = &crate::settings_type::settings_game().construction.limits;
    let saved = (
        limits.terraform_frame_burst.replace(12),
        limits.clear_frame_burst.replace(34),
        limits.tree_frame_burst.replace(56),
        limits.build_object_frame_burst.replace(78),
    );
    crate::window_func::testing::take();
    take_lifecycle_log();
    crate::window_func::testing::observe(Some(|effect| {
        if let crate::window_func::testing::Effect::InvalidateWindowData(cls, num, data, gui) =
            *effect
        {
            let (expected_id, expected_name) = EXPECTED_COMPANY.get();
            let bound = get_if_valid(expected_id).is_some_and(|c| {
                let r = CompanyRef(c);
                r.index() == expected_id && r.name_1() == expected_name
            });
            LIFECYCLE_LOG.with_borrow_mut(|log| {
                log.push((format!("{cls:?} {} {data} {gui}", num.base()), bound));
            });
        }
    }));

    assert!(can_allocate_item());
    EXPECTED_COMPANY.set((
        CompanyID::from_base(0),
        crate::table::strings::STR_SV_UNNAMED,
    ));
    let c0 = new_company(crate::table::strings::STR_SV_UNNAMED, false);
    // SAFETY: `c0` is a live company in `COMPANY_POOL`.
    unsafe {
        assert_eq!((*c0).index, CompanyID::from_base(0));
        assert_eq!((*c0).name_1, crate::table::strings::STR_SV_UNNAMED);
        assert!(!(*c0).is_ai);
        assert_eq!((*c0).finances.terraform_limit, 12 << 16);
        assert_eq!((*c0).finances.clear_limit, 34 << 16);
        assert_eq!((*c0).finances.tree_limit, 56 << 16);
        assert_eq!((*c0).finances.build_object_limit, 78 << 16);
    }
    let expected_inv = format!(
        "{:?} 0 {} false",
        WindowClass::WC_PERFORMANCE_DETAIL,
        i32::from(CompanyID::Invalid.base())
    );
    assert_eq!(take_lifecycle_log(), vec![(expected_inv.clone(), true)]);

    EXPECTED_COMPANY.set((CompanyID::from_base(3), crate::table::strings::STR_NULL));
    let c3 = new_company_at(
        CompanyID::from_base(3),
        crate::table::strings::STR_NULL,
        true,
    )
    .expect("slot 3 is free");
    // SAFETY: `c3` is a live company in `COMPANY_POOL`.
    unsafe {
        assert_eq!((*c3).index, CompanyID::from_base(3));
        assert_eq!((*c3).name_1, crate::table::strings::STR_NULL);
        assert!((*c3).is_ai);
        assert_eq!((*c3).finances.terraform_limit, 12 << 16);
    }
    assert_eq!(take_lifecycle_log(), vec![(expected_inv, true)]);

    let dup = new_company_at(
        CompanyID::from_base(3),
        crate::table::strings::STR_NULL,
        false,
    );
    assert_eq!(dup, Err("Company index 3 already in use".to_owned()));
    assert_eq!(take_lifecycle_log(), Vec::<(String, bool)>::new());

    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();
    limits.terraform_frame_burst.set(saved.0);
    limits.clear_frame_burst.set(saved.1);
    limits.tree_frame_burst.set(saved.2);
    limits.build_object_frame_burst.set(saved.3);
}

/// Ordinary `delete_company` runs `CloseCompanyWindows`, then `AI::Release` while the company is
/// still live and bound in `COMPANY_POOL`, then frees the slot, then runs the five
/// `Company::PostDestructor` `InvalidateWindowData` calls seeing the company absent.
#[test]
#[expect(unsafe_code, reason = "calls delete_company on a live pool item")]
fn delete_company_closes_windows_releases_ai_while_bound_then_runs_post_destructor() {
    let _fixture = crate::ai::tests::Fixture::new();
    let id = CompanyID::from_base(2);
    crate::ai::tests::company(2, true);
    crate::ai_config::start(id);
    take_lifecycle_log();
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(|effect| match *effect {
        crate::window_func::testing::Effect::CloseCompanyWindows(c) => {
            log_lifecycle(format!("close {}", c.base()), c);
        }
        crate::window_func::testing::Effect::InvalidateWindowData(cls, num, data, gui) => {
            log_lifecycle(
                format!("invalidate {cls:?} {} {data} {gui}", num.base()),
                CompanyID::from_base(2),
            );
        }
        _ => {}
    }));
    crate::script_instance::tests::on_delete(Some(|| {
        log_lifecycle("ai_release", CompanyID::from_base(2));
    }));

    // SAFETY: Company 2 is live in `COMPANY_POOL`, not read after deletion.
    unsafe { delete_company(get(id)) };

    crate::script_instance::tests::on_delete(None);
    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();

    assert!(!is_valid_id(id));
    assert!(crate::ai::instance(id).is_null());
    assert_eq!(
        take_lifecycle_log(),
        vec![
            ("close 2".to_owned(), true),
            ("ai_release".to_owned(), true),
            (
                format!("invalidate {:?} 0 2 false", WindowClass::WC_GRAPH_LEGEND),
                false
            ),
            (
                format!(
                    "invalidate {:?} 0 2 false",
                    WindowClass::WC_PERFORMANCE_DETAIL
                ),
                false
            ),
            (
                format!("invalidate {:?} 0 0 false", WindowClass::WC_COMPANY_LEAGUE),
                false
            ),
            (
                format!(
                    "invalidate {:?} 0 0 false",
                    WindowClass::WC_LINKGRAPH_LEGEND
                ),
                false
            ),
            (
                format!("invalidate {:?} 0 0 false", WindowClass::WC_ERRMSG),
                false
            ),
        ]
    );
}

/// `COMPANY_POOL.clean()` invokes `on_clean_company`, which runs `AI::Release` while the company
/// is still live and bound, and skips `CloseCompanyWindows` and `PostDestructor`.
#[test]
fn company_pool_clean_releases_ai_while_bound_and_skips_windows() {
    let _fixture = crate::ai::tests::Fixture::new();
    let id = CompanyID::from_base(5);
    crate::ai::tests::company(5, true);
    crate::ai_config::start(id);
    take_lifecycle_log();
    crate::window_func::testing::take();
    crate::window_func::testing::observe(Some(|effect| {
        log_lifecycle(format!("window {effect:?}"), CompanyID::from_base(5));
    }));
    crate::script_instance::tests::on_delete(Some(|| {
        log_lifecycle("ai_release", CompanyID::from_base(5));
    }));

    COMPANY_POOL.clean();

    crate::script_instance::tests::on_delete(None);
    crate::window_func::testing::observe(None);
    crate::window_func::testing::take();

    assert_eq!(get_num_items(), 0);
    assert!(crate::ai::instance(id).is_null());
    assert_eq!(take_lifecycle_log(), vec![("ai_release".to_owned(), true)]);
}

/// Dropping a detached `Box<Company>` (as `LoadCheckCompany` holds during savegame preview)
/// must not release the live company's AI at the same index.
#[test]
fn detached_company_drop_does_not_release_ai() {
    let _fixture = crate::ai::tests::Fixture::new();
    let id = CompanyID::from_base(4);
    let host = crate::ai::tests::company(4, true);
    let detached = Box::new(Company {
        index: id,
        is_ai: true,
        ..Company::default()
    });
    drop(detached);
    assert!(is_valid_id(id));
    assert_eq!(crate::ai::instance(id), host);
}
