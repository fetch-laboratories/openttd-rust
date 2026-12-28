/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The company and economy bodies against `company_cmd.cpp`, `economy.cpp` and `misc_cmd.cpp`.

/// The event record the native factory reads, written field by field from the original's
/// event arguments (`src/rust/services.cpp`'s factory: `company`, `other_company`, `value`),
/// so no expectation goes through the constructor it checks.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
fn company_event(
    r#type: crate::script_event::ScriptEventType,
    company: u8,
    other_company: u8,
    value: i64,
) -> crate::script_event_types::ScriptEvent {
    crate::script_event_types::ScriptEvent {
        company,
        other_company,
        value,
        ..crate::script_event_types::ScriptEvent::of(r#type)
    }
}

/// The five financial commands against the original's recorded observations.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod financial_command_tests {
    use crate::company::*;
    use crate::table::strings::{STR_INCOME_FLOAT_COST, STR_INCOME_FLOAT_INCOME};
    use std::cell::{Cell, RefCell};

    const MONEY: [i64; 7] = [i64::MIN, -1, 0, 9_999, 10_000, 30_000_000, i64::MAX];
    const LOANS: [i64; 4] = [0, 100_000, 300_000, i64::MAX];
    const AMOUNTS: [i64; 9] = [
        i64::MIN,
        -1,
        0,
        9_999,
        10_000,
        10_001,
        20_000_001,
        2_000_000_001,
        i64::MAX,
    ];
    const VARIANTS: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 255];

    /// The probe's `CommandCost`: its error enumerator (1 `CMD_ERROR`, then the four
    /// messages in `Error` order), cost, expense (255 `INVALID_EXPENSES`) and parameter.
    #[derive(Clone, Copy)]
    struct Recorded {
        error: i64,
        cost: i64,
        expense: u8,
        param: i64,
    }
    const CLEAR: Recorded = Recorded {
        error: 0,
        cost: 0,
        expense: ExpensesType::INVALID_EXPENSES.to_underlying(),
        param: 0,
    };
    fn of(out: *mut CommandCost) -> &'static mut Recorded {
        // SAFETY: Every result is the test's own `Recorded`, with no other live borrow.
        unsafe { &mut *out.cast::<Recorded>() }
    }
    fn code(message: u32) -> i64 {
        match message {
            m if m == crate::strings_type::StringID::INVALID_STRING_ID.base() => 1,
            m if m == STR_ERROR_MAXIMUM_PERMITTED_LOAN.base() => 2,
            m if m == STR_ERROR_LOAN_ALREADY_REPAID.base() => 3,
            m if m == STR_ERROR_CURRENCY_REQUIRED.base() => 4,
            m if m == STR_ERROR_INSUFFICIENT_FUNDS.base() => 5,
            m => panic!("unexpected error message {m}"),
        }
    }
    extern "C" fn zero(out: *mut CommandCost) {
        *of(out) = CLEAR;
    }
    extern "C" fn error(out: *mut CommandCost, message: u32) {
        *of(out) = Recorded {
            error: code(message),
            ..CLEAR
        };
    }
    extern "C" fn error_param(out: *mut CommandCost, message: u32, param: u64) {
        *of(out) = Recorded {
            error: code(message),
            param: param as i64,
            ..CLEAR
        };
    }
    extern "C" fn expense_money(out: *mut CommandCost, expense: u8, cost: i64) {
        *of(out) = Recorded {
            cost,
            expense,
            ..CLEAR
        };
    }
    const COSTS: CommandCostServices = CommandCostServices {
        error,
        error_param,
        expense_money,
        zero,
        ..crate::test_tables::COMMAND_COSTS
    };

    thread_local! {
        static OWNERS: Cell<[*mut Finances; 3]> = const { Cell::new([std::ptr::null_mut(); 3]) };
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
        static TRACE: RefCell<Vec<[i64; 3]>> = const { RefCell::new(Vec::new()) };
    }

    fn record(entry: [i64; 3]) {
        TRACE.with_borrow_mut(|t| t.push(entry));
    }
    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }
    /// The trace of the companies whose windows were invalidated.
    fn trace_invalidated() {
        for id in crate::company_func::testing::take_dirty_finances() {
            record([3, i64::from(id), 0]);
        }
    }
    /// The trace of the text that `ShowCostOrIncomeAnimation` shows for `cost`, or none for a
    /// cost of zero, at the flat map's tile 1.
    fn trace_animation(cost: i64) {
        let shown: Vec<_> = crate::texteff::testing::take()
            .into_iter()
            .map(|te| (te.position, te.msg))
            .collect();
        let (string, amount) = if cost < 0 {
            (STR_INCOME_FLOAT_INCOME, cost.saturating_neg())
        } else {
            (STR_INCOME_FLOAT_COST, cost)
        };
        let pt = crate::landscape::remap_coords(16, 0, 0);
        let msg = crate::strings_func::get_encoded_string(
            string,
            &[crate::strings_type::StringParameterData::Integer(
                amount.cast_unsigned(),
            )],
        );
        if cost == 0 {
            assert_eq!(shown, []);
        } else {
            assert_eq!(shown, [((pt.x, pt.y), msg)]);
        }
        record([53, 1, cost]);
    }
    /// The probe's `NetworkTextMessage` records the destination name's number and the amount.
    fn message(effect: &crate::news_func::testing::Effect) {
        // The source's name, the amount and the destination's name.
        if let crate::news_func::testing::Effect::NetworkAddChatMessage(_, _, message) = effect {
            let text = String::from_utf8(message.clone()).unwrap();
            let dest = text.rsplit(':').next().unwrap().parse::<i64>().unwrap();
            let amount = text.split(',').nth(1).unwrap().parse::<i64>().unwrap();
            trace_invalidated();
            record([52, dest, amount]);
        }
    }
    thread_local! {
        /// The thread's company pool, which holds companies 0 to 2 while a run lasts.
        static POOL: Cell<*mut crate::test_kit::TestCompanies> = Cell::new(crate::test_kit::TestCompanies::new().leak());
        /// The finance and identity tables over the pool.
        static TABLES: (&'static FinanceServices, &'static crate::company_identity::Services) = {
            // SAFETY: The thread's leaked pool.
            let slot = unsafe { &*POOL.get() }.slot();
            (
                leak(FinanceServices {
                    networking,
                    pool: slot,
                }),
                leak(crate::company_identity::Services {
                    pool: slot,
                    ..crate::test_tables::COMPANY_IDENTITY
                }),
            )
        };
    }
    /// The thread's company pool.
    fn pool() -> &'static mut crate::test_kit::TestCompanies {
        // SAFETY: The thread's leaked pool, borrowed for one call at a time.
        unsafe { &mut *POOL.get() }
    }
    fn finance() -> &'static FinanceServices {
        TABLES.with(|t| t.0)
    }
    fn identity() -> &'static crate::company_identity::Services {
        TABLES.with(|t| t.1)
    }
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        identity()
    }
    use crate::test_kit::leak;
    /// The company table, with the settings `give_money` and `infinite_money`.
    fn services(give_money: bool, infinite_money: bool) -> Services {
        settings_game().economy.give_money.set(give_money);
        settings_game()
            .difficulty
            .infinite_money
            .set(infinite_money);
        let shared = leak(crate::services::Services {
            company_identity,
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        });
        Services {
            cost: &COSTS,
            finance: finance(),
            identity: identity(),
            shared,
            ..crate::test_tables::COMPANY
        }
    }

    struct Run {
        old_max_loan: i64,
    }
    impl Run {
        fn start() -> Self {
            crate::network_internal::testing::installed();
            crate::viewport::testing::bind();
            crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
            assert!(OWNERS.get().iter().all(|p| p.is_null()));
            OWNERS.set(std::array::from_fn(|id| {
                pool()
                    .add(CompanyID::from_base(id as u8), |_| {})
                    .finances()
            }));
            // A flat 64x64 map of clear tiles for `GetTilePixelZ` of the animation tile.
            crate::map_func::fixture::install(6, 4096, 4096, true, |_, _| {});
            crate::news_func::testing::take();
            crate::news_func::testing::observe(Some(message));
            let old_max_loan = read_field!(super::super::economy(), max_loan);
            write_field!(super::super::economy(), max_loan, 300_000);
            Self { old_max_loan }
        }
    }
    impl Drop for Run {
        fn drop(&mut self) {
            crate::news_func::testing::observe(None);
            crate::news_func::testing::take();
            OWNERS.set([std::ptr::null_mut(); 3]);
            for id in 0..3 {
                pool().remove(CompanyID::from_base(id));
            }
            TRACE.with_borrow_mut(Vec::clear);
            write_field!(super::super::economy(), max_loan, self.old_max_loan);
        }
    }

    struct Case {
        op: u8,
        execute: bool,
        money: i64,
        loan: i64,
        amount: i64,
    }
    impl Case {
        /// Row `index` of the original's nested op, execute, money, loan and amount loops.
        fn from_index(index: usize) -> Self {
            Self {
                op: 21 + (index / 504) as u8,
                execute: !(index / 252).is_multiple_of(2),
                money: MONEY[(index / 36) % 7],
                loan: LOANS[(index / 9) % 4],
                amount: AMOUNTS[index % 9],
            }
        }

        fn reset(&self, variant: u8) {
            set_current_company(CompanyID::from_base(if self.op >= 24 && variant != 0 {
                Owner::OWNER_DEITY.base()
            } else {
                0
            }));
            NETWORKING.set(variant == 12);
            TRACE.with_borrow_mut(Vec::clear);
            for owner in OWNERS.get() {
                // SAFETY: Finances holds only zero-valid scalars and arrays; the owner is
                // exclusive and no command runs until every reset finishes.
                unsafe { owner.write(std::mem::zeroed()) };
                write_field!(owner, money, self.money);
                write_field!(owner, current_loan, self.loan);
                write_field!(
                    owner,
                    max_loan,
                    if variant == 2 {
                        MAX_LOAN_LIMIT
                    } else {
                        crate::company_base::COMPANY_MAX_LOAN_DEFAULT
                    }
                );
            }
        }

        fn invoke(&self, variant: u8) -> Recorded {
            let s = services(variant != 13, variant == 3);
            let id = if (self.op == 21 || self.op >= 24) && variant == 255 {
                255
            } else {
                1
            };
            let flags = if self.execute {
                DoCommandFlags::from_element(DoCommandFlag::Execute)
            } else {
                DoCommandFlags::EMPTY
            };
            let mut result = CLEAR;
            let out = Cost((&raw mut result).cast::<CommandCost>(), s.cost);
            let (amount, company) = (self.amount, CompanyID::from_base(id));
            let cmd = LoanCommand::from_underlying(variant);
            match self.op {
                21 => {
                    let args = CmdGiveMoney {
                        money: amount,
                        dest_company: company,
                    };
                    cmd_give_money(&s, out, flags, args);
                }
                22 => cmd_increase_loan(&s, out, flags, CmdIncreaseLoan { cmd, amount }),
                23 => cmd_decrease_loan(&s, out, flags, CmdDecreaseLoan { cmd, amount }),
                24 => cmd_set_company_max_loan(
                    &s,
                    out,
                    flags,
                    CmdSetCompanyMaxLoan { company, amount },
                ),
                25 => {
                    let args = CmdChangeBankBalance {
                        tile: TileIndex::from_base(u32::from(variant % 2)),
                        delta: amount,
                        company,
                        expenses_type: ExpensesType::from_underlying(if variant == 14 {
                            0
                        } else {
                            variant
                        }),
                    };
                    cmd_change_bank_balance(&s, out, flags, args);
                }
                _ => unreachable!(),
            }
            // The animation of a changed balance is over tile 1, not over tile 0.
            if self.op == 25
                && self.execute
                && result.error == CLEAR.error
                && !variant.is_multiple_of(2)
            {
                trace_invalidated();
                trace_animation(super::super::neg(self.amount));
            }
            trace_invalidated();
            assert_eq!(crate::texteff::testing::take(), []);
            result
        }
    }

    fn observation(result: Recorded) -> Vec<i64> {
        let mut values = vec![
            result.error,
            result.cost,
            i64::from(result.expense),
            result.param,
            i64::from(current_company().base()),
        ];
        for owner in OWNERS.get() {
            values.extend([
                read_field!(owner, money),
                read_field!(owner, current_loan),
                read_field!(owner, max_loan),
                read_field!(owner, cur_economy.income),
                read_field!(owner, cur_economy.expenses),
            ]);
            values.extend(read_field!(owner, yearly_expenses).iter().flatten());
        }
        TRACE.with_borrow(|trace| {
            values.push(trace.len() as i64);
            values.extend(trace.iter().flatten());
        });
        values
    }

    /// Observation field ranges of the oracle's sections, in observation order.
    const SECTIONS: [(&str, usize, Option<usize>); 7] = [
        ("result", 0, Some(5)),
        ("company0", 5, Some(49)),
        ("company1-money", 49, Some(50)),
        ("company1-loan", 50, Some(52)),
        ("company1-finances", 52, Some(93)),
        ("company2", 93, Some(137)),
        ("trace", 137, None),
    ];

    #[test]
    fn all_financial_commands_match_original() {
        let _run = Run::start();
        let mut actual: Vec<Vec<(String, String)>> = vec![Vec::new(); SECTIONS.len()];
        for row in 0..2_520 {
            let case = Case::from_index(row);
            for variant in VARIANTS {
                case.reset(variant);
                let values = observation(case.invoke(variant));
                let inputs = format!(
                    "op {} execute {} money {} loan {} amount {} variant {variant}",
                    case.op, case.execute, case.money, case.loan, case.amount
                );
                for (stream, &(_, start, end)) in actual.iter_mut().zip(&SECTIONS) {
                    let fields = &values[start..end.unwrap_or(values.len())];
                    let text: Vec<String> = fields.iter().map(i64::to_string).collect();
                    stream.push((inputs.clone(), text.join(" ")));
                }
            }
        }
        let oracle = crate::oracle::parse(include_str!("financial-command-oracle.txt"));
        assert_eq!(oracle.len(), SECTIONS.len());
        for (stream, &(name, _, _)) in actual.into_iter().zip(&SECTIONS) {
            assert_eq!(crate::oracle::check(&oracle, name, stream), 40_320);
        }
    }

    /// `SubtractMoneyFromCompanyFract` resolves the payer with the checked `Company::Get`
    /// (`company_cmd.cpp:326`), never the `GetIfValid` finance lookup.
    #[test]
    fn fract_charge_uses_checked_company_get() {
        let _run = Run::start();
        let finance = finance();
        let owner = OWNERS.get()[1];
        write_field!(owner, money, 100);
        subtract_money_from_company_fract(
            finance,
            CompanyID::from_base(1),
            0x240,
            ExpensesType::EXPENSES_ROADVEH_RUN,
        );
        assert_eq!(read_field!(owner, money_fraction), 0xC0);
        assert_eq!(read_field!(owner, money), 97);
        trace_invalidated();
        TRACE.with_borrow(|t| assert_eq!(*t, [[3, 1, 0]]));
    }
}

/// Road build, clear and convert price saturation, rounding and independent type masks, with
/// unclassified `NewGRF` masks and extreme prices that the default maps never load.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod road_price_tests {
    use crate::economy_type::Price;
    use crate::road::{road_build_cost, road_clear_cost, road_convert_cost};
    use crate::road_type::RoadType;

    const PR_BUILD_ROAD: Price = Price::PR_BUILD_ROAD;
    const PR_CLEAR_ROAD: Price = Price::PR_CLEAR_ROAD;

    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::road_type::RoadTypes;
    use crate::type_registry::{exchange_roadtypes_road, reset_types, roadtypes};

    #[test]
    fn road_price_saturation_rounding_and_type_masks() {
        // Process-wide scalars, restored below.
        let saved = (price(PR_BUILD_ROAD), price(PR_CLEAR_ROAD));
        reset_types();
        roadtypes(RoadType::ROADTYPE_ROAD).set_cost_multiplier(3);
        roadtypes(RoadType::ROADTYPE_TRAM).set_cost_multiplier(u16::MAX);
        set_price(PR_BUILD_ROAD, 7);
        set_price(PR_CLEAR_ROAD, -27);
        assert_eq!(road_build_cost(RoadType::ROADTYPE_ROAD), 2);
        assert_eq!(road_clear_cost(RoadType::ROADTYPE_ROAD), -27);
        assert_eq!(
            road_convert_cost(RoadType::ROADTYPE_ROAD, RoadType::ROADTYPE_ROAD),
            0
        );
        // Neither road nor tram: the source clear policy still earns removal value.
        exchange_roadtypes_road(RoadTypes::EMPTY);
        assert_eq!(road_clear_cost(RoadType::ROADTYPE_ROAD), -28);
        set_price(PR_BUILD_ROAD, -7);
        assert_eq!(road_build_cost(RoadType::ROADTYPE_ROAD), -3);
        assert_eq!(road_clear_cost(RoadType::ROADTYPE_ROAD), -25);
        set_price(PR_BUILD_ROAD, i64::MAX);
        assert_eq!(
            road_build_cost(RoadType::ROADTYPE_TRAM),
            1_152_921_504_606_846_975
        );
        assert_eq!(
            road_clear_cost(RoadType::ROADTYPE_TRAM),
            -864_691_128_455_135_258
        );
        set_price(PR_BUILD_ROAD, i64::MIN);
        assert_eq!(
            road_build_cost(RoadType::ROADTYPE_TRAM),
            -1_152_921_504_606_846_976
        );
        assert_eq!(
            road_clear_cost(RoadType::ROADTYPE_TRAM),
            864_691_128_455_135_205
        );
        set_price(PR_BUILD_ROAD, saved.0);
        set_price(PR_CLEAR_ROAD, saved.1);
    }
}

/// Company control: the first playable company and its allocation check, service intervals,
/// ownership errors with both original assertions before error selection, and the
/// special-owner takeover mask.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod control_tests {
    use crate::company::*;
    use crate::settings_type::VehicleDefaultSettings;
    use crate::test_tables::{COMMAND_COSTS, COMPANY, COMPANY_IDENTITY, FINANCE, SHARED};
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// The thread's company pool, which records the allocation credit.
        static POOL: Cell<*mut crate::test_kit::TestCompanies> =
            Cell::new(crate::test_kit::TestCompanies::with_assertions().leak());
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    /// The thread's company pool.
    fn pool() -> &'static mut crate::test_kit::TestCompanies {
        // SAFETY: The thread's leaked pool, borrowed for one call at a time.
        unsafe { &mut *POOL.get() }
    }
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
        thread_local! {
            static IDENTITY: &'static crate::company_identity::Services = pool().identity(&COMPANY_IDENTITY);
        }
        IDENTITY.with(|i| *i)
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    fn log(entry: String) {
        ERRORS.with(|e| e.borrow_mut().push(entry));
    }
    extern "C" fn zero(_: *mut crate::services::CommandCost) {
        log("zero".to_owned());
    }
    extern "C" fn error(_: *mut crate::services::CommandCost, message: u32) {
        log(format!("error {message}"));
    }
    extern "C" fn set_encoded_message(
        _: *mut crate::services::CommandCost,
        message: crate::services::ByteSpan,
    ) {
        log(format!(
            "encoded {:?}",
            crate::news_func::testing::bytes(message)
        ));
    }
    /// The log of the owned-by message with these parameters.
    fn encoded(params: &[crate::strings_type::StringParameterData<'_>]) -> String {
        let message = crate::strings_func::get_encoded_string(STR_ERROR_OWNED_BY, params);
        format!("encoded {:?}", message.as_bytes())
    }
    extern "C" fn error_owner(_: *mut crate::services::CommandCost, owner: Owner) {
        log(format!("owner {}", owner.base()));
    }
    use crate::test_kit::leak;
    fn identity() -> crate::company_identity::Services {
        crate::company_identity::Services {
            pool: pool().slot(),
            ..COMPANY_IDENTITY
        }
    }
    fn services() -> Services {
        let shared = leak(crate::services::Services {
            company_identity,
            local_company,
            ..SHARED
        });
        let costs = leak(crate::services::CommandCostServices {
            error,
            error_owner,
            set_encoded_message,
            zero,
            ..COMMAND_COSTS
        });
        Services {
            identity: leak(identity()),
            shared,
            cost: costs,
            ..COMPANY
        }
    }
    /// Company `id` free (`None`), or an AI or not.
    fn set(id: CompanyID, slot: Option<bool>) {
        pool().remove(id);
        if let Some(ai) = slot {
            pool().add(id, |c| c.is_ai = ai);
        }
    }
    fn check(s: &Services, owner: Owner, tile: TileIndex) -> Vec<String> {
        ERRORS.with(|e| e.borrow_mut().clear());
        check_ownership(
            s,
            crate::services::Cost(std::ptr::null_mut(), s.cost),
            owner,
            tile,
        );
        ERRORS.with(|e| e.borrow().clone())
    }

    thread_local! {
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
    }
    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }

    /// "Company economy - special owners have no bankruptcy takeover offer": no current owner
    /// at or above 16 whose bit lies outside the 16-bit offer mask can buy company 1, hostile or
    /// not, whether no offer or every offer bit is set. `BaseBitSet::Test` shifts `1ULL` by the
    /// owner, a count the processor masks to six bits, so an owner whose count modulo 64 is below
    /// 16 tests the mask's own bits and is left out.
    #[test]
    fn special_owners_have_no_takeover_offer() {
        let mut s = services();
        s.finance = leak(FinanceServices {
            networking,
            ..FINANCE
        });
        // Company 1, human, is the only company.
        for id in 0..MAX_COMPANIES {
            set(CompanyID::from_base(id), None);
        }
        set(CompanyID::from_base(1), Some(false));
        let offered = CompanyRef::get(s.identity, CompanyID::from_base(1)).finances();
        NETWORKING.set(true);
        let ownership = crate::tile_owner::Context {
            services: std::ptr::null(),
            cost: std::ptr::null_mut(),
            ret: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
            road: std::ptr::null(),
        };
        for asked in [0, u16::MAX] {
            // SAFETY: The company's leaked record; no call runs while the store lasts.
            unsafe { (*offered).bankrupt_asked = CompanyMask::from_base(asked) };
            for current in (16..=u8::MAX).filter(|current| current % 64 >= 16) {
                set_current_company(CompanyID::from_base(current));
                for hostile in [false, true] {
                    ERRORS.with(|e| e.borrow_mut().clear());
                    cmd_buy_company(
                        &s,
                        &ownership,
                        crate::services::Cost(std::ptr::null_mut(), s.cost),
                        crate::command_type::DoCommandFlags::from_base(0),
                        CmdBuyCompany {
                            target_company: CompanyID::from_base(1),
                            hostile_takeover: hostile,
                        },
                    );
                    assert_eq!(
                        ERRORS.with(|e| e.borrow().clone()),
                        [format!(
                            "error {}",
                            crate::strings_type::StringID::INVALID_STRING_ID.base()
                        )],
                        "asked {asked:#x} current {current} hostile {hostile}"
                    );
                }
            }
        }
        set(CompanyID::from_base(1), None);
    }

    /// The first existing human company wins, then the first free slot, then the first ID.
    #[test]
    fn first_playable_prefers_humans_then_free_slots() {
        let s = services();
        for id in 0..MAX_COMPANIES {
            set(CompanyID::from_base(id), None);
        }
        let descriptor = pool().descriptor();
        // Each selection, with the number of `Company::CanAllocateItem` calls it makes: a
        // human returns before the check; otherwise the check runs once and grants the
        // allocation credit that the caller's `new (vacant) Company` consumes, or refuses it.
        // A check rewrites the credit, which starts at a value no check writes.
        let select = move |checks: u32| {
            // SAFETY: The thread's pool descriptor; no call runs while the access lasts.
            unsafe { (*descriptor).checked = 7 };
            let id = get_first_playable_company_id(&s).base();
            // SAFETY: As above.
            let checked = unsafe { (*descriptor).checked };
            assert_eq!(
                u32::from(checked != 7),
                checks,
                "allocation checks for {id}"
            );
            id
        };
        set(CompanyID::from_base(3), Some(false));
        assert_eq!(select(0), 3, "a human wins before the hole at 0");
        set(CompanyID::from_base(3), Some(true));
        assert_eq!(select(1), 0);
        for id in (0..MAX_COMPANIES).filter(|&id| id != 3) {
            set(CompanyID::from_base(id), Some(true));
        }
        assert_eq!(select(1), CompanyID::Begin.base(), "a full AI pool");
        set(CompanyID::from_base(9), Some(false));
        set(CompanyID::from_base(12), Some(false));
        assert_eq!(select(0), 9);
        set(CompanyID::from_base(1), None);
        assert_eq!(select(0), 9);
        set(CompanyID::from_base(9), Some(true));
        set(CompanyID::from_base(12), Some(true));
        assert_eq!(select(1), 1);
        // The free slot is taken only when the pool grants the allocation.
        // SAFETY: As above.
        unsafe { (*descriptor).max_size = (*descriptor).items };
        assert_eq!(select(1), CompanyID::Begin.base(), "a refused allocation");
        // SAFETY: As above.
        unsafe { (*descriptor).max_size = usize::from(MAX_COMPANIES) };
    }

    /// Each vehicle type reads its own interval field of the company's or, with no company,
    /// the client's defaults, ignoring the percent flag.
    #[test]
    fn service_intervals_read_the_type_field() {
        for percent in [false, true] {
            let company = VehicleDefaultSettings {
                servint_ispercent: percent,
                servint_trains: 0,
                servint_roadveh: 121,
                servint_aircraft: 65535,
                servint_ships: 423,
            };
            let client = VehicleDefaultSettings {
                servint_ispercent: !percent,
                servint_trains: 224,
                servint_roadveh: 0,
                servint_aircraft: 426,
                servint_ships: 65535,
            };
            // Company 2's record holds the company's defaults.
            let company_two = crate::test_kit::TestCompanies::new()
                .leak()
                .add(CompanyID::from_base(2), |c| c.settings.vehicle = company);
            crate::settings_type::settings_client().company.set(
                crate::settings_type::CompanySettings {
                    vehicle: client,
                    ..Default::default()
                },
            );
            for (kind, company_interval, client_interval) in [
                (crate::vehicle_type::VehicleType::VEH_TRAIN, 0, 224),
                (crate::vehicle_type::VehicleType::VEH_ROAD, 121, 0),
                (crate::vehicle_type::VehicleType::VEH_AIRCRAFT, 65535, 426),
                (crate::vehicle_type::VehicleType::VEH_SHIP, 423, 65535),
            ] {
                assert_eq!(
                    company_service_interval(Some(company_two), kind),
                    company_interval
                );
                assert_eq!(company_service_interval(None, kind), client_interval);
            }
        }
    }

    /// The current company owns; another owner fails with the owned-by error, encoded with its
    /// owner only for the local company: the name of a company, or someone.
    #[test]
    fn ownership_errors() {
        use crate::strings_type::StringParameterData::{Empty, Integer};
        use crate::table::strings::{STR_COMPANY_NAME, STR_COMPANY_SOMEONE};
        let s = services();
        set(CompanyID::from_base(3), Some(false));
        let name = [Integer(STR_COMPANY_NAME.base().into()), Integer(3)];
        let someone = [Integer(STR_COMPANY_SOMEONE.base().into()), Empty];
        set_current_company(CompanyID::from_base(0));
        for observer in [0, CompanyID::COMPANY_SPECTATOR.base()] {
            LOCAL.set(observer);
            assert_eq!(
                check(&s, CompanyID::from_base(0), TileIndex::from_base(1)),
                ["zero"]
            );
            for (owner, params) in [
                (CompanyID::from_base(3), name),
                (CompanyID::from_base(4), someone),
                (Owner::OWNER_NONE, someone),
            ] {
                let mut expected = vec![format!("error {}", STR_ERROR_OWNED_BY.base())];
                if observer == 0 {
                    expected.extend([encoded(&params), format!("owner {}", owner.base())]);
                }
                assert_eq!(
                    check(&s, owner, TileIndex::from_base(1)),
                    expected,
                    "observer {observer} owner {}",
                    owner.base()
                );
            }
        }
    }

    /// Each original assertion fails alone before error selection; a town owner gets no error
    /// owner.
    #[test]
    fn ownership_assertions_precede_error_selection() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let s = services();
        set_current_company(CompanyID::from_base(0));
        LOCAL.set(CompanyID::COMPANY_SPECTATOR.base());
        for (owner, tile) in [
            (Owner::OWNER_END, TileIndex::from_base(1)),
            (Owner::OWNER_TOWN, TileIndex::from_base(0)),
        ] {
            crate::services_assert::clear_failures();
            assert_eq!(
                check(&s, owner, tile),
                [format!("error {}", STR_ERROR_OWNED_BY.base())]
            );
            assert_eq!(
                crate::services_assert::failure_count(),
                1,
                "owner {}",
                owner.base()
            );
        }
        LOCAL.set(0);
        // Tile 0 is a house of town 5. The parameters of the message assert the tile again.
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        let tile = TileIndex::from_base(0);
        map.set_tile_type(tile, crate::tile_type::TileType::MP_HOUSE);
        map.set_m2(tile, 5);
        let towns = crate::town::record::fixture::TestTowns::new();
        towns.add_at(5, |_| {});
        let s = Services {
            shared: leak(crate::services::Services {
                map: crate::map_func::fixture::statics(),
                ..*s.shared
            }),
            ..s
        };
        crate::services_assert::clear_failures();
        let town = [
            crate::strings_type::StringParameterData::Integer(
                crate::table::strings::STR_TOWN_NAME.base().into(),
            ),
            crate::strings_type::StringParameterData::Integer(5),
        ];
        assert_eq!(
            check(&s, Owner::OWNER_TOWN, tile),
            [
                format!("error {}", STR_ERROR_OWNED_BY.base()),
                encoded(&town),
            ]
        );
        assert_eq!(crate::services_assert::failure_count(), 2);
    }
}

/// Competitor posts return to the caller before each post: `on_tick_companies`' return
/// protocol, driven by a loop of the native caller's form (`while on_tick(..) { Post }`).
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod competitor_tests {
    use crate::company::*;
    use crate::test_tables::{COMPANY, COMPANY_IDENTITY, FINANCE, SHARED};

    extern "C" fn no() -> bool {
        false
    }
    use crate::test_kit::leak;
    fn services() -> Services {
        crate::settings_type::settings_client()
            .network
            .max_companies
            .set(15);
        let shared = leak(SHARED);
        Services {
            shared,
            finance: leak(FinanceServices {
                networking: no,
                ..FINANCE
            }),
            identity: leak(crate::company_identity::Services {
                pool: crate::test_kit::no_company_pool(),
                ..COMPANY_IDENTITY
            }),
            ..COMPANY
        }
    }

    #[test]
    fn competitor_posts_return_before_each_post() {
        let s = services();
        let saved_mode = crate::session::game_mode();
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        for change_limit in [false, true] {
            NEW_COMPETITOR_TIMEOUT.abort();
            // SAFETY: The process-wide tick cursor, which the process's one test reaches.
            let cursor = unsafe { *openttd_rust_company_tick() };
            settings_game().difficulty.max_no_competitors.set(2);
            settings_game().difficulty.competitors_interval.set(0);
            // The timeout draws once from OWNER_NONE's script state: seeded [0x01234567,
            // 0x89ABCDEF], `Randomizer::Next` gives 0xE02468AB, which scales to 4859 of the
            // 22200 / 4 = 5550 range, so the timeout is 22200 + 4859 - 22200 / 8 = 24284.
            let state = crate::script_object::get_randomizer(Owner::OWNER_NONE);
            // SAFETY: The process-wide state, which the process's one test reaches.
            let saved_state = unsafe { *state };
            // SAFETY: As above.
            unsafe { (*state).state = [0x0123_4567, 0x89AB_CDEF] };
            let mut tick = Tick::default();
            let mut posts = 0;
            while on_tick_companies(&s, &mut tick) {
                assert!(
                    NEW_COMPETITOR_TIMEOUT.has_fired(),
                    "the caller posts before the timeout"
                );
                posts += 1;
                if change_limit {
                    settings_game().difficulty.max_no_competitors.set(1);
                }
            }
            assert_eq!(posts, if change_limit { 1 } else { 2 });
            // The competitor timeout reads the same settings and game mode in place.
            settings_game().difficulty.competitors_interval.set(1);
            settings_game().difficulty.max_no_competitors.set(1);
            assert!(new_competitor_timeout(&s));
            settings_game().difficulty.max_no_competitors.set(0);
            assert!(!new_competitor_timeout(&s));
            settings_game().difficulty.max_no_competitors.set(1);
            settings_game().difficulty.competitors_interval.set(0);
            assert!(!new_competitor_timeout(&s));
            assert!(!NEW_COMPETITOR_TIMEOUT.has_fired());
            // SAFETY: As above.
            let period = unsafe { NEW_COMPETITOR_TIMEOUT.period_value().read() };
            assert_eq!(period, 24_284);
            // SAFETY: As above.
            assert_eq!(unsafe { (*state).state }, [0x225A_849F, 0xE024_68AB]);
            // SAFETY: As above.
            unsafe { *state = saved_state };
            // SAFETY: As above.
            assert_eq!(
                unsafe { *openttd_rust_company_tick() },
                (cursor + 1) % u32::from(MAX_COMPANIES)
            );
        }
        crate::session::set_game_mode(saved_mode);
    }
}

/// The callbacks of a command table that posts `CMD_COMPANY_CTRL`.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod control_tables {
    /// `CMD_COMPANY_CTRL`'s traits (`company_cmd.h`): `{Spectator, ClientID, NoEst}`,
    /// `ServerSetting`.
    pub(super) extern "C" fn control_flags(cmd: u8) -> u16 {
        use crate::command_type::{CommandFlag, CommandFlags};
        assert_eq!(
            cmd,
            crate::command_type::Commands::CMD_COMPANY_CTRL.to_underlying()
        );
        CommandFlags::from_element(CommandFlag::Spectator)
            .with(CommandFlags::from_element(CommandFlag::ClientID))
            .with(CommandFlags::from_element(CommandFlag::NoEst))
            .base()
    }
    pub(super) extern "C" fn control_type(cmd: u8) -> u8 {
        assert_eq!(
            cmd,
            crate::command_type::Commands::CMD_COMPANY_CTRL.to_underlying()
        );
        crate::command_type::CommandType::ServerSetting.to_underlying()
    }
    pub(super) extern "C" fn control_valid(cmd: u8) -> bool {
        cmd < crate::command_type::Commands::CMD_END.to_underlying()
    }
    /// The owner scratch's tables: no tile changes owner in the fixture's world.
    pub(super) extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices
    {
        const TILES: crate::landscape_cmd::TileServices = crate::landscape_cmd::TileServices {
            owners: &crate::tile_owner::Services::TEST_TABLE,
            ..crate::test_tables::LANDSCAPE_TILES
        };
        const TABLE: crate::landscape_cmd::LandscapeServices =
            crate::landscape_cmd::LandscapeServices {
                tile_procs: &TILES,
                ..crate::test_tables::LANDSCAPE
            };
        &TABLE
    }
    pub(super) extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices {
        &crate::road_cmd::RoadCommandServices::TEST_TABLE
    }
}

/// Company startup and control continuations: the AI startup continuation and abandoned
/// frames, and a network client's local switch before the face and settings sync. Company 2
/// is the slot every allocation takes.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod startup_tests {
    use crate::command_type::Commands;
    use crate::company::*;
    use crate::news_func::testing::Effect;
    use crate::test_tables::{
        COMMAND_COSTS, COMMAND_POST, COMPANY, COMPANY_IDENTITY, ENGINE, FINANCE, MOVEMENT,
        NETWORK_COMMAND, NETWORK_FRAME, OBJECTIVES, SHARED, TYPE_AVAILABILITY,
    };
    use std::cell::{Cell, RefCell};

    const ID: u8 = 2;
    thread_local! {
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        /// The company pool, which holds company 2 once allocated.
        static POOL: Cell<*mut crate::test_kit::TestCompanies> =
            Cell::new(crate::test_kit::TestCompanies::new().leak());
        /// Company 2's finances once allocated.
        static FINANCES: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
        /// The identity table over the pool.
        static IDENTITY: Cell<*const crate::company_identity::Services> = const { Cell::new(std::ptr::null()) };
        static COLOURED: Cell<Option<crate::vehicle::VehicleRef>> = const { Cell::new(None) };
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
        static SERVER: Cell<bool> = const { Cell::new(false) };
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static NETWORK: Cell<*const crate::network_command::Services> = const { Cell::new(std::ptr::null()) };
        static FRAME: Cell<*const crate::network_frame::Services> = const { Cell::new(std::ptr::null()) };
        static ENGINES: Cell<*const crate::engine::Services> = const { Cell::new(std::ptr::null()) };
    }
    fn trace(entry: impl Into<String>) {
        TRACE.with(|t| t.borrow_mut().push(entry.into()));
    }
    fn traced() -> Vec<String> {
        TRACE.with(|t| t.borrow().clone())
    }
    /// Trace each recorded window call and script event as it is made: `chat` for
    /// `SetLocalCompany`'s team chat invalidation, which still sees the spectator as local and
    /// current company, `classes` for a class invalidation, `windows` for the others.
    fn window_call(effect: &crate::window_func::testing::Effect) {
        use crate::window_func::testing::Effect;
        let entry = match *effect {
            Effect::InvalidateWindowData(WindowClass::WC_SEND_NETWORK_MSG, number, data, false)
                if number == WindowNumber::from(crate::network_type::DestType::DESTTYPE_TEAM)
                    && data == i32::from(CompanyID::COMPANY_SPECTATOR.base()) =>
            {
                assert_eq!(
                    (LOCAL.get(), current_company().base()),
                    (
                        CompanyID::COMPANY_SPECTATOR.base(),
                        CompanyID::COMPANY_SPECTATOR.base()
                    )
                );
                "chat"
            }
            Effect::CloseConstructionWindows => "construction",
            Effect::InvalidateWindowClassesData(..) => "classes",
            _ => "window",
        };
        trace(entry);
    }
    fn news_call(effect: &Effect) {
        if let Effect::ScriptEventNew(event) = effect {
            assert_eq!(
                *event,
                super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_NEW,
                    ID,
                    0,
                    0
                )
            );
            trace("event");
        }
    }
    fn handle() -> *mut OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(ID) + 1)
    }
    /// The company pool.
    fn pool() -> &'static mut crate::test_kit::TestCompanies {
        // SAFETY: The thread's leaked pool, borrowed for one call at a time.
        unsafe { &mut *POOL.get() }
    }
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        IDENTITY.get()
    }
    extern "C" fn legend() {
        trace("legend");
    }
    extern "C" fn network_command() -> &'static crate::network_command::Services {
        // SAFETY: As above.
        unsafe { &*NETWORK.get() }
    }
    extern "C" fn network_frame() -> &'static crate::network_frame::Services {
        // SAFETY: As above.
        unsafe { &*FRAME.get() }
    }
    extern "C" fn objectives() -> &'static crate::objectives::Services {
        &OBJECTIVES
    }
    extern "C" fn engines() -> *const crate::engine::Services {
        ENGINES.get()
    }
    extern "C" fn type_availability() -> *const crate::type_availability::Services {
        // SAFETY: Leaked by `services` for the test process.
        unsafe { (*ENGINES.get()).types }
    }

    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }
    extern "C" fn server() -> bool {
        SERVER.get()
    }
    extern "C" fn not_server() -> bool {
        false
    }
    extern "C" fn local() -> u8 {
        LOCAL.get()
    }
    extern "C" fn set_local(id: u8) {
        LOCAL.set(id);
        trace("local");
    }
    /// `new Company(STR_SV_UNNAMED, is_ai)` at the first free ID, company 2.
    extern "C" fn allocate(index: CompanyID, is_ai: bool) -> *mut crate::company_base::Company {
        assert_eq!(index, CompanyID::Invalid);
        let c = pool().add(CompanyID::from_base(ID), |c| {
            c.name_1 = crate::table::strings::STR_SV_UNNAMED;
            c.is_ai = is_ai;
        });
        FINANCES.set(c.finances());
        trace(format!("allocate, ai {is_ai}"));
        c.record()
    }
    extern "C" fn admin_new(c: *mut OpenTTDCompany) {
        assert_eq!(c, handle());
        trace("admin");
    }
    /// The client's own `engine_renew_money`, no default.
    const CLIENT_RENEW_MONEY: i32 = 70_000;
    /// The colour map the fixture's vehicle holds until `ResetVehicleColourMap`.
    const COLOURED_MAP: crate::gfx_type::PaletteID = 0x305;
    /// The favourite face's command on its way to the server: the packet's company, command and
    /// error message, its arguments (the style, then the bits) and the null callback.
    #[expect(
        unsafe_code,
        reason = "reads the packet and the fixture's live vehicle record"
    )]
    fn queued(
        _: *mut crate::network_tcp::NetworkTCPSocketHandler,
        event: &crate::network_tcp::testing::Event<'_>,
    ) {
        let crate::network_tcp::testing::Event::Queued(p) = event else {
            panic!("no connection closes");
        };
        // SAFETY: The live packet's initialized bytes.
        let packet = unsafe { std::slice::from_raw_parts(p.data, p.size) };
        if packet[4] == Commands::CMD_CHANGE_COMPANY_SETTING.to_underlying() {
            // `SyncCompanySettings` sends the one setting whose client value is no default.
            assert_eq!(packet[3], ID);
            let name = b"engine_renew_money";
            assert!(packet.windows(name.len()).any(|bytes| bytes == name));
            let mut end = CLIENT_RENEW_MONEY.to_le_bytes().to_vec();
            end.push(0);
            assert!(packet.ends_with(&end));
            trace("sync");
            return;
        }
        let vehicle = COLOURED.get().expect("the fixture's vehicle");
        let command = Commands::CMD_SET_COMPANY_MANAGER_FACE.to_underlying();
        let mut expected = vec![ID, command, 0, 0, 0, 8, 0];
        expected.extend(1_u32.to_le_bytes());
        expected.extend(1_048_608_u32.to_le_bytes());
        expected.push(0);
        assert_eq!(packet[3..], expected, "after the size and the type");
        assert_eq!((LOCAL.get(), current_company().base()), (ID, ID));
        // `SetLocalCompany` ends with `ResetVehicleColourMap`: trace a reset seen here, then
        // seed the colour map again.
        // SAFETY: The fixture's vehicle lives for the test process.
        if unsafe { (*vehicle.0.as_ptr()).colourmap } == crate::sprites::PAL_NONE {
            trace("colourmap");
            vehicle.set_colourmap(COLOURED_MAP);
        }
        trace("face");
    }
    extern "C" fn client_game() -> *mut crate::network_socket::GameSocket {
        Box::into_raw(Box::new(crate::network_socket::test_socket()))
    }

    use crate::test_kit::leak;
    fn shared() -> &'static crate::services::Services {
        leak(crate::services::Services {
            company_identity,
            local_company: local,
            set_local_company_id: set_local,
            type_availability,
            movement: leak(crate::movement::MovementServices { ..MOVEMENT }),
            ..SHARED
        })
    }
    fn identity(
        shared: &'static crate::services::Services,
    ) -> &'static crate::company_identity::Services {
        let identity = leak(crate::company_identity::Services {
            shared,
            groups: {
                // One vehicle whose colour map `ResetVehicleColourMap` resets.
                let (groups, vehicle) = crate::test_tables::groups_over_one_vehicle(COLOURED_MAP);
                COLOURED.set(Some(vehicle));
                groups
            },
            pool: pool().slot(),
            build_owner_legend: legend,
            ..COMPANY_IDENTITY
        });
        IDENTITY.set(identity);
        identity
    }
    /// The fixture's `FixtureReset`: company services over company 2's record, with the
    /// network leg (`NetworkServerNewCompany`) seeing a non-server company table.
    fn services(network: bool, is_server: bool) -> &'static Services {
        reset();
        crate::gfx_func::testing::watch_screen();
        NETWORKING.set(network);
        SERVER.set(is_server);
        let shared = shared();
        let mut capabilities = crate::engine_capabilities::TEST_TABLE;
        capabilities.pool = leak(crate::test_kit::TestEngines::new()).slot();
        let capabilities = leak(capabilities);
        ENGINES.set(leak(crate::engine::Services {
            capabilities,
            types: leak(crate::type_availability::Services {
                capabilities,
                shared,
                ..TYPE_AVAILABILITY
            }),
            ..ENGINE
        }));
        let s = leak(Services {
            identity: identity(shared),
            shared,
            finance: leak(FinanceServices {
                networking,
                ..FINANCE
            }),
            cost: &COMMAND_COSTS,
            objectives,
            engines,
            network_server: server,
            allocate_company: allocate,
            network_admin_company_new: admin_new,
            ..COMPANY
        });
        // Style 1 with valid bits of its own.
        crate::company_func::set_company_manager_face(b"default/face2:1048608");
        crate::settings_table::SERVICES.exchange(leak(crate::settings_table::Services {
            shared,
            ..crate::test_tables::SETTINGS
        }));
        let client = &crate::settings_type::settings_client().company;
        crate::settings::set_default_company_settings(CompanyID::from_base(ID), client.as_ptr());
        client.set(crate::settings_type::CompanySettings {
            engine_renew_money: CLIENT_RENEW_MONEY.cast_unsigned(),
            ..client.get()
        });
        // `NetworkServerNewCompany` reads the network command's own company table, which is
        // no server.
        let command = leak(crate::network_command::Services {
            company: leak(Services {
                network_server: not_server,
                ..*s
            }),
            network: network_frame,
            ..NETWORK_COMMAND
        });
        NETWORK.set(command);
        crate::network_tcp::testing::observe(queued);
        FRAME.set(leak(crate::network_frame::Services {
            client_game,
            command,
            ..NETWORK_FRAME
        }));
        crate::command_post::bind(leak(crate::command_post::Services {
            command: crate::script_instance::tests::command,
            network: network_command,
            ..COMMAND_POST
        }));
        s
    }
    fn reset() {
        // `GeneratePresidentName` and the renamed events print these two names.
        crate::language::testing::install_strings(&[
            crate::language::testing::numbers(crate::table::strings::STR_COMPANY_NAME, 1),
            crate::language::testing::numbers(crate::table::strings::STR_PRESIDENT_NAME, 1),
        ]);
        crate::news_func::testing::take();
        crate::news_func::testing::observe(Some(news_call));
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window_call));
        TRACE.with(|t| t.borrow_mut().clear());
        set_current_company(CompanyID::from_base(18));
        LOCAL.set(0);
        FINANCES.set(std::ptr::null_mut());
        pool().remove(CompanyID::from_base(ID));
    }
    fn finish() {
        reset();
        crate::news_func::testing::observe(None);
        crate::window_func::testing::observe(None);
    }
    fn ownership() -> crate::tile_owner::Context {
        crate::tile_owner::Context {
            services: std::ptr::null(),
            cost: std::ptr::null_mut(),
            ret: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
            road: std::ptr::null(),
        }
    }
    extern "C" fn zero(_: *mut crate::services::CommandCost) {
        trace("zero");
    }
    const COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        zero,
        ..COMMAND_COSTS
    };
    fn control(s: &Services, cca: CompanyCtrlAction, client: ClientID) {
        assert_eq!(
            cmd_company_ctrl(
                s,
                &ownership(),
                crate::services::Cost(std::ptr::null_mut(), &COSTS),
                std::ptr::null_mut(),
                crate::command_type::DoCommandFlags::from_element(
                    crate::command_type::DoCommandFlag::Execute,
                ),
                CmdCompanyCtrl {
                    cca,
                    company_id: CompanyID::Invalid,
                    reason: crate::company_type::CompanyRemoveReason::CRR_NONE,
                    client_id: client,
                },
            ),
            Ok(())
        );
    }
    fn colour_scope<R>(f: impl FnOnce() -> R) -> R {
        // SAFETY: The process-wide colour cache, which the process's one test reaches.
        let slot =
            unsafe { crate::company_identity::openttd_rust_company_colours().add(usize::from(ID)) };
        // SAFETY: As above.
        let saved = unsafe { slot.read() };
        let result = f();
        // SAFETY: As above.
        unsafe { slot.write(saved) };
        result
    }
    /// Everything `DoStartupNewCompany` does before `AI::StartNew`.
    const STARTED: [&str; 5] = ["allocate, ai true", "window", "window", "window", "legend"];

    /// Arm company 2's AI start: the scripts' company table is this test's, and the running
    /// configuration has an info, so `AI::StartNew` reaches the recording instance leaves.
    #[expect(unsafe_code, reason = "builds the running configuration")]
    fn arm_start(s: &'static Services) -> *mut crate::script_info::Info {
        crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = s);
        crate::script_instance::tests::take();
        let config = crate::ai_config::start(CompanyID::from_base(ID));
        let info = crate::script_config::tests::settings_script(
            41,
            crate::script_info::ScriptInfoKind::AI_INFO,
            b"Starter",
            1,
        );
        // SAFETY: The running configuration, live until the release.
        unsafe { (*config).info = info };
        info
    }
    /// Release company 2's AI and its info, and restore the scripts' default company table.
    fn disarm_start(info: *mut crate::script_info::Info) {
        crate::ai::openttd_rust_ai_release(CompanyID::from_base(ID));
        crate::script_config::tests::free_info_record(info);
        crate::script_instance::tests::take();
        crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = std::ptr::null());
    }

    /// An AI company's startup runs `AI::StartNew`, whose instance leaves run before its
    /// script-window invalidation, then creates the new-company events for the AIs and the
    /// Game Script; a command's AI startup then announces the company and invalidates the
    /// script windows.
    #[test]
    #[expect(unsafe_code, reason = "pops the new AI's queue")]
    fn ai_startup_creates_the_events_after_the_start() {
        colour_scope(|| {
            let s = services(false, false);
            let info = arm_start(s);
            let created = do_startup_new_company(s, std::ptr::null_mut(), true, CompanyID::Invalid);
            assert_eq!(created.map(|c| CompanyRef(c).company()), Ok(handle()));
            assert_eq!(
                crate::script_instance::tests::take(),
                ["ai_new", "ai_initialize", "load_on_stack"]
            );
            assert_eq!(
                current_company().base(),
                18,
                "the start restores the current company"
            );
            // The new-company broadcast skips the new company, whose AI now runs.
            let host = crate::ai::instance(CompanyID::from_base(ID));
            assert!(!host.is_null());
            // SAFETY: The running AI's live host.
            let queued = unsafe { crate::script_host::openttd_rust_script_event_pop(host) };
            assert!(queued.is_null(), "the broadcast skips the new company");
            let mut expected: Vec<String> = STARTED.iter().map(|&e| e.to_owned()).collect();
            expected.extend(["window", "classes", "event", "event"].map(str::to_owned));
            assert_eq!(traced(), expected);
            assert_eq!(
                read_field!(FINANCES.get(), money),
                read_field!(FINANCES.get(), current_loan)
            );
            disarm_start(info);

            let s = services(false, false);
            let info = arm_start(s);
            control(
                s,
                CompanyCtrlAction::CCA_NEW_AI,
                ClientID::INVALID_CLIENT_ID,
            );
            let mut control_expected = vec!["window".to_owned()];
            control_expected.extend(STARTED.iter().map(|&e| e.to_owned()));
            control_expected.extend(
                [
                    "window", "classes", "event", "event", "admin", "classes", "classes",
                    "classes", "zero",
                ]
                .map(str::to_owned),
            );
            assert_eq!(traced(), control_expected);
            disarm_start(info);
            finish();
        });
    }

    thread_local! {
        static COMMAND: Cell<*const crate::services::CommandServices> = const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn command() -> &'static crate::services::CommandServices {
        // SAFETY: Leaked by `posting_services` for the test process.
        unsafe { &*COMMAND.get() }
    }
    /// [`services`] of an offline game whose command table posts `CMD_COMPANY_CTRL` over them.
    fn posting_services() -> &'static Services {
        use super::control_tables::{
            control_flags, control_type, control_valid, landscape_commands, road_commands,
        };
        let s = services(false, false);
        crate::map_func::fixture::install(6, 64 * 64, 64 * 64, true, |_, _| {});
        let shared = leak(crate::services::Services {
            map: crate::map_func::fixture::recording().map,
            road_commands,
            ..*s.shared
        });
        COMMAND.set(leak(crate::services::CommandServices {
            command_flags: control_flags,
            command_type: control_type,
            command_valid: control_valid,
            landscape_commands,
            finance: s.finance,
            shared,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            ..*crate::script_instance::tests::command()
        }));
        crate::command_post::bind(leak(crate::command_post::Services {
            command,
            network: network_command,
            ..COMMAND_POST
        }));
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        s
    }

    /// Undo what a raised start leaves: the company, and the storage mode of the command, which
    /// the exception skipped the end of.
    fn after_a_raise(info: *mut crate::script_info::Info) {
        disarm_start(info);
        pool().remove(CompanyID::from_base(ID));
        crate::newgrf_storage::switch_mode(
            crate::newgrf_storage::PersistentStorageMode::PSM_LEAVE_COMMAND,
            false,
        );
    }

    /// The tick clock posts for the timeout in its session, once: a post that throws leaves the
    /// timeout due, and one that returns fires it.
    #[test]
    fn the_timeout_posts_through_the_session() {
        extern "C" fn script_unwind(_: *mut crate::session::Frame) -> *mut ScriptUnwind {
            std::ptr::null_mut()
        }
        colour_scope(|| {
            let s = posting_services();
            settings_game().difficulty.max_no_competitors.set(1);
            settings_game().difficulty.competitors_interval.set(1);
            let info = arm_start(s);
            let services = crate::session::Services {
                company: s,
                script_unwind,
                ..crate::test_tables::SESSION
            };
            let session = crate::session::Session::new(&services, std::ptr::null_mut());
            NEW_COMPETITOR_TIMEOUT.reset(TPeriod::new(Priority::COMPETITOR_TIMEOUT, 2));
            let elapse = || {
                let result = crate::timer_game_tick::elapsed(&session, 1, std::ptr::null_mut());
                let started = crate::company_base::is_valid_id(s, CompanyID::from_base(ID));
                (result, started, NEW_COMPETITOR_TIMEOUT.has_fired())
            };
            assert_eq!(elapse(), (Ok(()), false, false));
            crate::script_instance::tests::raise("ai_initialize");
            assert_eq!(elapse(), (Err(()), true, false), "the start raises");
            after_a_raise(info);

            let info = arm_start(s);
            assert_eq!(elapse(), (Ok(()), true, true));
            assert_eq!(elapse(), (Ok(()), true, true));
            disarm_start(info);
            finish();
        });
    }

    /// `start_ai` whose AI raises has thrown: what follows it in its line does not run.
    #[test]
    fn a_raised_start_ai_ends_its_line() {
        colour_scope(|| {
            let s = posting_services();
            crate::console_cmds::iconsole_std_lib_register();
            crate::console::alias_register(b"both", b"start_ai; echo after");
            crate::news_func::testing::observe(None);
            let both = || {
                crate::news_func::testing::take();
                let result =
                    crate::console_func::iconsole_cmd_exec(b"both", 0, std::ptr::null_mut());
                let echoed = crate::news_func::testing::take()
                    .contains(&Effect::IConsolePrint(1, b"after".to_vec()));
                (result, echoed)
            };
            let info = arm_start(s);
            crate::script_instance::tests::raise("ai_initialize");
            assert_eq!(both(), (Err(crate::console::Threw), false));
            after_a_raise(info);

            let info = arm_start(s);
            assert_eq!(both(), (Ok(()), true));
            disarm_start(info);
            finish();
        });
    }

    /// A raise in the AI's initialization leaves the new company in the pool and returns at
    /// once: no events, and the command skips the admin announcement, the script-window
    /// invalidations and its cost.
    #[test]
    fn a_raised_ai_start_keeps_the_company_and_skips_the_rest() {
        colour_scope(|| {
            let s = services(false, false);
            let info = arm_start(s);
            crate::script_instance::tests::raise("ai_initialize");
            let created = do_startup_new_company(s, std::ptr::null_mut(), true, CompanyID::Invalid);
            assert_eq!(created, Err(crate::script_instance::Raised));
            assert_eq!(
                crate::script_instance::tests::take(),
                ["ai_new", "ai_initialize"]
            );
            assert_eq!(
                current_company().base(),
                18,
                "the backup restores on the raise"
            );
            let mut expected: Vec<String> = STARTED.iter().map(|&e| e.to_owned()).collect();
            expected.push("window".to_owned());
            assert_eq!(traced(), expected);
            assert!(
                crate::company_base::is_valid_id(s, CompanyID::from_base(ID)),
                "the company stays"
            );
            disarm_start(info);

            let s = services(false, false);
            let info = arm_start(s);
            crate::script_instance::tests::raise("ai_initialize");
            assert_eq!(
                cmd_company_ctrl(
                    s,
                    &ownership(),
                    crate::services::Cost(std::ptr::null_mut(), &COSTS),
                    std::ptr::null_mut(),
                    crate::command_type::DoCommandFlags::from_element(
                        crate::command_type::DoCommandFlag::Execute,
                    ),
                    CmdCompanyCtrl {
                        cca: CompanyCtrlAction::CCA_NEW_AI,
                        company_id: CompanyID::Invalid,
                        reason: crate::company_type::CompanyRemoveReason::CRR_NONE,
                        client_id: ClientID::INVALID_CLIENT_ID,
                    },
                ),
                Err(crate::script_instance::Raised)
            );
            let mut control_expected = vec!["window".to_owned()];
            control_expected.extend(STARTED.iter().map(|&e| e.to_owned()));
            control_expected.push("window".to_owned());
            assert_eq!(traced(), control_expected);
            assert!(
                crate::company_base::is_valid_id(s, CompanyID::from_base(ID)),
                "the company stays"
            );
            disarm_start(info);
            finish();
        });
    }

    /// A human's company in a single player game takes the favourite face.
    #[test]
    fn offline_human_startup_takes_the_favourite_face() {
        colour_scope(|| {
            let s = services(false, false);
            let c = do_startup_new_company(s, std::ptr::null_mut(), false, CompanyID::Invalid);
            let face = CompanyRef(c.unwrap()).edit_face(|face| *face);
            assert_eq!(
                (face.style, face.bits, face.label()),
                (1, 1_048_608, &b"default/face2"[..])
            );
            finish();
        });
    }

    /// A key that enters the allow list is told to the client list, then marks the company's window.
    /// One that is there tells nobody.
    #[test]
    fn a_new_key_of_the_allow_list_is_told_to_the_windows() {
        use crate::window_func::testing::{Effect as Window, take};
        colour_scope(|| {
            let s = services(false, false);
            do_startup_new_company(s, std::ptr::null_mut(), false, CompanyID::Invalid).unwrap();
            let company = CompanyID::from_base(ID);
            set_current_company(company);
            let told = [
                Window::InvalidateWindowData(
                    WindowClass::WC_CLIENT_LIST,
                    WindowNumber::from_base(0),
                    0,
                    false,
                ),
                Window::SetWindowDirty(WindowClass::WC_COMPANY, company.into()),
            ];
            for expected in [&told[..], &[]] {
                take();
                cmd_company_allow_list_ctrl(
                    s,
                    crate::services::Cost(std::ptr::null_mut(), &COSTS),
                    crate::command_type::DoCommandFlags::from_element(
                        crate::command_type::DoCommandFlag::Execute,
                    ),
                    CmdCompanyAllowListCtrl {
                        action: CompanyAllowListCtrlAction::CALCA_ADD,
                        public_key: ByteSpan::of(&[b'a'; 64]),
                    },
                );
                assert_eq!(take(), expected);
            }
            finish();
        });
    }

    /// A network client's new company switches the local company before the face and
    /// settings sync, and only when the client asked for it.
    #[test]
    fn network_local_switch_precedes_face_and_settings_sync() {
        colour_scope(|| {
            for matching_client in [false, true] {
                let s = services(true, false);
                LOCAL.set(CompanyID::COMPANY_SPECTATOR.base());
                set_current_company(CompanyID::COMPANY_SPECTATOR);
                crate::network_client::set_own_client_id(ClientID::from_underlying(
                    if matching_client { 7 } else { 8 },
                ));
                control(s, CompanyCtrlAction::CCA_NEW, ClientID::from_underlying(7));
                let mut expected = vec!["window".to_owned(), "window".to_owned()];
                expected.extend(STARTED.iter().map(|&e| e.replace("ai true", "ai false")));
                expected.extend(["window", "event", "event", "admin"].map(str::to_owned));
                if matching_client {
                    expected.extend(
                        [
                            "chat",
                            "local",
                            "classes",
                            "construction",
                            "classes",
                            "classes",
                            "classes",
                            "colourmap",
                            "face",
                            "sync",
                        ]
                        .map(str::to_owned),
                    );
                }
                expected.extend(["classes", "classes", "classes", "zero"].map(str::to_owned));
                assert_eq!(traced(), expected, "matching client {matching_client}");
                assert_eq!(
                    crate::gfx_func::testing::take_whole_screen_dirty(),
                    matching_client
                );
                assert_eq!(
                    LOCAL.get(),
                    if matching_client {
                        ID
                    } else {
                        CompanyID::COMPANY_SPECTATOR.base()
                    }
                );
            }
            finish();
        });
    }
}

/// A network client never deletes a company bankrupt for a tenth month; it updates each one's
/// admin state and keeps both companies.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod bankruptcy_tests {
    use crate::company::*;
    use crate::test_tables::{COMPANY, COMPANY_IDENTITY, FINANCE, SHARED};
    use std::cell::RefCell;

    thread_local! {
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    /// The company of a dangling shell handle, `index + 1`.
    fn index(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn local() -> u8 {
        0
    }
    extern "C" fn admin_update(c: *mut OpenTTDCompany) {
        TRACE.with(|t| t.borrow_mut().push(format!("admin {}", index(c).base())));
    }
    use crate::test_kit::leak;
    /// Company `id` in `companies`, with the money, the loan and the months of bankruptcy.
    fn owner(
        companies: &mut crate::test_kit::TestCompanies,
        id: u8,
        money: i64,
        loan: i64,
        months: u8,
    ) -> *mut Finances {
        companies
            .add(CompanyID::from_base(id), |c| {
                c.finances.money = money;
                c.finances.current_loan = loan;
                c.finances.months_of_bankruptcy = months;
            })
            .finances()
    }

    #[test]
    fn network_client_never_deletes_bankrupt_companies() {
        static FINITE: bool = false;
        let economy = openttd_rust_economy_state();
        let saved = read_field!(economy, max_loan);
        write_field!(economy, max_loan, 300_000);
        let pool = crate::test_kit::TestCompanies::new().leak();
        let owners = [
            owner(pool, 0, 1_000_000, 0, 0),
            owner(pool, 1, -500_000, 100_000, 9),
            owner(pool, 2, -500_000, 100_000, 9),
        ];
        settings_game().difficulty.infinite_money.set(FINITE);
        let s = Services {
            identity: leak(crate::company_identity::Services {
                admin_update,
                pool: pool.slot(),
                ..COMPANY_IDENTITY
            }),
            shared: leak(crate::services::Services {
                local_company: local,
                ..SHARED
            }),
            finance: leak(FinanceServices {
                networking: yes,
                ..FINANCE
            }),
            network_server: no,
            ..COMPANY
        };
        TRACE.with(|t| t.borrow_mut().clear());
        companies(&s, |c| company_check_bankrupt(&s, c));
        assert_eq!(TRACE.with(|t| t.borrow().clone()), ["admin 1", "admin 2"]);
        for (p, months) in owners.into_iter().zip([0, 10, 10]) {
            assert_eq!(read_field!(p, months_of_bankruptcy), months);
        }
        write_field!(economy, max_loan, saved);
    }
}

/// The plan's new tests (#1048, Evidence): news, events, windows and native assertions, which
/// the harness's game-state comparison cannot see. Companies 0 to 2 are handles carrying their
/// index over owned finance records; each observed call joins one trace in order.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod evidence_tests {
    use crate::company::*;
    use crate::news_func::testing::{Effect, Param, company_news_name, encoded};
    use crate::test_tables::{
        COMMANDS, COMPANY, COMPANY_IDENTITY, FLEET_GROUPS, MOVEMENT, OBJECTIVES, SETTINGS, SHARED,
        STATION_COMMANDS, STATION_WORLD, VEHICLE,
    };
    use std::cell::{Cell, RefCell};

    const COUNT: usize = 3;
    thread_local! {
        static FINANCES: Cell<[*mut Finances; COUNT]> = const { Cell::new([std::ptr::null_mut(); COUNT]) };
        /// The world's company pool.
        static POOL: Cell<*mut crate::test_kit::TestCompanies> = const { Cell::new(std::ptr::null_mut()) };
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        /// The one station's record, in the pool [`station_pool`] gives.
        static STATION: Cell<*mut crate::base_station_base::BaseStation> = const { Cell::new(std::ptr::null_mut()) };
        /// The vehicle pool.
        static VEHICLES: RefCell<crate::test_kit::TestVehicles> =
            RefCell::new(crate::test_kit::TestVehicles::new());
    }
    fn trace(entry: impl Into<String>) {
        TRACE.with_borrow_mut(|t| t.push(entry.into()));
    }
    fn traced() -> Vec<String> {
        TRACE.with_borrow_mut(std::mem::take)
    }
    fn handle(id: CompanyID) -> *mut OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(id.base()) + 1)
    }
    fn finances_of(id: usize) -> *mut Finances {
        FINANCES.get()[id]
    }
    /// The company of a dangling shell handle, `index + 1`.
    fn index(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    /// The world's company pool.
    fn pool() -> &'static mut crate::test_kit::TestCompanies {
        // SAFETY: The world's leaked pool, borrowed for one call at a time.
        unsafe { &mut *POOL.get() }
    }
    /// Company `id`'s record, held or deleted.
    fn record(id: usize) -> CompanyRef {
        CompanyRef(pool().record(CompanyID::from_base(id as u8)))
    }
    /// Which companies are AIs.
    fn set_ai(ai: [bool; COUNT]) {
        for (id, ai) in ai.into_iter().enumerate() {
            // SAFETY: The world's leaked record.
            unsafe { (*record(id).record()).is_ai = ai };
        }
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn admin_update(c: *mut OpenTTDCompany) {
        trace(format!("admin {}", index(c).base()));
    }
    /// The end of each part's deletion: the part leaves the pool.
    fn destroy_vehicle(slot: &str, v: crate::vehicle::VehicleRef) {
        if slot != "destroy" {
            return;
        }
        let id = v.index().base();
        trace(format!("destroy vehicle {id}"));
        let part = v.0.as_ptr();
        VEHICLES.with_borrow_mut(|all| all.remove(v));
        // SAFETY: The test's own record, out of the pool and no longer referenced.
        unsafe { crate::vehicle_base::VehicleRecord::delete(part) };
    }
    /// The identity table the shared table reaches: the world's company pool.
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        thread_local! {
            static TABLE: Cell<*const crate::company_identity::Services> = const { Cell::new(std::ptr::null()) };
        }
        TABLE.with(|t| {
            if t.get().is_null() {
                t.set(leak(crate::company_identity::Services {
                    pool: pool().slot(),
                    ..COMPANY_IDENTITY
                }));
            }
            t.get()
        })
    }
    /// The pool of the one station.
    fn station_pool() -> *const *const crate::pool::PoolDescriptor {
        thread_local! {
            static STATION_POOL: *const *const crate::pool::PoolDescriptor = {
                let (pool, station) = crate::test_kit::TestStations::one(
                    crate::station_type::StationID::from_base(0),
                    |_| (),
                );
                STATION.set(station);
                pool
            };
        }
        STATION_POOL.with(|pool| *pool)
    }
    fn station_owner() -> CompanyID {
        station_pool();
        crate::base_station_base::owner(STATION.get())
    }
    fn set_station_owner(owner: CompanyID) {
        station_pool();
        crate::base_station_base::set_owner(STATION.get(), owner);
    }
    extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
        const WORLD: crate::station_service::World =
            crate::station_service::World { ..STATION_WORLD };
        // The command table whose company getter the group bodies reach the company table by.
        const COMMAND: crate::services::CommandServices = crate::services::CommandServices {
            company: fleet_company,
            ..COMMANDS
        };
        const TABLE: crate::station_cmd::CommandServicesTable =
            crate::station_cmd::CommandServicesTable {
                station: std::ptr::from_ref(&WORLD),
                command: std::ptr::from_ref(&COMMAND),
                ..STATION_COMMANDS
            };
        std::ptr::from_ref(&TABLE)
    }
    fn newgrf() -> *const crate::newgrf_vehicle::Services {
        const TABLE: crate::newgrf_vehicle::Services = crate::newgrf_vehicle::TEST_TABLE;
        std::ptr::from_ref(&TABLE)
    }
    extern "C" fn fleet_company() -> *const Services {
        thread_local! {
            static TABLE: &'static Services = leak(services());
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    extern "C" fn objectives() -> &'static crate::objectives::Services {
        &OBJECTIVES
    }
    fn change_window_owner(old: Owner, new: Owner) {
        // The stations have their new owner by now.
        let station = station_owner().base();
        trace(format!(
            "window owner {} {} station {station}",
            old.base(),
            new.base()
        ));
    }
    fn close_company_windows(c: CompanyID) {
        trace(format!("close windows {}", c.base()));
    }
    extern "C" fn delete_company(c: *mut OpenTTDCompany) {
        trace(format!("delete {}", index(c).base()));
    }
    extern "C" fn show_buy_company_dialog(c: CompanyID, hostile: bool) {
        trace(format!("buy dialog {} {hostile}", c.base()));
    }
    /// The news and event effects in the trace, by their recorded form.
    fn news_call(effect: &Effect) {
        trace(format!("{effect:?}"));
    }
    fn window_call(effect: &crate::window_func::testing::Effect) {
        use crate::window_func::testing::Effect as Window;
        match *effect {
            Window::ChangeWindowOwner(old, new) => change_window_owner(old, new),
            Window::CloseCompanyWindows(company) => close_company_windows(company),
            _ => trace(format!("{effect:?}")),
        }
    }

    use crate::test_kit::leak;
    use crate::vehicle::lifecycle::tests::tables;
    /// The shared table without its movement table, which the deletion does not reach.
    fn statics() -> crate::services::Services {
        static MAX: u16 = 500;
        static FINITE: bool = false;
        settings_game().difficulty.infinite_money.set(FINITE);
        settings_game().vehicle.max_trains.set(MAX);
        settings_game().vehicle.max_roadveh.set(MAX);
        settings_game().vehicle.max_ships.set(MAX);
        settings_game().vehicle.max_aircraft.set(MAX);
        crate::services::Services {
            local_company,
            vehicle_pool: VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot),
            company_identity,
            station_pool: station_pool(),
            station_commands,
            map: crate::map_func::fixture::statics(),
            ..SHARED
        }
    }
    fn shared() -> &'static crate::services::Services {
        thread_local! {
            static TABLE: &'static crate::services::Services = leak(crate::services::Services {
                movement: leak(crate::movement::MovementServices {
                    vehicle: tables::vehicles(&tables::Parts {
                        base: crate::vehicle::VehicleServices {
                            newgrf: newgrf(),
                            ..VEHICLE
                        },
                        identity: leak(crate::company_identity::Services {
                            pool: pool().slot(),
                            ..COMPANY_IDENTITY
                        }),
                        groups: leak(crate::fleet::GroupServices {
                            shared: leak(statics()),
                            ..FLEET_GROUPS
                        }),
                        ..tables::Parts::new(leak(statics()), destroy_vehicle)
                    }),
                    train: &crate::test_tables::TRAIN_LEAVES,
                    ..MOVEMENT
                }),
                ..statics()
            });
        }
        TABLE.with(|t| *t)
    }
    fn services() -> Services {
        crate::gfx_func::testing::watch_screen();
        let shared = shared();
        Services {
            shared,
            finance: leak(FinanceServices {
                networking: no,
                pool: pool().slot(),
            }),
            identity: leak(crate::company_identity::Services {
                shared,
                commands: leak(crate::services::CommandServices { shared, ..COMMANDS }),
                groups: leak(crate::fleet::GroupServices {
                    shared,
                    ..FLEET_GROUPS
                }),
                pool: pool().slot(),
                admin_update,
                ..COMPANY_IDENTITY
            }),
            objectives,
            delete_company,
            show_buy_company_dialog,
            network_server: no,
            ..COMPANY
        }
    }

    /// The world's records, owned for one test; dropped in place.
    struct World {
        towns: crate::town::record::fixture::TestTowns,
        /// Group 0, a train group of company 1 with number 3, and the pool it is alone in.
        group: crate::group::GroupRef,
        groups: crate::group::fixture::TestGroups,
    }
    impl World {
        fn new() -> Self {
            // Companies 0 to 2, human, with airports 4 to 6 and their vehicle defaults.
            if POOL.get().is_null() {
                POOL.set(crate::test_kit::TestCompanies::new().leak());
            }
            for id in 0..COUNT {
                pool().remove(CompanyID::from_base(id as u8));
                pool().add(CompanyID::from_base(id as u8), |c| {
                    c.infrastructure.airport = 4 + id as u32;
                    c.settings.vehicle = crate::settings_type::VehicleDefaultSettings {
                        servint_ispercent: id == 0,
                        servint_trains: 100 + id as u16,
                        servint_roadveh: 200 + id as u16,
                        servint_aircraft: 300 + id as u16,
                        servint_ships: 400 + id as u16,
                    };
                });
            }
            // Company 0 has the group numbers 1 to 6 in use.
            for number in 1..=6 {
                record(0).freegroups().use_id(number);
            }
            let groups = crate::group::fixture::TestGroups::new();
            let world = Self {
                towns: crate::town::record::fixture::TestTowns::new(),
                group: groups.add(|g| {
                    g.owner = CompanyID::from_base(1);
                    g.vehicle_type = crate::vehicle_type::VehicleType::VEH_TRAIN;
                    g.number = 3;
                }),
                groups,
            };
            FINANCES.set(std::array::from_fn(|i| record(i).finances()));
            set_station_owner(CompanyID::from_base(1));
            set_current_company(CompanyID::from_base(0));
            LOCAL.set(0);
            crate::map_func::fixture::set_dimensions(0, 0);
            crate::news_func::testing::take();
            crate::news_func::testing::observe(Some(news_call));
            crate::window_func::testing::take();
            crate::window_func::testing::observe(Some(window_call));
            TRACE.with_borrow_mut(Vec::clear);
            world
        }
        fn town(&mut self, have: u16, ratings: [i16; 3], exclusivity: u8, counter: u8) {
            let index = crate::town::record::TOWN_POOL.num_items() as u16;
            self.towns.add_at(index, |t| {
                t.have_ratings = CompanyMask::from_base(have);
                t.ratings[..3].copy_from_slice(&ratings);
                t.exclusivity = CompanyID::from_base(exclusivity);
                t.exclusive_counter = counter;
            });
        }
        /// Each town's ratings mask, first two ratings, exclusivity and its counter.
        fn town_rights() -> Vec<(u16, i16, i16, u8, u8)> {
            crate::town::record::TOWN_POOL
                .iter()
                .map(|t| {
                    // SAFETY: A live town, which nothing changes during the read.
                    let t = unsafe { &*t };
                    (
                        t.have_ratings.base(),
                        t.ratings[0],
                        t.ratings[1],
                        t.exclusivity.base(),
                        t.exclusive_counter,
                    )
                })
                .collect()
        }
    }
    impl Drop for World {
        fn drop(&mut self) {
            crate::news_func::testing::observe(None);
            crate::news_func::testing::take();
            crate::window_func::testing::observe(None);
            crate::window_func::testing::take();
            FINANCES.set([std::ptr::null_mut(); COUNT]);
            let slot = VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot);
            let left: Vec<_> = crate::vehicle_base::vehicles(&crate::services::Services {
                vehicle_pool: slot,
                ..SHARED
            })
            .collect();
            VEHICLES.with_borrow_mut(crate::test_kit::TestVehicles::clear);
            for v in left {
                // SAFETY: Created by the test; no access is live.
                unsafe { crate::vehicle_base::VehicleRecord::delete(v.0.as_ptr()) };
            }
        }
    }
    fn ownership() -> crate::tile_owner::Context {
        crate::tile_owner::Context {
            services: std::ptr::null(),
            cost: std::ptr::null_mut(),
            ret: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
            road: std::ptr::null(),
        }
    }
    fn get(s: &Services, id: u8) -> CompanyRef {
        CompanyRef::get(s.identity, CompanyID::from_base(id))
    }
    fn effect(e: &Effect) -> String {
        format!("{e:?}")
    }
    fn window(e: crate::window_func::testing::Effect) -> String {
        format!("{e:?}")
    }

    /// Evidence 1: At the fourth month of a bad balance, `CompanyCheckBankrupt` warns: the company's
    /// news with its headline, then the AI and Game events, and only then the admin update.
    #[test]
    fn bankrupt_month_four_warns_before_the_admin_update() {
        let _world = World::new();
        let s = services();
        let f = finances_of(1);
        write_field!(f, money, -500_000);
        write_field!(f, current_loan, 100_000);
        write_field!(f, months_of_bankruptcy, 3);
        write_field!(f, max_loan, crate::company_base::COMPANY_MAX_LOAN_DEFAULT);
        let saved = read_field!(economy(), max_loan);
        write_field!(economy(), max_loan, 300_000);
        company_check_bankrupt(&s, get(&s, 1));
        write_field!(economy(), max_loan, saved);
        let c = handle(CompanyID::from_base(1));
        let name = company_news_name(c);
        assert_eq!(
            traced(),
            [
                effect(&Effect::CompanyNewsInformation(
                    crate::table::strings::STR_NEWS_COMPANY_IN_TROUBLE_TITLE.base(),
                    c,
                    std::ptr::null()
                )),
                effect(&Effect::News {
                    headline: encoded(
                        crate::table::strings::STR_NEWS_COMPANY_IN_TROUBLE_DESCRIPTION.base(),
                        &[Param::S(&name)]
                    ),
                    r#type: crate::news_type::NewsType::CompanyInfo,
                    style: crate::news_type::NewsStyle::Company,
                    flags: crate::news_type::NewsFlags::default(),
                    ref1: crate::news_type::NewsReference::None,
                    ref2: crate::news_type::NewsReference::None,
                    data: Some(name.clone()),
                    advice_type: crate::news_type::AdviceType::Invalid,
                }),
                effect(&Effect::ScriptEventNew(super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_IN_TROUBLE,
                    1,
                    0,
                    0
                ))),
                effect(&Effect::ScriptEventNew(super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_IN_TROUBLE,
                    1,
                    0,
                    0
                ))),
                "admin 1".to_owned(),
            ]
        );
        assert_eq!(read_field!(f, months_of_bankruptcy), 4);
    }

    /// `AI::Stop`'s deletion of company 1's instance, with the current company it sets.
    fn ai_stopped() {
        assert_eq!(current_company().base(), 1);
        trace("ai stop 1");
    }

    /// The walk's calls of a takeover of company 1 by company 0 after its towns, in order.
    fn takeover_walk() -> Vec<String> {
        vec!["window owner 1 0 station 0".to_owned()]
    }

    /// Evidence 3: `DoAcquireCompany`, hostile and not: the merger news with both names and, when not
    /// hostile, the value; the two merger events of the old company and the buyer; the
    /// transfer; `AI::Stop` only for an AI; the windows; and the deletion last.
    #[test]
    fn acquire_company_news_events_transfer_and_deletion_in_order() {
        use crate::window_func::testing::Effect as W;
        use crate::window_type::{WindowClass, WindowNumber};
        for (hostile, ai) in [(false, false), (false, true), (true, true)] {
            let mut world = World::new();
            world.town(0, [0; 3], 0, 0);
            let s = services();
            set_ai([false, ai, false]);
            write_field!(finances_of(1), bankrupt_value, 12_345);
            // The scripts read this table, so `AI::Stop` deletes company 1's instance.
            crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = &raw const s);
            crate::script_instance::tests::on_delete(Some(ai_stopped));
            if ai {
                crate::ai::tests::company(1, true);
            }
            do_acquire_company(&s, &ownership(), get(&s, 1), hostile);
            crate::script_instance::tests::on_delete(None);
            crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = std::ptr::null());
            assert!(crate::ai::instance(CompanyID::from_base(1)).is_null());
            let (c, other) = (
                handle(CompanyID::from_base(1)),
                handle(CompanyID::from_base(0)),
            );
            let (name, other_name) = (company_news_name(c), company_news_name(other));
            let mut params = vec![Param::S(&name), Param::S(&other_name)];
            let string = if hostile {
                crate::table::strings::STR_NEWS_MERGER_TAKEOVER_TITLE
            } else {
                params.push(Param::N(12_345));
                crate::table::strings::STR_NEWS_COMPANY_MERGER_DESCRIPTION
            };
            let mut expected = vec![
                effect(&Effect::CompanyNewsInformation(
                    crate::table::strings::STR_NEWS_COMPANY_MERGER_TITLE.base(),
                    c,
                    other,
                )),
                effect(&Effect::News {
                    headline: encoded(string.base(), &params),
                    r#type: crate::news_type::NewsType::CompanyInfo,
                    style: crate::news_type::NewsStyle::Company,
                    flags: crate::news_type::NewsFlags::default(),
                    ref1: crate::news_type::NewsReference::None,
                    ref2: crate::news_type::NewsReference::None,
                    data: Some(name.clone()),
                    advice_type: crate::news_type::AdviceType::Invalid,
                }),
                effect(&Effect::ScriptEventNew(super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_MERGER,
                    1,
                    0,
                    0,
                ))),
                effect(&Effect::ScriptEventNew(super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_MERGER,
                    1,
                    0,
                    0,
                ))),
            ];
            expected.extend(takeover_walk());
            if ai {
                expected.push("ai stop 1".to_owned());
                expected.push(window(W::InvalidateWindowClassesData(
                    WindowClass::WC_SCRIPT_DEBUG,
                    -1,
                    false,
                )));
            }
            expected.push("close windows 1".to_owned());
            for class in [
                WindowClass::WC_TRAINS_LIST,
                WindowClass::WC_SHIPS_LIST,
                WindowClass::WC_ROADVEH_LIST,
                WindowClass::WC_AIRCRAFT_LIST,
            ] {
                expected.push(window(W::InvalidateWindowClassesData(class, 0, false)));
            }
            expected.push(window(W::InvalidateWindowData(
                WindowClass::WC_CLIENT_LIST,
                WindowNumber::from_base(0),
                0,
                false,
            )));
            expected.push("delete 1".to_owned());
            assert_eq!(traced(), expected, "hostile {hostile}");
            assert_eq!(current_company().base(), 0);
            drop(world);
        }
    }

    /// Evidence 4: `HandleBankruptcyTakeover` asks the best-performing company that has not been
    /// asked, with the value, and shows the dialog only to the local company.
    #[test]
    fn bankruptcy_takeover_asks_the_best_company() {
        for local in [0, 2] {
            let world = World::new();
            let s = services();
            LOCAL.set(local);
            write_field!(finances_of(0), old_economy[1].performance_history, 10);
            write_field!(finances_of(2), old_economy[1].performance_history, 20);
            let f = finances_of(1);
            let mut asked = CompanyMask::default();
            asked.set(CompanyID::from_base(1));
            write_field!(f, bankrupt_asked, asked);
            write_field!(f, bankrupt_value, 777);
            handle_bankruptcy_takeover(&s, get(&s, 1));
            let mut expected = vec![effect(&Effect::ScriptEventNew(super::company_event(
                crate::script_event::ScriptEventType::ET_COMPANY_ASK_MERGER,
                1,
                0,
                777,
            )))];
            if local == 2 {
                expected.push("buy dialog 1 false".to_owned());
            }
            assert_eq!(traced(), expected, "local {local}");
            assert!(read_field!(f, bankrupt_asked).test(CompanyID::from_base(2)));
            assert_eq!(
                i32::from(read_field!(f, bankrupt_timeout)),
                3 * 30 * crate::timer_game_tick::DAY_TICKS / 14
            );
            drop(world);
        }
    }

    /// Equal quarterly performance breaks the tie in pool-ID order (`>` in `HandleBankruptcyTakeover`).
    #[test]
    fn bankruptcy_takeover_breaks_performance_tie_by_first_company_id() {
        let world = World::new();
        let s = services();
        LOCAL.set(0);
        write_field!(finances_of(0), old_economy[1].performance_history, 20);
        write_field!(finances_of(2), old_economy[1].performance_history, 20);
        let f = finances_of(1);
        let mut asked = CompanyMask::default();
        asked.set(CompanyID::from_base(1));
        write_field!(f, bankrupt_asked, asked);
        write_field!(f, bankrupt_value, 777);
        handle_bankruptcy_takeover(&s, get(&s, 1));
        let asked = read_field!(f, bankrupt_asked);
        assert!(asked.test(CompanyID::from_base(0)));
        assert!(!asked.test(CompanyID::from_base(2)));
        assert_eq!(
            traced(),
            vec![
                effect(&Effect::ScriptEventNew(super::company_event(
                    crate::script_event::ScriptEventType::ET_COMPANY_ASK_MERGER,
                    1,
                    0,
                    777,
                ))),
                "buy dialog 1 false".to_owned(),
            ]
        );
        drop(world);
    }

    /// Evidence 4: With no bit of `bankrupt_asked` set, `HandleBankruptcyTakeover` ends at the native
    /// assertion.
    #[test]
    fn bankruptcy_takeover_without_an_offer_fails_the_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let world = World::new();
        let s = services();
        handle_bankruptcy_takeover(&s, get(&s, 1));
        drop(world);
        unreachable!("the assertion ends the child");
    }

    /// Two goals, two pages and four elements of company 1, around a global goal and page and
    /// company 2's, with an element each.
    fn add_objectives() {
        use crate::objectives::fixture::TestObjectives;
        let (old, other) = (CompanyID::from_base(1), CompanyID::from_base(2));
        let owners = [old, CompanyID::Invalid, other, old];
        let pages = owners.map(|company| {
            TestObjectives::add_goal(company);
            TestObjectives::add_page(company)
        });
        for page in [pages[0], pages[1], pages[3], pages[0], pages[2], pages[3]] {
            TestObjectives::add_element(page);
        }
    }
    /// The slot and company of each goal and of each page, and the slot and page of each element.
    fn objectives_left() -> [Vec<(u16, u16)>; 3] {
        [
            crate::goal_base::iterate_goals()
                .map(|g| (g.index().base(), u16::from(g.company().base())))
                .collect(),
            crate::story_base::iterate_story_pages()
                .map(|p| (p.index().base(), u16::from(p.company().base())))
                .collect(),
            crate::story_base::iterate_story_page_elements()
                .map(|pe| (pe.index().base(), pe.page().base()))
                .collect(),
        ]
    }
    /// What `ChangeOwnershipOfCompanyItems` of company 1 leaves of [`add_objectives`].
    fn objectives_kept() -> [Vec<(u16, u16)>; 3] {
        let invalid = u16::from(CompanyID::Invalid.base());
        [
            vec![(1, invalid), (2, 2)],
            vec![(1, invalid), (2, 2)],
            vec![(1, 1), (4, 2)],
        ]
    }

    /// Subsidies 0 and 1 between the two towns, awarded to companies 1 and 2.
    fn awarded_subsidies() -> crate::subsidy_base::fixture::TestSubsidies {
        let town = |id| crate::source_type::Source::town(crate::town_type::TownID::from_base(id));
        let subsidies = crate::subsidy_base::fixture::TestSubsidies::new();
        for index in [0, 1] {
            subsidies.add_at(index, |s| {
                (s.src, s.dst, s.remaining) = (town(0), town(1), 12);
                s.awarded = CompanyID::from_base(index as u8 + 1);
            });
        }
        subsidies
    }
    /// Each subsidy's index and the company it is awarded to.
    fn awards() -> Vec<(u16, u8)> {
        crate::subsidy_base::SUBSIDY_POOL
            .iter()
            // SAFETY: A live subsidy, which nothing changes during the read.
            .map(|s| unsafe { ((*s).index.base(), (*s).awarded.base()) })
            .collect()
    }

    /// Evidence 5: `ChangeOwnershipOfCompanyItems` for a takeover over two towns, one
    /// group, one station and a map of no tiles. Either way the goals, the story pages and the
    /// pages' elements of the old company go; the global ones and another company's stay.
    #[test]
    fn change_ownership_moves_ratings_rights_groups_and_stations() {
        let _pools = crate::objectives::fixture::TestObjectives::new();
        let initial = RATING_INITIAL as i16;
        // A takeover: the new owner gets the old ratings, or the better of both, and the old
        // owner's exclusivity.
        let mut world = World::new();
        world.town(0b010, [0, 500, 0], 1, 3);
        world.town(0b011, [100, 700, 0], 2, 5);
        let s = services();
        add_objectives();
        let _subsidies = awarded_subsidies();
        change_ownership_of_company_items(
            &s,
            &ownership(),
            CompanyID::from_base(1),
            CompanyID::from_base(0),
        );
        assert_eq!(
            World::town_rights(),
            [(0b001, 500, initial, 0, 3), (0b001, 700, initial, 2, 5)]
        );
        assert_eq!(
            (world.group.owner(), world.group.number()),
            (CompanyID::from_base(0), 7)
        );
        assert_eq!(station_owner(), CompanyID::from_base(0));
        assert_eq!(read_field!(record(0).infrastructure(), airport), 4 + 5);
        assert_eq!(
            read_field!(record(1).vehicle_defaults(), servint_trains),
            100
        );
        assert!(read_field!(record(1).vehicle_defaults(), servint_ispercent));
        assert_eq!(traced(), takeover_walk());
        assert!(crate::gfx_func::testing::take_whole_screen_dirty());
        assert_eq!(objectives_left(), objectives_kept());
        assert_eq!(awards(), [(0, 0), (1, 2)]);
        drop(world);
    }

    /// Evidence 5: As above, for a deletion.
    #[test]
    fn change_ownership_to_nobody_removes_the_company_s_items() {
        let _pools = crate::objectives::fixture::TestObjectives::new();
        let initial = RATING_INITIAL as i16;
        // A deletion: no ratings move, the rights end, the group goes and the station is
        // nobody's; the company holds the jackpot while its property is removed. Of its
        // two-part train, the walk deletes the head, whose deletion takes the second part
        // first.
        let mut world = World::new();
        world.town(0b010, [0, 500, 0], 1, 3);
        world.town(0b011, [100, 700, 0], 2, 5);
        let parts = [0, 1].map(|index| {
            let v = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_TRAIN,
            );
            write_field!(v, owner, CompanyID::from_base(1));
            write_field!(v, index, crate::vehicle_type::VehicleID::from_base(index));
            v
        });
        // SAFETY: Both records are the test's own.
        unsafe { crate::vehicle_base::set_next(parts[0], parts[1]) };
        VEHICLES.with_borrow_mut(|all| {
            for part in parts {
                all.put(crate::vehicle::VehicleRef::of(part));
            }
        });
        let s = services();
        add_objectives();
        let _subsidies = awarded_subsidies();
        change_ownership_of_company_items(
            &s,
            &ownership(),
            CompanyID::from_base(1),
            Owner::INVALID_OWNER,
        );
        assert_eq!(
            World::town_rights(),
            [
                (0b000, 0, initial, CompanyID::Invalid.base(), 0),
                (0b001, 100, initial, 2, 5)
            ]
        );
        let mut steps = traced();
        steps.retain(|s| s.starts_with("destroy"));
        assert_eq!(steps, ["destroy vehicle 1", "destroy vehicle 0"]);
        assert!(crate::gfx_func::testing::take_whole_screen_dirty());
        assert!(crate::group::GroupRef::iterate().next().is_none());
        assert_eq!(station_owner(), Owner::OWNER_NONE);
        assert_eq!(read_field!(finances_of(1), money), (u64::MAX >> 2) as i64);
        assert_eq!(read_field!(record(0).infrastructure(), airport), 4);
        assert_eq!(objectives_left(), objectives_kept());
        assert_eq!(awards(), [(1, 2)]);
        drop(world);
    }

    /// Evidence 5: `ChangeOwnershipOfCompanyItems` with the same old and new owner ends at the native
    /// assertion.
    #[test]
    fn change_ownership_to_the_same_owner_fails_the_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let world = World::new();
        let s = services();
        LOCAL.set(2);
        change_ownership_of_company_items(
            &s,
            &ownership(),
            CompanyID::from_base(1),
            CompanyID::from_base(1),
        );
        drop(world);
        unreachable!("the assertion ends the child");
    }

    /// The settings `RecomputePrices` reads, with `costs` as the vehicle costs.
    fn set_price_settings(costs: u8) {
        let difficulty = &settings_game().difficulty;
        difficulty.max_loan.set(300_000);
        difficulty.vehicle_costs.set(costs);
        difficulty.construction_cost.set(1);
    }

    /// Evidence 6: `RecomputePrices` never stores a zero price. With the original's rows and
    /// the least multiplier, `PR_STATION_VALUE`'s start price of 100 shifts to zero and stores
    /// 1, `PR_CLEAR_RAIL`'s −70 rounds down to −1, and `PR_BUILD_ROAD`'s 95 is unchanged.
    #[test]
    fn recompute_prices_keeps_each_price_off_zero() {
        set_price_settings(1);
        let e = economy();
        let saved = (
            read_field!(e, max_loan),
            read_field!(e, inflation_prices),
            read_field!(e, inflation_payment),
        );
        let prices: Vec<i64> = (0..Price::PR_END.to_underlying())
            .map(|i| price(Price::from_underlying(i)))
            .collect();
        write_field!(e, inflation_prices, 1 << 16);
        write_field!(e, inflation_payment, 1 << 16);
        reset_price_base_multipliers();
        set_price_base_multiplier(
            Price::PR_STATION_VALUE,
            crate::economy_type::MIN_PRICE_MODIFIER,
        );
        set_price_base_multiplier(
            Price::PR_CLEAR_RAIL,
            crate::economy_type::MIN_PRICE_MODIFIER,
        );
        crate::window_func::testing::take();
        {
            let _no_cargo = crate::cargo_registry::TestCargoRegistry::new();
            recompute_prices();
        }
        crate::window_func::testing::take();
        assert_eq!(
            (
                price(Price::PR_STATION_VALUE),
                price(Price::PR_CLEAR_RAIL),
                price(Price::PR_BUILD_ROAD)
            ),
            (1, -1, 95)
        );
        assert_eq!(read_field!(e, max_loan), 300_000);
        reset_price_base_multipliers();
        for (i, value) in prices.into_iter().enumerate() {
            set_price(Price::from_underlying(i as u8), value);
        }
        write_field!(e, max_loan, saved.0);
        write_field!(e, inflation_prices, saved.1);
        write_field!(e, inflation_payment, saved.2);
    }

    /// Evidence 6: A difficulty of 3 ends at the native unreachable path.
    #[test]
    fn recompute_prices_of_an_unknown_difficulty_is_not_reached() {
        crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
        set_price_settings(3);
        recompute_prices();
        unreachable!("NOT_REACHED ends the child");
    }

    /// Evidence 7: `SubtractMoneyFromAnyCompany` returns at a zero cost before its assertion, and ends
    /// at the assertion for `INVALID_EXPENSES` with a cost.
    #[test]
    fn subtracting_an_invalid_expense_fails_the_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let world = World::new();
        let f = finances_of(1);
        // SAFETY: The world's live record of company 1.
        unsafe {
            subtract_money_from_any_company(
                f,
                CompanyID::from_base(1),
                0,
                ExpensesType::INVALID_EXPENSES,
            );
            subtract_money_from_any_company(
                f,
                CompanyID::from_base(1),
                5,
                ExpensesType::INVALID_EXPENSES,
            );
        }
        drop(world);
        unreachable!("the assertion ends the child");
    }

    extern "C" fn delete_and_free(c: *mut OpenTTDCompany) {
        let id = usize::from(index(c).base());
        trace(format!("delete {id}"));
        let mut slots = FINANCES.get();
        slots[id] = std::ptr::null_mut();
        FINANCES.set(slots);
        pool().remove(CompanyID::from_base(id as u8));
    }
    extern "C" fn admin_remove(c: CompanyID, reason: crate::company_type::CompanyRemoveReason) {
        trace(format!(
            "admin remove {} {}",
            c.base(),
            reason.to_underlying()
        ));
    }
    use super::control_tables::{
        control_flags, control_type, control_valid, landscape_commands, road_commands,
    };
    thread_local! {
        static COMMAND: Cell<*const crate::services::CommandServices> = const { Cell::new(std::ptr::null()) };
        static POST_COMPANY: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn command() -> &'static crate::services::CommandServices {
        // SAFETY: As above.
        unsafe { &*COMMAND.get() }
    }
    extern "C" fn post_company() -> *const Services {
        POST_COMPANY.get()
    }

    /// The services of the offline economy month: the company table over the world, whose
    /// shared table posts through a command table that runs `CmdCompanyCtrl` over it.
    fn month_services() -> &'static Services {
        static FINITE: bool = false;
        let base = services();
        settings_game().difficulty.infinite_money.set(FINITE);
        settings_game()
            .economy
            .infrastructure_maintenance
            .set(FINITE);
        settings_game().difficulty.economy.set(FINITE);
        let shared = leak(crate::services::Services {
            road_commands,
            ..*base.shared
        });
        let s = leak(Services {
            shared,
            delete_company: delete_and_free,
            company_admin_remove: admin_remove,
            ..base
        });
        POST_COMPANY.set(s);
        COMMAND.set(leak(crate::services::CommandServices {
            command_flags: control_flags,
            command_type: control_type,
            command_valid: control_valid,
            landscape_commands,
            finance: s.finance,
            company: post_company,
            shared,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            ..COMMANDS
        }));
        crate::command_post::bind(leak(crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        }));
        s
    }
    fn bankrupt(id: usize) {
        let f = finances_of(id);
        write_field!(f, money, -500_000);
        write_field!(f, current_loan, 100_000);
        write_field!(f, months_of_bankruptcy, 9);
        write_field!(f, max_loan, crate::company_base::COMPANY_MAX_LOAN_DEFAULT);
    }
    /// Run the economy month callback once, with the economy and clock it reads.
    fn economy_month(s: &'static Services) {
        let e = economy();
        // SAFETY: All-zero is the record's value-initialised state; restored below.
        let saved = std::mem::replace(unsafe { &mut *e }, unsafe { std::mem::zeroed() });
        write_field!(e, max_loan, 300_000);
        write_field!(e, fluct, 100);
        let month = crate::timer_game_common::economy_month();
        crate::timer_game_common::set_economy_month(1);
        crate::company::economy_companies_monthly(s);
        crate::timer_game_common::set_economy_month(month);
        // SAFETY: As above.
        unsafe { e.write(saved) };
    }

    /// Evidence 2: offline, one economy month deletes both companies bankrupt for a tenth
    /// month inside the one callback, in ID order, each through `Command::Post` and
    /// `CmdCompanyCtrl` with `CRR_BANKRUPT` and no admin update after it, and the current
    /// company is the local company, 18, again afterwards. A local company is kept, asked of
    /// everyone, with its admin update instead.
    #[test]
    fn offline_bankrupt_deletion_executes_in_id_order() {
        let world = World::new();
        let s = month_services();
        world.groups.clear();
        write_field!(finances_of(0), money, 1_000_000);
        bankrupt(1);
        bankrupt(2);
        LOCAL.set(18);
        set_current_company(CompanyID::from_base(18));
        economy_month(s);
        let bankrupt_reason =
            crate::company_type::CompanyRemoveReason::CRR_BANKRUPT.to_underlying();
        let calls: Vec<String> = traced()
            .into_iter()
            .filter(|t| t.starts_with("delete") || t.starts_with("admin"))
            .collect();
        assert_eq!(
            calls,
            [
                "delete 1".to_owned(),
                format!("admin remove 1 {bankrupt_reason}"),
                "delete 2".to_owned(),
                format!("admin remove 2 {bankrupt_reason}"),
            ]
        );
        assert_eq!(current_company().base(), 18);
        assert_eq!(crate::company_base::get_num_items(s), 1);
        drop(world);

        // The local company is not deleted offline: it is asked of everyone.
        let world = World::new();
        let s = month_services();
        world.groups.clear();
        bankrupt(1);
        LOCAL.set(1);
        set_current_company(CompanyID::from_base(18));
        economy_month(s);
        let calls: Vec<String> = traced()
            .into_iter()
            .filter(|t| t.starts_with("delete") || t.starts_with("admin"))
            .collect();
        assert_eq!(calls, ["admin 1"]);
        assert!(read_field!(finances_of(1), bankrupt_asked).all());
        assert_eq!(crate::company_base::get_num_items(s), 3);
        drop(world);
    }

    thread_local! {
        /// A takeover's vehicles, whose native shells carry their pool index.
        static SHELLS: RefCell<Vec<*mut crate::vehicle_base::VehicleRecord>> = const { RefCell::new(Vec::new()) };
    }
    thread_local! {
        /// The takeover's vehicle pool descriptor, whose address the scheduler table names.
        static TAKEOVER_POOL_VIEW: Cell<*const crate::pool::PoolDescriptor> =
            const { Cell::new(std::ptr::null()) };
        static TAKEOVER_ORDERS: Cell<*const crate::orders::Leaves> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn takeover_orders() -> *const crate::orders::Leaves {
        TAKEOVER_ORDERS.get()
    }
    /// The vehicle's stored service interval, traced with the current company where its
    /// details window is marked dirty, after the store.
    fn interval_at_details(effect: &crate::window_func::testing::Effect) {
        if let crate::window_func::testing::Effect::SetWindowDirty(
            crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
            id,
        ) = effect
        {
            let id = id.base();
            SHELLS.with_borrow(|shells| {
                let v = crate::vehicle::VehicleRef(
                    std::ptr::NonNull::new(shells[id as usize]).unwrap(),
                );
                trace(format!(
                    "interval {id} {} current {}",
                    v.get_service_interval(),
                    current_company().base()
                ));
            });
        }
    }
    thread_local! {
        static TAKEOVER: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn takeover_company() -> *const Services {
        TAKEOVER.get()
    }
    struct TakeoverFixture {
        services: &'static Services,
        // Drop TLS guards before `_pool` so no thread-local points at a dropped descriptor.
        _orders: crate::test_kit::ScopedTls<*const crate::orders::Leaves>,
        _settings: crate::game_state::ServiceGuard<crate::settings_table::Services>,
        _takeover: crate::test_kit::ScopedTls<*const Services>,
        _pool_view: crate::test_kit::ScopedTls<*const crate::pool::PoolDescriptor>,
        _pool: crate::test_kit::TestPool<
            crate::vehicle_type::VehicleID,
            crate::vehicle_base::VehicleRecord,
            std::ffi::c_void,
        >,
    }
    /// The company table of a takeover whose vehicles run the nested `CmdChangeServiceInt`
    /// through the real `command::nested` and `vehicle_transactions::cmd_change_service_int`.
    fn takeover_services() -> TakeoverFixture {
        let base = services();
        let vehicles = leak(crate::vehicle::VehicleServices {
            newgrf: takeover_newgrf(),
            orders: takeover_orders,
            maintenance: leak(crate::vehicle::maintenance::Services {
                ..crate::test_tables::MAINTENANCE
            }),
            ..VEHICLE
        });
        let shared = leak(crate::services::Services {
            movement: leak(crate::movement::MovementServices {
                vehicle: vehicles,
                train: &crate::test_tables::TRAIN_LEAVES,
                ..MOVEMENT
            }),
            ..*base.shared
        });
        let groups = leak(crate::fleet::GroupServices {
            vehicles,
            ..*base.identity.groups
        });
        // The vehicle pool: each of `SHELLS` in the slot of its index.
        let count = SHELLS.with_borrow(Vec::len);
        let mut pool = crate::test_kit::TestPool::<
            crate::vehicle_type::VehicleID,
            crate::vehicle_base::VehicleRecord,
            std::ffi::c_void,
        >::new(count);
        SHELLS.with_borrow(|shells| {
            for (id, part) in shells.iter().enumerate() {
                pool.push(std::ptr::without_provenance_mut(id + 1), *part);
            }
        });
        let pool_view = crate::test_kit::ScopedTls::set(&TAKEOVER_POOL_VIEW, pool.descriptor());
        let orders = crate::test_kit::ScopedTls::set(
            &TAKEOVER_ORDERS,
            leak(crate::orders::Leaves {
                base: vehicles,
                scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
                    pool: pool.descriptor_slot(),
                    ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
                }),
                ..crate::test_tables::ORDERS
            }),
        );
        let commands = leak(crate::services::CommandServices {
            shared,
            finance: base.finance,
            company: takeover_company,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            ..COMMANDS
        });
        let transactions = leak(crate::vehicle_transactions::TransactionServices {
            shared,
            commands,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            groups,
            ..crate::test_tables::VEHICLE_TRANSACTION
        });
        let settings =
            crate::settings_table::SERVICES.guard(leak(crate::settings_table::Services {
                transactions,
                ..SETTINGS
            }));
        let s = leak(Services {
            shared,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            identity: leak(crate::company_identity::Services {
                groups,
                shared,
                ..*base.identity
            }),
            ..base
        });
        let takeover = crate::test_kit::ScopedTls::set(&TAKEOVER, s);
        TakeoverFixture {
            services: s,
            _orders: orders,
            _settings: settings,
            _takeover: takeover,
            _pool_view: pool_view,
            _pool: pool,
        }
    }
    fn takeover_newgrf() -> *const crate::newgrf_vehicle::Services {
        thread_local! {
            static TABLE: &'static crate::newgrf_vehicle::Services = {
                let table = crate::newgrf_vehicle::TEST_TABLE;
                Box::leak(Box::new(table))
            };
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    /// A road vehicle front engine of `owner`, with a custom service interval or not.
    fn road_vehicle(owner: CompanyID, custom: bool) {
        SHELLS.with_borrow_mut(|s| {
            let id = s.len();
            let v = crate::vehicle_base::VehicleRecord::new(
                std::ptr::without_provenance_mut(id + 1),
                crate::vehicle_type::VehicleType::VEH_ROAD,
            );
            crate::vehicle::VehicleRef::of(v).set_service_interval_is_custom(custom);
            write_field!(v, owner, owner);
            write_field!(v, index, crate::vehicle_base::pool_id(id));
            write_field!(
                v,
                subtype,
                1 << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying()
            );
            s.push(v);
            VEHICLES.with_borrow_mut(|all| all.put(crate::vehicle::VehicleRef::of(v)));
        });
    }

    /// `CmdChangeServiceInt` back to the default on a vehicle whose interval is custom and in
    /// percent: the execution stores the company's default interval, clears the custom flag,
    /// takes the company's percent setting (off for company 1) and only then marks the details
    /// window, at which both flags read their new values.
    #[test]
    fn change_service_int_to_default_clears_both_flags_before_the_details_window() {
        fn flags_at_details(effect: &crate::window_func::testing::Effect) {
            interval_at_details(effect);
            if let crate::window_func::testing::Effect::SetWindowDirty(
                crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
                _,
            ) = effect
            {
                SHELLS.with_borrow(|shells| {
                    let v = crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[0]).unwrap());
                    trace(format!(
                        "details custom {} percent {}",
                        v.service_interval_is_custom(),
                        v.service_interval_is_percent()
                    ));
                });
            }
        }
        let world = World::new();
        world.groups.clear();
        road_vehicle(CompanyID::from_base(1), true);
        SHELLS.with_borrow(|shells| {
            let v = crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[0]).unwrap());
            v.set_service_interval_is_percent(true);
        });
        let takeover = takeover_services();
        let transactions = crate::settings_table::services().transactions;
        set_current_company(CompanyID::from_base(1));
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(flags_at_details));
        let result = crate::test_kit::FakeCost::new();
        // SAFETY: The test's live tables and result storage.
        unsafe {
            crate::vehicle_transactions::cmd_change_service_int(
                transactions,
                result.as_ptr(),
                crate::command_type::DoCommandFlags::from_element(
                    crate::command_type::DoCommandFlag::Execute,
                ),
                crate::vehicle_transactions::CmdChangeServiceInt {
                    veh_id: crate::vehicle_type::VehicleID::from_base(0),
                    serv_int: 0,
                    is_custom: false,
                    is_percent: false,
                },
            );
        }
        crate::window_func::testing::observe(None);
        assert!(result.state().succeeded());
        let calls: Vec<String> = traced()
            .into_iter()
            .filter(|t| t.starts_with("interval") || t.starts_with("details"))
            .collect();
        assert_eq!(
            calls,
            [
                "interval 0 201 current 1",
                "details custom false percent false"
            ]
        );
        drop(takeover);
        SHELLS.with_borrow_mut(Vec::clear);
        drop(world);
    }

    /// `ChangeOwnershipOfCompanyItems` on a takeover (`economy.cpp:447-453`): each vehicle of
    /// the old owner whose interval is not custom runs the nested `CMD_CHANGE_SERVICE_INT`
    /// with the old owner as the current company, executed, not custom, and gets the buyer's
    /// default; a vehicle with a custom interval runs none.
    #[test]
    fn takeover_resets_each_non_custom_service_interval() {
        let world = World::new();
        world.groups.clear();
        road_vehicle(CompanyID::from_base(1), false);
        road_vehicle(CompanyID::from_base(1), true);
        road_vehicle(CompanyID::from_base(2), false);
        road_vehicle(CompanyID::from_base(1), false);
        let takeover = takeover_services();
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(interval_at_details));
        change_ownership_of_company_items(
            takeover.services,
            &ownership(),
            CompanyID::from_base(1),
            CompanyID::from_base(0),
        );
        crate::window_func::testing::observe(None);
        let details: Vec<_> = crate::window_func::testing::take()
            .into_iter()
            .filter(|e| {
                matches!(
                    e,
                    crate::window_func::testing::Effect::SetWindowDirty(
                        crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
                        _
                    )
                )
            })
            .collect();
        let intervals: Vec<String> = traced()
            .into_iter()
            .filter(|t| t.starts_with("interval"))
            .collect();
        // Company 0's road vehicle default is 200, its percent flag set; the walk first
        // copies both to company 1's defaults, which the command reads. Only the command's
        // execution stores, with company 1 current. The custom vehicle 1 and company 2's
        // vehicle 2 run no command.
        assert_eq!(
            intervals,
            ["interval 0 200 current 1", "interval 3 200 current 1"]
        );
        // Each execution then stores the flags, not custom and the company's percent, and
        // marks the vehicle's details window dirty.
        assert_eq!(
            details,
            [0, 3].map(|v| crate::window_func::testing::Effect::SetWindowDirty(
                crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
                crate::window_type::WindowNumber::from_base(v)
            ))
        );
        SHELLS.with_borrow(|shells| {
            for (i, (custom, percent)) in
                [(false, true), (true, false), (false, false), (false, true)]
                    .into_iter()
                    .enumerate()
            {
                let v = crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[i]).unwrap());
                assert_eq!(v.service_interval_is_custom(), custom, "vehicle {i}");
                assert_eq!(v.service_interval_is_percent(), percent, "vehicle {i}");
            }
        });
        SHELLS.with_borrow(|shells| {
            for (i, owner) in [0, 0, 2, 0].into_iter().enumerate() {
                assert_eq!(
                    read_field!(shells[i], owner),
                    CompanyID::from_base(owner),
                    "vehicle {i}"
                );
            }
        });
        drop(takeover);
        SHELLS.with_borrow_mut(Vec::clear);
        drop(world);
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod cash_error_tests {
    use crate::company::{Finances, check_company_has_money};
    use crate::control_codes::{SCC_ENCODED_INTERNAL, SCC_ENCODED_NUMERIC, SCC_RECORD_SEPARATOR};
    use crate::services::{ByteSpan, CommandCost, Cost};
    use crate::settings_type::settings_game;
    use crate::table::strings::STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY;
    use std::cell::{Cell, RefCell};

    /// The fixture's `CommandCost`: success and money.
    struct Result {
        ok: bool,
        money: i64,
    }
    thread_local! {
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static OWNER: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
        static ERRORS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        static MESSAGES: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
    }
    #[allow(unsafe_code, reason = "a load of the fixture's own result")]
    extern "C" fn money(cost: *const CommandCost) -> i64 {
        // SAFETY: Every fixture cost is a live `Result` of the test.
        unsafe { (&raw const (*cost.cast::<Result>()).money).read() }
    }
    #[allow(unsafe_code, reason = "a store to the fixture's own result")]
    extern "C" fn make_error(cost: *mut CommandCost, message: u32) {
        ERRORS.with_borrow_mut(|e| e.push(message));
        // SAFETY: Every fixture cost is a live `Result` of the test.
        unsafe { (&raw mut (*cost.cast::<Result>()).ok).write(false) };
    }
    #[allow(unsafe_code, reason = "the encoded bytes, live for the call")]
    extern "C" fn set_encoded_message(_: *mut CommandCost, message: ByteSpan) {
        // SAFETY: The caller's live encoded bytes.
        let bytes = unsafe { message.bytes() }.to_vec();
        MESSAGES.with_borrow_mut(|m| m.push(bytes));
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    fn utf8(codepoint: u32) -> Vec<u8> {
        let mut buffer = [0; 4];
        char::from_u32(codepoint)
            .unwrap()
            .encode_utf8(&mut buffer)
            .as_bytes()
            .to_vec()
    }

    /// `CheckCompanyHasMoney` on a cost of 21 for company 0, which holds 20: the cash error,
    /// and for the local company its encoded message, `GetEncodedString(..,
    /// cost.GetCost())`, written out from `GetEncodedStringWithArgs`: `SCC_ENCODED_INTERNAL`,
    /// the string ID in lowercase hexadecimal, a record separator, `SCC_ENCODED_NUMERIC` and
    /// the cost in hexadecimal. Another local company gets no message.
    #[test]
    fn cash_error_encodes_only_for_the_local_company() {
        static FINITE: bool = false;
        settings_game().difficulty.infinite_money.set(FINITE);
        let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
            local_company,
            ..crate::test_tables::SHARED
        }));
        // Company 0, which holds 20.
        let companies = crate::test_kit::TestCompanies::new().leak();
        companies.add(crate::company_type::CompanyID::from_base(0), |c| {
            c.finances.money = 20;
        });
        let finance = crate::company::FinanceServices {
            pool: companies.slot(),
            ..crate::test_tables::FINANCE
        };
        let costs = crate::services::CommandCostServices {
            make_error,
            money,
            set_encoded_message,
            ..crate::test_tables::COMMAND_COSTS
        };
        let mut expected = utf8(SCC_ENCODED_INTERNAL);
        expected
            .extend(format!("{:x}", STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY.base()).bytes());
        expected.extend(utf8(SCC_RECORD_SEPARATOR));
        expected.extend(utf8(SCC_ENCODED_NUMERIC));
        expected.extend(b"15");
        for (local, messages) in [(0, vec![expected]), (1, vec![])] {
            LOCAL.set(local);
            ERRORS.with_borrow_mut(Vec::clear);
            MESSAGES.with_borrow_mut(Vec::clear);
            let mut result = Result {
                ok: true,
                money: 21,
            };
            let cost = Cost(std::ptr::from_mut(&mut result).cast(), &costs);
            assert!(!check_company_has_money(shared, &finance, cost));
            assert!(!result.ok);
            assert_eq!(
                ERRORS.with_borrow(Clone::clone),
                [STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY.base()]
            );
            assert_eq!(
                MESSAGES.with_borrow(Clone::clone),
                messages,
                "local {local}"
            );
        }
        OWNER.set(std::ptr::null_mut());
    }
}
