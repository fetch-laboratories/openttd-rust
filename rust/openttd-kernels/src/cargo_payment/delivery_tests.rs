/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CargoPayment::PayFinalDelivery` at a station near one of two industries: the profit callback,
//! and what the cargo monitors of `cargomonitor.cpp` count. The expected values are those of the
//! retired `cargo-profit` and `monitors` cases of `tools/simulation/engines-console.cpp` on the
//! original.
#![deny(unsafe_code)]
use super::*;
use crate::cargomonitor::{
    CargoMonitorID, add_cargo_delivery, clear_cargo_delivery_monitoring,
    clear_cargo_pickup_monitoring, encode_cargo_industry_monitor, encode_cargo_town_monitor,
    get_delivery_amount, get_pickup_amount,
};
use crate::cargopacket::CARGOPACKET_POOL;
use crate::cargotype::{CargoSpec, cargo_spec_get};
use crate::industry::record::fixture::TestIndustries;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::fixture::sprite_groups;
use crate::newgrf_spritegroup::test_groups::{callback, read, resolved, store};
use crate::newgrf_spritegroup::{VarSpriteGroupScope, get_register, set_register};
use crate::test_kit::{TestStations, leak};
use crate::test_tables::{CARGO, CATCHMENT, FINANCE, INDUSTRY_RESOLVER, SHARED, SUBSIDY};
use crate::town::record::fixture::TestTowns;
use crate::town_type::TownID;
use std::ptr;
use std::sync::PoisonError;

const COMPANY: CompanyID = CompanyID::from_base(3);
const STATION: StationID = StationID::from_base(4);
const TOWN: TownID = TownID::from_base(5);
/// The industry in the station's catchment, and one outside.
const NEAR: IndustryID = IndustryID::from_base(2);
const FAR: IndustryID = IndustryID::from_base(6);
/// Always accepted at the station, as houses do.
const PASSENGERS: CargoType = CargoType::from_base(0);
/// Accepted by the industry alone.
const COAL: CargoType = CargoType::from_base(1);
/// The sign's tile on a map of 256 by 64 tiles, and one 17 tiles away.
const SIGN: TileIndex = TileIndex::from_base(20 * 256 + 30);
const DESTINATION: TileIndex = TileIndex::from_base(20 * 256 + 47);

extern "C" fn subsidies() -> *const crate::subsidy::Services {
    leak(crate::subsidy::Services {
        shared: &SHARED,
        ..SUBSIDY
    })
}

/// The station, its town and industries, and a vehicle of [`COMPANY`] that pays there.
struct Delivery {
    map: TestMap,
    services: &'static Services,
    front: VehicleRef,
    station: *mut BaseStation,
    _industries: TestIndustries,
    _towns: TestTowns,
    _registry: crate::cargo_registry::TestCargoRegistry,
    _temp_store: crate::test_kit::FixtureGuard,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Delivery {
    #[expect(unsafe_code, reason = "opens the catchment context over live tables")]
    fn new() -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let temp_store = crate::newgrf_spritegroup::temp_store_lock();
        let towns = TestTowns::new();
        let town = towns.add_at(TOWN.base(), |_| {});
        let (station_pool, station) = TestStations::one(STATION, |st| {
            base_station_base::set_xy(st, SIGN);
            base_station_base::set_town(st, town);
        });
        crate::station_service::fixture::always_accept(station, PASSENGERS);
        let map = TestMap::new(8, 6).with_shared(|s| {
            s.station_pool = station_pool;
            s.sprite_groups = sprite_groups;
        });
        let shared: &'static crate::services::Services =
            leak(crate::services::Services { ..*map.shared() });
        let spec = |payment| CargoSpec {
            bitnum: 0,
            current_payment: payment,
            ..CargoSpec::DEFAULT
        };
        let registry = crate::cargo_registry::TestCargoRegistry::new()
            .spec(PASSENGERS.base(), spec(0))
            .spec(COAL.base(), spec(13095))
            .shared(shared);
        let industries = TestIndustries::new();
        let [near, _] = [NEAR, FAR].map(|id| {
            industries.add_at(id.base(), |ind| {
                ind.accepted
                    .push(crate::industry::record::AcceptedCargo::new(COAL));
            })
        });
        let catchment = crate::station::CatchmentServices {
            shared,
            ..CATCHMENT
        };
        // SAFETY: The table and the tables it names live past the context.
        let ctx = unsafe { crate::station::Ctx::new(&raw const catchment) };
        crate::station::add_industry_to_deliver(station, near, SIGN, &ctx);
        let companies = crate::test_kit::TestCompanies::new().leak();
        companies.add(COMPANY, |_| {});
        let services = leak(Services {
            finance: leak(crate::company::FinanceServices {
                pool: companies.slot(),
                ..FINANCE
            }),
            resolver: leak(crate::industry::resolver::ResolverServices {
                shared,
                ..INDUSTRY_RESOLVER
            }),
            shared,
            subsidies,
            ..CARGO
        });
        let front = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_TRAIN,
        ));
        front.set_owner(COMPANY);
        front.set_last_station_visited(STATION);
        Self {
            map,
            services,
            front,
            station,
            _industries: industries,
            _towns: towns,
            _registry: registry,
            _temp_store: temp_store,
            _lock: lock,
        }
    }

    /// Pay at `tile` for `count` pieces of a new packet from `source`, loaded at the station's
    /// sign. Returns the route and visual profit.
    #[expect(unsafe_code, reason = "makes and deletes the payment and the packet")]
    fn pay(&self, cargo: CargoType, source: Source, count: u16, tile: TileIndex) -> (i64, i64) {
        let shared = self.map.shared();
        assert!(CARGOPACKET_POOL.can_allocate(1) && CARGO_PAYMENT_POOL.can_allocate(1));
        let packet = CargoPacket::create(shared, STATION, count, source);
        let payment = CargoPayment::create(shared, self.front);
        // SAFETY: The live payment and packet made above, each freed once.
        unsafe {
            (*packet).update_loading_tile(shared, SIGN);
            let ctx = FinalDelivery {
                payment,
                services: self.services,
                shared,
            };
            pay_final_delivery(&ctx, cargo, packet, u32::from(count), tile);
            let profit = ((*payment).route_profit, (*payment).visual_profit);
            CARGO_PAYMENT_POOL.delete(payment);
            CargoPacket::delete(packet);
            profit
        }
    }
}

impl Drop for Delivery {
    #[expect(unsafe_code, reason = "frees the vehicle")]
    fn drop(&mut self) {
        clear_cargo_pickup_monitoring(CompanyID::Invalid);
        clear_cargo_delivery_monitoring(CompanyID::Invalid);
        // SAFETY: The delivery list borrows no industry after its last delivery; the record made
        // by `new` is freed once.
        unsafe {
            (&mut *CARGO_DELIVERY_DESTINATIONS.get()).clear();
            crate::vehicle_base::VehicleRecord::delete(self.front.0.as_ptr());
        }
    }
}

/// The profit callback gets the distance, the amount and the periods in variable 0x18 and nothing
/// in 0x10, and its signed 15 bit answer multiplies the amount and the payment. It draws no random
/// number: the table's draw ends the test. A delivery pays the same amount to the route and the
/// vehicle.
#[test]
fn the_profit_callback_pays_the_delivery() {
    let delivery = Delivery::new();
    let mut adjusts = [read(0x18, 0), store(0x100)].to_vec();
    adjusts.extend([read(0x10, 0), store(0x101)]);
    adjusts.extend([read(0x0C, 0), store(0x102)]);
    cargo_spec_get(COAL).assign(CargoSpec {
        group: resolved(
            VarSpriteGroupScope::VSG_SCOPE_SELF,
            adjusts,
            callback(0x4001),
        ),
        callback_mask: crate::newgrf_callbacks::CargoCallbackMasks::from_element(
            CargoCallbackMask::ProfitCalc,
        ),
        ..cargo_spec_get(COAL).load()
    });
    // 17 tiles, 31 pieces from bit 16 and 5 periods from bit 24.
    let registers = || [0x100, 0x101, 0x102].map(get_register);
    let callback = i32::from(CallbackID::CBID_CARGO_PROFIT_CALC.to_underlying());
    assert_eq!(get_transported_goods_income(31, 17, 5, COAL), -811_840);
    assert_eq!(registers(), [0x051F_0011, 0, callback]);
    set_register(0x102, -1);
    let source = Source::town(TOWN);
    crate::station_service::fixture::always_accept(delivery.station, COAL);
    assert_eq!(
        delivery.pay(COAL, source, 31, DESTINATION),
        (-811_840, -811_840)
    );
    assert_eq!(registers(), [0x001F_0011, 0, callback]);
}

/// The monitored amounts since the last query, which keeps every monitor.
fn amounts(get: fn(CargoMonitorID, bool) -> i32, monitors: [CargoMonitorID; 3]) -> [i32; 3] {
    monitors.map(|monitor| get(monitor, true))
}

/// Monitors count final deliveries alone, from their first query on. Industry cargo reaches the
/// listed industry and the station's town, and credits the industry it came from. The delivery to
/// an industry does not name a town as its source, so the town that sent the cargo is credited
/// for what the station itself accepts. An unknown source and a headquarters credit no pickup.
/// Both amounts stop at `INT32_MAX`.
#[test]
fn monitors_count_final_deliveries() {
    let delivery = Delivery::new();
    let monitors = |cargo| {
        [
            encode_cargo_town_monitor(COMPANY, cargo, TOWN),
            encode_cargo_industry_monitor(COMPANY, cargo, NEAR),
            encode_cargo_industry_monitor(COMPANY, cargo, FAR),
        ]
    };
    let (coal, pax) = (monitors(COAL), monitors(PASSENGERS));
    let town = Source::town(TOWN);
    // A query without monitoring starts none.
    assert_eq!(get_pickup_amount(pax[0], false), 0);
    delivery.pay(PASSENGERS, town, 9, SIGN);
    for monitors in [coal, pax] {
        assert_eq!(amounts(get_pickup_amount, monitors), [0; 3]);
        assert_eq!(amounts(get_delivery_amount, monitors), [0; 3]);
    }

    delivery.pay(COAL, Source::industry(FAR), 5, SIGN);
    assert_eq!(amounts(get_pickup_amount, coal), [0, 0, 5]);
    assert_eq!(amounts(get_delivery_amount, coal), [5, 5, 0]);
    delivery.pay(COAL, town, 7, SIGN);
    assert_eq!(amounts(get_pickup_amount, coal), [0; 3]);
    assert_eq!(amounts(get_delivery_amount, coal), [7, 7, 0]);

    let headquarters = Source {
        r#type: SourceType::Headquarters,
        ..town
    };
    let unknown = Source {
        id: Source::Invalid,
        ..town
    };
    for (source, pickup) in [(town, 9), (unknown, 0), (headquarters, 0)] {
        delivery.pay(PASSENGERS, source, 9, SIGN);
        assert_eq!(amounts(get_pickup_amount, pax), [pickup, 0, 0]);
        assert_eq!(amounts(get_delivery_amount, pax), [9, 0, 0]);
    }

    // 65535 pieces 32768 times, then the last ones: `INT32_MAX + 1` in all.
    for amount in [65535 * 32768, 32768] {
        add_cargo_delivery(
            PASSENGERS,
            COMPANY,
            amount,
            town,
            delivery.station,
            IndustryID::Invalid,
        );
    }
    assert_eq!(get_pickup_amount(pax[0], false), i32::MAX);
    assert_eq!(get_delivery_amount(pax[0], false), i32::MAX);
    // The last query ended the monitoring.
    delivery.pay(PASSENGERS, town, 9, SIGN);
    assert_eq!(get_pickup_amount(pax[0], true), 0);
    assert_eq!(get_delivery_amount(pax[0], true), 0);
}
