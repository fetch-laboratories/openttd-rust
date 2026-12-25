/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `subsidy.cpp` over a small world: the command, the deliveries that qualify and what they
//! pay, the monthly loop with each of its searches, and the ends of a subsidy. A station near
//! `(12, 10)` serves the houses of town 0 and industry 1; town 1 and industry 0 are out of its
//! reach. Every test holds `GLOBAL_LOCK`.
#![deny(unsafe_code)]

use super::{Cargo, CmdCreateSubsidy, SUBSIDY_POOL, Services, Subsidy};
use crate::base_station_base::BaseStation;
use crate::cargo_registry::TestCargoRegistry;
use crate::cargo_type::CargoType;
use crate::cargotype::{CargoSpec, TownAcceptanceEffect, TownProductionEffect};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, Owner};
use crate::industry::record::fixture::TestIndustries;
use crate::industry::{AcceptedCargo, Industry, ProducedCargo};
use crate::industry_type::IndustryID;
use crate::linkgraph_type::DistributionType;
use crate::map_func::fixture::TestMap;
use crate::news_func::testing as news;
use crate::settings_type::LinkGraphSettings;
use crate::source_type::{Source, SourceID, SourceType};
use crate::station_type::StationID;
use crate::subsidy_base::fixture::TestSubsidies;
use crate::subsidy_type::PartOfSubsidy;
use crate::test_kit::{TestCompanies, TestStations, leak};
use crate::test_tables::{self as tables, noop2};
use crate::tile_type::{TileIndex, TileType};
use crate::town::Town;
use crate::town::record::fixture::TestTowns;
use crate::town_type::TownID;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr;

const PASSENGERS: CargoType = CargoType::from_base(0);
const COAL: CargoType = CargoType::from_base(1);
const MAIL: CargoType = CargoType::from_base(2);
const COMPANY: CompanyID = CompanyID::from_base(3);
const RIVAL: CompanyID = CompanyID::from_base(4);

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static CURRENT: Cell<u8> = const { Cell::new(0) };
    static DURATION: Cell<u16> = const { Cell::new(1) };
    static MULTIPLIER: Cell<u8> = const { Cell::new(0) };
    static MANUAL: Cell<bool> = const { Cell::new(true) };
    static MANUAL_PAX: Cell<bool> = const { Cell::new(true) };
    static DIRTY: Cell<u32> = const { Cell::new(0) };
    /// The next draws, 0 after the last, and the number taken.
    static DRAWS: RefCell<VecDeque<u32>> = const { RefCell::new(VecDeque::new()) };
    static DRAWN: Cell<u32> = const { Cell::new(0) };
    static SUBSIDIES: Cell<*const Services> = const { Cell::new(ptr::null()) };
    static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
        const { Cell::new(ptr::null()) };
    static IDENTITY: Cell<*const crate::company_identity::Services> =
        const { Cell::new(ptr::null()) };
}
extern "C" fn random(_: *mut c_void) -> u32 {
    DRAWN.set(DRAWN.get() + 1);
    DRAWS.with_borrow_mut(|d| d.pop_front().unwrap_or(0))
}
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
extern "C" fn local_company() -> u8 {
    COMPANY.base()
}
extern "C" fn duration() -> u16 {
    DURATION.get()
}
extern "C" fn multiplier() -> u8 {
    MULTIPLIER.get()
}
extern "C" fn any_manual() -> bool {
    MANUAL.get()
}
extern "C" fn manual_pax() -> bool {
    MANUAL_PAX.get()
}
extern "C" fn dirty() {
    DIRTY.set(DIRTY.get() + 1);
}
extern "C" fn subsidies() -> *const Services {
    SUBSIDIES.get()
}
extern "C" fn catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}
extern "C" fn identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}

fn town(id: u16) -> Source {
    Source::town(TownID::from_base(id))
}
fn industry(id: u16) -> Source {
    Source::industry(IndustryID::from_base(id))
}
fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}

/// Link graph settings that distribute every cargo by hand.
const MANUAL_LINKS: LinkGraphSettings = LinkGraphSettings {
    recalc_time: 0,
    recalc_interval: 0,
    distribution_pax: DistributionType::DT_MANUAL,
    distribution_mail: DistributionType::DT_MANUAL,
    distribution_armoured: DistributionType::DT_MANUAL,
    distribution_default: DistributionType::DT_MANUAL,
    accuracy: 0,
    demand_size: 0,
    demand_distance: 0,
    short_path_saturation: 0,
};
/// Passengers, coal and mail, and a house that makes and takes mail beside its passengers.
fn cargoes_and_houses() -> (TestCargoRegistry, crate::house::fixture::Specs) {
    let spec = |bitnum, production, payment| CargoSpec {
        label: crate::cargo_type::CargoLabel::from_base(u32::from(bitnum) + 1),
        bitnum,
        town_acceptance_effect: TownAcceptanceEffect::TAE_NONE,
        town_production_effect: production,
        initial_payment: payment,
        current_payment: i64::from(payment),
        ..CargoSpec::DEFAULT
    };
    let cargoes = TestCargoRegistry::new()
        .spec(0, spec(0, TownProductionEffect::TPE_PASSENGERS, 83886))
        .spec(1, spec(1, TownProductionEffect::TPE_NONE, 1))
        .spec(2, spec(2, TownProductionEffect::TPE_MAIL, 1));
    let mut house = crate::house::HouseSpec::EMPTY;
    house.enabled = true;
    house.population = 10;
    house.mail_generation = 10;
    house.grf_prop.override_id = crate::house::INVALID_HOUSE_ID;
    house.accepts_cargo[0] = MAIL;
    house.cargo_acceptance[0] = 8;
    (cargoes, crate::house::fixture::Specs::install(vec![house]))
}
/// The towns, industries, station, cargoes and houses, and the subsidy table over them.
struct World {
    s: &'static Services,
    station: *mut BaseStation,
    towns: [*mut Town; 2],
    industries: [*mut Industry; 2],
    companies: &'static mut TestCompanies,
    subsidies: TestSubsidies,
    _pools: (TestTowns, TestIndustries, TestStations),
    _houses: crate::house::fixture::Specs,
    _cargoes: TestCargoRegistry,
    _map: TestMap,
}
#[cfg(test)] // tools/code-standards-inventory.py reads this file without its parent.
impl World {
    #[expect(unsafe_code, reason = "sets the test station's catchment")]
    fn new() -> Self {
        CURRENT.set(CompanyID::OWNER_DEITY.base());
        DURATION.set(1);
        MULTIPLIER.set(0);
        MANUAL.set(true);
        MANUAL_PAX.set(true);
        let (cargoes, houses) = cargoes_and_houses();
        let mut pool = TestStations::new();
        let station = pool.add(StationID::from_base(5), |_| ());
        let companies = TestCompanies::new().leak();
        for id in [COMPANY, RIVAL] {
            companies.add(id, |_| {});
        }
        IDENTITY.set(companies.identity(&tables::COMPANY_IDENTITY));
        let mut map = TestMap::new(6, 6).with_shared(|s| {
            s.random = random;
            s.current_company = current_company;
            s.local_company = local_company;
            s.company_identity = identity;
            s.station_pool = pool.slot();
            s.station_catchment = catchment;
            s.sort_cargo_specs = noop2;
            s.settings = leak(crate::settings_type::SettingAddresses {
                linkgraph: leak(MANUAL_LINKS),
                ..crate::settings_type::SettingAddresses::NULL
            });
        });
        for (x, id) in [(10, 0), (30, 1)] {
            map.set_tile_type(at(x, 10), TileType::MP_HOUSE);
            map.set_m2(at(x, 10), id);
        }
        let shared: &'static crate::services::Services = leak(*map.shared());
        crate::cargo_registry::initialize_sorted_cargo_specs(shared);
        CATCHMENT.set(leak(crate::station::CatchmentServices {
            shared,
            ..tables::CATCHMENT
        }));

        let town_pool = TestTowns::new();
        let towns = [(0, 10), (1, 30)].map(|(id, x)| {
            town_pool.add_at(id, |t| {
                t.xy = at(x, 10);
                t.cache.population = 1000;
            })
        });
        let industry_pool = TestIndustries::new();
        // Both make coal; the second one takes it.
        let industries = [(0, 40), (1, 14)].map(|(id, x)| {
            industry_pool.add_at(id, |i| {
                i.location.tile = at(x, 12);
                let mut coal = ProducedCargo::new(COAL);
                coal.history[usize::from(crate::history_type::LAST_MONTH)].production = 100;
                i.produced.push(coal);
                if id == 1 {
                    i.accepted.push(AcceptedCargo::new(COAL));
                }
            })
        });
        crate::base_station_base::set_town(station, towns[0]);
        crate::station::fixture::serve(station, shared, at(12, 10), &[at(10, 10), at(11, 10)]);
        // SAFETY: The test's live station and industry.
        unsafe {
            crate::station::set_neutral_industry(station, industries[1], IndustryID::from_base(1));
        }

        let leaves = leak(crate::town::Leaves {
            shared,
            houses: leak(crate::town::house::HouseServices::TEST_TABLE),
            ..tables::TOWN_LEAVES
        });
        let s = leak(Services {
            shared,
            town: leaves,
            industry: leak(crate::industry::Services {
                shared,
                ..crate::industry::Services::TEST_TABLE
            }),
            duration,
            multiplier,
            manual_pax,
            any_manual,
            dirty,
        });
        SUBSIDIES.set(s);
        news::take();
        Self {
            s,
            station,
            towns,
            industries,
            companies,
            subsidies: TestSubsidies::new(),
            _pools: (town_pool, industry_pool, pool),
            _houses: houses,
            _cargoes: cargoes,
            _map: map,
        }
    }
    fn command(&self, execute: bool, cargo_type: CargoType, src: Source, dst: Source) -> bool {
        let flags = if execute {
            DoCommandFlags::from_element(DoCommandFlag::Execute)
        } else {
            DoCommandFlags::EMPTY
        };
        let args = CmdCreateSubsidy {
            cargo_type,
            src,
            dst,
        };
        self.s.cmd_create_subsidy(flags, args)
    }
    fn check(&self, cargo: CargoType, company: CompanyID, src: Source) -> bool {
        self.s
            .check_subsidised(cargo, company, src, || self.station)
    }
    /// Run the monthly loop on these draws; returns how many it took.
    fn month(&self, draws: &[u32]) -> u32 {
        DRAWS.with_borrow_mut(|d| *d = draws.iter().copied().collect());
        DRAWN.set(0);
        let mut scratch = [0_u32; 64];
        self.s.monthly(Cargo {
            data: scratch.as_mut_ptr(),
        });
        assert!(DRAWS.take().is_empty(), "every given draw is taken");
        DRAWN.get()
    }
    /// Replace every subsidy with these: slot, cargo, ends, months left and company.
    fn offers(&self, offers: &[(u16, CargoType, Source, Source, u16, CompanyID)]) {
        SUBSIDY_POOL.clean();
        for &(slot, cargo_type, src, dst, remaining, awarded) in offers {
            self.subsidies.add_at(slot, |s| {
                (s.cargo_type, s.src, s.dst) = (cargo_type, src, dst);
                (s.remaining, s.awarded) = (remaining, awarded);
            });
        }
        Services::rebuild_subsidised_source_and_destination_cache();
        news::take();
        DIRTY.set(0);
    }
    /// Every live subsidy, as [`Self::offers`] takes it.
    #[expect(unsafe_code, reason = "copies the pool's live subsidies")]
    fn live() -> Vec<(u16, CargoType, Source, Source, u16, CompanyID)> {
        SUBSIDY_POOL
            .iter()
            .map(|s| {
                // SAFETY: A live subsidy; the borrow ends with the copy.
                let s: &Subsidy = unsafe { &*s };
                (
                    s.index.base(),
                    s.cargo_type,
                    s.src,
                    s.dst,
                    s.remaining,
                    s.awarded,
                )
            })
            .collect()
    }
    /// Whether each town, then each industry, is the source and the destination of a subsidy.
    #[expect(unsafe_code, reason = "loads fields of the test's own records")]
    fn parts(&self) -> [(bool, bool); 4] {
        // SAFETY: The pools' live records; field-sized loads.
        let parts = unsafe {
            [
                (*self.towns[0]).cache.part_of_subsidy,
                (*self.towns[1]).cache.part_of_subsidy,
                (*self.industries[0]).part_of_subsidy,
                (*self.industries[1]).part_of_subsidy,
            ]
        };
        parts.map(|p| {
            (
                p.test(PartOfSubsidy::Source),
                p.test(PartOfSubsidy::Destination),
            )
        })
    }
}
fn lock() -> std::sync::MutexGuard<'static, ()> {
    crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `CmdCreateSubsidy`: the deity alone, a cargo in use and two live ends, each a town or an
/// industry. A test run makes nothing; the same route may be offered twice, and a town may be
/// both ends.
#[test]
fn the_command_checks_its_company_cargo_and_ends() {
    let _guard = lock();
    let world = World::new();
    let ends = [town(0), industry(0)];
    for (src, dst) in ends.into_iter().flat_map(|s| ends.map(|d| (s, d))) {
        assert!(world.command(false, PASSENGERS, src, dst));
    }
    assert_eq!(World::live(), []);
    let headquarters = Source {
        id: SourceID::from_base(0),
        r#type: SourceType::Headquarters,
    };
    for (cargo, src, dst) in [
        (CargoType::INVALID_CARGO, town(0), town(1)),
        (CargoType::NUM_CARGO, town(0), town(1)),
        (CargoType::from_base(3), town(0), town(1)),
        (COAL, town(2), town(1)),
        (COAL, town(0), industry(2)),
        (COAL, town(TownID::Invalid.base()), town(1)),
        (COAL, headquarters, town(1)),
        (COAL, town(0), headquarters),
    ] {
        assert!(!world.command(true, cargo, src, dst));
    }
    CURRENT.set(COMPANY.base());
    assert!(!world.command(true, COAL, town(0), town(1)));
    assert_eq!((World::live(), DRAWN.get()), (vec![], 0));

    CURRENT.set(CompanyID::OWNER_DEITY.base());
    for (src, dst) in [(town(0), town(0)), (town(0), town(1)), (town(0), town(1))] {
        assert!(world.command(true, COAL, src, dst));
    }
    let offer = |slot, dst| (slot, COAL, town(0), dst, 12, CompanyID::Invalid);
    assert_eq!(
        World::live(),
        [offer(0, town(0)), offer(1, town(1)), offer(2, town(1))]
    );
    // A full pool refuses even a test run.
    while SUBSIDY_POOL.can_allocate(1) {
        assert!(world.command(true, COAL, town(0), town(1)));
    }
    assert!(!world.command(false, COAL, town(0), town(1)));
}

/// `CheckSubsidised`: a town or an industry as the source, to the town with a house in the
/// catchment and the industry near the station, not to the ones out of its reach. The first
/// delivery awards every offer that applies, for `subsidy_duration * 12` months in 16 bits;
/// from then on another company gets nothing.
#[test]
fn a_delivery_wins_every_offer_the_station_reaches() {
    let _guard = lock();
    let world = World::new();
    DURATION.set(u16::MAX);
    for src in [town(0), industry(0)] {
        let offer = |slot, dst| (slot, COAL, src, dst, 12, CompanyID::Invalid);
        world.offers(&[
            offer(0, town(0)),
            offer(1, town(1)),
            offer(2, industry(0)),
            offer(3, industry(1)),
        ]);
        // Another cargo, another source and a source without a subsidy award nothing.
        assert!(!world.check(MAIL, COMPANY, src));
        assert!(!world.check(COAL, COMPANY, town(1)));
        assert!(!world.check(COAL, COMPANY, industry(1)));
        assert!(!world.check(COAL, COMPANY, town(TownID::Invalid.base())));
        assert!(World::live().iter().all(|s| s.5 == CompanyID::Invalid));

        assert!(world.check(COAL, COMPANY, src));
        let won = |slot, dst| (slot, COAL, src, dst, 65524, COMPANY);
        let expected = [
            won(0, town(0)),
            offer(1, town(1)),
            offer(2, industry(0)),
            won(3, industry(1)),
        ];
        assert_eq!(World::live(), expected);
        assert!(!world.check(COAL, RIVAL, src));
        assert!(world.check(COAL, COMPANY, src));
        assert_eq!(World::live(), expected);
    }
}

/// `DeliverGoods` over `CheckSubsidised`: a final delivery pays its income, and for a won
/// subsidy one and a half, two, three or four times that.
#[test]
#[expect(unsafe_code, reason = "builds the payment's vehicle and packet")]
fn a_final_delivery_pays_the_subsidy_multiplier() {
    use crate::cargo_payment::{CARGO_PAYMENT_POOL, CargoPayment, FinalDelivery};
    let _guard = lock();
    let world = World::new();
    let shared = world.s.shared();
    // The passengers are always accepted here.
    crate::station::fixture::always_accept(world.station, PASSENGERS);
    let payments = crate::cargo_payment::Services {
        feeder_animation: tables::unreachable5,
        finance: leak(crate::company::FinanceServices {
            pool: world.companies.slot(),
            ..tables::FINANCE
        }),
        resolver: leak(crate::industry::resolver::ResolverServices {
            shared,
            ..tables::INDUSTRY_RESOLVER
        }),
        shared,
        subsidies,
        vehicles: &tables::VEHICLE,
    };
    let front = crate::vehicle_base::VehicleRecord::new(
        ptr::null_mut(),
        crate::vehicle_type::VehicleType::VEH_TRAIN,
    );
    // SAFETY: The record allocated above, released at the end of the test.
    unsafe {
        (*front).owner = COMPANY;
        (*front).last_station_visited = StationID::from_base(5);
    }
    let mut packet =
        crate::cargo_storage::CargoPacket::new(crate::cargopacket::CargoPacketID::Invalid);
    packet.count = 10;
    packet.source_id = 0;
    packet.source_type = SourceType::Town.to_underlying();
    packet.update_loading_tile(shared, at(12, 10));
    let deliver = || {
        assert!(CARGO_PAYMENT_POOL.can_allocate(1));
        let payment = CargoPayment::create(shared, crate::vehicle::VehicleRef::of(front));
        let context = FinalDelivery {
            payment,
            services: &payments,
            shared,
        };
        // SAFETY: The live payment and packet; the payment is freed without a settlement.
        unsafe {
            crate::cargo_payment::pay_final_delivery(
                &context,
                PASSENGERS,
                &raw const packet,
                10,
                at(22, 10),
            );
            let profit = ((*payment).route_profit, (*payment).visual_profit);
            CARGO_PAYMENT_POOL.clean();
            profit
        }
    };
    world.offers(&[]);
    // 10 items over 10 tiles at 83886: 10 * 10 * 255 * 83886 >> 21.
    assert_eq!(deliver(), (1019, 1019));
    for (multiplier, income) in [(0, 1528), (1, 2038), (2, 3057), (3, 4076)] {
        MULTIPLIER.set(multiplier);
        world.offers(&[(0, PASSENGERS, town(0), town(0), 12, CompanyID::Invalid)]);
        assert_eq!(deliver(), (income, income));
        assert_eq!(World::live()[0].5, COMPANY);
        // A rival's subsidy pays nothing extra.
        world.offers(&[(0, PASSENGERS, town(0), town(0), 12, RIVAL)]);
        assert_eq!(deliver(), (1019, 1019));
    }
    // SAFETY: The record allocated above, which nothing else holds.
    unsafe { crate::vehicle_base::openttd_rust_vehicle_record_delete(front) };
}

/// The draw that `RandomRange(16)` scales to `chance`.
const fn chance(chance: u32) -> u32 {
    chance << 28
}
/// The second of two towns or industries in `GetRandom`, and `Chance16(1, 2)` for a town.
const SECOND: u32 = 0x8000_0000;
/// `Chance16(1, 2)` for an industry.
const INDUSTRY: u32 = 0xFFFF;

/// `_economy_subsidies_monthly`'s first part: `remaining` counts down in 16 bits, and what
/// reaches 0 goes, whatever the settings. Then a duration of 0 or no manual cargo ends the
/// month without a draw, unless something expired, which draws once and updates the window.
#[test]
fn a_month_expires_subsidies_before_it_draws() {
    let _guard = lock();
    let world = World::new();
    let route = |slot, months, company| (slot, COAL, town(0), town(1), months, company);
    let (nobody, unused) = (CompanyID::Invalid, chance(4));
    for (duration, manual) in [(0, true), (1, false)] {
        DURATION.set(duration);
        MANUAL.set(manual);
        world.offers(&[route(0, 0, nobody), route(2, 2, COMPANY)]);
        assert_eq!(world.month(&[]), 0);
        let left = [route(0, u16::MAX, nobody), route(2, 1, COMPANY)];
        assert_eq!((World::live(), DIRTY.get()), (left.to_vec(), 0));
        assert_eq!(news::take(), []);

        assert_eq!(world.month(&[unused]), 1);
        assert_eq!(World::live(), [route(0, u16::MAX - 1, nobody)]);
        assert_eq!(DIRTY.get(), 1);
        assert!(world.parts()[0].0 && world.parts()[1].1);
        world.offers(&[route(1, 1, nobody)]);
        assert_eq!(world.month(&[unused]), 1);
        assert_eq!((World::live(), DIRTY.get()), (vec![], 1));
        assert_eq!(world.parts(), [(false, false); 4]);
    }
    // The withdrawal of a won subsidy is news for the local company alone; an expired offer
    // is news for everybody. Both send the AI and the game event.
    for (company, items) in [(nobody, 3), (COMPANY, 3), (RIVAL, 2)] {
        world.offers(&[route(0, 1, company)]);
        world.month(&[unused]);
        assert_eq!(news::take().len(), items);
    }
}

/// `_economy_subsidies_monthly`'s searches: chances 0 and 1 for passengers, 2 for a town's
/// cargo, 3 for an industry's, and no other. A search that finds nothing makes 1001 attempts;
/// a full pool ends each attempt before its draws.
#[test]
#[expect(unsafe_code, reason = "changes the population of the test's towns")]
fn a_month_searches_the_route_of_its_chance() {
    let _guard = lock();
    let world = World::new();
    let offer = |cargo, src, dst| (0, cargo, src, dst, 12, CompanyID::Invalid);
    for (draws, made) in [
        // The first passenger attempt picks town 0 twice.
        (
            &[chance(0), 0, 0, 0, 0, 0, SECOND][..],
            offer(PASSENGERS, town(0), town(1)),
        ),
        (
            &[chance(1), 0, SECOND, 0],
            offer(PASSENGERS, town(1), town(0)),
        ),
        // The one other cargo of a house is mail, which the other town's house takes.
        (&[chance(2), 0, 0, 0, SECOND], offer(MAIL, town(0), town(1))),
        // The coal of industry 0, which industry 1 takes.
        (
            &[chance(3), 0, 0, INDUSTRY, SECOND],
            offer(COAL, industry(0), industry(1)),
        ),
    ] {
        world.offers(&[]);
        assert_eq!(world.month(draws) as usize, draws.len());
        assert_eq!((World::live(), DIRTY.get()), (vec![made], 2));
    }
    for unused in 4..16 {
        world.offers(&[]);
        assert_eq!(world.month(&[chance(unused)]), 1);
        assert_eq!((World::live(), DIRTY.get()), (vec![], 0));
    }
    // Passengers distributed automatically: no search for them.
    MANUAL_PAX.set(false);
    assert_eq!(world.month(&[chance(1)]), 1);
    MANUAL_PAX.set(true);

    // Without inhabitants a passenger attempt takes two draws, a town's cargo one.
    for t in world.towns {
        // SAFETY: The pool's live town; one field-sized store.
        unsafe { (*t).cache.population = 0 };
    }
    assert_eq!(world.month(&[]), 1 + 2 * 1001);
    assert_eq!(world.month(&[chance(2)]), 1 + 1001);
    for t in world.towns {
        // SAFETY: As above.
        unsafe { (*t).cache.population = 1000 };
    }
    let mut slot = 0;
    while SUBSIDY_POOL.can_allocate(1) {
        world.subsidies.add_at(slot, |s| {
            (s.src, s.dst, s.remaining) = (town(0), town(1), 12);
        });
        slot += 1;
    }
    for full in [0, 2, 3] {
        assert_eq!(world.month(&[chance(full)]), 1);
    }
    assert_eq!(World::live().len(), usize::from(slot));
}

/// `ChangeOwnershipOfCompanyItems`' subsidies follow a company that takes over and go with one
/// that is removed; `DeleteSubsidyWith` deletes the subsidies of either end.
#[test]
fn subsidies_end_with_their_company_and_their_ends() {
    let _guard = lock();
    let world = World::new();
    let all = [
        (0, COAL, industry(0), town(1), 12, RIVAL),
        (1, COAL, town(0), industry(1), 12, COMPANY),
        (2, COAL, town(0), industry(0), 12, CompanyID::Invalid),
    ];
    world.offers(&all);
    Services::transfer(RIVAL, COMPANY);
    let mut taken_over = all;
    taken_over[0].5 = COMPANY;
    assert_eq!(World::live(), taken_over);
    Services::transfer(COMPANY, Owner::INVALID_OWNER);
    assert_eq!(World::live(), all[2..]);
    assert_eq!(
        world.parts(),
        [(true, false), (false, false), (false, true), (false, false)]
    );

    world.offers(&all);
    world.s.delete_with(town(3));
    assert_eq!((World::live(), DIRTY.get()), (all.to_vec(), 0));
    // The same number as an industry's is not the town's.
    world.s.delete_with(industry(0));
    assert_eq!((World::live(), DIRTY.get()), (all[1..2].to_vec(), 1));
    assert_eq!(
        world.parts(),
        [(true, false), (false, false), (false, false), (false, true)]
    );
}
