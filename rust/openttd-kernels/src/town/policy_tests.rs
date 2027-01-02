/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Policy corpus tests for town histories, radii, ratings, percent transported, and local authority.
#![deny(unsafe_code)]

use super::*;
use crate::command_type::CommandCost;
use crate::company_type::CompanyMask;
use crate::strings_type::StringID;
use std::cell::Cell;
use std::fmt::Write;
use std::ptr;

// Process-wide rating scratch also belongs to the existing cross-thread test.
// Callback state is local to this fixture thread; no production storage changes.
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static VALID: Cell<u32> = const { Cell::new(0) };
    static DIRTY: Cell<u32> = const { Cell::new(0) };
}
/// The company pool, companies 0 and 4, counting each read through the shared table.
extern "C" fn valid() -> *const crate::company_identity::Services {
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static IDENTITY: &'static crate::company_identity::Services = {
            let companies = crate::test_kit::TestCompanies::new().leak();
            for id in [0, 4] {
                companies.add(CompanyID::from_base(id), |_| {});
            }
            companies.identity(&crate::test_tables::COMPANY_IDENTITY)
        };
    }
    VALID.set(VALID.get() + 1);
    IDENTITY.with(|i| *i)
}
/// Count the authority window's invalidations; the rating makes no other window call.
fn dirty(effect: &crate::window_func::testing::Effect) {
    assert_eq!(
        *effect,
        crate::window_func::testing::Effect::SetWindowDirty(
            crate::window_type::WindowClass::WC_TOWN_AUTHORITY,
            crate::window_type::WindowNumber::from_base(17)
        )
    );
    DIRTY.set(DIRTY.get() + 1);
}
extern "C" fn local_company() -> u8 {
    crate::company_func::current_company().base()
}
fn shared() -> Services {
    let mut services = crate::services::fixture();
    services.company_identity = valid;
    services.local_company = local_company;
    services.map = crate::map_func::fixture::statics();
    // The authority cases' tolerance cell and the default 20-tile authority distance.
    settings_game().economy.dist_local_authority.set(20);
    services
}

/// The tile the authority cases query.
const AUTHORITY_TILE: u32 = 129;

/// Compare regenerated `"<kind> <inputs> <outputs>"` rows with the kind's oracle section,
/// which stores only the outputs; the input field counts are the header's.
fn check_rows(kind: char, actual: &[String], count: usize) {
    let inputs = match kind {
        'H' => 4,
        'R' => 8,
        'Z' => 1,
        'P' => 2,
        _ => unreachable!("unknown policy oracle kind {kind}"),
    };
    let oracle = crate::oracle::parse(include_str!("policy-oracle.txt"));
    assert_eq!(actual.len(), count);
    let rows = actual.iter().map(|row| {
        let fields: Vec<&str> = row.split(' ').collect();
        (fields[..=inputs].join(" "), fields[inputs + 1..].join(" "))
    });
    assert_eq!(
        crate::oracle::check(&oracle, &kind.to_string(), rows),
        count
    );
}
fn supplied_history(
    count: usize,
    production: u32,
    transported: u32,
    stride: u32,
) -> Vec<SuppliedHistory> {
    (0..count)
        .map(|i| SuppliedHistory {
            production: production.wrapping_add((i as u32).wrapping_mul(stride)),
            transported: transported.wrapping_add((i as u32).wrapping_mul(stride)),
        })
        .collect()
}
#[test]
fn histories_match_original_policy_corpus() {
    let mut rows = Vec::new();
    // Exact 4 x 5 x 5 x 4 input order from CompareHistories.
    for case in 0..400 {
        let count = [1, 3, 4, 61][case / 100];
        let production = [0_u32, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX][(case / 20) % 5];
        let transported = [0_u32, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX][(case / 4) % 5];
        let stride = [0_u32, 17, 0x4000_0000, 0x8000_0000][case % 4];
        let history = supplied_history(count, production, transported, stride);
        let result = <SuppliedHistory as crate::history::HistoryElement>::sum_history(&history);
        rows.push(format!(
            "H {count} {production} {transported} {stride} {} {}",
            result.production, result.transported
        ));
    }
    check_rows('H', &rows, 400);
}
#[test]
#[expect(
    unsafe_code,
    reason = "calls update_town_radius on a live stack-owned town state"
)]
fn radii_match_original_policy_corpus() {
    let mut town = Town::default();
    let mut rows = Vec::new();
    for houses in (0..=100).chain([1000, 10000, 0x100_0000, 0x7fff_ffff, 0x8000_0000, u32::MAX]) {
        town.cache.num_houses = houses;
        // SAFETY: Live local canonical owner, no callbacks.
        unsafe {
            update_town_radius(&raw mut town);
        }
        let mut row = format!("Z {houses}");
        for value in town.cache.squared_town_zone_radius {
            write!(row, " {value}").unwrap();
        }
        rows.push(row);
    }
    check_rows('Z', &rows, 107);
}
#[test]
fn percent_transported_matches_original_policy_corpus() {
    let mut rows = Vec::new();
    for production in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
        for transported in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
            let history = SuppliedHistory {
                production,
                transported,
            };
            let result = history.percent_transported();
            rows.push(format!("P {production} {transported} {result}"));
        }
    }
    check_rows('P', &rows, 36);
}
struct Ratings {
    town: Box<Town>,
    shared: Services,
    rows: Vec<String>,
    depth: u32,
}
impl Ratings {
    fn new() -> Self {
        Self {
            town: Box::new(record::fixture::town(TownID::from_base(17))),
            shared: shared(),
            rows: Vec::new(),
            depth: 0,
        }
    }
    fn reset(&mut self, initial: i16) {
        self.town.ratings.fill(initial);
        self.town.have_ratings = CompanyMask::EMPTY;
    }
    fn mode(&mut self, enabled: bool) {
        set_town_rating_test_mode(&self.shared, enabled);
        if enabled {
            self.depth += 1;
        } else {
            self.depth -= 1;
        }
    }
    #[cfg(test)]
    #[expect(
        unsafe_code,
        reason = "calls change_town_rating and get_rating with fixture raw pointers"
    )]
    fn change(&mut self, add: i32, maximum: i32, company: u8, flags: [bool; 3]) {
        let [no_modify, bulldozer, null_town] = flags;
        VALID.set(0);
        DIRTY.set(0);
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(dirty));
        let state = if null_town {
            ptr::null_mut()
        } else {
            &raw mut *self.town
        };
        let _cheats = crate::cheat::TestCheats::magic_bulldozer(bulldozer);
        // SAFETY: The local town and tables live throughout.
        unsafe {
            change_town_rating(
                &self.shared,
                state,
                RatingChange {
                    company: CompanyID::from_base(company),
                    add,
                    maximum,
                    flags: if no_modify {
                        DoCommandFlags::from_element(DoCommandFlag::NoModifyTownRating)
                    } else {
                        DoCommandFlags::EMPTY
                    },
                    bulldozer,
                },
            );
        }
        let mut row = format!(
            "R {} {add} {maximum} {company} {} {} {} {} {} {} {}",
            self.rows.len(),
            u8::from(self.depth != 0),
            u8::from(no_modify),
            u8::from(bulldozer),
            u8::from(null_town),
            VALID.get(),
            DIRTY.get(),
            self.town.have_ratings.base()
        );
        for value in self.town.ratings {
            write!(row, " {value}").unwrap();
        }
        let rating = if company == 0 || company == 4 {
            // SAFETY: Only the original fixture's two valid companies read ratings.
            unsafe { get_rating(&raw const *self.town, CompanyID::from_base(company)) }
        } else {
            0
        };
        write!(row, " {rating}").unwrap();
        self.rows.push(row);
    }
}
#[test]
fn ratings_match_original_policy_corpus() {
    let mut r = Ratings::new();
    for initial in [-32768, -1000, 0, 1000, 32767] {
        for add in [-40000, -1, 0, 1, 40000] {
            for maximum in [-50000, -1000, 0, 1000, 50000] {
                r.reset(initial);
                r.change(add, maximum, 0, [false; 3]);
                r.change(add, maximum, 4, [false; 3]);
                r.reset(initial);
                r.mode(true);
                r.change(add, maximum, 0, [false; 3]);
                r.mode(true);
                r.change(add, maximum, 4, [false; 3]);
                r.mode(false);
                r.change(-add, maximum, 0, [false; 3]);
                r.mode(false);
                r.change(add, maximum, 0, [true, false, false]);
                r.change(add, maximum, 255, [false; 3]);
                r.change(add, maximum, 4, [false, true, false]);
                r.change(add, maximum, 0, [false, false, true]);
            }
        }
    }
    r.reset(10);
    r.mode(true);
    r.change(100, 1000, 0, [false; 3]);
    r.mode(true);
    // Another town takes the address, which keys the ratings.
    *r.town = record::fixture::town(TownID::from_base(17));
    r.reset(-100);
    r.change(1, 1000, 4, [false; 3]);
    r.mode(false);
    r.change(-1, -1000, 0, [false; 3]);
    r.mode(false);
    r.mode(true);
    r.change(1, 1000, 4, [false; 3]);
    r.mode(false);
    check_rows('R', &r.rows, 1129);
}
/// Decode the single numeric parameter encoded for `expected_id`.
fn decode_u64_param(encoded: &[u8], expected_id: StringID) -> u64 {
    let mut prefix = Vec::new();
    let mut buf = [0_u8; 4];
    prefix.extend_from_slice(
        char::from_u32(crate::control_codes::SCC_ENCODED_INTERNAL)
            .unwrap()
            .encode_utf8(&mut buf)
            .as_bytes(),
    );
    prefix.extend_from_slice(format!("{:x}", expected_id.base()).as_bytes());
    prefix.extend_from_slice(
        char::from_u32(crate::control_codes::SCC_RECORD_SEPARATOR)
            .unwrap()
            .encode_utf8(&mut buf)
            .as_bytes(),
    );
    prefix.extend_from_slice(
        char::from_u32(crate::control_codes::SCC_ENCODED_NUMERIC)
            .unwrap()
            .encode_utf8(&mut buf)
            .as_bytes(),
    );
    let rest = encoded
        .strip_prefix(prefix.as_slice())
        .expect("encoded message prefix matches expected string ID");
    let hex = std::str::from_utf8(rest).expect("valid UTF-8 hex digits");
    u64::from_str_radix(hex, 16).expect("valid hex numeric parameter")
}

#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "calls the authority station and removal checks with fixture raw pointers"
)]
fn authority_result(services: &Services, args: (u8, *const Town, bool)) -> CommandCost {
    let (kind, shell, no_test) = args;
    let mut out = CommandCost::new();
    let flags = if no_test {
        DoCommandFlags::from_element(DoCommandFlag::NoTestTownRating)
    } else {
        DoCommandFlags::EMPTY
    };
    // SAFETY: Real production dispatch; immutable tables outlive this call.
    // No reference to the owner crosses a callback.
    if kind == 2 {
        check_if_authority_allows_new_station(
            services,
            &mut out,
            TileIndex::from_base(AUTHORITY_TILE),
            flags,
        );
    } else {
        unsafe {
            check_for_town_rating(
                services,
                &mut out,
                flags,
                shell,
                TownRatingCheckType(kind),
            );
        }
    }
    out
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "updates fixture town ratings and calls change_town_rating"
)]
fn authority_case(
    map: &mut crate::map_func::fixture::TestMap,
    town: *mut Town,
    rows: &mut Vec<String>,
    case: usize,
) {
    // Mixed-radix order is the retiring 3 x 4 x 2 x 2 x 2 x 26 x 2
    // input nest. All three action kinds are still observed for every input.
    let company = [0, 4, 255][case / 1664];
    let council = ((case / 416) % 4) as u8;
    let no_test = (case / 208) & 1 != 0;
    let cheat = (case / 104) & 1 != 0;
    let absent = (case / 52) & 1 != 0;
    let rating = [
        -32768, -1001, -1000, -999, -201, -200, -199, 15, 16, 17, 63, 64, 65, 111, 112, 113, 143,
        144, 145, 207, 208, 209, 399, 400, 401, 32767,
    ][(case / 2) % 26];
    let testing = case & 1 != 0;
    let services = shared();
    crate::company_func::set_current_company(crate::company_type::CompanyID::from_base(company));
    settings_game()
        .difficulty
        .town_council_tolerance
        .set(council);
    let _cheats = crate::cheat::TestCheats::magic_bulldozer(cheat);
    let tile = crate::tile_type::TileIndex::from_base(AUTHORITY_TILE);
    // The town of its house, or none of the absent town's road.
    map.set_m2(tile, if absent { TownID::Invalid.base() } else { 17 });
    map.set_tile_type(
        tile,
        if absent {
            crate::tile_type::TileType::MP_ROAD
        } else {
            crate::tile_type::TileType::MP_HOUSE
        },
    );
    // SAFETY: Serialized local canonical owner; the field borrow ends here.
    unsafe {
        (*town).ratings.fill(rating);
    }
    if testing {
        set_town_rating_test_mode(&services, true);
        set_town_rating_test_mode(&services, true);
        // SAFETY: Local owner/tables remain live, shell key is the owner address.
        unsafe {
            change_town_rating(
                &services,
                town,
                RatingChange {
                    company: CompanyID::from_base(company),
                    add: -40000,
                    maximum: -1000,
                    flags: DoCommandFlags::EMPTY,
                    bulldozer: cheat,
                },
            );
        }
    }
    for kind in 0..3 {
        VALID.set(0);
        let shell = if absent {
            ptr::null()
        } else {
            town.cast_const()
        };
        let cost = authority_result(&services, (kind, shell, no_test));
        let (error_token, param) = if cost.succeeded() {
            assert!(cost.encoded_message().is_empty());
            (0_u32, 0_u64)
        } else {
            /* Both authority entries fail only with the local authority's refusal. The policy
             * oracle records it as its reference fixture's token 19, so the raw ID is checked
             * before it is written as that token. */
            assert_eq!(
                cost.get_error_message(),
                STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS
            );
            (
                19,
                decode_u64_param(
                    cost.encoded_message(),
                    STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS,
                ),
            )
        };
        rows.push(format!(
            "A {} {company} {council} {} {} {} {rating} {} {kind} {} {error_token} {param} {}",
            rows.len(),
            u8::from(no_test),
            u8::from(cheat),
            u8::from(absent),
            u8::from(testing),
            u8::from(cost.succeeded()),
            VALID.get()
        ));
    }
    if testing {
        set_town_rating_test_mode(&services, false);
        set_town_rating_test_mode(&services, false);
    }
}
#[test]
fn authority_matches_original_policy_corpus() {
    let towns = record::fixture::TestTowns::new();
    let town = towns.add_at(17, |_| ());
    // A 64 by 64 map of houses with assertions off; each case writes the type and town of
    // tile 129. Every other house is town 0's, which does not exist.
    let mut map = crate::map_func::fixture::TestMap::with_assertions(6, 6, false);
    map.fill_tile_type(crate::tile_type::TileType::MP_HOUSE);
    let mut rows = Vec::new();
    for case in 0..4992 {
        authority_case(&mut map, town, &mut rows, case);
    }
    drop(towns);
    // The probe's last column, `closest`, counts its calls of `GetTownIndex`, a field read
    // here; the other columns are compared.
    let oracle = crate::oracle::parse(include_str!("policy-oracle.txt"));
    let original = &oracle["A"];
    assert_eq!((rows.len(), original.len()), (14976, 14976));
    for (case, row) in rows.iter().enumerate() {
        let fields: Vec<&str> = row.split(' ').collect();
        let (outputs, _closest) = original.case(case).unwrap().rsplit_once(' ').unwrap();
        assert_eq!(
            fields[10..].join(" "),
            outputs,
            "{}",
            fields[..10].join(" ")
        );
    }
}
