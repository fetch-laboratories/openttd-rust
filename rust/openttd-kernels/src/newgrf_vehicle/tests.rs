/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `VehicleResolverObject` over real sprite groups: real groups, wagon overrides, callback 36,
//! variables, procedures and random triggers. The rows are those the fleet console recorded
//! from the original (#656), or follow from `newgrf_engine.cpp`'s bodies.
use super::*;
use crate::cargo_registry::TestCargoRegistry;
use crate::cargo_type::CargoTypes;
use crate::engine::Lifecycle;
use crate::engine::records::{RailVehicleInfo, VehicleInfo};
use crate::newgrf_callbacks::{VehicleCallbackMask, VehicleCallbackMasks};
use crate::newgrf_spritegroup::set_register;
use crate::newgrf_spritegroup::test_groups::{
    calculated, call, callback, number, randomized, read, real, store,
};
use crate::newgrf_text_type::GRFStringID;
use crate::random_func::testing::GAME;
use crate::strings_type::StringID;
use crate::test_kit::{TestEngines, leak};
use crate::vehicle::EngineRef;
use crate::vehicle::lifecycle::tests::tables::{link, load, set_index};
use std::cell::Cell;

const SELF: VarSpriteGroupScope = VarSpriteGroupScope::VSG_SCOPE_SELF;
const PARENT: VarSpriteGroupScope = VarSpriteGroupScope::VSG_SCOPE_PARENT;
const RELATIVE: VarSpriteGroupScope = VarSpriteGroupScope::VSG_SCOPE_RELATIVE;
/// The engine of the chain's head, and that of its two wagons.
const HEAD: EngineID = EngineID::from_base(12);
const WAGON: EngineID = EngineID::from_base(27);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static GROUPS: Cell<*const crate::newgrf_spritegroup::Services> =
        const { Cell::new(ptr::null()) };
    static VEHICLES: Cell<*const VehicleServices> = const { Cell::new(ptr::null()) };
}
extern "C" fn vehicles() -> *const VehicleServices {
    VEHICLES.get()
}
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    GROUPS.get()
}

/// A train of three parts, an engine and two wagons with a capacity, in vehicles 8 to 10.
struct Train {
    s: &'static Services,
    head: EngineRef,
    wagon: EngineRef,
    parts: [VehicleRef; 3],
}

impl Train {
    fn new() -> Self {
        Self::with_head_capacity(0)
    }

    fn with_head_capacity(head_capacity: u8) -> Self {
        let engine = |capacity| {
            let mut record = Lifecycle::default();
            record.r#type = VehicleType::VEH_TRAIN;
            record.vehicle_info_type = VehicleType::VEH_TRAIN;
            record.vehicle_info = VehicleInfo {
                rail: RailVehicleInfo {
                    capacity,
                    ..RailVehicleInfo::default()
                },
            };
            record
        };
        let mut engines = TestEngines::new();
        let head = engines.add(HEAD, engine(head_capacity));
        let wagon = engines.add(WAGON, engine(40));
        let pool = leak(engines).slot();
        let shared = leak(crate::services::Services {
            sprite_groups,
            ..crate::test_tables::SHARED
        });
        let s: &'static Services = leak(Services {
            capabilities: leak(
                crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool),
            ),
            shared,
            vehicle: leak(VehicleServices {
                engine_pool: pool,
                ..crate::test_tables::VEHICLE
            }),
            ..TEST_TABLE
        });
        GROUPS.set(leak(
            crate::newgrf_spritegroup::TEST_TABLE
                .with_shared(shared)
                .with_vehicle(s),
        ));
        let parts = [HEAD, WAGON, WAGON].map(|engine| {
            let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
                ptr::null_mut(),
                VehicleType::VEH_TRAIN,
            ));
            v.set_engine_type(engine);
            v.gcache().set_first_engine(HEAD);
            v
        });
        for (v, index) in parts.into_iter().zip(8..) {
            set_index(v, VehicleID::from_base(index));
        }
        link(parts[0], parts[1]);
        link(parts[1], parts[2]);
        Self {
            s,
            head,
            wagon,
            parts,
        }
    }

    /// The default sprite group of `e`.
    fn give(e: EngineRef, group: *const SpriteGroup) {
        e.grf_prop()
            .set_sprite_group(CargoGRFFileProps::SG_DEFAULT, group);
    }

    /// Callback 36 for `v`.
    fn ask(&self, v: VehicleRef) -> u16 {
        self.ask_with(v, RegisterSpan::EMPTY)
    }

    fn ask_with(&self, v: VehicleRef, regs100: RegisterSpan) -> u16 {
        get_vehicle_callback(
            self.s,
            CallbackID::CBID_VEHICLE_MODIFY_PROPERTY,
            0,
            0,
            v.engine_type(),
            Some(v),
            regs100,
        )
    }

    /// `variable` of `v` for `callback` and the file `caller`, or `None` if it is unavailable.
    #[expect(unsafe_code, reason = "evaluates over the test's own object")]
    fn variable_for(
        &self,
        v: VehicleRef,
        callback: CallbackID,
        caller: *const GRFFile,
        variable: u8,
        parameter: u32,
    ) -> Option<u32> {
        let mut ro = VehicleResolverObject::new(
            self.s,
            v.engine_type(),
            Some(v),
            WagonOverride::WO_NONE,
            callback,
            0,
            0,
        );
        let record = ro.bind();
        let mut available = true;
        // SAFETY: The test's own object and records, live for the call.
        let value = unsafe {
            (*record).grffile = caller;
            get_variable(
                self.s,
                &raw const ro.self_scope,
                record,
                variable,
                parameter,
                &raw mut available,
            )
        };
        available.then_some(value)
    }

    fn variable(&self, v: VehicleRef, variable: u8, parameter: u32) -> Option<u32> {
        self.variable_for(
            v,
            CallbackID::CBID_NO_CALLBACK,
            ptr::null(),
            variable,
            parameter,
        )
    }
}

/// `VehicleResolverObject::ResolveReal`: a moving vehicle takes a loaded set and a loading one a
/// loading set, unless its order neither loads nor unloads; the load of the capacity picks the
/// set, whose bounds hold for no capacity and for an overload; an empty list resolves nothing.
/// The purchase list takes the first loading set, or else the first loaded one.
#[test]
fn real_groups_select_by_order_and_load() {
    let train = Train::new();
    let v = train.parts[0];
    let loaded = [101, 102, 103].map(callback);
    let loading = [211, 212, 213].map(callback);
    for (mask, purchase) in [17, 101, 211, 211].into_iter().enumerate() {
        let lists = |bit, list: &[*const SpriteGroup; 3]| {
            if mask & bit == 0 {
                vec![]
            } else {
                list.to_vec()
            }
        };
        Train::give(train.head, real(&lists(1, &loaded), &lists(2, &loading)));
        assert_eq!(
            get_engine_property(train.s, HEAD, PropertyID::PROP_TRAIN_SPEED, 17, None, false),
            purchase,
            "lists {mask}"
        );
        // Moving, loading, and loading with both, one or the other disabled.
        for state in 0..5 {
            let order = crate::orders::current_order(v.first());
            if state == 0 {
                order.make_dummy();
            } else {
                order.make_loading(false);
            }
            if state == 2 || state == 3 {
                order.set_load_type(OrderLoadType::NoLoad);
            }
            if state == 2 || state == 4 {
                order.set_unload_type(OrderUnloadType::NoUnload);
            }
            let moving = state == 0 || state == 2;
            for (capacity, count, set) in [
                (0, 0, 0),
                (0, 1, 2),
                (8, 0, 0),
                (8, 1, 0),
                (8, 2, 0),
                (8, 3, 1),
                (8, 5, 1),
                (8, 6, 2),
                (8, 7, 2),
                (8, 8, 2),
                (8, 9, 2),
            ] {
                v.set_cargo_cap(capacity);
                load(v, count);
                let expected = match (moving, mask & 1 != 0, mask & 2 != 0) {
                    (true, true, _) => 101 + set,
                    (false, _, true) => 211 + set,
                    _ => CALLBACK_FAILED,
                };
                assert_eq!(
                    train.ask(v),
                    expected,
                    "lists {mask} state {state} load {count} of {capacity}"
                );
            }
        }
    }
}

/// `GetWagonOverrideSpriteSet`: the first override in registration order that names the first
/// engine and the cargo, or the default cargo, wins, a null one included, which falls back to the
/// engine's own group. The rows are the original's.
#[test]
fn the_first_matching_wagon_override_wins() {
    const CARGO: CargoType = CargoType::from_base(4);
    const OTHER: CargoType = CargoType::from_base(5);
    const THIRD: CargoType = CargoType::from_base(6);
    const DEFAULT: CargoType = CargoGRFFileProps::SG_DEFAULT;
    let (first, second, own) = (callback(311), callback(419), callback(523));
    let none = ptr::null();
    for (overrides, expected) in [
        (vec![(DEFAULT, first), (CARGO, second)], [311, 311]),
        (vec![(CARGO, second), (DEFAULT, first)], [419, 311]),
        (vec![(CARGO, first), (CARGO, second)], [311, 523]),
        (vec![(CARGO, none), (DEFAULT, second)], [523, 419]),
        (vec![(CARGO, first)], [311, 523]),
        (vec![], [523, 523]),
    ] {
        let train = Train::new();
        Train::give(train.wagon, own);
        let register = |cargo, group, engines: &[EngineID]| {
            crate::engine::bindings::set_wagon_override_sprites(train.wagon, cargo, group, engines);
        };
        // Neither a wrong engine nor a wrong cargo matches.
        register(DEFAULT, second, &[EngineID::Invalid]);
        register(THIRD, second, &[EngineID::Invalid, HEAD]);
        for &(cargo, group) in &overrides {
            register(cargo, group, &[EngineID::Invalid, HEAD]);
        }
        let v = train.parts[1];
        let answers = [CARGO, OTHER].map(|cargo| {
            v.set_cargo_type(cargo);
            train.ask(v)
        });
        assert_eq!(answers, expected);
    }
}

/// `GetVehicleProperty` and `GetEngineProperty` extend a signed answer from its fifteenth bit and
/// return the whole `int` fallback only when the callback fails. The rows are the original's.
#[test]
fn signed_properties_extend_fifteen_bits() {
    const PROPERTY: PropertyID = PropertyID::PROP_TRAIN_SPEED;
    let train = Train::new();
    let v = train.parts[0];
    for (value, signed) in [
        (0, Some(0)),
        (1, Some(1)),
        (0x3FFE, Some(16382)),
        (0x3FFF, Some(16383)),
        (0x4000, Some(-16384)),
        (0x4001, Some(-16383)),
        (0x7FFE, Some(-2)),
        (0x7FFF, Some(-1)),
        (0xFFFF, None),
    ] {
        Train::give(
            train.head,
            if signed.is_some() {
                calculated(SELF, vec![number(value)], ptr::null())
            } else {
                ptr::null()
            },
        );
        for fallback in [i32::MIN, -17, 0, 17, i32::MAX] {
            for is_signed in [false, true] {
                let expected = match signed {
                    None => fallback,
                    Some(signed) if is_signed => signed,
                    Some(_) => value.cast_signed(),
                };
                assert_eq!(
                    get_vehicle_property(train.s, v, PROPERTY, fallback, is_signed),
                    expected
                );
                assert_eq!(
                    get_engine_property(train.s, HEAD, PROPERTY, fallback, None, is_signed),
                    expected
                );
            }
        }
    }
}

/// A file of `version` whose cargo `c` has the local ID `map(c)`.
fn file(version: u8, map: impl Fn(u8) -> u8) -> &'static GRFFile {
    let mut file = GRFFile::new();
    file.grf_version = version;
    for (cargo, local) in (0..).zip(&mut file.cargo_map) {
        *local = map(cargo);
    }
    leak(file)
}

/// Variable 42 stores the untranslated cargo once and translates it for each caller: by the
/// table of a file of version 8, and else by the cargo's bit number.
#[test]
#[expect(unsafe_code, reason = "reads the test's own cache")]
fn variable_42_is_cached_untranslated() {
    use crate::cargotype::{CargoClass, CargoClasses, CargoSpec};
    let _registry = TestCargoRegistry::new().spec(
        3,
        CargoSpec {
            bitnum: 21,
            classes: CargoClasses::from_element(CargoClass::Mail),
            ..CargoSpec::DEFAULT
        },
    );
    let train = Train::new();
    let v = train.parts[0];
    for part in train.parts {
        part.set_cargo_type(CargoType::from_base(3));
        part.set_cargo_subtype(6);
    }
    let ask = |caller| train.variable_for(v, CallbackID::CBID_NO_CALLBACK, caller, 0x42, 0);
    let cached = || {
        let cache = v.grf_cache();
        // SAFETY: The test's own record.
        unsafe { ((*cache).consist_cargo_information, (*cache).cache_valid) }
    };
    // Mail is class bit 1; cargo 3 and subtype 6 are in the second and third bytes.
    let value = |cargo: u32| Some(0x0006_0002 | cargo << 8);
    assert_eq!(ask(file(8, |cargo| 63 - cargo)), value(60));
    let first = cached();
    assert_eq!(first.0, 0x0006_0302);
    // The cache answers although the cargo is another by now.
    v.next().unwrap().set_cargo_type(CargoType::from_base(4));
    assert_eq!(ask(file(8, |cargo| 63 - cargo)), value(60));
    assert_eq!(ask(ptr::null()), value(21));
    assert_eq!(ask(file(7, |cargo| cargo)), value(21));
    assert_eq!(ask(file(8, |cargo| cargo)), value(3));
    assert_eq!(cached(), first);
}

/// `VehicleResolverObject::GetScope` as groups use it: the parent scope is the vehicle
/// `GetVehicleCallbackParent` names; a procedure reads a relative scope and returns to the
/// self scope, whose registers the callback hands out; an unavailable variable resolves the
/// group's error group.
#[test]
fn groups_reach_the_parent_and_relative_scopes() {
    let train = Train::new();
    let [v, second, _] = train.parts;
    // Variable 84 is the low word of the vehicle's index.
    let index = |scope| calculated(scope, vec![read(0x84, 0)], ptr::null());
    Train::give(train.head, index(PARENT));
    let parent = get_vehicle_callback_parent(
        train.s,
        &VehicleCallbackParent {
            callback: CallbackID::CBID_VEHICLE_MODIFY_PROPERTY,
            param1: 0,
            param2: 0,
            engine: HEAD,
            v: Some(v),
            parent: Some(second),
            regs100: RegisterSpan::EMPTY,
        },
    );
    assert_eq!(parent, 9);

    let procedure = vec![
        number(1),
        store(0x100),
        call(index(RELATIVE)),
        store(0x101),
        read(0x84, 0),
    ];
    Train::give(train.head, calculated(SELF, procedure, ptr::null()));
    let mut registers = [0_i32; 2];
    assert_eq!(train.ask_with(v, RegisterSpan::from(&mut registers[..])), 8);
    assert_eq!(registers, [1, 9]);

    Train::give(
        train.head,
        calculated(SELF, vec![read(0x61, 0x84)], callback(123)),
    );
    assert_eq!(train.ask(v), 123);
}

/// Variable 61 reads the vehicle that register 10F names, relative to its own, for the
/// callbacks that change no property, and never itself; variable 5F of that vehicle is its
/// random bits and triggers. A vehicle outside the chain is available and zero.
#[test]
fn variable_61_reads_other_vehicles_for_callbacks_without_properties() {
    let train = Train::new();
    let [v, second, _] = train.parts;
    second.set_random_bits(0x1234);
    second.set_waiting_random_triggers(VehicleRandomTriggers::from_base(0x15));
    set_register(0x10E, 0);
    for (callback, allowed) in [
        (CallbackID::CBID_NO_CALLBACK, true),
        (CallbackID::CBID_RANDOM_TRIGGER, true),
        (CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH, true),
        (CallbackID::CBID_VEHICLE_START_STOP_CHECK, true),
        (CallbackID::CBID_VEHICLE_32DAY_CALLBACK, true),
        (CallbackID::CBID_VEHICLE_COLOUR_MAPPING, true),
        (CallbackID::CBID_VEHICLE_SPAWN_VISUAL_EFFECT, true),
        (CallbackID::CBID_VEHICLE_MODIFY_PROPERTY, false),
    ] {
        for (parameter, value) in [(0x5F, Some(0x0012_3415)), (0x61, None), (0x84, Some(9))] {
            set_register(0x10F, 1);
            let asked = |v| train.variable_for(v, callback, ptr::null(), 0x61, parameter);
            assert_eq!(asked(v), value.filter(|_| allowed));
            set_register(0x10F, 3);
            assert_eq!(asked(v), value.filter(|_| allowed).map(|_| 0));
        }
    }
    // The second vehicle's own answer.
    set_register(0x10F, 1);
    let relative = train.variable(v, 0x61, 0x40);
    assert_eq!(relative, train.variable(second, 0x40, 0));
    // One before, one after, three in all.
    assert_eq!(relative, Some(0x0002_0101));
}

/// `TestVehicleBuildProbability` draws once for a result, which passes from 100 less the draw
/// on, and not at all for a failed callback.
#[test]
fn a_build_probability_draws_only_for_a_result() {
    let train = Train::new();
    let ask = || {
        let result = test_vehicle_build_probability(
            train.s,
            Some(train.parts[0]),
            HEAD,
            BuildProbabilityType::Reversed,
        );
        (result, GAME.taken())
    };
    assert_eq!(ask(), (None, 0));
    // `RandomRange(100)` of `UINT32_MAX / 2` is 49.
    for (probability, passes) in [(0, false), (50, false), (51, true), (0x7FFE, true)] {
        Train::give(train.head, callback(probability));
        GAME.set(u32::MAX / 2, 0);
        assert_eq!(ask(), (Some(passes), 1), "{probability}");
    }
}

/// Variable 64 counts the parts of a train whose engine has the badge the file lists, whose ID may
/// need 32 bits, and is all ones past the list.
#[test]
fn variable_64_counts_the_parts_with_a_badge() {
    use crate::newgrf_badge_type::BadgeID;
    const WIDE: BadgeID = BadgeID::from_base(0x1234_5678);
    let train = Train::new();
    let v = train.parts[0];
    let mut file = GRFFile::new();
    file.badge_list = crate::industrytype::NativeVec::from_vec(vec![WIDE]);
    let file: *const GRFFile = leak(file);
    let ask =
        |parameter| train.variable_for(v, CallbackID::CBID_NO_CALLBACK, file, 0x64, parameter);
    // An ID with the same low 16 bits is another badge.
    train.wagon.set_badges(vec![BadgeID::from_base(0x5678)]);
    assert_eq!(ask(0), Some(0));
    train.head.set_badges(vec![WIDE]);
    assert_eq!(ask(0), Some(1));
    train.wagon.set_badges(vec![WIDE]);
    assert_eq!(ask(0), Some(3));
    assert_eq!(ask(1), Some(u32::MAX));
}

/// `DoTriggerVehicleRandomisation` over a chain. New cargo gives every part the first one's bits,
/// as an empty train does, a depot gives each part its own, and callback 32 stops at the part.
/// Every part draws once for each trigger it gets, and uses the trigger up.
#[test]
fn random_triggers_reseed_the_chain() {
    let train = Train::new();
    let v = train.parts[0];
    let outcome = callback(7);
    let two = randomized(0x1F, 3, &[outcome, outcome]);
    let start = |group| {
        // Bit 3, the bit reseeded below, alternates in the seed's first four draws from set on.
        GAME.seed(0);
        for part in train.parts {
            crate::train::Handle::from_vehicle(part).set_cached_override(group);
            part.set_random_bits(0xA5A0);
            part.set_waiting_random_triggers(VehicleRandomTriggers::from_base(0));
        }
    };
    let bits = || train.parts.map(VehicleRef::random_bits);
    let waiting = || {
        train
            .parts
            .map(|part| part.waiting_random_triggers().base())
    };
    for (trigger, expected, draws) in [
        (VehicleRandomTrigger::NewCargo, [0xA5A8, 0xA5A8, 0xA5A8], 4),
        (VehicleRandomTrigger::Depot, [0xA5A8, 0xA5A0, 0xA5A8], 3),
        (VehicleRandomTrigger::Empty, [0xA5A8, 0xA5A8, 0xA5A8], 3),
        (
            VehicleRandomTrigger::Callback32,
            [0xA5A8, 0xA5A0, 0xA5A0],
            1,
        ),
    ] {
        start(two);
        trigger_vehicle_randomisation(train.s, v, trigger);
        assert_eq!((bits(), GAME.taken()), (expected, draws));
        assert_eq!(waiting(), [0; 3]);
    }
    // One outcome reseeds no bit and still draws.
    start(randomized(0x1F, 3, &[outcome]));
    trigger_vehicle_randomisation(train.s, v, VehicleRandomTrigger::Callback32);
    assert_eq!((bits(), GAME.taken()), ([0xA5A0; 3], 1));
    // A trigger no group asks for waits.
    start(randomized(0, 3, &[outcome, outcome]));
    trigger_vehicle_randomisation(train.s, v, VehicleRandomTrigger::Callback32);
    assert_eq!((bits(), waiting()), ([0xA5A0; 3], [0x10, 0, 0]));
}

/// The file of the subtype texts, and its text in register 0x100.
const SUBTYPES: u32 = 0x5355_4254;
const REGISTER_TEXT: u32 = 0x1234;

/// Add the text `stringid` of the file.
fn add_text(stringid: GRFStringID) -> StringID {
    crate::newgrf_text::add_grf_string(&crate::newgrf_text::AddGRFString {
        grfid: SUBTYPES,
        stringid,
        langid_to_add: 0x7F,
        new_scheme: true,
        allow_newlines: false,
        text_to_add: b"subtype",
        def_string: crate::table::strings::STR_UNDEFINED,
    })
}

impl Train {
    /// Bind the tables that a function without one finds.
    fn bind(&self) {
        VEHICLES.set(leak(VehicleServices {
            engine_pool: self.s.vehicle.engine_pool,
            newgrf: self.s,
            ..crate::test_tables::VEHICLE
        }));
        let shared = crate::services::Services {
            sprite_groups,
            vehicles,
            ..crate::test_tables::SHARED
        };
        crate::services_assert::bind_test_services(&shared, true);
    }

    /// Give `e` the callback for the subtype of its cargo, from a file of a version.
    fn give_suffix(e: EngineRef, version: u8, group: *const SpriteGroup) {
        let mut file = GRFFile::new();
        file.grf_version = version;
        file.grfid = SUBTYPES;
        e.grf_prop().set_grf_file(leak(file));
        e.info()
            .set_callback_mask(VehicleCallbackMasks::from_element(
                VehicleCallbackMask::CargoSuffix,
            ));
        Self::give(e, group);
    }
}

/// `GetCargoSubtypeText`: 0xFF names no text before version 8, 0x400 and a failure never do, 0x40F
/// takes the text from register 0x100, and the other results above 0x400 are the file's fault.
#[test]
fn a_cargo_subtype_has_the_text_that_the_result_names() {
    use crate::table::strings::STR_EMPTY;
    use crate::vehicle_gui::get_cargo_subtype_text;
    crate::newgrf_commons::callback_tests::with_config(
        SUBTYPES,
        crate::newgrf_config::GRFBugs::EMPTY,
        || {
            let train = Train::new();
            train.bind();
            let v = train.parts[0];
            Train::give(train.head, callback(0x12));
            assert_eq!(get_cargo_subtype_text(v), STR_EMPTY, "without the callback");

            let text = |id| add_text(GRFStringID::GRFSTR_MISC_GRF_TEXT + id);
            let (plain, last) = (text(0x12), text(0xFF));
            let register = add_text(GRFStringID::from_base(REGISTER_TEXT));
            let in_register = vec![number(REGISTER_TEXT), store(0x100), number(0x40F)];
            let failed = ptr::null();
            for (version, group, expected, reports) in [
                (8, callback(0x12), plain, false),
                (8, failed, STR_EMPTY, false),
                (8, callback(0x400), STR_EMPTY, false),
                (7, callback(0xFF), STR_EMPTY, false),
                (8, callback(0xFF), last, false),
                (8, calculated(SELF, in_register, failed), register, false),
                (8, callback(0x401), STR_EMPTY, true),
            ] {
                Train::give_suffix(train.head, version, group);
                crate::debug::tests::take();
                assert_eq!(
                    get_cargo_subtype_text(v),
                    expected,
                    "{version} {expected:?}"
                );
                assert_eq!(!crate::debug::tests::take().is_empty(), reports);
            }
        },
    );
}

/// `GetBestFittingSubType`: an empty text ends the cycle of its part alone, so that the next part
/// gives the first of its subtypes with a text of `v_from`. A part counts whose cargo is the wanted
/// one, although it cannot be refitted to it. Nothing stays changed or cached.
#[test]
#[expect(unsafe_code, reason = "reads and fills the test's own caches")]
fn the_best_fitting_subtype_is_searched_in_each_part() {
    use crate::vehicle_base::GroundVehicleSubtypeFlags as Flags;
    use crate::vehicle_gui::get_best_fitting_sub_type;
    let [wanted, other] = [5, 6].map(CargoType::from_base);
    let train = Train::with_head_capacity(20);
    train.bind();
    let [first, second, from] = train.parts;
    second.set_subtype(1 << Flags::GVSF_ARTICULATED_PART.to_underlying());
    for id in 0..5 {
        add_text(GRFStringID::GRFSTR_MISC_GRF_TEXT + id);
    }
    // Variable F2 is the subtype.
    let by_subtype = calculated(SELF, vec![read(0xF2, 0)], ptr::null());
    Train::give_suffix(train.head, 8, callback(0x400));
    Train::give_suffix(train.wagon, 8, by_subtype);
    let refit_mask = CargoTypes::from_base(1 << wanted.base());
    train.head.info().set_refit_mask(refit_mask);
    for v in [first, second] {
        v.set_cargo_subtype(7);
    }
    from.set_cargo_subtype(3);

    let state = || {
        [first, second].map(|v| {
            // SAFETY: The test's own record.
            let valid = unsafe { (*v.grf_cache()).cache_valid };
            (v.cargo_type(), v.cargo_subtype(), valid)
        })
    };
    for (cargo, expected) in [(wanted, 3), (other, 0)] {
        first.set_cargo_type(other);
        second.set_cargo_type(cargo);
        for v in [first, second] {
            // SAFETY: As above.
            unsafe { (*v.grf_cache()).cache_valid = 0xFF };
        }
        let fitting = get_best_fitting_sub_type(from, second, wanted);
        assert_eq!(fitting, expected);
        assert_eq!(
            state(),
            [
                (other, 7, 0),
                (cargo, 7, if cargo == wanted { 0 } else { 0xFF })
            ]
        );
    }
}

/// `MapAircraftMovementState` (Var 0xE2) and `MapAircraftMovementAction` (Var 0xE6) across the
/// full domain of states, airport moving-data flags, heliport `delta_z`, speed, and order type,
/// compared against the pinned-original `aircraft_movement` oracle.
#[test]
fn aircraft_movement_matches_original_oracle() {
    use crate::airport::{AirportMovingDataFlag, AirportMovingDataFlags};
    use crate::order_type::OrderType;
    let sections = crate::oracle::parse(include_str!("aircraft-movement-oracle.txt"));

    let null_cases = (0..=u8::MAX).map(|state| {
        let got = map_aircraft_movement_state_parts(state, None).0;
        (format!("state={state} airport=None"), got.to_string())
    });
    assert_eq!(
        crate::oracle::check(&sections, "state-null", null_cases),
        256
    );

    let flag_bits = [
        AirportMovingDataFlag::SlowTurn,
        AirportMovingDataFlag::ExactPosition,
        AirportMovingDataFlag::Brake,
        AirportMovingDataFlag::HeliRaise,
        AirportMovingDataFlag::HeliLower,
        AirportMovingDataFlag::Hold,
    ];
    let state_cases = (0..=u8::MAX).flat_map(|state| {
        [0_u8, 60_u8].into_iter().flat_map(move |delta_z| {
            (0_u8..64).map(move |mask| {
                let mut flags = AirportMovingDataFlags::EMPTY;
                for (bit, flag) in flag_bits.into_iter().enumerate() {
                    if (mask & (1 << bit)) != 0 {
                        flags = flags.with(AirportMovingDataFlags::from_element(flag));
                    }
                }
                let got = map_aircraft_movement_state_parts(state, Some((delta_z, flags))).0;
                (
                    format!("state={state} delta_z={delta_z} mask={mask:#04x}"),
                    got.to_string(),
                )
            })
        })
    });
    assert_eq!(
        crate::oracle::check(&sections, "state", state_cases),
        256 * 2 * 64
    );

    let action_cases = (0..=u8::MAX).flat_map(|state| {
        [0_u16, 1_u16].into_iter().flat_map(move |speed| {
            [
                OrderType::OT_NOTHING,
                OrderType::OT_LOADING,
                OrderType::OT_GOTO_DEPOT,
            ]
            .into_iter()
            .map(move |order_type| {
                let got = map_aircraft_movement_action_parts(state, speed, order_type).0;
                (
                    format!("state={state} speed={speed} order={order_type:?}"),
                    got.to_string(),
                )
            })
        })
    });
    assert_eq!(
        crate::oracle::check(&sections, "action", action_cases),
        256 * 2 * 3
    );
}
