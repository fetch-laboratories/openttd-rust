/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CheckTrainAttachment`'s callback. The results and errors are the original's, recorded by the
//! fleet console (#656).
use super::*;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_config::GRFBugs;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::newgrf_text::{AddGRFString, add_grf_string};
use crate::table::strings::STR_UNDEFINED;
use crate::test_kit::{TestEngines, leak};
use crate::vehicle::lifecycle::tests::tables::link;
use std::cell::Cell;

const GRFID: u32 = 0x156C_A110;
const HEAD: EngineID = EngineID::from_base(12);
const WAGON: EngineID = EngineID::from_base(27);
/// The text that register 100 names.
const REGISTER_TEXT: u32 = 0xD042;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static ANSWER: Cell<u16> = const { Cell::new(CALLBACK_FAILED) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
    static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(ptr::null()) };
    static BUILD: Cell<Option<&'static build::Services>> = const { Cell::new(None) };
}

/// The wagon under test is alone, without its first engine, and both caches are empty: the head's
/// chain is the parts attached so far.
#[expect(unsafe_code, reason = "the evaluating record and its vehicles")]
extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator passes its live record, whose scopes are bound vehicle scopes.
    let (callback, wagon, head) = unsafe {
        (
            (*ro).callback,
            VehicleRef::of((*(*ro).scopes.self_scope.data.vehicle).v.cast_mut()),
            VehicleRef::of((*(*ro).scopes.parent_scope.data.vehicle).v.cast_mut()),
        )
    };
    assert_eq!(callback, CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH);
    assert!(wagon.next().is_none() && wagon.previous().is_none() && wagon.first() == wagon);
    assert_eq!(wagon.gcache().first_engine(), EngineID::Invalid);
    for v in [wagon, head] {
        // SAFETY: The live record's cache.
        assert_eq!(unsafe { (*v.grf_cache()).cache_valid }, 0);
        // What the call caches must not outlive it.
        // SAFETY: As above.
        unsafe { (*v.grf_cache()).cache_valid = 1 };
    }
    let mut attached = 0;
    let mut part = head.next();
    while let Some(v) = part {
        attached += 1;
        part = v.next();
    }
    assert_eq!(attached, ASKED.get());
    ASKED.set(ASKED.get() + 1);
    crate::newgrf_spritegroup::set_register(0x100, REGISTER_TEXT.cast_signed());
    match ANSWER.get() {
        CALLBACK_FAILED => ResolverResult::Monostate,
        result => ResolverResult::CallbackResult(result),
    }
    .into()
}
extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    NEWGRF.get()
}
extern "C" fn build_table() -> &'static build::Services {
    BUILD.get().expect("bound by the test")
}
extern "C" fn presentation(_: VehicleRef, _: VehicleType) {
    unreachable!("nothing is built")
}

/// The tables of a train whose head's file has `version`.
fn context(version: u8) -> Ctx {
    let mut engines = TestEngines::new();
    for id in [HEAD, WAGON] {
        let mut record = Lifecycle::default();
        record.r#type = VehicleType::VEH_TRAIN;
        record.vehicle_info_type = VehicleType::VEH_TRAIN;
        let e = engines.add(id, record);
        if id == HEAD {
            let mut file = crate::newgrf::GRFFile::new();
            file.grfid = GRFID;
            file.grf_version = version;
            e.grf_prop().set_grf_file(leak(file));
            crate::newgrf_vehicle::give_test_group(e.as_ptr());
        }
    }
    let pool = leak(engines).slot();
    let shared = leak(crate::services::Services {
        settings: leak(crate::settings_type::SettingAddresses {
            max_train_length: leak(7_u8),
            ..crate::settings_type::SettingAddresses::NULL
        }),
        ..crate::test_tables::SHARED
    });
    let capabilities =
        leak(crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool));
    NEWGRF.set(leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(capabilities)
            .with_sprite_groups(groups),
    ));
    let vehicles = leak(crate::vehicle::VehicleServices {
        engine_pool: pool,
        newgrf,
        ..crate::test_tables::VEHICLE
    });
    let common = leak(CommonServices {
        base: leak(TransactionServices {
            shared,
            ..crate::test_tables::VEHICLE_TRANSACTION
        }),
        transactions: leak(crate::fleet::transactions::Services {
            build: build_table,
            ..crate::test_tables::FLEET_TRANSACTIONS
        }),
        vehicles,
        ..crate::test_tables::VEHICLE_COMMON
    });
    let refit: &'static refit::Services = leak(refit::Services {
        capabilities,
        common,
        ..refit::Services::TEST_TABLE
    });
    let build = leak(build::Services {
        refit,
        mass: leak(super::super::mass::Services {
            common,
            selection: &crate::test_tables::VEHICLE_SELECTION,
        }),
        random: &crate::test_tables::RANDOM,
        construct: leak(construct::Services {
            articulated: leak(super::super::articulated::Services { refit }),
        }),
        rail: leak(Services {
            company_dirty: crate::test_tables::unreachable0,
            depot_changed: crate::test_tables::unreachable1,
        }),
        presentation,
    });
    BUILD.set(Some(build));
    Ctx::new(build)
}

/// The callback runs once for each wagon until one is refused, and its result allows the wagon,
/// refuses it with the engine's rail type, or names a text of the file, in register 100 for
/// 40F. Files before version 8 have results of eight bits and report others. The first
/// engine returns and the caches are emptied.
#[test]
#[expect(unsafe_code, reason = "reads the test's own caches")]
fn the_attachment_callback_allows_or_names_its_error() {
    crate::newgrf_commons::callback_tests::with_config(GRFID, GRFBugs::EMPTY, || {
        let _lock = crate::newgrf_spritegroup::temp_store_lock();
        let services = crate::newgrf_text::test_services();
        crate::newgrf_text::clean_up_strings();
        let add = |stringid, text: &[u8]| {
            add_grf_string(
                &services,
                &AddGRFString {
                    grfid: GRFID,
                    stringid,
                    langid_to_add: 0x7F,
                    new_scheme: true,
                    allow_newlines: false,
                    text_to_add: text,
                    def_string: STR_UNDEFINED,
                },
            )
        };
        let text = add(GRFStringID::GRFSTR_MISC_GRF_TEXT, b"attachment text");
        let register = add(GRFStringID::from_base(REGISTER_TEXT), b"register text");
        assert_ne!(text, register);
        let rail_type = STR_ERROR_INCOMPATIBLE_RAIL_TYPES;
        for (version, result, error) in [
            (7, 0, Some(text)),
            (7, 0xFD, Some(rail_type)),
            (7, 0xFE, None),
            (7, 0xFF, None),
            (7, 0x100, None),
            (8, 0, Some(text)),
            (8, 0x400, None),
            (8, 0x401, None),
            (8, 0x402, Some(rail_type)),
            (8, 0x403, Some(rail_type)),
            (8, 0x40F, Some(register)),
            (8, CALLBACK_FAILED, None),
        ] {
            let x = context(version);
            let parts = [HEAD, WAGON, WAGON].map(|engine| {
                let v = VehicleRef::of(VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_TRAIN));
                v.set_engine_type(engine);
                v.gcache().set_first_engine(HEAD);
                v.gcache().set_cached_veh_length(8);
                v
            });
            parts[0].set_subtype(gv::set_engine(gv::set_front_engine(0)));
            for wagon in &parts[1..] {
                wagon.set_subtype(gv::set_wagon(0));
            }
            link(parts[0], parts[1]);
            link(parts[1], parts[2]);
            ANSWER.set(result);
            ASKED.set(0);
            crate::newgrf_commons::callback_tests::reports();
            assert_eq!(
                check_train_attachment(x, parts[0].0.as_ptr()),
                error,
                "{version} {result:#x}"
            );
            assert_eq!(ASKED.get(), if error.is_some() { 1 } else { 2 });
            let unknown = (
                u64::from(CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH.to_underlying()),
                0x100,
            );
            assert_eq!(
                crate::newgrf_commons::callback_tests::reports(),
                vec![unknown; if result == 0x100 { 2 } else { 0 }]
            );
            for v in parts {
                assert_eq!(v.gcache().first_engine(), HEAD);
            }
            for v in &parts[..2] {
                // SAFETY: The test's live record.
                assert_eq!(unsafe { (*v.grf_cache()).cache_valid }, 0);
            }
            if error.is_none() {
                assert_eq!(parts[2].first(), parts[0]);
            }
        }
        crate::newgrf_text::clean_up_strings();
    });
}
