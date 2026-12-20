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
        static CURRENT: Cell<u8> = const { Cell::new(0) };
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
        static TRACE: RefCell<Vec<[i64; 3]>> = const { RefCell::new(Vec::new()) };
    }

    fn record(entry: [i64; 3]) {
        TRACE.with_borrow_mut(|t| t.push(entry));
    }
    extern "C" fn current_company() -> u8 {
        CURRENT.get()
    }
    extern "C" fn set_current_company(id: u8) {
        CURRENT.set(id);
    }
    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }
    extern "C" fn company_finances(id: u8) -> *mut Finances {
        OWNERS
            .get()
            .get(usize::from(id))
            .copied()
            .unwrap_or(std::ptr::null_mut())
    }
    extern "C" fn company_valid(id: u8) -> bool {
        !company_finances(id).is_null()
    }
    extern "C" fn invalidate(id: u8) {
        record([3, i64::from(id), 0]);
    }
    extern "C" fn animation(x: i32, _: i32, _: i32, cost: i64) {
        record([53, i64::from(x / 16), cost]);
    }
    extern "C" fn colour(_: CompanyID) -> crate::gfx_type::TextColour {
        crate::gfx_type::TextColour::from_underlying(0)
    }
    /// The probe's `NetworkTextMessage` records the destination name's number and the amount.
    fn message(effect: &crate::news_func::testing::Effect) {
        use crate::news_func::testing::{Effect, Parameter};
        if let Effect::NetworkTextMessage { str, data, .. } = effect {
            let text = String::from_utf8(str.clone()).unwrap();
            let dest = text.rsplit(':').next().unwrap().parse::<i64>().unwrap();
            let Parameter::Integer(amount) = data else {
                panic!("give money passes an integer")
            };
            record([52, dest, *amount as i64]);
        }
    }
    extern "C" fn company(id: CompanyID) -> *mut OpenTTDCompany {
        assert!(company_valid(id.base()));
        std::ptr::without_provenance_mut(usize::from(id.base()) + 1)
    }
    extern "C" fn index(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    extern "C" fn finances(c: *mut OpenTTDCompany) -> *mut Finances {
        company_finances(index(c).base())
    }

    const FINANCE: FinanceServices = FinanceServices {
        set_current_company,
        networking,
        company_finances,
        company_get_finances: company_finances,
        invalidate_company_windows: invalidate,
    };
    const IDENTITY: crate::company_identity::Services = crate::company_identity::Services {
        company,
        finances,
        index,
        ..crate::test_tables::COMPANY_IDENTITY
    };
    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    /// The company table whose settings catalog holds `give_money` and `infinite_money`.
    fn services(give_money: &'static bool, infinite_money: &'static bool) -> Services {
        let shared = leak(crate::services::Services {
            current_company,
            company_valid,
            cost_animation: animation,
            map: crate::map_func::fixture::statics(),
            settings: leak(crate::settings_type::SettingAddresses {
                give_money,
                infinite_money,
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..crate::test_tables::SHARED
        });
        Services {
            cost: &COSTS,
            finance: &FINANCE,
            identity: &IDENTITY,
            shared,
            draw_string_company_colour: colour,
            ..crate::test_tables::COMPANY
        }
    }

    struct Run {
        old_max_loan: i64,
    }
    impl Run {
        fn start() -> Self {
            assert!(OWNERS.get().iter().all(|p| p.is_null()));
            OWNERS.set(std::array::from_fn(|_| {
                Box::into_raw(Box::new(unsafe { std::mem::zeroed::<Finances>() }))
            }));
            // A flat 64x64 map of clear tiles for `GetTilePixelZ` of the animation tile.
            let tiles = 1 << 12;
            let base: Box<[crate::map_func::BaseTileLayout]> =
                (0..tiles).map(|_| unsafe { std::mem::zeroed() }).collect();
            let extended: Box<[crate::map_func::ExtendedTileLayout]> =
                (0..tiles).map(|_| unsafe { std::mem::zeroed() }).collect();
            crate::map_func::fixture::set(
                crate::map_func::TileTypeAllocation {
                    base: Box::leak(base).as_ptr(),
                    extended: Box::leak(extended).as_ptr(),
                    count: tiles,
                    assertions: true,
                },
                6,
            );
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
            for owner in OWNERS.replace([std::ptr::null_mut(); 3]) {
                // SAFETY: Each owner is this test's own allocation; every access has ended.
                drop(unsafe { Box::from_raw(owner) });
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
            CURRENT.set(if self.op >= 24 && variant != 0 {
                Owner::OWNER_DEITY.base()
            } else {
                0
            });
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
            static ON: bool = true;
            static OFF: bool = false;
            let s = services(
                if variant == 13 { &OFF } else { &ON },
                if variant == 3 { &ON } else { &OFF },
            );
            let id = if (self.op == 21 || self.op >= 24) && variant == 255 {
                255
            } else {
                1
            };
            let flags = if self.execute {
                crate::command_type::DoCommandFlags::from_element(
                    crate::command_type::DoCommandFlag::Execute,
                )
                .base()
            } else {
                0
            };
            let mut result = CLEAR;
            let out = (&raw mut result).cast::<CommandCost>();
            match self.op {
                21 => openttd_rust_company_give_money(&s, out, flags, self.amount, id),
                22 => openttd_rust_company_increase_loan(&s, out, flags, variant, self.amount),
                23 => openttd_rust_company_decrease_loan(&s, out, flags, variant, self.amount),
                24 => openttd_rust_company_set_max_loan(&s, out, flags, id, self.amount),
                25 => openttd_rust_company_change_bank_balance(
                    &s,
                    out,
                    flags,
                    u32::from(variant % 2),
                    self.amount,
                    id,
                    if variant == 14 { 0 } else { variant },
                ),
                _ => unreachable!(),
            }
            result
        }
    }

    fn observation(result: Recorded) -> Vec<i64> {
        let mut values = vec![
            result.error,
            result.cost,
            i64::from(result.expense),
            result.param,
            i64::from(CURRENT.get()),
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
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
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
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let _run = Run::start();
        let finance = FinanceServices {
            company_finances: crate::test_tables::FINANCE.company_finances,
            ..FINANCE
        };
        let owner = OWNERS.get()[1];
        write_field!(owner, money, 100);
        subtract_money_from_company_fract(
            &finance,
            CompanyID::from_base(1),
            0x240,
            ExpensesType::EXPENSES_ROADVEH_RUN,
        );
        assert_eq!(read_field!(owner, money_fraction), 0xC0);
        assert_eq!(read_field!(owner, money), 97);
        TRACE.with_borrow(|t| assert_eq!(*t, [[3, 1, 0]]));
    }
}

/// Road build, clear and convert price saturation, rounding and independent type masks, with
/// unclassified `NewGRF` masks and extreme prices that the default maps never load.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod road_price_tests {
    use crate::economy_type::Price;
    use crate::road::{RoadTypeInfo, road_build_cost, road_clear_cost, road_convert_cost};
    use crate::road_type::RoadType;
    use std::cell::Cell;

    const PR_BUILD_ROAD: Price = Price::PR_BUILD_ROAD;
    const PR_CLEAR_ROAD: Price = Price::PR_CLEAR_ROAD;

    /// One stand-in `RoadTypeInfo` per road type; `road_info` returns its address.
    static INFOS: [u8; 2] = [0, 1];
    thread_local! {
        static TYPES: Cell<*const crate::type_availability::Services> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn road_info(rt: RoadType) -> *const RoadTypeInfo {
        (&raw const INFOS[usize::from(rt.to_underlying())]).cast()
    }
    extern "C" fn cost_multiplier(rti: *const RoadTypeInfo) -> u16 {
        if rti == road_info(RoadType::ROADTYPE_ROAD) {
            3
        } else if rti == road_info(RoadType::ROADTYPE_TRAM) {
            u16::MAX
        } else {
            unreachable!()
        }
    }
    extern "C" fn type_availability() -> *const crate::type_availability::Services {
        TYPES.with(Cell::get)
    }
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::road_type::RoadTypes;
    use crate::type_registry::{exchange_roadtypes_road, exchange_roadtypes_tram};

    #[test]
    fn road_price_saturation_rounding_and_type_masks() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        // Process-wide scalars, serialized by the lock and restored below.
        let saved = (
            price(PR_BUILD_ROAD),
            price(PR_CLEAR_ROAD),
            exchange_roadtypes_road(RoadTypes::from_element(RoadType::ROADTYPE_ROAD)),
            exchange_roadtypes_tram(RoadTypes::from_element(RoadType::ROADTYPE_TRAM)),
        );
        TYPES.with(|t| {
            t.set(Box::leak(Box::new(crate::type_availability::Services {
                road_cost_multiplier: cost_multiplier,
                road_info,
                ..crate::test_tables::TYPE_AVAILABILITY
            })));
        });
        let s = crate::services::Services {
            type_availability,
            ..crate::test_tables::SHARED
        };
        set_price(PR_BUILD_ROAD, 7);
        set_price(PR_CLEAR_ROAD, -27);
        assert_eq!(road_build_cost(&s, RoadType::ROADTYPE_ROAD), 2);
        assert_eq!(road_clear_cost(&s, RoadType::ROADTYPE_ROAD), -27);
        assert_eq!(
            road_convert_cost(&s, RoadType::ROADTYPE_ROAD, RoadType::ROADTYPE_ROAD),
            0
        );
        // Neither road nor tram: the source clear policy still earns removal value.
        exchange_roadtypes_road(RoadTypes::EMPTY);
        assert_eq!(road_clear_cost(&s, RoadType::ROADTYPE_ROAD), -28);
        set_price(PR_BUILD_ROAD, -7);
        assert_eq!(road_build_cost(&s, RoadType::ROADTYPE_ROAD), -3);
        assert_eq!(road_clear_cost(&s, RoadType::ROADTYPE_ROAD), -25);
        set_price(PR_BUILD_ROAD, i64::MAX);
        assert_eq!(
            road_build_cost(&s, RoadType::ROADTYPE_TRAM),
            1_152_921_504_606_846_975
        );
        assert_eq!(
            road_clear_cost(&s, RoadType::ROADTYPE_TRAM),
            -864_691_128_455_135_258
        );
        set_price(PR_BUILD_ROAD, i64::MIN);
        assert_eq!(
            road_build_cost(&s, RoadType::ROADTYPE_TRAM),
            -1_152_921_504_606_846_976
        );
        assert_eq!(
            road_clear_cost(&s, RoadType::ROADTYPE_TRAM),
            864_691_128_455_135_205
        );
        set_price(PR_BUILD_ROAD, saved.0);
        set_price(PR_CLEAR_ROAD, saved.1);
        exchange_roadtypes_road(saved.2);
        exchange_roadtypes_tram(saved.3);
    }
}

/// Company control: the first playable company and its allocation check, service intervals,
/// ownership errors with both original assertions before error selection, and the
/// special-owner takeover mask.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod control_tests {
    use crate::company::*;
    use crate::settings_table::VehicleDefaults;
    use crate::test_tables::{COMMAND_COSTS, COMPANY, COMPANY_IDENTITY, FINANCE, SHARED};
    use std::cell::{Cell, RefCell};

    /// Per company slot: `None` free, else whether it is an AI.
    type Slots = [Option<bool>; MAX_COMPANIES as usize];
    thread_local! {
        static SLOTS: RefCell<Slots> = const { RefCell::new([None; MAX_COMPANIES as usize]) };
        static CURRENT: Cell<u8> = const { Cell::new(0) };
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        /// Calls to `Company::CanAllocateItem`, each of which grants the native pool's
        /// allocation credit that the caller's next allocation consumes.
        static ALLOCATION_CHECKS: Cell<u32> = const { Cell::new(0) };
        /// What the next `Company::CanAllocateItem` returns, when set.
        static ALLOCATION_ANSWER: Cell<Option<bool>> = const { Cell::new(None) };
        static VEHICLE_DEFAULTS: Cell<[*mut VehicleDefaults; 2]> =
            const { Cell::new([std::ptr::null_mut(); 2]) };
    }
    /// The isolated child's native assertion results, in order.
    static FAILED: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());

    fn handle(id: CompanyID) -> *mut OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(id.base()) + 1)
    }
    extern "C" fn company(id: CompanyID) -> *mut OpenTTDCompany {
        handle(id)
    }
    extern "C" fn company_id(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    extern "C" fn next_company(from: u32) -> *mut OpenTTDCompany {
        SLOTS.with(|s| {
            let s = s.borrow();
            (from..u32::from(MAX_COMPANIES))
                .find(|&id| s[id as usize].is_some())
                .map_or(std::ptr::null_mut(), |id| {
                    handle(CompanyID::from_base(id as u8))
                })
        })
    }
    extern "C" fn is_ai(c: *mut OpenTTDCompany) -> bool {
        SLOTS.with(|s| s.borrow()[usize::from(company_id(c).base())].unwrap())
    }
    extern "C" fn company_valid(id: u8) -> bool {
        SLOTS.with(|s| s.borrow().get(usize::from(id)).copied().flatten().is_some())
    }
    extern "C" fn can_allocate() -> bool {
        ALLOCATION_CHECKS.set(ALLOCATION_CHECKS.get() + 1);
        ALLOCATION_ANSWER
            .get()
            .unwrap_or_else(|| SLOTS.with(|s| s.borrow().iter().any(Option::is_none)))
    }
    extern "C" fn current_company() -> u8 {
        CURRENT.get()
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
    extern "C" fn encode_owned_by(
        _: *mut crate::services::CommandCost,
        owner: Owner,
        tile: TileIndex,
    ) {
        log(format!("encode {} {}", owner.base(), tile.base()));
    }
    extern "C" fn error_owner(_: *mut crate::services::CommandCost, owner: Owner) {
        log(format!("owner {}", owner.base()));
    }
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED.lock().unwrap().push(false);
    }

    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    fn identity() -> crate::company_identity::Services {
        crate::company_identity::Services {
            company,
            index: company_id,
            next_company,
            is_ai,
            ..COMPANY_IDENTITY
        }
    }
    fn services() -> Services {
        let shared = leak(crate::services::Services {
            company_valid,
            current_company,
            local_company,
            ..SHARED
        });
        let costs = leak(crate::services::CommandCostServices {
            encode_owned_by,
            error,
            error_owner,
            zero,
            ..COMMAND_COSTS
        });
        Services {
            identity: leak(identity()),
            shared,
            cost: costs,
            can_allocate_company: can_allocate,
            ..COMPANY
        }
    }
    fn set(id: CompanyID, slot: Option<bool>) {
        SLOTS.with(|s| s.borrow_mut()[usize::from(id.base())] = slot);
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
        static OFFERED: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
    }
    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }
    extern "C" fn offered_company(id: CompanyID) -> *mut OpenTTDCompany {
        if id == CompanyID::from_base(1) {
            handle(id)
        } else {
            std::ptr::null_mut()
        }
    }
    extern "C" fn offered_finances(c: *mut OpenTTDCompany) -> *mut Finances {
        assert_eq!(company_id(c), CompanyID::from_base(1));
        OFFERED.get()
    }
    extern "C" fn human(_: *mut OpenTTDCompany) -> bool {
        false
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
        s.identity = leak(crate::company_identity::Services {
            company_if_valid: offered_company,
            finances: offered_finances,
            is_ai: human,
            ..identity()
        });
        NETWORKING.set(true);
        // SAFETY: Plain integer record.
        let mut offered: Box<Finances> = Box::new(unsafe { std::mem::zeroed() });
        OFFERED.set(&raw mut *offered);
        let ownership = crate::tile_owner::Context {
            services: std::ptr::null(),
            cost: std::ptr::null_mut(),
            ret: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
            road: std::ptr::null(),
        };
        for asked in [0, u16::MAX] {
            offered.bankrupt_asked = CompanyMask::from_base(asked);
            for current in (16..=u8::MAX).filter(|current| current % 64 >= 16) {
                CURRENT.set(current);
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
        OFFERED.set(std::ptr::null_mut());
    }

    /// The first existing human company wins, then the first free slot, then the first ID.
    #[test]
    fn first_playable_prefers_humans_then_free_slots() {
        let s = services();
        SLOTS.with(|slots| *slots.borrow_mut() = [None; MAX_COMPANIES as usize]);
        ALLOCATION_ANSWER.set(None);
        // Each selection, with the number of `Company::CanAllocateItem` calls it makes: a
        // human returns before the check; otherwise the check runs once and grants the
        // allocation credit that the caller's `new (vacant) Company` consumes.
        let select = |checks: u32| {
            ALLOCATION_CHECKS.set(0);
            let id = get_first_playable_company_id(&s).base();
            assert_eq!(
                ALLOCATION_CHECKS.get(),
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
        ALLOCATION_ANSWER.set(Some(false));
        assert_eq!(select(1), CompanyID::Begin.base(), "a refused allocation");
        ALLOCATION_ANSWER.set(None);
    }

    /// The company record the test passes; only its address is compared.
    const COMPANY_TWO: *mut OpenTTDCompany = std::ptr::dangling_mut();
    extern "C" fn company_defaults(c: *mut OpenTTDCompany) -> *mut VehicleDefaults {
        assert_eq!(c, COMPANY_TWO);
        VEHICLE_DEFAULTS.get()[0]
    }

    /// Each vehicle type reads its own interval field of the company's or, with no company,
    /// the client's defaults, ignoring the percent flag.
    #[test]
    fn service_intervals_read_the_type_field() {
        let identity = crate::company_identity::Services {
            vehicle_defaults: company_defaults,
            ..crate::test_tables::COMPANY_IDENTITY
        };
        for percent in [false, true] {
            let mut company = VehicleDefaults {
                servint_ispercent: percent,
                servint_trains: 0,
                servint_roadveh: 121,
                servint_aircraft: 65535,
                servint_ships: 423,
            };
            let mut client = VehicleDefaults {
                servint_ispercent: !percent,
                servint_trains: 224,
                servint_roadveh: 0,
                servint_aircraft: 426,
                servint_ships: 65535,
            };
            VEHICLE_DEFAULTS.set([&raw mut company, &raw mut client]);
            let settings = crate::settings_table::Services {
                client_vehicle_defaults: &raw mut client,
                ..crate::test_tables::SETTINGS
            };
            for (kind, company_interval, client_interval) in [
                (crate::vehicle_type::VehicleType::VEH_TRAIN, 0, 224),
                (crate::vehicle_type::VehicleType::VEH_ROAD, 121, 0),
                (crate::vehicle_type::VehicleType::VEH_AIRCRAFT, 65535, 426),
                (crate::vehicle_type::VehicleType::VEH_SHIP, 423, 65535),
            ] {
                assert_eq!(
                    company_service_interval(&settings, &identity, Some(COMPANY_TWO), kind),
                    company_interval
                );
                assert_eq!(
                    company_service_interval(&settings, &identity, None, kind),
                    client_interval
                );
            }
            VEHICLE_DEFAULTS.set([std::ptr::null_mut(); 2]);
        }
    }

    /// The current company owns; another owner fails with the owned-by error, encoded with its
    /// owner only for the local company.
    #[test]
    fn ownership_errors() {
        let s = services();
        CURRENT.set(0);
        for observer in [0, CompanyID::COMPANY_SPECTATOR.base()] {
            LOCAL.set(observer);
            assert_eq!(
                check(&s, CompanyID::from_base(0), TileIndex::from_base(1)),
                ["zero"]
            );
            for owner in [CompanyID::from_base(3), Owner::OWNER_NONE] {
                let mut expected = vec![format!("error {}", STR_ERROR_OWNED_BY.base())];
                if observer == 0 {
                    expected.extend([
                        format!("encode {} 1", owner.base()),
                        format!("owner {}", owner.base()),
                    ]);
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
        if crate::services_assert::isolate_test_check(
            "company::tests::control_tests::ownership_assertions_precede_error_selection",
            record_failure,
        ) {
            return;
        }
        let s = services();
        CURRENT.set(0);
        LOCAL.set(CompanyID::COMPANY_SPECTATOR.base());
        for (owner, tile) in [
            (Owner::OWNER_END, TileIndex::from_base(1)),
            (Owner::OWNER_TOWN, TileIndex::from_base(0)),
        ] {
            FAILED.lock().unwrap().clear();
            assert_eq!(
                check(&s, owner, tile),
                [format!("error {}", STR_ERROR_OWNED_BY.base())]
            );
            assert_eq!(*FAILED.lock().unwrap(), [false], "owner {}", owner.base());
        }
        LOCAL.set(0);
        FAILED.lock().unwrap().clear();
        assert_eq!(
            check(&s, Owner::OWNER_TOWN, TileIndex::from_base(0)),
            [
                format!("error {}", STR_ERROR_OWNED_BY.base()),
                format!("encode {} 0", Owner::OWNER_TOWN.base()),
            ]
        );
        assert_eq!(*FAILED.lock().unwrap(), [false]);
    }
}

/// Competitor posts return to the caller before each post: `on_tick_companies`' return
/// protocol, driven by a loop of the native caller's form (`while on_tick(..) { Post }`).
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod competitor_tests {
    use crate::company::*;
    use crate::test_tables::{COMPANY, COMPANY_IDENTITY, FINANCE, SHARED};
    use std::cell::{Cell, RefCell};

    thread_local! {
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static MAX_COMPETITORS: Cell<u8> = const { Cell::new(0) };
        static COMPANY_LIMIT: Cell<u8> = const { Cell::new(15) };
        static INTERVAL: Cell<u16> = const { Cell::new(0) };
    }
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn none(_: CompanyID) -> *mut OpenTTDCompany {
        std::ptr::null_mut()
    }
    extern "C" fn end(_: u32) -> *mut OpenTTDCompany {
        std::ptr::null_mut()
    }
    extern "C" fn no_companies() -> usize {
        0
    }
    extern "C" fn reset_timeout(ticks: u32) {
        TRACE.with(|t| t.borrow_mut().push(format!("timeout {ticks}")));
    }
    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    fn services() -> Services {
        let shared = leak(crate::services::Services {
            settings: leak(crate::settings_type::SettingAddresses {
                max_no_competitors: MAX_COMPETITORS.with(Cell::as_ptr),
                max_companies: COMPANY_LIMIT.with(Cell::as_ptr),
                competitors_interval: INTERVAL.with(Cell::as_ptr),
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..SHARED
        });
        Services {
            shared,
            finance: leak(FinanceServices {
                networking: no,
                ..FINANCE
            }),
            identity: leak(crate::company_identity::Services {
                company_if_valid: none,
                next_company: end,
                ..COMPANY_IDENTITY
            }),
            new_competitor_timeout_has_fired: yes,
            company_count: no_companies,
            new_competitor_timeout_reset: reset_timeout,
            ..COMPANY
        }
    }

    #[test]
    fn competitor_posts_return_before_each_post() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let s = services();
        let saved_mode = crate::session::game_mode();
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        for change_limit in [false, true] {
            TRACE.with(|t| t.borrow_mut().clear());
            // SAFETY: The process-wide tick cursor, serialized by the lock.
            let cursor = unsafe { *openttd_rust_company_tick() };
            MAX_COMPETITORS.set(2);
            INTERVAL.set(0);
            // The timeout draws once from OWNER_NONE's script state: seeded [0x01234567,
            // 0x89ABCDEF], `Randomizer::Next` gives 0xE02468AB, which scales to 4859 of the
            // 22200 / 4 = 5550 range, so the timeout is 22200 + 4859 - 22200 / 8 = 24284.
            let state = crate::script_object::get_randomizer(Owner::OWNER_NONE);
            // SAFETY: The process-wide state, serialized by the lock.
            let saved_state = unsafe { *state };
            // SAFETY: As above.
            unsafe { (*state).state = [0x0123_4567, 0x89AB_CDEF] };
            let mut tick = Tick::default();
            let mut posts = 0;
            while on_tick_companies(&s, &mut tick) {
                assert!(
                    TRACE.with(|t| t.borrow().is_empty()),
                    "the caller posts before the timeout"
                );
                posts += 1;
                if change_limit {
                    MAX_COMPETITORS.set(1);
                }
            }
            assert_eq!(posts, if change_limit { 1 } else { 2 });
            // The competitor timeout reads the same settings and game mode in place.
            INTERVAL.set(1);
            MAX_COMPETITORS.set(1);
            assert_eq!(openttd_rust_company_competitor_timeout_abi(&s), 1);
            MAX_COMPETITORS.set(0);
            assert_eq!(openttd_rust_company_competitor_timeout_abi(&s), 0);
            MAX_COMPETITORS.set(1);
            INTERVAL.set(0);
            assert_eq!(openttd_rust_company_competitor_timeout_abi(&s), 0);
            assert_eq!(TRACE.with(|t| t.borrow().clone()), ["timeout 24284"]);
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

/// Company startup and control continuations: the AI startup continuation and abandoned
/// frames, and a network client's local switch before the face and settings sync. Company 2
/// is the slot every allocation takes.
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
mod startup_tests {
    use crate::company::*;
    use crate::company_type::CompanyManagerFace;
    use crate::gfx_type::Colours;
    use crate::livery::{Livery, LiveryScheme};
    use crate::news_func::testing::Effect;
    use crate::test_tables::{
        COMMAND_COSTS, COMMAND_POST, COMPANY, COMPANY_IDENTITY, ENGINE, FACES, FINANCE,
        FLEET_GROUPS, MOVEMENT, NETWORK_CLIENT, NETWORK_COMMAND, NETWORK_FRAME, OBJECTIVES, SHARED,
        TYPE_AVAILABILITY,
    };
    use std::cell::{Cell, RefCell};

    const ID: u8 = 2;
    /// Company 2's native record: colour, liveries, face bits and president.
    struct Record {
        colour: Colours,
        liveries: [Livery; LiveryScheme::LS_END.to_underlying() as usize],
        face_bits: u32,
        president: (u32, u32),
    }
    thread_local! {
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static RECORD: RefCell<Record> = RefCell::new(Record {
            colour: Colours::COLOUR_BEGIN,
            liveries: [Livery::default(); LiveryScheme::LS_END.to_underlying() as usize],
            face_bits: 0,
            president: (0, 0),
        });
        static FINANCES: Cell<*mut Finances> = const { Cell::new(std::ptr::null_mut()) };
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
        static SERVER: Cell<bool> = const { Cell::new(false) };
        static CURRENT: Cell<u8> = const { Cell::new(18) };
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static OWN_CLIENT: Cell<u32> = const { Cell::new(0) };
        static POST: Cell<*const crate::command_post::Services> = const { Cell::new(std::ptr::null()) };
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
                    (LOCAL.get(), CURRENT.get()),
                    (
                        CompanyID::COMPANY_SPECTATOR.base(),
                        CompanyID::COMPANY_SPECTATOR.base()
                    )
                );
                "chat"
            }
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
    extern "C" fn company(id: CompanyID) -> *mut OpenTTDCompany {
        assert_eq!(id, CompanyID::from_base(ID));
        handle()
    }
    extern "C" fn company_id(_: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base(ID)
    }
    /// Company 2 is valid once allocated; it is the AI.
    extern "C" fn company_if_valid(id: CompanyID) -> *mut OpenTTDCompany {
        if company_valid(id.base()) {
            handle()
        } else {
            std::ptr::null_mut()
        }
    }
    extern "C" fn ai_company(_: *mut OpenTTDCompany) -> bool {
        true
    }
    extern "C" fn finances(_: *mut OpenTTDCompany) -> *mut Finances {
        FINANCES.get()
    }
    extern "C" fn no_company(_: u32) -> *mut OpenTTDCompany {
        std::ptr::null_mut()
    }
    extern "C" fn colour(_: *mut OpenTTDCompany) -> Colours {
        RECORD.with(|r| r.borrow().colour)
    }
    extern "C" fn set_colour(_: *mut OpenTTDCompany, value: Colours) {
        RECORD.with(|r| r.borrow_mut().colour = value);
    }
    extern "C" fn livery(_: *mut OpenTTDCompany) -> *mut Livery {
        RECORD.with(|r| r.borrow_mut().liveries.as_mut_ptr())
    }
    extern "C" fn face(_: *mut OpenTTDCompany) -> *mut CompanyManagerFace {
        std::ptr::without_provenance_mut(1)
    }
    extern "C" fn face_bits(_: *mut CompanyManagerFace) -> *mut u32 {
        RECORD.with(|r| &raw mut r.borrow_mut().face_bits)
    }
    extern "C" fn set_president_name_1(_: *mut OpenTTDCompany, value: StringID) {
        RECORD.with(|r| r.borrow_mut().president.0 = value.base());
    }
    extern "C" fn set_president_name_2(_: *mut OpenTTDCompany, value: u32) {
        RECORD.with(|r| r.borrow_mut().president.1 = value);
    }
    extern "C" fn utf8_length(_: *const u8, size: usize) -> usize {
        size
    }
    extern "C" fn no_draw(_: *mut std::ffi::c_void) -> u32 {
        0
    }
    extern "C" fn one_style() -> u32 {
        1
    }
    extern "C" fn no_vars(_: u32) -> crate::company_manager_face::FaceVars {
        crate::company_manager_face::FaceVars {
            data: std::ptr::null(),
            size: 0,
        }
    }
    extern "C" fn face_spec(_: u32) -> *const crate::company_manager_face::FaceSpec {
        std::ptr::without_provenance(1)
    }
    extern "C" fn set_style(_: *mut CompanyManagerFace, _: u32) {}
    extern "C" fn set_style_label(
        _: *mut CompanyManagerFace,
        _: *const crate::company_manager_face::FaceSpec,
    ) {
    }
    extern "C" fn style(_: *mut CompanyManagerFace) -> u32 {
        0
    }
    extern "C" fn no_group(_: u32) -> crate::fleet::GroupRecord {
        crate::fleet::GroupRecord {
            shell: std::ptr::null_mut(),
            group: std::ptr::null_mut(),
            statistics: std::ptr::null_mut(),
            index: 0,
        }
    }
    extern "C" fn legend() {
        trace("legend");
    }
    extern "C" fn reset_colourmap() {
        trace("colourmap");
    }
    extern "C" fn screen_dirty() {
        trace("screen");
    }
    extern "C" fn company_valid(id: u8) -> bool {
        id == ID && !FINANCES.get().is_null()
    }
    extern "C" fn command_post() -> &'static crate::command_post::Services {
        // SAFETY: Leaked by `services` for the test process.
        unsafe { &*POST.get() }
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
    extern "C" fn no_client(_: u32) -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }
    extern "C" fn no_engine(_: u32) -> *const crate::engine::Lifecycle {
        std::ptr::null()
    }
    extern "C" fn no_rail_type_info(
        _: crate::rail_type::RailType,
    ) -> *const crate::rail::RailTypeInfo {
        std::ptr::null()
    }
    extern "C" fn no_rail_label(_: *const crate::rail::RailTypeInfo) -> u32 {
        0
    }
    extern "C" fn no_road_info(_: crate::road_type::RoadType) -> *const crate::road::RoadTypeInfo {
        std::ptr::null()
    }
    extern "C" fn no_road_label(
        _: *const crate::road::RoadTypeInfo,
    ) -> crate::road_type::RoadTypeLabel {
        crate::road_type::RoadTypeLabel::from_base(0)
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
    extern "C" fn current() -> u8 {
        CURRENT.get()
    }
    extern "C" fn set_current(id: u8) {
        CURRENT.set(id);
    }
    extern "C" fn local() -> u8 {
        LOCAL.get()
    }
    extern "C" fn set_local(id: u8) {
        LOCAL.set(id);
        trace("local");
    }
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn allocate(index: CompanyID, is_ai: bool) -> *mut OpenTTDCompany {
        assert_eq!(index, CompanyID::Invalid);
        // SAFETY: Plain integer record, freed by `reset`.
        let finances = Box::into_raw(Box::new(unsafe { std::mem::zeroed::<Finances>() }));
        FINANCES.set(finances);
        trace(format!("allocate, ai {is_ai}"));
        handle()
    }
    extern "C" fn rail_types(_: *mut OpenTTDCompany, _: crate::rail_type::RailTypes) {
        trace("rail types");
    }
    extern "C" fn road_types(_: *mut OpenTTDCompany, _: crate::road_type::RoadTypes) {
        trace("road types");
    }
    extern "C" fn inaugurated(_: *mut OpenTTDCompany, _: crate::timer_game_economy::EconomyYear) {}
    extern "C" fn inaugurated_calendar(
        _: *mut OpenTTDCompany,
        _: crate::timer_game_calendar::CalendarYear,
    ) {
    }
    extern "C" fn parse_face(_: *mut OpenTTDCompany) -> bool {
        trace("parse face");
        false
    }
    extern "C" fn default_settings(id: CompanyID) {
        assert_eq!(id, CompanyID::from_base(ID));
        trace("settings");
    }
    extern "C" fn admin_new(c: *mut OpenTTDCompany) {
        assert_eq!(c, handle());
        trace("admin");
    }
    extern "C" fn send_face(c: *mut OpenTTDCompany) {
        assert_eq!(c, handle());
        assert_eq!((LOCAL.get(), CURRENT.get()), (ID, ID));
        trace("face");
    }
    extern "C" fn sync() {
        trace("sync");
    }
    extern "C" fn close_construction() {
        trace("construction");
    }

    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    fn shared() -> &'static crate::services::Services {
        leak(crate::services::Services {
            random: no_draw,
            utf8_length,
            screen_dirty,
            company_valid,
            current_company: current,
            local_company: local,
            set_local_company_id: set_local,
            command_post,
            network_client_info: no_client,
            type_availability,
            rail_type_info: no_rail_type_info,
            rail_type_label: no_rail_label,
            movement: leak(crate::movement::MovementServices { ..MOVEMENT }),
            ..SHARED
        })
    }
    fn identity(
        shared: &'static crate::services::Services,
    ) -> &'static crate::company_identity::Services {
        leak(crate::company_identity::Services {
            shared,
            faces: leak(crate::company_manager_face::Services {
                count: one_style,
                vars: no_vars,
                spec: face_spec,
                set_style,
                set_style_label,
                style,
                bits: face_bits,
                ..FACES
            }),
            groups: leak(crate::fleet::GroupServices {
                next_group: no_group,
                ..FLEET_GROUPS
            }),
            company,
            company_if_valid,
            is_ai: ai_company,
            next_company: no_company,
            index: company_id,
            finances,
            colour,
            set_colour,
            livery,
            face,
            set_president_name_1,
            set_president_name_2,
            randomizer: Box::into_raw(Box::new(crate::random_func::Randomizer::default())),
            build_owner_legend: legend,
            reset_colourmap,
            ..COMPANY_IDENTITY
        })
    }
    /// The fixture's `FixtureReset`: company services over company 2's record, with the
    /// network leg (`NetworkServerNewCompany`) seeing a non-server company table.
    fn services(network: bool, is_server: bool) -> &'static Services {
        reset();
        NETWORKING.set(network);
        SERVER.set(is_server);
        let shared = shared();
        let mut capabilities = crate::engine_capabilities::TEST_TABLE;
        capabilities.next = no_engine;
        let capabilities = leak(capabilities);
        ENGINES.set(leak(crate::engine::Services {
            capabilities,
            types: leak(crate::type_availability::Services {
                capabilities,
                shared,
                road_info: no_road_info,
                road_label: no_road_label,
                ..TYPE_AVAILABILITY
            }),
            ..ENGINE
        }));
        let s = leak(Services {
            identity: identity(shared),
            shared,
            finance: leak(FinanceServices {
                networking,
                set_current_company: set_current,
                ..FINANCE
            }),
            cost: &COMMAND_COSTS,
            objectives,
            engines,
            network_server: server,
            can_allocate_company: yes,
            allocate_company: allocate,
            set_avail_railtypes: rail_types,
            set_avail_roadtypes: road_types,
            set_inaugurated_year: inaugurated,
            set_inaugurated_year_calendar: inaugurated_calendar,
            parse_company_manager_face: parse_face,
            set_default_company_settings: default_settings,
            network_admin_company_new: admin_new,
            send_company_manager_face: send_face,
            sync_company_settings: sync,
            close_construction_windows: close_construction,
            ..COMPANY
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
        FRAME.set(leak(crate::network_frame::Services {
            command,
            client: leak(crate::network_client::Services {
                own_client_id: OWN_CLIENT.with(Cell::as_ptr),
                ..NETWORK_CLIENT
            }),
            ..NETWORK_FRAME
        }));
        POST.set(leak(crate::command_post::Services {
            network: network_command,
            ..COMMAND_POST
        }));
        s
    }
    fn reset() {
        // `GeneratePresidentName` formats through the recording `GetString`.
        crate::news_func::testing::take();
        crate::news_func::testing::observe(Some(news_call));
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window_call));
        TRACE.with(|t| t.borrow_mut().clear());
        CURRENT.set(18);
        LOCAL.set(0);
        let finances = FINANCES.replace(std::ptr::null_mut());
        if !finances.is_null() {
            // SAFETY: Allocated by `allocate`.
            drop(unsafe { Box::from_raw(finances) });
        }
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
        // SAFETY: The process-wide colour cache, serialized by the game-state test lock.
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
    const STARTED: [&str; 8] = [
        "allocate, ai true",
        "rail types",
        "road types",
        "settings",
        "window",
        "window",
        "window",
        "legend",
    ];

    /// Arm company 2's AI start: the scripts' company table is this test's, and the running
    /// configuration has an info, so `AI::StartNew` reaches the recording instance leaves.
    #[expect(unsafe_code, reason = "builds the running configuration")]
    fn arm_start(s: &'static Services) -> *mut crate::script_info::Info {
        crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = s);
        crate::script_instance::tests::POOL_SIZE.set(15);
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
        crate::script_instance::tests::POOL_SIZE.set(0);
    }

    /// An AI company's startup runs `AI::StartNew`, whose instance leaves run before its
    /// script-window invalidation, then creates the new-company events for the AIs and the
    /// Game Script; a command's AI startup then announces the company and invalidates the
    /// script windows.
    #[test]
    #[expect(unsafe_code, reason = "pops the new AI's queue")]
    fn ai_startup_creates_the_events_after_the_start() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        colour_scope(|| {
            let s = services(false, false);
            let info = arm_start(s);
            let created = do_startup_new_company(s, std::ptr::null_mut(), true, CompanyID::Invalid);
            assert_eq!(created, Ok(handle()));
            assert_eq!(
                crate::script_instance::tests::take(),
                ["ai_new", "ai_initialize", "load_on_stack"]
            );
            assert_eq!(CURRENT.get(), 18, "the start restores the current company");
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

    /// A raise in the AI's initialization leaves the new company in the pool and returns at
    /// once: no events, and the command skips the admin announcement, the script-window
    /// invalidations and its cost.
    #[test]
    fn a_raised_ai_start_keeps_the_company_and_skips_the_rest() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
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
            assert_eq!(CURRENT.get(), 18, "the backup restores on the raise");
            let mut expected: Vec<String> = STARTED.iter().map(|&e| e.to_owned()).collect();
            expected.push("window".to_owned());
            assert_eq!(traced(), expected);
            assert!(company_valid(ID), "the company stays");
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
            assert!(company_valid(ID), "the company stays");
            disarm_start(info);
            finish();
        });
    }

    /// A network client's new company switches the local company before the face and
    /// settings sync, and only when the client asked for it.
    #[test]
    fn network_local_switch_precedes_face_and_settings_sync() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        colour_scope(|| {
            for matching_client in [false, true] {
                let s = services(true, false);
                LOCAL.set(CompanyID::COMPANY_SPECTATOR.base());
                CURRENT.set(CompanyID::COMPANY_SPECTATOR.base());
                OWN_CLIENT.set(if matching_client { 7 } else { 8 });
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
                            "screen",
                            "classes",
                            "classes",
                            "classes",
                            "colourmap",
                            "face",
                            "sync",
                            "screen",
                        ]
                        .map(str::to_owned),
                    );
                }
                expected.extend(["classes", "classes", "classes", "zero"].map(str::to_owned));
                assert_eq!(traced(), expected, "matching client {matching_client}");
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
        static OWNERS: RefCell<Vec<*mut Finances>> = const { RefCell::new(Vec::new()) };
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    fn handle(id: usize) -> *mut OpenTTDCompany {
        std::ptr::without_provenance_mut(id + 1)
    }
    extern "C" fn next(from: u32) -> *mut OpenTTDCompany {
        OWNERS.with(|o| {
            let o = o.borrow();
            (from as usize..o.len())
                .find(|&i| !o[i].is_null())
                .map_or(std::ptr::null_mut(), handle)
        })
    }
    extern "C" fn index(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    extern "C" fn finances(c: *mut OpenTTDCompany) -> *mut Finances {
        OWNERS.with(|o| o.borrow()[usize::from(index(c).base())])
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
    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    fn owner(money: i64, loan: i64, months: u8) -> *mut Finances {
        // SAFETY: Plain integer record; freed at the end of the test.
        let mut p: Box<Finances> = Box::new(unsafe { std::mem::zeroed() });
        p.money = money;
        p.current_loan = loan;
        p.months_of_bankruptcy = months;
        // The native default: the economy's maximum loan.
        p.max_loan = crate::company_base::COMPANY_MAX_LOAN_DEFAULT;
        Box::into_raw(p)
    }

    #[test]
    fn network_client_never_deletes_bankrupt_companies() {
        static FINITE: bool = false;
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let economy = openttd_rust_economy_state();
        let saved = read_field!(economy, max_loan);
        write_field!(economy, max_loan, 300_000);
        OWNERS.with(|o| {
            *o.borrow_mut() = vec![
                owner(1_000_000, 0, 0),
                owner(-500_000, 100_000, 9),
                owner(-500_000, 100_000, 9),
            ];
        });
        let s = Services {
            identity: leak(crate::company_identity::Services {
                admin_update,
                next_company: next,
                index,
                finances,
                ..COMPANY_IDENTITY
            }),
            shared: leak(crate::services::Services {
                local_company: local,
                settings: leak(crate::settings_type::SettingAddresses {
                    infinite_money: &raw const FINITE,
                    ..crate::settings_type::SettingAddresses::NULL
                }),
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
        OWNERS.with(|o| {
            let o = o.borrow();
            for (&p, months) in o.iter().zip([0, 10, 10]) {
                assert_eq!(read_field!(p, months_of_bankruptcy), months);
                // SAFETY: Allocated by `owner`.
                drop(unsafe { Box::from_raw(p) });
            }
        });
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
        COMMANDS, COMPANY, COMPANY_IDENTITY, FINANCE, FLEET_GROUPS, MOVEMENT, OBJECTIVES, SETTINGS,
        SHARED, STATION_COMMANDS, STATION_WORLD, SUBSIDY, VEHICLE,
    };
    use std::cell::{Cell, RefCell};

    const COUNT: usize = 3;
    thread_local! {
        static FINANCES: Cell<[*mut Finances; COUNT]> = const { Cell::new([std::ptr::null_mut(); COUNT]) };
        static AI: Cell<[bool; COUNT]> = const { Cell::new([false; COUNT]) };
        static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static CURRENT: Cell<u8> = const { Cell::new(0) };
        static LOCAL: Cell<u8> = const { Cell::new(0) };
        static TOWNS: RefCell<Vec<*mut crate::town::State>> = const { RefCell::new(Vec::new()) };
        /// The one group's Rust owner, which also stands for its shell.
        static GROUP: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
        static STATION_OWNER: Cell<u8> = const { Cell::new(0) };
        static RENEWALS: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
        static STATS: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
        static INFRASTRUCTURE: Cell<[*mut crate::company_base::CompanyInfrastructure; COUNT]> =
            const { Cell::new([std::ptr::null_mut(); COUNT]) };
        static DEFAULTS: Cell<[*mut crate::settings_table::VehicleDefaults; COUNT]> =
            const { Cell::new([std::ptr::null_mut(); COUNT]) };
        /// The vehicle pool: each record, null once destroyed.
        static VEHICLES: RefCell<Vec<*mut crate::vehicle_base::VehicleRecord>> =
            const { RefCell::new(Vec::new()) };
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
    fn valid(id: u8) -> bool {
        usize::from(id) < COUNT && !finances_of(usize::from(id)).is_null()
    }
    extern "C" fn company(id: CompanyID) -> *mut OpenTTDCompany {
        assert!(valid(id.base()), "Company::Get({})", id.base());
        handle(id)
    }
    extern "C" fn company_if_valid(id: CompanyID) -> *mut OpenTTDCompany {
        if valid(id.base()) {
            handle(id)
        } else {
            std::ptr::null_mut()
        }
    }
    extern "C" fn index(c: *mut OpenTTDCompany) -> CompanyID {
        CompanyID::from_base((c.addr() - 1) as u8)
    }
    extern "C" fn finances(c: *mut OpenTTDCompany) -> *mut Finances {
        finances_of(usize::from(index(c).base()))
    }
    extern "C" fn next_company(from: u32) -> *mut OpenTTDCompany {
        (from as usize..COUNT)
            .find(|&id| !finances_of(id).is_null())
            .map_or(std::ptr::null_mut(), |id| {
                handle(CompanyID::from_base(id as u8))
            })
    }
    extern "C" fn is_ai(c: *mut OpenTTDCompany) -> bool {
        AI.get()[usize::from(index(c).base())]
    }
    extern "C" fn company_valid(id: u8) -> bool {
        valid(id)
    }
    extern "C" fn company_finances(id: u8) -> *mut Finances {
        if valid(id) {
            finances_of(usize::from(id))
        } else {
            std::ptr::null_mut()
        }
    }
    extern "C" fn current_company() -> u8 {
        CURRENT.get()
    }
    extern "C" fn set_current_company(id: u8) {
        CURRENT.set(id);
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn invalidate(_: u8) {}
    extern "C" fn admin_update(c: *mut OpenTTDCompany) {
        trace(format!("admin {}", index(c).base()));
    }
    extern "C" fn renewal_head(_: *const OpenTTDCompany) -> *mut crate::fleet::EngineRenewList {
        RENEWALS.with(Cell::as_ptr).cast()
    }
    extern "C" fn town_next_id(from: u32) -> u32 {
        let count = TOWNS.with_borrow(Vec::len) as u32;
        if from < count { from } else { u32::MAX }
    }
    extern "C" fn town_owner_by_id(id: u32) -> *mut crate::town::State {
        TOWNS.with_borrow(|t| t[id as usize])
    }
    extern "C" fn vehicle_next(from: u32) -> Option<crate::vehicle::VehicleRef> {
        VEHICLES.with_borrow(|v| {
            v.iter()
                .skip(from as usize)
                .find(|p| !p.is_null())
                .map(|&p| crate::vehicle::VehicleRef(std::ptr::NonNull::new(p.cast()).unwrap()))
        })
    }
    unsafe extern "C" fn vehicle_id(v: *mut crate::vehicle_base::VehicleRecord) -> u32 {
        VEHICLES.with_borrow(|all| all.iter().position(|&p| p.cast() == v).unwrap() as u32)
    }
    extern "C" fn destroy_vehicle(v: crate::vehicle::VehicleRef) {
        // SAFETY: A live record of the fixture's pool.
        let id = unsafe { vehicle_id(v.0.as_ptr()) };
        trace(format!("destroy vehicle {id}"));
        // `delete v` of a head frees its chain: each part leaves the pool.
        let mut part = v.0.as_ptr().cast::<crate::vehicle_base::VehicleRecord>();
        while !part.is_null() {
            let next = read_field!(part, next);
            VEHICLES.with_borrow_mut(|all| {
                for slot in all.iter_mut().filter(|p| **p == part) {
                    *slot = std::ptr::null_mut();
                }
            });
            // SAFETY: The test's own record, out of the pool and no longer referenced.
            unsafe { crate::vehicle_base::VehicleRecord::delete(part) };
            part = next;
        }
    }
    extern "C" fn screen_dirty() {
        trace("screen");
    }
    extern "C" fn infrastructure(
        c: *mut OpenTTDCompany,
    ) -> *mut crate::company_base::CompanyInfrastructure {
        INFRASTRUCTURE.get()[usize::from(index(c).base())]
    }
    /// The identity table `CompanyInfrastructure::get` resolves: `Company::Get` over the
    /// fixture's handles and `&c->infrastructure` of each.
    extern "C" fn company_identity() -> *const crate::company_identity::Services {
        thread_local! {
            static TABLE: &'static crate::company_identity::Services =
                leak(crate::company_identity::Services {
                    company,
                    index,
                    infrastructure,
                    ..COMPANY_IDENTITY
                });
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    /// `Station::Iterate()` over the one station, whose service record is never read here.
    extern "C" fn for_each_station(context: *mut c_void, visit: crate::services::StationVisitor) {
        // SAFETY: The visitor and its context come from `Services::for_each_station`.
        unsafe {
            visit(
                context,
                std::ptr::without_provenance(1),
                std::ptr::null_mut(),
                0,
            );
        }
    }
    extern "C" fn station_owner(_: *mut crate::station::BaseStation) -> u8 {
        STATION_OWNER.get()
    }
    extern "C" fn set_station_owner(_: *mut crate::station::BaseStation, owner: u8) {
        STATION_OWNER.set(owner);
        trace(format!("station owner {owner}"));
    }
    extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
        const WORLD: crate::station_service::World = crate::station_service::World {
            station_owner,
            ..STATION_WORLD
        };
        // The command table whose company getter the group bodies reach the company table by.
        const COMMAND: crate::services::CommandServices = crate::services::CommandServices {
            company: fleet_company,
            ..COMMANDS
        };
        const TABLE: crate::station_cmd::CommandServicesTable =
            crate::station_cmd::CommandServicesTable {
                station: std::ptr::from_ref(&WORLD),
                set_station_owner,
                command: std::ptr::from_ref(&COMMAND),
                ..STATION_COMMANDS
            };
        std::ptr::from_ref(&TABLE)
    }
    extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
        const TABLE: crate::newgrf_vehicle::Services =
            crate::newgrf_vehicle::TEST_TABLE.with_index(vehicle_id);
        std::ptr::from_ref(&TABLE)
    }
    extern "C" fn next_group(from: u32) -> crate::fleet::GroupRecord {
        let group = GROUP.get();
        if from == 0 && !group.is_null() {
            crate::fleet::GroupRecord {
                shell: group.cast(),
                group: group.cast(),
                statistics: STATS.get().cast(),
                index: 0,
            }
        } else {
            crate::fleet::GroupRecord {
                shell: std::ptr::null_mut(),
                group: std::ptr::null_mut(),
                statistics: std::ptr::null_mut(),
                index: 0,
            }
        }
    }
    extern "C" fn delete_group(shell: *mut crate::fleet::OpenTTDGroup) {
        assert_eq!(shell.cast(), GROUP.get());
        trace("delete group 0");
        GROUP.set(std::ptr::null_mut());
    }
    extern "C" fn stats(
        _: CompanyID,
        _: crate::group_type::GroupID,
        _: crate::vehicle_type::VehicleType,
    ) -> *mut crate::fleet::StatsFields {
        STATS.get().cast()
    }
    extern "C" fn fleet_company() -> *const Services {
        thread_local! {
            static TABLE: &'static Services = leak(services());
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    extern "C" fn group_all(
        _: *mut OpenTTDCompany,
        _: crate::vehicle_type::VehicleType,
    ) -> *mut () {
        STATS.get()
    }
    extern "C" fn use_free_group(c: *mut OpenTTDCompany) -> u16 {
        trace(format!("free group of {}", index(c).base()));
        7
    }
    extern "C" fn subsidies() -> *const crate::subsidy::Services {
        thread_local! {
            static TABLE: &'static crate::subsidy::Services = leak(crate::subsidy::Services {
                shared: shared(),
                next_industry,
                clear_source_flags,
                ..SUBSIDY
            });
        }
        TABLE.with(|t| *t)
    }
    extern "C" fn next_industry(_: u32) -> u32 {
        u32::MAX
    }
    extern "C" fn clear_source_flags(_: crate::source_type::Source) {}
    extern "C" fn settings() -> &'static crate::settings_table::Services {
        &SETTINGS
    }
    /// `&c->settings.vehicle` of a resolved company.
    extern "C" fn vehicle_defaults(
        c: *mut OpenTTDCompany,
    ) -> *mut crate::settings_table::VehicleDefaults {
        DEFAULTS.get()[usize::from(index(c).base())]
    }
    extern "C" fn end(_: u32) -> crate::company::PoolCursor {
        crate::company::PoolCursor {
            item: std::ptr::null_mut(),
            index: u32::MAX,
        }
    }
    extern "C" fn objectives() -> &'static crate::objectives::Services {
        &OBJECTIVES
    }
    extern "C" fn change_window_owner(old: Owner, new: Owner) {
        trace(format!("window owner {} {}", old.base(), new.base()));
    }
    extern "C" fn close_company_windows(c: CompanyID) {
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
        if !matches!(effect, Effect::GetString(..)) {
            trace(format!("{effect:?}"));
        }
    }
    fn window_call(effect: &crate::window_func::testing::Effect) {
        trace(format!("{effect:?}"));
    }

    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }
    fn shared() -> &'static crate::services::Services {
        static MAX: u16 = 500;
        static FINITE: bool = false;
        thread_local! {
            static TABLE: &'static crate::services::Services = leak(crate::services::Services {
                company_valid,
                current_company,
                local_company,
                town_next_id,
                town_owner_by_id,
                vehicle_next,
                screen_dirty,
                company_identity,
                for_each_station,
                station_commands,
                map: crate::map_func::fixture::statics(),
                settings: leak(crate::settings_type::SettingAddresses {
                    infinite_money: &raw const FINITE,
                    max_trains: &raw const MAX,
                    max_roadveh: &raw const MAX,
                    max_ships: &raw const MAX,
                    max_aircraft: &raw const MAX,
                    ..crate::settings_type::SettingAddresses::NULL
                }),
                movement: leak(crate::movement::MovementServices {
                    vehicle: leak(crate::vehicle::VehicleServices {
                        newgrf,
                        destroy: destroy_vehicle,
                        ..VEHICLE
                    }),
                    train: &crate::test_tables::TRAIN_LEAVES,
                    ..MOVEMENT
                }),
                ..SHARED
            });
        }
        TABLE.with(|t| *t)
    }
    fn services() -> Services {
        let shared = shared();
        Services {
            shared,
            finance: leak(FinanceServices {
                set_current_company,
                networking: no,
                company_finances,
                invalidate_company_windows: invalidate,
                ..FINANCE
            }),
            identity: leak(crate::company_identity::Services {
                shared,
                commands: leak(crate::services::CommandServices { shared, ..COMMANDS }),
                groups: leak(crate::fleet::GroupServices {
                    shared,
                    next_group,
                    group_statistics_get: stats,
                    group_delete: delete_group,
                    ..FLEET_GROUPS
                }),
                company,
                company_if_valid,
                index,
                finances,
                next_company,
                is_ai,
                admin_update,
                renewal_head,
                vehicle_defaults,
                ..COMPANY_IDENTITY
            }),
            subsidies,
            settings,
            objectives,
            group_all,
            group_default: group_all,
            use_free_group,
            next_waypoint: end,
            next_sign: end,
            next_goal: end,
            next_story_page: end,
            change_window_owner,
            close_company_windows,
            delete_company,
            show_buy_company_dialog,
            network_server: no,
            ..COMPANY
        }
    }

    /// The world's records, owned for one test; dropped in place.
    struct World {
        finances: Vec<Finances>,
        towns: Vec<crate::town::State>,
        group: *mut (),
        stats: *mut (),
        infrastructure: Vec<crate::company_base::CompanyInfrastructure>,
        defaults: Vec<crate::settings_table::VehicleDefaults>,
    }
    impl World {
        fn new() -> Self {
            // SAFETY: Plain integer records.
            let mut world = Self {
                finances: (0..COUNT).map(|_| unsafe { std::mem::zeroed() }).collect(),
                towns: Vec::new(),
                group: {
                    let g = crate::fleet::openttd_rust_fleet_group_create();
                    let fields = g.cast::<crate::fleet::GroupFields>();
                    write_field!(fields, owner, 1);
                    write_field!(fields, vehicle_type, 0);
                    write_field!(fields, number, 3);
                    g
                },
                stats: crate::fleet::openttd_rust_fleet_stats_create(),
                infrastructure: (0..COUNT).map(|_| unsafe { std::mem::zeroed() }).collect(),
                defaults: (0..COUNT)
                    .map(|id| crate::settings_table::VehicleDefaults {
                        servint_ispercent: id == 0,
                        servint_trains: 100 + id as u16,
                        servint_roadveh: 200 + id as u16,
                        servint_aircraft: 300 + id as u16,
                        servint_ships: 400 + id as u16,
                    })
                    .collect(),
            };
            FINANCES.set(std::array::from_fn(|i| &raw mut world.finances[i]));
            INFRASTRUCTURE.set(std::array::from_fn(|i| &raw mut world.infrastructure[i]));
            DEFAULTS.set(std::array::from_fn(|i| &raw mut world.defaults[i]));
            GROUP.set(world.group);
            STATS.set(world.stats);
            AI.set([false; COUNT]);
            RENEWALS.set(std::ptr::null_mut());
            STATION_OWNER.set(1);
            CURRENT.set(0);
            LOCAL.set(0);
            for (owner, value) in world.infrastructure.iter_mut().zip([4, 5, 6]) {
                owner.airport = value;
            }
            crate::map_func::fixture::set_dimensions(0, 0);
            crate::news_func::testing::take();
            crate::news_func::testing::observe(Some(news_call));
            crate::window_func::testing::take();
            crate::window_func::testing::observe(Some(window_call));
            TRACE.with_borrow_mut(Vec::clear);
            world
        }
        fn town(&mut self, have: u16, ratings: [i16; 3], exclusivity: u8, counter: u8) {
            let mut t = crate::town::State::default();
            t.simulation.have_ratings = have;
            t.simulation.ratings[..3].copy_from_slice(&ratings);
            t.simulation.exclusivity = exclusivity;
            t.simulation.exclusive_counter = counter;
            self.towns.push(t);
            TOWNS.set(self.towns.iter_mut().map(|t| &raw mut *t).collect());
        }
    }
    impl Drop for World {
        fn drop(&mut self) {
            crate::news_func::testing::observe(None);
            crate::news_func::testing::take();
            crate::window_func::testing::observe(None);
            crate::window_func::testing::take();
            FINANCES.set([std::ptr::null_mut(); COUNT]);
            INFRASTRUCTURE.set([std::ptr::null_mut(); COUNT]);
            DEFAULTS.set([std::ptr::null_mut(); COUNT]);
            GROUP.set(std::ptr::null_mut());
            STATS.set(std::ptr::null_mut());
            TOWNS.set(Vec::new());
            for v in VEHICLES.take() {
                if !v.is_null() {
                    // SAFETY: Created by the test; no access is live.
                    unsafe { crate::vehicle_base::VehicleRecord::delete(v) };
                }
            }
            // SAFETY: Created by `World::new`; no access is live.
            unsafe {
                crate::fleet::openttd_rust_fleet_stats_destroy(self.stats);
                crate::fleet::openttd_rust_fleet_group_destroy(self.group);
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
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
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
        assert_eq!(CURRENT.get(), 1);
        trace("ai stop 1");
    }

    /// The walk's calls of a takeover of company 1 by company 0 after its towns, in order.
    fn takeover_walk() -> Vec<String> {
        [
            "free group of 0",
            "station owner 0",
            "window owner 1 0",
            "screen",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    /// Evidence 3: `DoAcquireCompany`, hostile and not: the merger news with both names and, when not
    /// hostile, the value; the two merger events of the old company and the buyer; the
    /// transfer; `AI::Stop` only for an AI; the windows; and the deletion last.
    #[test]
    fn acquire_company_news_events_transfer_and_deletion_in_order() {
        use crate::window_func::testing::Effect as W;
        use crate::window_type::{WindowClass, WindowNumber};
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        for (hostile, ai) in [(false, false), (false, true), (true, true)] {
            let mut world = World::new();
            world.town(0, [0; 3], 0, 0);
            let s = services();
            AI.set([false, ai, false]);
            write_field!(finances_of(1), bankrupt_value, 12_345);
            // The scripts read this table, so `AI::Stop` deletes company 1's instance.
            crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = &raw const s);
            crate::script_instance::tests::POOL_SIZE.set(3);
            crate::script_instance::tests::on_delete(Some(ai_stopped));
            if ai {
                crate::ai::tests::company(1, true);
            }
            do_acquire_company(&s, &ownership(), get(&s, 1), hostile);
            crate::script_instance::tests::on_delete(None);
            crate::script_instance::tests::COMPANIES.with(|c| *c.borrow_mut() = std::ptr::null());
            crate::script_instance::tests::POOL_SIZE.set(0);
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
            assert_eq!(CURRENT.get(), 0);
            drop(world);
        }
    }

    /// Evidence 4: `HandleBankruptcyTakeover` asks the best-performing company that has not been
    /// asked, with the value, and shows the dialog only to the local company.
    #[test]
    fn bankruptcy_takeover_asks_the_best_company() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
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

    /// Evidence 4: With no bit of `bankrupt_asked` set, `HandleBankruptcyTakeover` ends at the native
    /// assertion.
    #[test]
    fn bankruptcy_takeover_without_an_offer_fails_the_assertion() {
        if crate::services_assert::isolate_test_exit(
            "company::tests::evidence_tests::bankruptcy_takeover_without_an_offer_fails_the_assertion",
        ) {
            return;
        }
        let world = World::new();
        let s = services();
        handle_bankruptcy_takeover(&s, get(&s, 1));
        drop(world);
        unreachable!("the assertion ends the child");
    }

    /// Evidence 5: `ChangeOwnershipOfCompanyItems` for a takeover and for a deletion over two towns, one
    /// group, one station and a map of no tiles.
    #[test]
    fn change_ownership_moves_ratings_rights_groups_and_stations() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let initial = RATING_INITIAL as i16;
        // A takeover: the new owner gets the old ratings, or the better of both, and the old
        // owner's exclusivity.
        let mut world = World::new();
        world.town(0b010, [0, 500, 0], 1, 3);
        world.town(0b011, [100, 700, 0], 2, 5);
        let s = services();
        change_ownership_of_company_items(
            &s,
            &ownership(),
            CompanyID::from_base(1),
            CompanyID::from_base(0),
        );
        let towns: Vec<_> = world
            .towns
            .iter()
            .map(|t| {
                (
                    t.simulation.have_ratings,
                    t.simulation.ratings[0],
                    t.simulation.ratings[1],
                    t.simulation.exclusivity,
                    t.simulation.exclusive_counter,
                )
            })
            .collect();
        assert_eq!(
            towns,
            [(0b001, 500, initial, 0, 3), (0b001, 700, initial, 2, 5)]
        );
        let group = world.group.cast::<crate::fleet::GroupFields>();
        assert_eq!(
            (read_field!(group, owner), read_field!(group, number)),
            (0, 7)
        );
        assert_eq!(STATION_OWNER.get(), 0);
        assert_eq!(world.infrastructure[0].airport, 4 + 5);
        assert_eq!(world.defaults[1].servint_trains, 100);
        assert!(world.defaults[1].servint_ispercent);
        assert_eq!(traced(), takeover_walk());
        drop(world);

        // A deletion: no ratings move, the rights end, the group goes and the station is
        // nobody's; the company holds the jackpot while its property is removed. Of its
        // two-part train, only the part with no previous link, the head, is deleted.
        let mut world = World::new();
        world.town(0b010, [0, 500, 0], 1, 3);
        world.town(0b011, [100, 700, 0], 2, 5);
        let parts = [0, 1].map(|_| {
            let v = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_TRAIN,
            );
            write_field!(v, owner, CompanyID::from_base(1));
            v
        });
        // SAFETY: Both records are the test's own.
        unsafe { crate::vehicle_base::set_next(parts[0], parts[1]) };
        VEHICLES.set(parts.to_vec());
        let s = services();
        change_ownership_of_company_items(
            &s,
            &ownership(),
            CompanyID::from_base(1),
            Owner::INVALID_OWNER,
        );
        let towns: Vec<_> = world
            .towns
            .iter()
            .map(|t| {
                (
                    t.simulation.have_ratings,
                    t.simulation.ratings[0],
                    t.simulation.ratings[1],
                    t.simulation.exclusivity,
                    t.simulation.exclusive_counter,
                )
            })
            .collect();
        assert_eq!(
            towns,
            [
                (0b000, 0, initial, CompanyID::Invalid.base(), 0),
                (0b001, 100, initial, 2, 5)
            ]
        );
        assert_eq!(
            traced(),
            [
                "destroy vehicle 0",
                "delete group 0",
                "station owner 16",
                "screen"
            ]
            .map(str::to_owned)
        );
        assert_eq!(STATION_OWNER.get(), Owner::OWNER_NONE.base());
        assert_eq!(world.finances[1].money, (u64::MAX >> 2) as i64);
        assert_eq!(world.infrastructure[0].airport, 4);
        drop(world);
    }

    /// Evidence 5: `ChangeOwnershipOfCompanyItems` with the same old and new owner ends at the native
    /// assertion.
    #[test]
    fn change_ownership_to_the_same_owner_fails_the_assertion() {
        if crate::services_assert::isolate_test_exit(
            "company::tests::evidence_tests::change_ownership_to_the_same_owner_fails_the_assertion",
        ) {
            return;
        }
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

    fn price_services(costs: &'static u8) -> Services {
        static LOAN: u32 = 300_000;
        static CONSTRUCTION: u8 = 1;
        Services {
            shared: leak(crate::services::Services {
                settings: leak(crate::settings_type::SettingAddresses {
                    max_loan: &raw const LOAN,
                    vehicle_costs: costs,
                    construction_cost: &raw const CONSTRUCTION,
                    ..crate::settings_type::SettingAddresses::NULL
                }),
                ..SHARED
            }),
            ..COMPANY
        }
    }

    /// Evidence 6: `RecomputePrices` never stores a zero price. With the original's rows and
    /// the least multiplier, `PR_STATION_VALUE`'s start price of 100 shifts to zero and stores
    /// 1, `PR_CLEAR_RAIL`'s −70 rounds down to −1, and `PR_BUILD_ROAD`'s 95 is unchanged.
    #[test]
    fn recompute_prices_keeps_each_price_off_zero() {
        static COSTS: u8 = 1;
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let s = price_services(&COSTS);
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
        crate::cargo_registry::install_test_no_cargo();
        recompute_prices(&s);
        crate::cargo_registry::clear_test_labels();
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

    const ENDED: i32 = 87;
    const ENDED_MARKER: &str = "openttd-rust test: NOT_REACHED";
    /// Evidence 6: A difficulty of 3 ends at the native unreachable path.
    #[test]
    fn recompute_prices_of_an_unknown_difficulty_is_not_reached() {
        static COSTS: u8 = 3;
        extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
            eprintln!("{ENDED_MARKER}");
            std::process::exit(ENDED);
        }
        extern "C" fn holds(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("a native assertion failed");
        }
        if crate::services_assert::isolate_test_ends(
            "company::tests::evidence_tests::recompute_prices_of_an_unknown_difficulty_is_not_reached",
            ENDED,
            ENDED_MARKER,
        ) {
            return;
        }
        let mut s = price_services(&COSTS);
        s.shared = leak(crate::services::Services {
            not_reached,
            map: crate::map_func::fixture::statics(),
            ..*s.shared
        });
        // SAFETY: The leaked shared table and this thread's map statics live through the child.
        unsafe { crate::services_assert::bind_test_policy(holds, s.shared) };
        recompute_prices(&s);
        unreachable!("NOT_REACHED ends the child");
    }

    /// Evidence 7: `SubtractMoneyFromAnyCompany` returns at a zero cost before its assertion, and ends
    /// at the assertion for `INVALID_EXPENSES` with a cost.
    #[test]
    fn subtracting_an_invalid_expense_fails_the_assertion() {
        if crate::services_assert::isolate_test_exit(
            "company::tests::evidence_tests::subtracting_an_invalid_expense_fails_the_assertion",
        ) {
            return;
        }
        let world = World::new();
        let s = services();
        let f = finances_of(1);
        // SAFETY: The world's live record of company 1.
        unsafe {
            subtract_money_from_any_company(
                s.finance,
                f,
                CompanyID::from_base(1),
                0,
                ExpensesType::INVALID_EXPENSES,
            );
            subtract_money_from_any_company(
                s.finance,
                f,
                CompanyID::from_base(1),
                5,
                ExpensesType::INVALID_EXPENSES,
            );
        }
        drop(world);
        unreachable!("the assertion ends the child");
    }

    /// The command result of the offline deletion's `Command::Post`, held in its native
    /// storage: its error message (0 for success), cost and expense type.
    #[derive(Clone, Copy)]
    struct Posted {
        error: u32,
        cost: i64,
        expense: ExpensesType,
    }
    fn posted(out: *const crate::services::CommandCost) -> Posted {
        // SAFETY: Every result is a `Posted` that `construct` wrote into its storage.
        unsafe { out.cast::<Posted>().read() }
    }
    fn store(out: *mut crate::services::CommandCost, value: Posted) {
        // SAFETY: As `posted`.
        unsafe { out.cast::<Posted>().write(value) };
    }
    const SUCCESS: Posted = Posted {
        error: 0,
        cost: 0,
        expense: ExpensesType::INVALID_EXPENSES,
    };
    unsafe extern "C" fn construct(
        storage: *mut crate::services::CommandCostStorage,
    ) -> *mut crate::services::CommandCost {
        let out = storage.cast::<crate::services::CommandCost>();
        store(out, SUCCESS);
        out
    }
    unsafe extern "C" fn destroy(_: *mut crate::services::CommandCost) {}
    extern "C" fn zero(out: *mut crate::services::CommandCost) {
        store(out, SUCCESS);
    }
    extern "C" fn error(out: *mut crate::services::CommandCost, message: u32) {
        store(
            out,
            Posted {
                error: message,
                ..SUCCESS
            },
        );
    }
    extern "C" fn move_cost(
        to: *mut crate::services::CommandCost,
        from: *mut crate::services::CommandCost,
    ) {
        store(to, posted(from));
    }
    extern "C" fn success(out: *const crate::services::CommandCost) -> bool {
        posted(out).error == 0
    }
    extern "C" fn money(out: *const crate::services::CommandCost) -> i64 {
        posted(out).cost
    }
    extern "C" fn expense(out: *const crate::services::CommandCost) -> ExpensesType {
        posted(out).expense
    }
    const POST_COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        construct,
        destroy,
        error,
        expense,
        money,
        move_cost,
        success,
        zero,
        ..crate::test_tables::COMMAND_COSTS
    };
    extern "C" fn count() -> usize {
        (0..COUNT).filter(|&id| !finances_of(id).is_null()).count()
    }
    extern "C" fn delete_and_free(c: *mut OpenTTDCompany) {
        let id = usize::from(index(c).base());
        trace(format!("delete {id}"));
        let mut slots = FINANCES.get();
        slots[id] = std::ptr::null_mut();
        FINANCES.set(slots);
    }
    extern "C" fn admin_remove(c: CompanyID, reason: crate::company_type::CompanyRemoveReason) {
        trace(format!(
            "admin remove {} {}",
            c.base(),
            reason.to_underlying()
        ));
    }
    extern "C" fn no_pages() -> u32 {
        0
    }
    extern "C" fn counted_objectives() -> &'static crate::objectives::Services {
        const TABLE: crate::objectives::Services = crate::objectives::Services {
            page_count: no_pages,
            goal_count: no_pages,
            ..OBJECTIVES
        };
        &TABLE
    }
    /// `CMD_COMPANY_CTRL`'s traits (`company_cmd.h`): `{Spectator, ClientID, NoEst}`,
    /// `ServerSetting`.
    extern "C" fn control_flags(cmd: u8) -> u16 {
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
    extern "C" fn control_type(cmd: u8) -> u8 {
        assert_eq!(
            cmd,
            crate::command_type::Commands::CMD_COMPANY_CTRL.to_underlying()
        );
        crate::command_type::CommandType::ServerSetting.to_underlying()
    }
    extern "C" fn control_valid(cmd: u8) -> bool {
        cmd < crate::command_type::Commands::CMD_END.to_underlying()
    }
    /// The owner scratch's tables: no tile changes owner in the fixture's world.
    extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
        const TILES: crate::landscape_cmd::TileServices = crate::test_tables::LANDSCAPE_TILES;
        const TABLE: crate::landscape_cmd::LandscapeServices =
            crate::landscape_cmd::LandscapeServices {
                tile_procs: &TILES,
                ..crate::test_tables::LANDSCAPE
            };
        &TABLE
    }
    extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices {
        &crate::test_tables::ROAD_COMMANDS
    }
    thread_local! {
        static POST: Cell<*const crate::command_post::Services> = const { Cell::new(std::ptr::null()) };
        static COMMAND: Cell<*const crate::services::CommandServices> = const { Cell::new(std::ptr::null()) };
        static POST_COMPANY: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn command_post() -> &'static crate::command_post::Services {
        // SAFETY: Leaked by the test for the process.
        unsafe { &*POST.get() }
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
        let shared = leak(crate::services::Services {
            command_post,
            road_commands,
            settings: leak(crate::settings_type::SettingAddresses {
                infinite_money: &raw const FINITE,
                infrastructure_maintenance: &raw const FINITE,
                economy: &raw const FINITE,
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..*base.shared
        });
        let s = leak(Services {
            shared,
            objectives: counted_objectives,
            company_count: count,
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
            cost: &POST_COSTS,
            signals: leak(crate::signal::SignalServices {
                ..crate::test_tables::SIGNALS
            }),
            shift_pressed: no,
            ..COMMANDS
        }));
        POST.set(leak(crate::command_post::Services {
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
        let clock = crate::timer_game_common::ClockCompany { services: s };
        // SAFETY: The clock context outlives the call; no exception slot is used.
        let ok = unsafe {
            crate::timer_game_common::openttd_rust_clock_economy_month(
                (&raw const clock).cast(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(ok, 1);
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
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let world = World::new();
        let s = month_services();
        GROUP.set(std::ptr::null_mut());
        write_field!(finances_of(0), money, 1_000_000);
        bankrupt(1);
        bankrupt(2);
        LOCAL.set(18);
        CURRENT.set(18);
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
        assert_eq!(CURRENT.get(), 18);
        assert_eq!(count(), 1);
        drop(world);

        // The local company is not deleted offline: it is asked of everyone.
        let world = World::new();
        let s = month_services();
        GROUP.set(std::ptr::null_mut());
        bankrupt(1);
        LOCAL.set(1);
        CURRENT.set(18);
        economy_month(s);
        let calls: Vec<String> = traced()
            .into_iter()
            .filter(|t| t.starts_with("delete") || t.starts_with("admin"))
            .collect();
        assert_eq!(calls, ["admin 1"]);
        assert!(read_field!(finances_of(1), bankrupt_asked).all());
        assert_eq!(count(), 3);
        drop(world);
    }

    /// A takeover vehicle the test owns: its record, consist and `NewGRF` cache.
    type Part = (
        *mut crate::vehicle_base::VehicleRecord,
        Box<crate::orders::Consist>,
        Box<crate::newgrf_vehicle::NewGRFCache>,
    );
    thread_local! {
        /// A takeover's vehicles, whose native shells carry their pool index.
        static SHELLS: RefCell<Vec<Part>> = const { RefCell::new(Vec::new()) };
    }
    fn shell_index(shell: *mut ()) -> usize {
        shell.addr() - 1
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
    extern "C" fn never(_: crate::vehicle::VehicleRef) -> bool {
        false
    }
    extern "C" fn no_profit(_: crate::vehicle::VehicleRef) -> i64 {
        0
    }
    extern "C" fn young(_: crate::vehicle::VehicleRef) -> i32 {
        0
    }
    extern "C" fn default_group(_: crate::vehicle::VehicleRef) -> crate::group_type::GroupID {
        crate::group_type::GroupID::DEFAULT_GROUP
    }
    extern "C" fn record_from_shell(
        shell: *mut crate::vehicle_base::OpenTTDVehicleShell,
    ) -> *mut crate::vehicle_base::VehicleRecord {
        trace(format!("resolve {}", shell_index(shell.cast())));
        SHELLS.with_borrow(|s| s[shell_index(shell.cast())].0.cast())
    }
    extern "C" fn set_colourmap(_: crate::vehicle::VehicleRef, _: crate::gfx_type::PaletteID) {}
    /// `Vehicle::SetServiceInterval`, traced with the current company at the store.
    unsafe extern "C" fn set_service_interval(
        v: *mut crate::vehicle_base::VehicleRecord,
        interval: u16,
    ) {
        // SAFETY: A live record of the fixture's pool.
        let id = unsafe { vehicle_id(v) };
        trace(format!(
            "interval {id} {interval} current {}",
            CURRENT.get()
        ));
    }
    extern "C" fn use_free_unit(
        _: *mut OpenTTDCompany,
        _: crate::vehicle_type::VehicleType,
    ) -> u16 {
        1
    }
    extern "C" fn set_unitnumber(_: crate::vehicle::VehicleRef, _: u16) {}
    /// `_current_company`, traced: `CheckOwnership` reads it once per validation.
    extern "C" fn traced_current() -> u8 {
        trace(format!("current {}", CURRENT.get()));
        CURRENT.get()
    }
    thread_local! {
        static TAKEOVER: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
        static TAKEOVER_SETTINGS: Cell<*const crate::settings_table::Services> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn takeover_company() -> *const Services {
        TAKEOVER.get()
    }
    extern "C" fn takeover_settings() -> &'static crate::settings_table::Services {
        // SAFETY: Leaked by `takeover_services` for the test process.
        unsafe { &*TAKEOVER_SETTINGS.get() }
    }
    struct TakeoverFixture {
        services: &'static Services,
        // Drop TLS guards before `_pool` so no thread-local points at a dropped descriptor.
        _orders: crate::test_kit::ScopedTls<*const crate::orders::Leaves>,
        _settings: crate::test_kit::ScopedTls<*const crate::settings_table::Services>,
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
            newgrf: takeover_newgrf,
            destroy: destroy_vehicle,
            record_from_shell,
            set_colourmap,
            orders: takeover_orders,
            profit_last_year: no_profit,
            maintenance: leak(crate::vehicle::maintenance::Services {
                economy_age: young,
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
            current_company: traced_current,
            ..*base.shared
        });
        let groups = leak(crate::fleet::GroupServices {
            vehicles,
            is_engine_countable: never,
            group_id: default_group,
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
                pool.push(std::ptr::without_provenance_mut(id + 1), part.0);
            }
        });
        let pool_view = crate::test_kit::ScopedTls::set(&TAKEOVER_POOL_VIEW, pool.descriptor());
        let orders = crate::test_kit::ScopedTls::set(
            &TAKEOVER_ORDERS,
            leak(crate::orders::Leaves {
                base: vehicles,
                scheduler: leak(crate::vehicle::scheduler::SchedulerServices {
                    pool: pool.descriptor_slot(),
                    ..crate::test_tables::SCHEDULER
                }),
                ..crate::test_tables::ORDERS
            }),
        );
        let commands = leak(crate::services::CommandServices {
            shared,
            finance: base.finance,
            company: takeover_company,
            cost: &POST_COSTS,
            signals: leak(crate::signal::SignalServices {
                ..crate::test_tables::SIGNALS
            }),
            ..COMMANDS
        });
        let transactions = leak(crate::vehicle_transactions::TransactionServices {
            shared,
            commands,
            cost: &POST_COSTS,
            groups,
            ..crate::test_tables::VEHICLE_TRANSACTION
        });
        let settings = crate::test_kit::ScopedTls::set(
            &TAKEOVER_SETTINGS,
            leak(crate::settings_table::Services {
                transactions,
                ..SETTINGS
            }),
        );
        let s = leak(Services {
            shared,
            cost: &POST_COSTS,
            identity: leak(crate::company_identity::Services {
                groups,
                shared,
                ..*base.identity
            }),
            settings: takeover_settings,
            use_free_unit,
            set_unitnumber,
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
    extern "C" fn takeover_newgrf() -> *const crate::newgrf_vehicle::Services {
        thread_local! {
            static TABLE: &'static crate::newgrf_vehicle::Services = {
                let mut table = crate::newgrf_vehicle::TEST_TABLE.with_index(vehicle_id);
                table.set_service_interval = set_service_interval;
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
            // SAFETY: Plain integer records.
            let mut consist: Box<crate::orders::Consist> = Box::new(unsafe { std::mem::zeroed() });
            if custom {
                consist.vehicle_flags =
                    1 << crate::base_consist::VehicleFlag::ServiceIntervalIsCustom.to_underlying();
            }
            write_field!(v, consist, &raw mut *consist);
            write_field!(v, owner, owner);
            write_field!(
                v,
                subtype,
                1 << crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_FRONT.to_underlying()
            );
            let mut cache: Box<crate::newgrf_vehicle::NewGRFCache> = Box::default();
            write_field!(v, grf_cache, &raw mut *cache);
            s.push((v, consist, cache));
            VEHICLES.with_borrow_mut(|all| all.push(v));
        });
    }

    /// `CmdChangeServiceInt` back to the default on a vehicle whose interval is custom and in
    /// percent: the execution stores the company's default interval, clears the custom flag,
    /// takes the company's percent setting (off for company 1) and only then marks the details
    /// window, at which both flags read their new values.
    #[test]
    fn change_service_int_to_default_clears_both_flags_before_the_details_window() {
        fn flags_at_details(effect: &crate::window_func::testing::Effect) {
            if let crate::window_func::testing::Effect::SetWindowDirty(
                crate::window_type::WindowClass::WC_VEHICLE_DETAILS,
                _,
            ) = effect
            {
                SHELLS.with_borrow(|shells| {
                    let v =
                        crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[0].0).unwrap());
                    trace(format!(
                        "details custom {} percent {}",
                        v.service_interval_is_custom(),
                        v.service_interval_is_percent()
                    ));
                });
            }
        }
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let world = World::new();
        GROUP.set(std::ptr::null_mut());
        road_vehicle(CompanyID::from_base(1), true);
        SHELLS.with_borrow(|shells| {
            let v = crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[0].0).unwrap());
            v.set_service_interval_is_percent(true);
        });
        let takeover = takeover_services();
        // SAFETY: `takeover_services` installed the table for the scope of `takeover`.
        let transactions = unsafe { &*TAKEOVER_SETTINGS.get() }.transactions;
        CURRENT.set(1);
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(flags_at_details));
        let mut result = SUCCESS;
        // SAFETY: The test's live tables and result storage.
        unsafe {
            crate::vehicle_transactions::cmd_change_service_int(
                transactions,
                (&raw mut result).cast(),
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
        assert_eq!(result.error, 0);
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
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let world = World::new();
        GROUP.set(std::ptr::null_mut());
        road_vehicle(CompanyID::from_base(1), false);
        road_vehicle(CompanyID::from_base(1), true);
        road_vehicle(CompanyID::from_base(2), false);
        road_vehicle(CompanyID::from_base(1), false);
        let takeover = takeover_services();
        crate::window_func::testing::take();
        change_ownership_of_company_items(
            takeover.services,
            &ownership(),
            CompanyID::from_base(1),
            CompanyID::from_base(0),
        );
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
            .filter(|t| t.starts_with("interval") || t.starts_with("current"))
            .collect();
        // Company 0's road vehicle default is 200, its percent flag set; the walk first
        // copies both to company 1's defaults, which the command reads. The takeover reads
        // the current company once (`current 0`) before it switches to company 1. Outside a
        // command the nested call is top-level: its test pass and its execution each check
        // the vehicle's ownership against the current company 1 (one `current 1` each) before
        // the execute gate, and only the execution stores. The custom vehicle 1 and company
        // 2's vehicle 2 run no command, so no check falls between them.
        assert_eq!(
            intervals,
            [
                "current 0",
                "current 1",
                "current 1",
                "interval 0 200 current 1",
                "current 1",
                "current 1",
                "interval 3 200 current 1",
            ]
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
                let v = crate::vehicle::VehicleRef(std::ptr::NonNull::new(shells[i].0).unwrap());
                assert_eq!(v.service_interval_is_custom(), custom, "vehicle {i}");
                assert_eq!(v.service_interval_is_percent(), percent, "vehicle {i}");
            }
        });
        SHELLS.with_borrow(|shells| {
            for (i, owner) in [0, 0, 2, 0].into_iter().enumerate() {
                assert_eq!(
                    read_field!(shells[i].0, owner),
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
    extern "C" fn current_company() -> u8 {
        0
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.get()
    }
    extern "C" fn company_finances(id: u8) -> *mut Finances {
        if id == 0 {
            OWNER.get()
        } else {
            std::ptr::null_mut()
        }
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
    #[allow(unsafe_code, reason = "the zeroed finance record")]
    fn cash_error_encodes_only_for_the_local_company() {
        static FINITE: bool = false;
        let shared: &'static _ = Box::leak(Box::new(crate::services::Services {
            current_company,
            local_company,
            settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                infinite_money: &raw const FINITE,
                ..crate::settings_type::SettingAddresses::NULL
            })),
            ..crate::test_tables::SHARED
        }));
        let finance = crate::company::FinanceServices {
            company_finances,
            ..crate::test_tables::FINANCE
        };
        let costs = crate::services::CommandCostServices {
            make_error,
            money,
            set_encoded_message,
            ..crate::test_tables::COMMAND_COSTS
        };
        // SAFETY: Plain integer record.
        let mut owner: Box<Finances> = Box::new(unsafe { std::mem::zeroed() });
        owner.money = 20;
        OWNER.set(&raw mut *owner);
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
