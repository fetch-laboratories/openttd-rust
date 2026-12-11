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
