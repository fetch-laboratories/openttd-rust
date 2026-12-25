/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Capacities and articulated parts, with the callbacks that answer them. The rows are those the
//! fleet console recorded from the original (#656).
use super::*;
use crate::cargo_registry::TestCargoRegistry;
use crate::cargotype::CargoSpec;
use crate::newgrf_callbacks::VehicleCallbackMasks;
use crate::vehicle::lifecycle::tests::tables::{self, link};
use std::cell::RefCell;

const PASSENGERS: CargoType = CargoType::from_base(0);
const MAIL: CargoType = CargoType::from_base(2);
const GOODS: CargoType = CargoType::from_base(5);
/// The engine whose callbacks answer, and the articulated part it names by its local ID.
const FRONT: EngineID = EngineID::from_base(12);
const PART: EngineID = EngineID::from_base(27);
const LOCAL_PART: u16 = 27;
const OWNER: crate::company_type::CompanyID = crate::company_type::CompanyID::from_base(3);

/// What the callbacks answer; `None` fails.
#[derive(Clone, Copy)]
struct Answers {
    capacity: Option<u16>,
    mail: Option<u16>,
    refit: Option<u16>,
    /// The number of parts, and the answer after the last.
    parts: u32,
    part: u16,
    stop: Option<u16>,
}
const ANSWERS: Answers = Answers {
    capacity: Some(20),
    mail: None,
    refit: Some(17),
    parts: 1,
    part: LOCAL_PART | 0x4000,
    stop: Some(0x7FFF),
};

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static CURRENT: Cell<Answers> = const { Cell::new(ANSWERS) };
    static REFITS: Cell<u32> = const { Cell::new(0) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// The first parameter and the vehicle's type of each articulated part's callback.
    static PARTS: RefCell<Vec<(u32, Option<VehicleType>)>> = const { RefCell::new(Vec::new()) };
    /// The calls for the temporary vehicle.
    static VEHICLES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static LOADING: Cell<*const crate::engine_loading::Services> =
        const { Cell::new(std::ptr::null()) };
}

#[expect(unsafe_code, reason = "the evaluating record")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record and bound vehicle scope.
    let (callback, param1, scope) = unsafe {
        (
            (*ro).callback,
            (*ro).callback_param1,
            crate::newgrf_vehicle::test_self_scope(ro),
        )
    };
    let answers = CURRENT.get();
    let property = |p: PropertyID| param1 == u32::from(p.to_underlying());
    let result = if callback == CallbackID::CBID_VEHICLE_REFIT_CAPACITY {
        REFITS.set(REFITS.get() + 1);
        answers.refit
    } else if callback == CallbackID::CBID_VEHICLE_ARTIC_ENGINE {
        let v = std::ptr::NonNull::new(scope.v.cast_mut()).map(VehicleRef);
        if let Some(v) = v {
            assert_eq!((v.engine_type(), v.owner()), (FRONT, OWNER));
        }
        PARTS.with_borrow_mut(|parts| parts.push((param1, v.map(VehicleRef::r#type))));
        if param1 <= answers.parts {
            Some(answers.part)
        } else {
            answers.stop
        }
    } else if property(PropertyID::PROP_AIRCRAFT_MAIL_CAPACITY)
        && scope.self_type == FRONT
        && answers.mail.is_some()
    {
        answers.mail
    } else if property(PropertyID::PROP_TRAIN_CARGO_CAPACITY)
        || property(PropertyID::PROP_AIRCRAFT_PASSENGER_CAPACITY)
    {
        answers.capacity
    } else {
        None
    };
    result
        .map_or(ResolverResult::Monostate, ResolverResult::CallbackResult)
        .into()
}
extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}
extern "C" fn loading() -> *const crate::engine_loading::Services {
    LOADING.get()
}
extern "C" fn owner() -> u8 {
    OWNER.base()
}
extern "C" fn can_allocate(_: usize) -> bool {
    true
}
extern "C" fn new_vehicle(kind: VehicleType) -> VehicleRef {
    VEHICLES.with_borrow_mut(|calls| calls.push("new"));
    VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
        std::ptr::null_mut(),
        kind,
    ))
}
fn slot(name: &str, _: VehicleRef) {
    if name == "destroy" {
        VEHICLES.with_borrow_mut(|calls| calls.push("destroyed"));
    }
}

/// Two engines with a table, cargoes with multiplier 256, and the locks both need.
struct Fixture {
    s: &'static Services,
    front: EngineRef,
    part: EngineRef,
    _registry: TestCargoRegistry,
    _groups: crate::test_kit::FixtureGuard,
    _global: std::sync::MutexGuard<'static, ()>,
}

fn set_multiplier(cargo: CargoType, multiplier: u16) {
    let spec = crate::cargotype::cargo_spec_get(cargo);
    spec.assign(CargoSpec {
        multiplier,
        ..spec.load()
    });
}

impl Fixture {
    /// The front engine is of `kind` with `info` and the part a train engine of capacity 7 for
    /// mail; both may be refitted to mail.
    fn new(kind: VehicleType, info: VehicleInfo) -> Self {
        let global = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let spec = |class| CargoSpec {
            classes: CargoClasses::from_element(class),
            multiplier: 0x100,
            ..CargoSpec::DEFAULT
        };
        let registry = TestCargoRegistry::new()
            .spec(PASSENGERS.base(), spec(CargoClass::Passengers))
            .spec(MAIL.base(), spec(CargoClass::Mail))
            .spec(GOODS.base(), spec(CargoClass::Express))
            .labels(
                &[CargoLabel::CT_PASSENGERS.base(), CargoLabel::CT_MAIL.base()],
                &[PASSENGERS.base(), MAIL.base()],
            );
        let mut file = crate::newgrf::GRFFile::new();
        file.grf_version = 8;
        let record = |kind, info, cargo: CargoType| {
            let mut record = Lifecycle::default();
            record.r#type = kind;
            record.vehicle_info_type = kind;
            record.vehicle_info = info;
            record.info.cargo_type = cargo.base();
            record.info.refit_mask = 1 << MAIL.base();
            record
        };
        let mut engines = TestEngines::new();
        let front = engines.add(FRONT, record(kind, info, PASSENGERS));
        front.grf_prop().set_grf_file(leak(file));
        crate::newgrf_vehicle::give_test_group(front.as_ptr());
        let part = engines.add(PART, record(VehicleType::VEH_TRAIN, rail(7), MAIL));
        crate::engine_loading::set_id(kind, LOCAL_PART, crate::newgrf::INVALID_GRFID, 0, PART);
        let pool = leak(engines).slot();
        let shared = leak(crate::services::Services {
            current_company: owner,
            settings: leak(crate::settings_type::SettingAddresses {
                dynamic_engines: leak(false),
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..crate::test_tables::SHARED
        });
        let vehicles = leak(crate::vehicle::VehicleServices {
            can_allocate,
            engine_pool: pool,
            new_vehicle,
            newgrf: resolver,
            ..*tables::vehicles(&tables::Parts::new(shared, slot))
        });
        let s: &'static Services = leak(Services {
            vehicles,
            loading,
            pool,
            shared,
        });
        LOADING.set(leak(crate::engine_loading::TEST_TABLE.with_shared(shared)));
        RESOLVER.set(leak(
            crate::newgrf_vehicle::TEST_TABLE
                .with_capabilities(s)
                .with_sprite_groups(groups),
        ));
        CURRENT.set(ANSWERS);
        // Deleting the temporary vehicle calls both tables, which these bind.
        crate::news_func::testing::take();
        crate::window_func::testing::take();
        Self {
            s,
            front,
            part,
            _registry: registry,
            _groups: crate::newgrf_spritegroup::temp_store_lock(),
            _global: global,
        }
    }

    /// A train engine with capacity 10, the articulated and the refit callback.
    fn train() -> Self {
        let f = Self::new(VehicleType::VEH_TRAIN, rail(10));
        f.callbacks(&[
            VehicleCallbackMask::ArticEngine,
            VehicleCallbackMask::RefitCapacity,
        ]);
        f
    }

    #[expect(unsafe_code, reason = "a store to the test's own engine")]
    fn edit(e: EngineRef, edit: impl FnOnce(&mut Lifecycle)) {
        // SAFETY: The test's leaked record; the borrow ends with the closure.
        edit(unsafe { &mut *e.as_ptr().cast_mut() });
    }

    fn callbacks(&self, masks: &[VehicleCallbackMask]) {
        let mask = masks.iter().fold(0, |all, &mask| {
            all | VehicleCallbackMasks::from_element(mask).base()
        });
        Self::edit(self.front, |e| e.info.callback_mask = mask);
    }

    /// `NoDefaultCargoMultiplier`: the new algorithm for the multipliers.
    fn new_algorithm(&self, on: bool) {
        let flags = if on {
            crate::engine_type::EngineMiscFlags::from_element(
                EngineMiscFlag::NoDefaultCargoMultiplier,
            )
        } else {
            crate::engine_type::EngineMiscFlags::from_base(0)
        };
        Self::edit(self.front, |e| e.info.misc_flags = flags.base());
    }

    /// A vehicle of the front engine.
    fn vehicle(&self, cargo: CargoType, subtype: u8) -> VehicleRef {
        let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            self.front.r#type(),
        ));
        v.set_engine_type(FRONT);
        v.set_cargo_type(cargo);
        v.set_cargo_subtype(subtype);
        v
    }
}

fn rail(capacity: u8) -> VehicleInfo {
    VehicleInfo {
        rail: RailVehicleInfo {
            capacity,
            ..RailVehicleInfo::default()
        },
    }
}

/// `Engine::DetermineCapacity` asks the refit callback for another cargo or subtype than the
/// default, or with the new multipliers, and asks for nothing else then.
#[test]
fn the_refit_callback_is_asked_outside_the_default_configuration() {
    let f = Fixture::train();
    for algorithm in [false, true] {
        f.new_algorithm(algorithm);
        for cargo in [PASSENGERS, MAIL] {
            for subtype in [0, 1] {
                REFITS.set(0);
                let capacity =
                    determine_capacity(f.s, f.front, Some(f.vehicle(cargo, subtype)), None);
                let expected = if algorithm || cargo == MAIL || subtype != 0 {
                    (17, 1)
                } else {
                    (20, 0)
                };
                assert_eq!((capacity, REFITS.get()), expected);
            }
        }
    }
}

/// The multipliers scale by the default cargo's, or by 256 with the new algorithm, rounded to
/// the nearest at the bounds of `uint16_t`.
#[test]
fn multipliers_scale_and_round_the_capacity() {
    let f = Fixture::train();
    f.callbacks(&[]);
    let v = f.vehicle(MAIL, 0);
    for (algorithm, base, factor, expected) in [
        (false, 1, 1, 20),
        (false, 1, 65535, 1_310_700),
        (false, 256, 1, 0),
        (false, 256, 256, 20),
        (false, 256, 65535, 5120),
        (false, 65535, 256, 0),
        (false, 65535, 65535, 20),
        (true, 1, 1, 0),
        (true, 1, 256, 20),
        (true, 65535, 65535, 5120),
    ] {
        f.new_algorithm(algorithm);
        set_multiplier(PASSENGERS, base);
        set_multiplier(MAIL, factor);
        assert_eq!(
            determine_capacity(f.s, f.front, Some(v), None),
            expected,
            "{algorithm} {base} {factor}"
        );
    }
}

/// A property of zero carries nothing whatever the callback says, a callback of zero is a
/// capacity of zero, and the purchase list adds the plain property for a second head.
#[test]
fn zero_capacities_and_second_heads() {
    let f = Fixture::train();
    let state = |capacity| {
        CURRENT.set(Answers {
            capacity,
            ..ANSWERS
        });
        (
            can_carry_cargo(f.front),
            determine_capacity(f.s, f.front, None, None),
        )
    };
    assert_eq!(state(Some(0)), (true, 0));
    Fixture::edit(f.front, |e| e.vehicle_info = rail(0));
    assert_eq!(state(Some(20)), (false, 0));
    Fixture::edit(f.front, |e| {
        e.vehicle_info = VehicleInfo {
            rail: RailVehicleInfo {
                capacity: 10,
                railveh_type: RailVehicleTypes::RAILVEH_MULTIHEAD.to_underlying(),
                ..RailVehicleInfo::default()
            },
        };
    });
    CURRENT.set(ANSWERS);
    assert_eq!(get_display_default_capacity(f.s, f.front, None), 30);
}

/// A ship's capacity passes 16 bits, which the parts' array keeps the low ones of.
#[test]
fn a_ships_capacity_is_narrowed_in_the_parts_array() {
    let ship = ShipVehicleInfo {
        capacity: u16::MAX,
        ..ShipVehicleInfo::default()
    };
    let f = Fixture::new(VehicleType::VEH_SHIP, VehicleInfo { ship });
    Fixture::edit(f.front, |e| e.info.cargo_type = MAIL.base());
    f.new_algorithm(true);
    set_multiplier(MAIL, u16::MAX);
    assert_eq!(get_display_default_capacity(f.s, f.front, None), 16_776_704);
    assert_eq!(
        get_capacity_of_articulated_parts(f.s, FRONT)[usize::from(MAIL.base())],
        65024
    );
}

/// An aircraft's mail: a second capacity beside passengers, a part of the capacity for mail, and
/// for other cargo scaled by mail's multiplier with the new algorithm.
#[test]
fn an_aircrafts_mail_joins_other_cargo() {
    let aircraft = AircraftVehicleInfo {
        passenger_capacity: 100,
        mail_capacity: 11,
        ..AircraftVehicleInfo::default()
    };
    let f = Fixture::new(VehicleType::VEH_AIRCRAFT, VehicleInfo { aircraft });
    CURRENT.set(Answers {
        mail: Some(17),
        ..ANSWERS
    });
    let capacities = |cargo| {
        let mut mail = 999_u16;
        let v = f.vehicle(cargo, 0);
        let capacity = determine_capacity(f.s, f.front, Some(v), Some(NonNull::from(&mut mail)));
        (capacity, mail)
    };
    assert_eq!(capacities(PASSENGERS), (20, 17));
    set_multiplier(PASSENGERS, u16::MAX);
    set_multiplier(GOODS, u16::MAX);
    for (algorithm, factor, mail, goods) in [
        (false, 1, 37, 37),
        (false, 65535, 37, 37),
        (true, 1, 17, 1_119_215),
        (true, 256, 37, 9472),
        (true, 65535, 5137, 5137),
    ] {
        f.new_algorithm(algorithm);
        set_multiplier(MAIL, factor);
        assert_eq!(capacities(MAIL), (mail, 0), "{algorithm} {factor}");
        assert_eq!(capacities(GOODS), (goods, 0), "{algorithm} {factor}");
    }
}

/// `CountArticulatedParts` asks for each index from 1 until the callback stops, by its own stop
/// value for each file version or by failing, and at most 99 times. The purchase list asks
/// without a vehicle, and a depot with a temporary one that it frees.
#[test]
fn articulated_parts_are_counted_to_the_stop_or_the_limit() {
    let f = Fixture::train();
    for (version, part, stop) in [
        (7, LOCAL_PART | 0x180, 0x1FF),
        (8, LOCAL_PART | 0x4000, 0x7FFF),
    ] {
        let mut file = crate::newgrf::GRFFile::new();
        file.grf_version = version;
        f.front.grf_prop().set_grf_file(leak(file));
        for stop in [Some(stop), None] {
            CURRENT.set(Answers {
                part,
                stop,
                ..ANSWERS
            });
            for purchase in [false, true] {
                PARTS.take();
                VEHICLES.take();
                assert_eq!(count_articulated_parts(f.s, FRONT, purchase), 1);
                let vehicle = (!purchase).then_some(VehicleType::VEH_INVALID);
                assert_eq!(PARTS.take(), [(1, vehicle), (2, vehicle)]);
                let calls: &[&str] = if purchase { &[] } else { &["new", "destroyed"] };
                assert_eq!(VEHICLES.take(), calls);
            }
        }
    }
    CURRENT.set(Answers {
        parts: 99,
        ..ANSWERS
    });
    assert_eq!(count_articulated_parts(f.s, FRONT, true), 99);
    assert_eq!(PARTS.take().last(), Some(&(99, None)));
}

/// The queries over an engine for passengers with a part for mail: capacities, cargo types, and
/// the union and the intersection of the refit masks, which skip a part that carries nothing.
#[test]
fn articulated_parts_join_the_queries_of_their_front() {
    let f = Fixture::train();
    let (passengers, mail) = (1 << PASSENGERS.base(), 1 << MAIL.base());
    let capacity = get_capacity_of_articulated_parts(f.s, FRONT);
    assert_eq!(
        [PASSENGERS, MAIL].map(|cargo| capacity[usize::from(cargo.base())]),
        [20, 7]
    );
    assert_eq!(
        get_cargo_types_of_articulated_parts(f.s, FRONT).base(),
        passengers | mail
    );
    let masks = |initial| {
        let (union, intersection) = get_articulated_refit_masks(f.s, FRONT, initial);
        (union.base(), intersection.base())
    };
    assert_eq!(masks(false), (mail, mail));
    assert_eq!(masks(true), (passengers | mail, mail));
    assert!(is_articulated_vehicle_refittable(f.s, FRONT));

    // Only a cargo suffix makes a refit to the default cargo one.
    Fixture::edit(f.front, |e| e.info.refit_mask = passengers);
    assert!(!is_engine_refittable(f.s, FRONT));
    f.callbacks(&[VehicleCallbackMask::CargoSuffix]);
    assert!(is_engine_refittable(f.s, FRONT));

    f.callbacks(&[VehicleCallbackMask::ArticEngine]);
    for e in [f.front, f.part] {
        Fixture::edit(e, |e| e.vehicle_info = rail(0));
    }
    assert_eq!(masks(false), (0, CargoTypes::ALL_CARGOTYPES.base()));
}

/// `GetCargoTypesOfArticulatedVehicle` gives the common cargo of the parts, or none where they
/// differ.
#[test]
fn a_live_articulated_vehicle_has_a_common_cargo_or_none() {
    let f = Fixture::train();
    let (front, part) = (f.vehicle(PASSENGERS, 0), f.vehicle(MAIL, 0));
    part.set_engine_type(PART);
    part.set_subtype(crate::ground_vehicle::set_articulated_part(0));
    link(front, part);
    let query = || {
        let mut common = GOODS;
        let cargoes = get_cargo_types_of_articulated_vehicle(f.s, front, Some(&mut common));
        (cargoes.base(), common)
    };
    assert_eq!(query(), (5, CargoType::INVALID_CARGO));
    assert_eq!(
        get_cargo_types_of_articulated_vehicle(f.s, front, None).base(),
        5
    );
    front.set_cargo_type(MAIL);
    assert_eq!(query(), (4, MAIL));
}

extern "C" fn draw(_: *mut std::ffi::c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    0xABCD_1234
}

/// `AddArticulatedParts` hangs each part the callback names behind the vehicle: its engine, cargo,
/// capacity and mirrored sprite, the front's place and state, and one draw for its random bits. A
/// part that carries nothing takes the front's cargo. The rows of a train with cargo are the
/// original's; the others follow its `articulated_vehicles.cpp`.
#[test]
#[expect(unsafe_code, reason = "calls the body with the test's own vehicles")]
fn articulated_parts_are_built_behind_their_front() {
    use crate::vehicle_transactions::{CommonServices, TransactionServices, articulated, refit};
    let mut map = crate::map_func::fixture::TestMap::new(6, 6);
    let tile = crate::tile_type::TileIndex::from_base(5 + 5 * 64);
    map.set_tile_type(tile, crate::tile_type::TileType::MP_CLEAR);
    let part_info = |kind, capacity| {
        if kind == VehicleType::VEH_TRAIN {
            VehicleInfo {
                rail: RailVehicleInfo {
                    image_index: 33,
                    capacity,
                    ..RailVehicleInfo::default()
                },
            }
        } else {
            VehicleInfo {
                road: RoadVehicleInfo {
                    image_index: 33,
                    capacity,
                    ..RoadVehicleInfo::default()
                },
            }
        }
    };
    for kind in [VehicleType::VEH_TRAIN, VehicleType::VEH_ROAD] {
        let f = Fixture::new(kind, part_info(kind, 10));
        f.callbacks(&[VehicleCallbackMask::ArticEngine]);
        let shared = leak(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            random: draw,
            ..crate::test_tables::SHARED
        });
        let s = articulated::Services {
            refit: leak(refit::Services {
                capabilities: f.s,
                common: leak(CommonServices {
                    base: leak(TransactionServices {
                        shared,
                        ..crate::test_tables::VEHICLE_TRANSACTION
                    }),
                    vehicles: f.s.vehicles,
                    ..crate::test_tables::VEHICLE_COMMON
                }),
                ..refit::Services::TEST_TABLE
            }),
        };
        for (capacity, flip, cargo, sprite) in [
            (7, 0x4000, MAIL, 34),
            (7, 0, MAIL, 33),
            (0, 0, PASSENGERS, 33),
        ] {
            Fixture::edit(f.part, |e| {
                e.r#type = kind;
                e.vehicle_info_type = kind;
                e.vehicle_info = part_info(kind, capacity);
            });
            CURRENT.set(Answers {
                part: LOCAL_PART | flip,
                ..ANSWERS
            });
            let first = f.vehicle(PASSENGERS, 3);
            first.set_owner(OWNER);
            first.set_tile(tile);
            first.set_x_pos(88);
            first.set_y_pos(89);
            first.set_z_pos(4);
            first.set_vehstatus(crate::vehicle_base::VehStates::from_element(
                crate::vehicle_base::VehState::Stopped,
            ));
            PARTS.take();
            DRAWS.set(0);
            // SAFETY: The test's own live front, engines and tables.
            unsafe { articulated::add_articulated_parts(&s, first) };
            assert_eq!(PARTS.take(), [(1, Some(kind)), (2, Some(kind))]);
            assert_eq!(DRAWS.get(), 1);
            let part = first.next().expect("one part");
            assert!(part.next().is_none());
            assert_eq!((part.r#type(), part.engine_type()), (kind, PART));
            // Subtype 2 is `GVSF_ARTICULATED_PART` alone.
            assert_eq!((part.subtype(), part.cargo_subtype()), (2, 0));
            assert_eq!(
                (part.cargo_type(), part.cargo_cap(), part.spritenum()),
                (cargo, u16::from(capacity), sprite),
                "{kind:?} {capacity} {flip:#x}"
            );
            assert_eq!(part.random_bits(), 0x1234);
            assert_eq!((part.owner(), part.tile()), (OWNER, tile));
            assert_eq!((part.x_pos(), part.y_pos(), part.z_pos()), (88, 89, 4));
            assert_eq!(
                part.vehstatus(),
                crate::vehicle_base::VehStates::from_base(0)
            );
            assert_eq!(first.get_ground_vehicle_cache().first_engine(), FRONT);
            crate::vehicle::occupancy::update_vehicle_tile_hash(part, std::ptr::null_mut());
        }
    }
}
