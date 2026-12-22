/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Frozen observations of the unchanged 15.3 engine mapping manager. These calls use
//! the production registry, including a joined game thread, rather than a local map.
use super::*;
use std::fmt::Write;

#[allow(unsafe_code, reason = "the live view of the mappings")]
fn mapping_snapshot(kind: u8) -> Vec<EngineIDMapping> {
    let view = openttd_rust_engine_mappings(kind);
    // SAFETY: Copy the live view before any further registry mutation or thread.
    unsafe { std::slice::from_raw_parts(view.data, view.size) }.to_vec()
}

fn record_entry(observed: &mut String, operation: &str, entry: EngineIDMapping) {
    writeln!(
        observed,
        "{operation} {} {} {} {} {}",
        entry.grfid, entry.internal_id, entry.r#type, entry.substitute_id, entry.engine
    )
    .unwrap();
}

#[test]
fn reservation_replacement_and_serialized_threads_match_original() {
    // Original engine.cpp ResetToDefaultMapping/GetID/UseUnreservedID/SetID,
    // baseline 14ec60f248547d4d062a1160f0fc26d742319888, GNU/Linux x86_64.
    // Counts are the original table sizes. The trace includes every assertion
    // from the retired native mapping case, including unchanged substitute_id.
    let _lock = super::lock();
    let mut observed = String::new();
    let counts = [116, 88, 11, 41];
    reset_to_default_mapping(&Services {
        engine_counts: counts.as_ptr(),
        ..TEST_TABLE
    });
    for kind in VehicleType::VEH_BEGIN.to_underlying()..VehicleType::VEH_COMPANY_END.to_underlying()
    {
        let get = |local, grf| get_id(VehicleType::from_underlying(kind), local, grf).base();
        let reserve = |static_access| {
            use_unreserved_id(VehicleType::from_underlying(kind), 1, 17, static_access).base()
        };
        let size = mapping_snapshot(kind).len();
        let first = get(0, INVALID_GRFID);
        writeln!(observed, "default {kind} {size} {first}").unwrap();
        writeln!(observed, "static {} {}", reserve(true), get(1, 17)).unwrap();
        let reserved = reserve(false);
        let unreserved = get(1, INVALID_GRFID);
        writeln!(observed, "reserve {reserved} {unreserved} {}", get(1, 17)).unwrap();
        // The parent does not access the mappings until it joins this thread.
        let visible = std::thread::spawn(move || {
            let value = get_id(VehicleType::from_underlying(kind), 1, 17).base();
            set_id(
                VehicleType::from_underlying(kind),
                1,
                17,
                99,
                EngineID::from_base(500),
            );
            value
        })
        .join()
        .unwrap();
        writeln!(observed, "thread {visible}").unwrap();
        record_entry(&mut observed, "replace", mapping_snapshot(kind)[0]);
        // The game thread has joined and no view into the registry remains.
        set_id(
            VehicleType::from_underlying(kind),
            300,
            12,
            44,
            EngineID::from_base(501),
        );
        let map = mapping_snapshot(kind);
        let sorted = map
            .windows(2)
            .all(|pair| pair[0].own_key() <= pair[1].own_key());
        let mut entry = String::new();
        record_entry(&mut entry, "insert", map[0]);
        writeln!(observed, "{} {}", entry.trim_end(), u8::from(sorted)).unwrap();
    }
    // All worker threads have joined and registry views are owned snapshots.
    clear_mapping();
    assert_eq!(
        observed,
        include_str!("mapping-oracle.txt").replace("\r\n", "\n")
    );
}

/// `ResetPersistentNewGRFData` (`newgrf.cpp`) resets the engine mappings to the original
/// engines and clears the house, industry, industry tile, airport and airport tile mappings.
/// It leaves `_object_mngr` alone.
#[test]
#[expect(
    unsafe_code,
    reason = "the process-wide managers under their fixture's lock"
)]
fn persistent_reset_leaves_the_object_mapping() {
    use crate::override_manager::{self, EntityIDMapping, fixture::Managers};
    let _lock = super::lock();
    let _managers = Managers::install();
    let counts = [116, 88, 11, 41];
    let engine = Services {
        engine_counts: counts.as_ptr(),
        ..TEST_TABLE
    };
    let s = crate::newgrf_loading::table_with_engine(&engine);
    let managers = [
        override_manager::house_mngr(),
        override_manager::industry_mngr(),
        override_manager::industile_mngr(),
        override_manager::airport_mngr(),
        override_manager::airporttile_mngr(),
        override_manager::object_mngr(),
    ];
    for manager in managers {
        // SAFETY: The fixture's lock; ID 7 is below every maximum.
        unsafe {
            *(*manager).mappings(7) = EntityIDMapping {
                grfid: 17,
                entity_id: 5,
                substitute_id: 3,
            };
        }
    }
    clear_mapping();
    set_id(VehicleType::VEH_TRAIN, 1, 17, 99, EngineID::from_base(500));

    crate::newgrf_loading::reset_persistent_new_grf_data(&s);

    // SAFETY: As above.
    let left = managers.map(|manager| unsafe {
        let map = &*(*manager).mappings(7);
        (map.grfid, map.entity_id, map.substitute_id)
    });
    let zero = (0, 0, 0);
    assert_eq!(left, [zero, zero, zero, zero, zero, (17, 5, 3)]);
    let mut engine = 0;
    for (kind, count) in (0..).zip(counts) {
        let map = mapping_snapshot(kind);
        assert_eq!(map.len(), usize::from(count));
        for (id, entry) in (0_u16..).zip(&map) {
            assert_eq!(
                (entry.grfid, entry.internal_id, entry.engine),
                (INVALID_GRFID, id, engine)
            );
            engine += 1;
        }
    }
    clear_mapping();
}
