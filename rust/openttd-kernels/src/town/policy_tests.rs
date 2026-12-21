/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Policy corpus tests for town histories, radii, ratings, percent transported, and local authority.
#![deny(unsafe_code)]

use super::*;
use crate::economy_type::ExpensesType;
use crate::services::{CommandCost, CommandCostStorage};
use std::cell::Cell;
use std::fmt::Write;
use std::ptr;

// Process-wide rating scratch also belongs to the existing cross-thread test.
// Callback state is local to this fixture thread; no production storage changes.
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static COMPANY: Cell<u8> = const { Cell::new(0) };
    static VALID: Cell<u32> = const { Cell::new(0) };
    static DIRTY: Cell<u32> = const { Cell::new(0) };
    static CLOSEST: Cell<u32> = const { Cell::new(0) };
    static COUNCIL: Cell<u8> = const { Cell::new(0) };
    static ABSENT: Cell<bool> = const { Cell::new(false) };
    static OWNER: Cell<*mut State> = const { Cell::new(ptr::null_mut()) };
    /// The corpus's 64 by 64 map, whose tile 129 is a house unless the town is absent.
    static TILES: Cell<*mut crate::map_func::BaseTileLayout> = const { Cell::new(ptr::null_mut()) };
}
extern "C" fn valid(company: u8) -> bool {
    VALID.set(VALID.get() + 1);
    company == 0 || company == 4
}
extern "C" fn dirty(town: u32) {
    assert_eq!(town, 17);
    DIRTY.set(DIRTY.get() + 1);
}
extern "C" fn unused_random(_: *mut std::ffi::c_void) -> u32 {
    unreachable!()
}
extern "C" fn company() -> u8 {
    COMPANY.get()
}
extern "C" fn town_index(_: *const crate::town_type::TownHandle) -> u16 {
    17
}
/// `CalcClosestTownFromTile`'s town count, which `ClosestTownFromTile` calls once on
/// the absent town's clear tile: one of its two counted calls.
extern "C" fn no_towns() -> usize {
    CLOSEST.set(CLOSEST.get() + 1);
    0
}
/// `Town::GetByTile`'s town index, which `ClosestTownFromTile` calls once on the
/// house tile: the other of its two counted calls.
extern "C" fn index(tile: u32) -> u16 {
    assert_eq!(tile, 129);
    CLOSEST.set(CLOSEST.get() + 1);
    17
}
extern "C" fn by_id(id: u32) -> *mut crate::town_type::TownHandle {
    assert_eq!(id, 17);
    assert!(!ABSENT.get());
    OWNER.get().cast()
}
extern "C" fn owner(town: *const crate::town_type::TownHandle) -> *mut State {
    assert_eq!(town.cast_mut().cast::<State>(), OWNER.get());
    OWNER.get()
}
fn shared() -> Services {
    let mut services = crate::services::fixture(ptr::null_mut(), unused_random);
    services.company_valid = valid;
    services.current_company = company;
    services.town_count = no_towns;
    services.town_index = index;
    services.town_by_id = by_id;
    services.town_owner = owner;
    services.map = crate::map_func::fixture::statics();
    // The authority cases' tolerance cell and the default 20-tile authority distance.
    services.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
        town_council_tolerance: COUNCIL.with(Cell::as_ptr),
        dist_local_authority: Box::leak(Box::new(20_u8)),
        ..crate::settings_type::SettingAddresses::NULL
    }));
    services
}
extern "C" fn unexpected_map_log_x() -> u32 {
    unreachable!("unexpected Leaves::map_log_x")
}
extern "C" fn unexpected_generating_world() -> bool {
    unreachable!("unexpected Leaves::generating_world")
}
extern "C" fn unexpected_climate() -> u8 {
    unreachable!("unexpected Leaves::climate")
}
extern "C" fn unexpected_road_info(_: u8) -> RoadChoice {
    unreachable!("unexpected Leaves::road_info")
}
extern "C" fn unexpected_dirty_town(_: u32) {
    unreachable!("unexpected Leaves::dirty_town")
}
extern "C" fn unexpected_terraform_price() -> i64 {
    unreachable!("unexpected Leaves::terraform_price")
}
extern "C" fn unexpected_set_road_town(_: u32, _: u32) {
    unreachable!("unexpected Leaves::set_road_town")
}
extern "C" fn unexpected_exchange_company(_: u32) -> u32 {
    unreachable!("unexpected Leaves::exchange_company")
}
extern "C" fn unexpected_make_house(_: u32, _: u32, _: u32, _: u32) {
    unreachable!("unexpected Leaves::make_house")
}
extern "C" fn unexpected_update_virt(_: *mut crate::town_type::TownHandle) {
    unreachable!("unexpected Leaves::update_virt")
}
extern "C" fn unexpected_build_bridge(_: u32, _: u32, _: u32, _: u32, _: u32) -> bool {
    unreachable!("unexpected Leaves::build_bridge")
}
extern "C" fn unexpected_build_tunnel(_: u32, _: u32, _: u32) -> bool {
    unreachable!("unexpected Leaves::build_tunnel")
}
fn leaves() -> Leaves {
    Leaves {
        shared: std::ptr::null(),
        map_log_x: unexpected_map_log_x,
        environment: crate::services::EnvironmentServices {
            editor: unexpected_generating_world,
            freeform_edges: unexpected_generating_world,
        },
        climate: unexpected_climate,
        road_info: unexpected_road_info,
        dirty_authority: dirty,
        dirty_town: unexpected_dirty_town,
        terraform_price: unexpected_terraform_price,
        set_road_town: unexpected_set_road_town,
        exchange_company: unexpected_exchange_company,
        make_house: unexpected_make_house,
        update_virt: unexpected_update_virt,
        build_bridge: unexpected_build_bridge,
        build_tunnel: unexpected_build_tunnel,
        houses: ptr::null(),
    }
}

/// Compare regenerated `"<kind> <inputs> <outputs>"` rows with the kind's oracle section,
/// which stores only the outputs; the input field counts are the header's.
fn check_rows(kind: char, actual: &[String], count: usize) {
    let inputs = match kind {
        'H' => 4,
        'R' => 8,
        'Z' => 1,
        'A' => 9,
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
    let mut town = State::default();
    let mut rows = Vec::new();
    for houses in (0..=100).chain([1000, 10000, 0x100_0000, 0x7fff_ffff, 0x8000_0000, u32::MAX]) {
        town.simulation.num_houses = houses;
        // SAFETY: Live local canonical owner, no callbacks.
        unsafe {
            update_town_radius(&raw mut town);
        }
        let mut row = format!("Z {houses}");
        for value in town.simulation.radius {
            write!(row, " {value}").unwrap();
        }
        rows.push(row);
    }
    check_rows('Z', &rows, 107);
}
#[test]
#[expect(
    unsafe_code,
    reason = "calls openttd_rust_town_percent_transported on a live supplied-history record"
)]
fn percent_transported_matches_original_policy_corpus() {
    let mut rows = Vec::new();
    for production in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
        for transported in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
            let history = SuppliedHistory {
                production,
                transported,
            };
            // SAFETY: Live typed supplied-history record.
            let result = unsafe { openttd_rust_town_percent_transported(&raw const history) };
            rows.push(format!("P {production} {transported} {result}"));
        }
    }
    check_rows('P', &rows, 36);
}
struct Ratings {
    town: Box<State>,
    leaves: Leaves,
    shared: Services,
    rows: Vec<String>,
    depth: u32,
}
impl Ratings {
    fn new() -> Self {
        Self {
            town: Box::default(),
            leaves: leaves(),
            shared: shared(),
            rows: Vec::new(),
            depth: 0,
        }
    }
    fn reset(&mut self, initial: i16) {
        self.town.simulation.ratings.fill(initial);
        self.town.simulation.have_ratings = 0;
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
        reason = "calls openttd_rust_town_change_rating and get_rating with fixture raw pointers"
    )]
    fn change(&mut self, add: i32, maximum: i32, company: u8, flags: [bool; 3]) {
        let [no_modify, bulldozer, null_town] = flags;
        VALID.set(0);
        DIRTY.set(0);
        let state = if null_town {
            ptr::null_mut()
        } else {
            &raw mut *self.town
        };
        let _cheats = crate::cheat::TestCheats::magic_bulldozer(bulldozer);
        // SAFETY: Local owner/tables live throughout; 42 models the single native
        // shell address, deliberately stable across canonical owner replacement.
        unsafe {
            openttd_rust_town_change_rating(
                &raw const self.leaves,
                &raw const self.shared,
                state,
                17,
                42,
                company,
                add,
                maximum,
                if no_modify {
                    DoCommandFlags::from_element(DoCommandFlag::NoModifyTownRating).base()
                } else {
                    0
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
            self.town.simulation.have_ratings
        );
        for value in self.town.simulation.ratings {
            write!(row, " {value}").unwrap();
        }
        let rating = if company == 0 || company == 4 {
            // SAFETY: Only the original fixture's two valid companies read ratings.
            unsafe {
                get_rating(
                    &raw const *self.town,
                    std::ptr::without_provenance(42),
                    CompanyID::from_base(company),
                )
            }
        } else {
            0
        };
        write!(row, " {rating}").unwrap();
        self.rows.push(row);
    }
}
#[test]
fn ratings_match_original_policy_corpus() {
    let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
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
    // Replace the canonical owner allocation while retaining its native shell key.
    drop(std::mem::take(&mut r.town));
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
#[repr(C)]
#[derive(Default)]
struct Cost {
    ok: bool,
    error: u32,
    parameter: u64,
}
#[expect(
    unsafe_code,
    reason = "writes the fixture Cost outcome through the out raw pointer"
)]
extern "C" fn zero(out: *mut crate::services::CommandCost) {
    // SAFETY: Stack-owned typed result passed synchronously to the real entry.
    unsafe {
        *out.cast::<Cost>() = Cost {
            ok: true,
            ..Cost::default()
        };
    }
}
#[expect(
    unsafe_code,
    reason = "writes the fixture Cost error outcome through the out raw pointer"
)]
extern "C" fn error(out: *mut crate::services::CommandCost, error: u32, parameter: u64) {
    /* Both authority entries fail only with the local authority's refusal. The policy
     * oracle records it as its reference fixture's token 19, so the raw ID is checked
     * before it is written as that token. */
    assert_eq!(
        error,
        STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base()
    );
    let error = 19;
    // SAFETY: Same typed result lifetime as zero.
    unsafe {
        *out.cast::<Cost>() = Cost {
            ok: false,
            error,
            parameter,
        };
    }
}
fn costs() -> crate::services::CommandCostServices {
    extern "C" fn unexpected_construct(_: *mut CommandCostStorage) -> *mut CommandCost {
        unreachable!("unexpected CommandCostServices::construct")
    }
    extern "C" fn unexpected_destroy(_: *mut CommandCost) {
        unreachable!("unexpected CommandCostServices::destroy")
    }
    extern "C" fn unexpected_error(_: *mut CommandCost, _: u32) {
        unreachable!("unexpected CommandCostServices::error")
    }
    extern "C" fn unexpected_expense_money(_: *mut CommandCost, _: u8, _: i64) {
        unreachable!("unexpected CommandCostServices::expense_money")
    }
    extern "C" fn unexpected_error_extra(_: *mut CommandCost, _: u32, _: u32) {
        unreachable!("unexpected CommandCostServices::error_extra")
    }
    extern "C" fn unexpected_add(_: *mut CommandCost, _: *mut CommandCost) {
        unreachable!("unexpected CommandCostServices::add")
    }
    extern "C" fn unexpected_move_cost(_: *mut CommandCost, _: *mut CommandCost) {
        unreachable!("unexpected CommandCostServices::move_cost")
    }
    extern "C" fn unexpected_amount(_: *mut CommandCost, _: i64) {
        unreachable!("unexpected CommandCostServices::amount")
    }
    extern "C" fn unexpected_success(_: *const CommandCost) -> bool {
        unreachable!("unexpected CommandCostServices::success")
    }
    extern "C" fn unexpected_error_message(_: *const CommandCost) -> u32 {
        unreachable!("unexpected CommandCostServices::error_message")
    }
    extern "C" fn unexpected_money(_: *const CommandCost) -> i64 {
        unreachable!("unexpected CommandCostServices::money")
    }
    extern "C" fn unexpected_expense(_: *const CommandCost) -> ExpensesType {
        unreachable!("unexpected CommandCostServices::expense")
    }
    extern "C" fn unexpected_make_error(_: *mut CommandCost, _: u32) {
        unreachable!("unexpected CommandCostServices::make_error")
    }
    extern "C" fn unexpected_encode_owned_by(
        _: *mut CommandCost,
        _: crate::company_type::Owner,
        _: crate::tile_type::TileIndex,
    ) {
        unreachable!("unexpected CommandCostServices::encode_owned_by")
    }
    extern "C" fn unexpected_error_owner(_: *mut CommandCost, _: crate::company_type::Owner) {
        unreachable!("unexpected CommandCostServices::error_owner")
    }
    crate::services::CommandCostServices {
        construct: unexpected_construct,
        destroy: unexpected_destroy,
        zero,
        error: unexpected_error,
        expense_money: unexpected_expense_money,
        error_extra: unexpected_error_extra,
        error_param: error,
        add: unexpected_add,
        move_cost: unexpected_move_cost,
        amount: unexpected_amount,
        success: unexpected_success,
        error_message: unexpected_error_message,
        money: unexpected_money,
        expense: unexpected_expense,
        make_error: unexpected_make_error,
        encode_owned_by: unexpected_encode_owned_by,
        error_owner: unexpected_error_owner,
        set_encoded_message: crate::test_tables::unreachable2,
    }
}

#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "dispatches authority station and removal exports with fixture raw pointers"
)]
fn authority_result(
    authority: &AuthorityServices,
    services: &Services,
    costs: &crate::services::CommandCostServices,
    args: (u8, *const crate::town_type::TownHandle, bool),
) -> Cost {
    let (kind, shell, no_test) = args;
    let mut cost = Cost::default();
    let out = (&raw mut cost).cast();
    // SAFETY: Real production dispatch; typed result and immutable tables
    // outlive this call. No reference to the owner crosses a callback.
    unsafe {
        if kind == 2 {
            openttd_rust_town_authority_station(authority, services, costs, out, 129, no_test);
        } else {
            openttd_rust_town_authority_remove(
                authority, services, costs, out, shell, no_test, kind,
            );
        }
    }
    cost
}
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "updates fixture map tile 129 and town ratings and calls openttd_rust_town_change_rating"
)]
fn authority_case(town: *mut State, rows: &mut Vec<String>, case: usize) {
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
    let leaves = leaves();
    let costs = costs();
    let authority = AuthorityServices { town_index };
    COMPANY.set(company);
    COUNCIL.set(council);
    let _cheats = crate::cheat::TestCheats::magic_bulldozer(cheat);
    ABSENT.set(absent);
    // SAFETY: Tile 129 of the test's live 64 by 64 map; no reader is live.
    unsafe {
        (*TILES.get().add(129)).kind = if absent {
            crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4
        } else {
            crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4
        };
    }
    // SAFETY: Serialized local canonical owner; the field borrow ends here.
    unsafe {
        (*town).simulation.ratings.fill(rating);
    }
    if testing {
        set_town_rating_test_mode(&services, true);
        set_town_rating_test_mode(&services, true);
        // SAFETY: Local owner/tables remain live, shell key is the owner address.
        unsafe {
            openttd_rust_town_change_rating(
                &raw const leaves,
                &raw const services,
                town,
                17,
                town as usize,
                company,
                -40000,
                -1000,
                0,
            );
        }
    }
    for kind in 0..3 {
        VALID.set(0);
        CLOSEST.set(0);
        let shell = if absent {
            ptr::null()
        } else {
            town.cast_const().cast()
        };
        let cost = authority_result(&authority, &services, &costs, (kind, shell, no_test));
        rows.push(format!(
            "A {} {company} {council} {} {} {} {rating} {} {kind} {} {} {} {} {}",
            rows.len(),
            u8::from(no_test),
            u8::from(cheat),
            u8::from(absent),
            u8::from(testing),
            u8::from(cost.ok),
            cost.error,
            cost.parameter,
            VALID.get(),
            CLOSEST.get()
        ));
    }
    if testing {
        set_town_rating_test_mode(&services, false);
        set_town_rating_test_mode(&services, false);
    }
}
#[test]
fn authority_matches_original_policy_corpus() {
    let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
    let mut town = State::default();
    OWNER.set(&raw mut town);
    // A 64 by 64 map of houses with assertions off; each case writes tile 129's
    // type, so a lookup of any other tile reaches `index`'s tile check.
    let mut base: Vec<_> = (0..4096)
        .map(|_| crate::map_func::BaseTileLayout {
            kind: crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4,
            height: 0,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let extended: Vec<_> = (0..4096)
        .map(|_| crate::map_func::ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    TILES.set(base.as_mut_ptr());
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: TILES.get(),
            extended: extended.as_ptr(),
            count: 4096,
            assertions: false,
        },
        6,
    );
    let mut rows = Vec::new();
    for case in 0..4992 {
        authority_case(&raw mut town, &mut rows, case);
    }
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: ptr::null(),
            extended: ptr::null(),
            count: 0,
            assertions: false,
        },
        6,
    );
    TILES.set(ptr::null_mut());
    OWNER.set(ptr::null_mut());
    check_rows('A', &rows, 14976);
}
