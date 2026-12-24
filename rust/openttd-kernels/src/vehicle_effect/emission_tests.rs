/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Vehicle::ShowVisualEffect` and `Vehicle::UpdateVisualEffect` over a road vehicle and a train
//! on a map, with the `NewGRF` callbacks that answer them. The rows are the original's, recorded
//! by the fleet console (#656). The creation table of effects is process-wide, so each test that
//! creates some runs in a child process.
use super::*;
use crate::engine::Lifecycle;
use crate::engine::records::{RailVehicleInfo, RoadVehicleInfo, VehicleInfo};
use crate::engine_type::EngineID;
use crate::map_func::fixture::{TestMap, statics};
use crate::newgrf_config::GRFBugs;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::rail_type::{RailType, RailTypes};
use crate::test_kit::{TestEngines, leak};
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::TrackBits;
use crate::vehicle_base::VehicleRecord;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

const TILE: TileIndex = TileIndex::from_base(5 + 5 * 64);
const ENGINE: EngineID = EngineID::from_base(7);
const GRFID: u32 = 0x466E_FFE0;
/// `CBID_VEHICLE_VISUAL_EFFECT` answers the advanced model with steam.
const ADVANCED: u8 = 0x41;
/// A tile's type byte below a bridge along the X axis.
const UNDER_BRIDGE: u8 = 1 << 2;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// The answers of the visual effect callback, and of the spawning one with its registers.
    static VISUAL: Cell<u16> = const { Cell::new(ADVANCED as u16) };
    static SPAWN: Cell<Option<u16>> = const { Cell::new(None) };
    static REGISTERS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
    static SPAWNED: Cell<u32> = const { Cell::new(0) };
    static SOUNDS: Cell<u32> = const { Cell::new(0) };
    static CREATED: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
    static ERRORS: Cell<u32> = const { Cell::new(0) };
    static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(std::ptr::null()) };
}
/// A draw of zero, with which every chance succeeds.
extern "C" fn random(_: *mut c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    0
}
#[expect(unsafe_code, reason = "the evaluating record")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record.
    let callback = unsafe { (*ro).callback };
    let result = if callback == CallbackID::CBID_VEHICLE_VISUAL_EFFECT {
        Some(VISUAL.get()).filter(|&visual| visual != CALLBACK_FAILED)
    } else {
        assert_eq!(callback, CallbackID::CBID_VEHICLE_SPAWN_VISUAL_EFFECT);
        SPAWNED.set(SPAWNED.get() + 1);
        for (register, value) in (0x100..).zip(REGISTERS.get()) {
            crate::newgrf_spritegroup::set_register(register, value.cast_signed());
        }
        SPAWN.get()
    };
    result
        .map_or(ResolverResult::Monostate, ResolverResult::CallbackResult)
        .into()
}
extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    NEWGRF.get()
}
extern "C" fn sound(_: VehicleRef, event: VehicleSoundEvent) -> bool {
    assert!(event == VehicleSoundEvent::VSE_VISUAL_EFFECT);
    SOUNDS.set(SOUNDS.get() + 1);
    true
}
extern "C" fn error(_: u16, _: u32, _: u32, _: GRFBug, _: bool) {
    ERRORS.set(ERRORS.get() + 1);
}
extern "C" fn can_allocate(_: usize) -> bool {
    true
}
extern "C" fn new_vehicle(kind: VehicleType) -> VehicleRef {
    let v = VehicleRef::of(VehicleRecord::new(std::ptr::null_mut(), kind));
    CREATED.with_borrow_mut(|created| created.push(v));
    v
}
extern "C" fn ignore(_: VehicleRef) {}
extern "C" fn rail_type_info(_: RailType) -> *const crate::rail::RailTypeInfo {
    std::ptr::without_provenance(1)
}
extern "C" fn powered(_: *const crate::rail::RailTypeInfo) -> u64 {
    1
}
extern "C" fn unused_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    std::process::abort();
}

/// A primary vehicle on [`TILE`] and its tables.
struct Fixture {
    map: TestMap,
    vs: &'static VehicleServices,
    shared: &'static Services,
    engine: *mut Lifecycle,
    v: VehicleRef,
}

impl Fixture {
    fn new(kind: VehicleType, vehicle_info: VehicleInfo, land: TileType) -> Self {
        let mut map = TestMap::new(6, 6);
        map.set_tile_type(TILE, land);
        map.set_m5(TILE, TrackBits::TRACK_BIT_X.to_underlying());
        let shared: &'static Services = leak(Services {
            map: statics(),
            rail_type_info,
            rail_type_powered_railtypes: powered,
            random,
            settings: leak(crate::settings_type::SettingAddresses {
                smoke_amount: leak(2_u8),
                ..crate::settings_type::SettingAddresses::NULL
            }),
            ..crate::test_tables::SHARED
        });
        let mut file = crate::newgrf::GRFFile::new();
        file.grf_version = 8;
        file.grfid = GRFID;
        let mut engine = Lifecycle::default();
        engine.r#type = kind;
        engine.vehicle_info_type = kind;
        engine.vehicle_info = vehicle_info;
        engine.info.callback_mask = crate::newgrf_callbacks::VehicleCallbackMasks::from_element(
            VehicleCallbackMask::VisualEffect,
        )
        .base();
        let engine = std::ptr::from_mut(Box::leak(Box::new(engine)));
        let e = crate::vehicle::EngineRef::of(engine);
        e.grf_prop().set_grf_file(leak(file));
        crate::newgrf_vehicle::give_test_group(engine);
        let pool = TestEngines::one(ENGINE, engine);
        NEWGRF.set(leak(
            crate::newgrf_vehicle::TEST_TABLE
                .with_capabilities(leak(
                    crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool),
                ))
                .with_shared(shared)
                .with_sprite_groups(groups),
        ));
        let vs = leak(VehicleServices {
            base_viewport: ignore,
            can_allocate,
            engine_pool: pool,
            new_vehicle,
            newgrf,
            play_vehicle_sound: sound,
            show_newgrf_vehicle_error: error,
            update_delta: ignore,
            ..crate::test_tables::VEHICLE
        });
        crate::effect::bind_for_test(shared, vs);
        // No station stands on the map, so only the table's shared one is read.
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
        let v = VehicleRef::of(VehicleRecord::new(std::ptr::null_mut(), kind));
        v.set_engine_type(ENGINE);
        v.set_subtype(crate::ground_vehicle::set_front_engine(0));
        v.set_tile(TILE);
        v.set_xy(5 * 16 + 8, 5 * 16 + 8);
        v.set_z_pos(30);
        v.set_cur_speed(2);
        v.set_direction(crate::direction_type::Direction::DIR_NE);
        v.gcache().set_cached_veh_length(5);
        v.set_cached_vis_effect(ADVANCED);
        Self {
            map,
            vs,
            shared,
            engine,
            v,
        }
    }

    fn road() -> Self {
        let road = RoadVehicleInfo {
            visual_effect: VisualEffect::VE_DEFAULT.to_underlying(),
            ..RoadVehicleInfo::default()
        };
        let f = Self::new(
            VehicleType::VEH_ROAD,
            VehicleInfo { road },
            TileType::MP_CLEAR,
        );
        REGISTERS.set([0xFE03_FCF1, 0x04FE_02F2, 0x0601_FFF3]);
        f
    }

    /// `ShowVisualEffect`: each effect's type and place beside the vehicle, and the numbers of
    /// sounds, spawning callbacks and draws.
    fn show(&self) -> (Vec<[i32; 4]>, [u32; 3]) {
        CREATED.take();
        SOUNDS.set(0);
        SPAWNED.set(0);
        DRAWS.set(0);
        show_visual_effect(self.vs, self.shared, self.v, || 100);
        let created = CREATED.take().into_iter().map(|u| {
            [
                i32::from(u.subtype()),
                u.x_pos() - self.v.x_pos(),
                u.y_pos() - self.v.y_pos(),
                u.z_pos() - self.v.z_pos(),
            ]
        });
        (
            created.collect(),
            [SOUNDS.get(), SPAWNED.get(), DRAWS.get()],
        )
    }
}

const STEAM: i32 = 1;
const DIESEL: i32 = 2;
const SPARK: i32 = 3;

/// The spawning callback of a road vehicle: up to three effects, turned with the vehicle and
/// moved to its centre as the result's bits say; one draw, one callback and one sound, also for
/// no effect, an unknown one and a failed callback.
#[test]
fn an_advanced_effect_spawns_what_its_callback_lists() {
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::an_advanced_effect_spawns_what_its_callback_lists",
        unused_check,
    ) {
        return;
    }
    let f = Fixture::road();
    for (result, effects) in [
        (
            Some(0x2003),
            vec![[STEAM, -5, -3, -2], [DIESEL, 1, 2, 4], [SPARK, -2, -1, 6]],
        ),
        (Some(0), vec![]),
        (Some(0x4001), vec![[STEAM, -4, 3, -2]]),
        (None, vec![]),
    ] {
        SPAWN.set(result);
        assert_eq!(f.show(), (effects, [1, 1, 1]), "{result:?}");
    }
    REGISTERS.set([0xFE03_FCF0, 0, 0]);
    SPAWN.set(Some(1));
    assert_eq!(f.show(), (vec![], [1, 1, 1]));
}

/// The gates of `ShowVisualEffect`, which draw, ask and play nothing. A bridge hides a vehicle
/// under it, but not one on its middle, whose tile is the ramp.
#[test]
fn hidden_and_covered_vehicles_emit_nothing() {
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::hidden_and_covered_vehicles_emit_nothing",
        unused_check,
    ) {
        return;
    }
    let mut f = Fixture::road();
    SPAWN.set(Some(1));
    let nothing = (vec![], [0, 0, 0]);
    for (speed, status) in [
        (1, None),
        (2, Some(VehState::Stopped)),
        (2, Some(VehState::Hidden)),
    ] {
        f.v.set_cur_speed(speed);
        f.v.set_vehstatus(status.map_or(VehStates::from_base(0), VehStates::from_element));
        assert_eq!(f.show(), nothing);
    }
    f.v.set_cur_speed(2);
    f.v.set_vehstatus(VehStates::from_base(0));

    let kind = |t: TileType| t.to_underlying() << 4;
    let ramp = 1 << 7 | 1 << 2;
    for (tile, m5) in [
        (kind(TileType::MP_CLEAR) | UNDER_BRIDGE, 0),
        // A road depot, and a road tunnel.
        (kind(TileType::MP_ROAD), 2 << 6),
        (kind(TileType::MP_TUNNELBRIDGE), 1 << 2),
        (kind(TileType::MP_TUNNELBRIDGE) | UNDER_BRIDGE, ramp),
    ] {
        f.map.set_kind(TILE, tile);
        f.map.set_m5(TILE, m5);
        assert_eq!(f.show(), nothing, "tile {tile:#x} {m5:#x}");
    }
    f.v.set_xy(6 * 16 + 8, 5 * 16 + 8);
    let (effects, counts) = f.show();
    assert_eq!((effects.len(), counts), (1, [1, 1, 1]));
}

/// The stock models of a road vehicle: steam and sparks on their ticks, diesel smoke below the
/// highest speed, 10 above the vehicle.
#[test]
fn stock_effects_follow_the_tick_and_the_speed() {
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::stock_effects_follow_the_tick_and_the_speed",
        unused_check,
    ) {
        return;
    }
    let f = Fixture::road();
    for (model, tick, speed, draws, emits) in [
        (STEAM, 0, 2, 0, true),
        (DIESEL, 0, 2, 1, true),
        (SPARK, 0, 2, 1, true),
        (STEAM, 1, 2, 0, false),
        (SPARK, 1, 2, 0, false),
        (DIESEL, 0, 100, 0, false),
    ] {
        let model_bits =
            u8::try_from(model).unwrap() << VisualEffect::VE_TYPE_START.to_underlying();
        f.v.set_cached_vis_effect(model_bits | VisualEffect::VE_OFFSET_CENTRE.to_underlying());
        f.v.set_tick_counter(tick);
        f.v.set_cur_speed(speed);
        let effects = if emits {
            vec![[model, 0, 0, 10]]
        } else {
            vec![]
        };
        assert_eq!(
            f.show(),
            (effects, [u32::from(emits), 0, draws]),
            "{model} {tick} {speed}"
        );
    }
}

/// A train's effects: a flipped one emits on the other side, a short one off its centre, and a
/// reversing one, or one without power on the rail, not at all.
#[test]
fn a_trains_effects_follow_its_flip_and_length() {
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::a_trains_effects_follow_its_flip_and_length",
        unused_check,
    ) {
        return;
    }
    let f = Fixture::new(
        VehicleType::VEH_TRAIN,
        VehicleInfo {
            rail: RailVehicleInfo::default(),
        },
        TileType::MP_RAILWAY,
    );
    REGISTERS.set([0xFE03_FCF1, 0, 0]);
    let t = Train::from_vehicle(f.v);
    let flipped = crate::train::VehicleRailFlags::from_element(VehicleRailFlag::Flipped);
    let reversing = crate::train::VehicleRailFlags::from_element(VehicleRailFlag::Reversing);
    for (cache, spawn, flags, rail, effects) in [
        (0x11, 0, flipped, 1, vec![[STEAM, 6, 0, 10]]),
        (0x11, 0, flipped.with(reversing), 1, vec![]),
        (0x11, 0, flipped, 0, vec![]),
        (ADVANCED, 1, flipped, 1, vec![[STEAM, 3, 3, -2]]),
        (ADVANCED, 0x2001, flipped, 1, vec![[STEAM, 4, 3, -2]]),
    ] {
        f.v.set_cached_vis_effect(cache);
        SPAWN.set(Some(spawn));
        t.set_flags(flags);
        t.set_railtypes(RailTypes::from_base(rail));
        let (created, [sounds, _, draws]) = f.show();
        let count = u32::from(!effects.is_empty());
        assert_eq!(
            (created, sounds, draws),
            (effects, count, u32::from(cache == ADVANCED))
        );
    }
}

/// `UpdateVisualEffect` keeps eight bits of the callback, never the default value itself, turns
/// a default off for a road vehicle, and takes back a change of a wagon's power it may not make.
#[test]
fn the_visual_effect_callback_is_normalised() {
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::the_visual_effect_callback_is_normalised",
        unused_check,
    ) {
        return;
    }
    crate::newgrf_commons::callback_tests::with_config(GRFID, GRFBugs::EMPTY, || {
        let f = Fixture::road();
        for (callback, cache, errors) in [
            (CALLBACK_FAILED, 64, 0),
            (0, 64, 0),
            (0xFF, 207, 0),
            (0x80, 192, 0),
            (0x141, 65, 0),
            (0xC1, 65, 1),
        ] {
            VISUAL.set(callback);
            f.v.set_cached_vis_effect(ADVANCED);
            ERRORS.set(0);
            crate::newgrf_commons::callback_tests::reports();
            update_visual_effect(f.vs, f.shared, f.v, callback != 0xC1);
            assert_eq!(
                (f.v.cached_vis_effect(), ERRORS.get()),
                (cache, errors),
                "{callback:#x}"
            );
            // Bits above the lowest eight are reported.
            let unknown = (
                u64::from(CallbackID::CBID_VEHICLE_VISUAL_EFFECT.to_underlying()),
                0x141,
            );
            assert_eq!(
                crate::newgrf_commons::callback_tests::reports(),
                vec![unknown; usize::from(callback == 0x141)]
            );
        }
        assert_eq!(DRAWS.get(), 0);
    });
}

/// The defaults of a train engine by its class, and none for a wagon.
#[test]
#[expect(unsafe_code, reason = "edits the test's own engine")]
fn only_train_engines_have_default_effects() {
    let _lock = crate::newgrf_spritegroup::temp_store_lock();
    if crate::services_assert::isolate_test_check(
        "vehicle_effect::emission_tests::only_train_engines_have_default_effects",
        unused_check,
    ) {
        return;
    }
    let f = Fixture::new(
        VehicleType::VEH_TRAIN,
        VehicleInfo {
            rail: RailVehicleInfo::default(),
        },
        TileType::MP_RAILWAY,
    );
    let engine = RailVehicleTypes::RAILVEH_SINGLEHEAD;
    let wagon = RailVehicleTypes::RAILVEH_WAGON;
    for (kind, class, cache) in [
        (engine, 0, 20),
        (engine, 1, 40),
        (engine, 2, 56),
        (engine, 3, 64),
        (engine, 255, 64),
        (wagon, 0, 64),
    ] {
        // SAFETY: The test's own leaked engine; no borrow of it is live.
        unsafe {
            (*f.engine).info.callback_mask = 0;
            (*f.engine).vehicle_info = VehicleInfo {
                rail: RailVehicleInfo {
                    railveh_type: kind.to_underlying(),
                    engclass: class,
                    visual_effect: VisualEffect::VE_DEFAULT.to_underlying(),
                    ..RailVehicleInfo::default()
                },
            };
        }
        update_visual_effect(f.vs, f.shared, f.v, true);
        assert_eq!(f.v.cached_vis_effect(), cache, "class {class}");
    }
}
