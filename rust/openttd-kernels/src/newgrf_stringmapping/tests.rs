/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the string mapping: `TTDPStringIDToOTTDStringIDMapping` over every source it
//! accepts, against an expectation written from the original's table, and the order of a
//! mapping's calls. The loading scenarios reach about 30 sources.
use super::*;
use crate::newgrf::GRFFile;

/// Empty the mapping list: the source and target of each `AddStringForMapping(source,
/// target)` it held, in order. Other mappings are dropped.
#[allow(
    unsafe_code,
    reason = "the loader's process-wide static, under the test lock"
)]
pub(crate) fn take_targets() -> Vec<(GRFStringID, *mut StringID)> {
    // SAFETY: The caller holds the test lock, and the borrow ends with the statement.
    let list = std::mem::take(&mut unsafe { &mut *STRING_TO_GRF_MAPPING.get() }.0);
    list.into_iter()
        .filter(|mapping| std::ptr::fn_addr_eq(mapping.func.call, store_target as fn(_, _, _)))
        .map(|mapping| (mapping.source, mapping.func.capture.cast()))
        .collect()
}

/// The original's mapping of `str`, written from `TTDPStringIDToOTTDStringIDMapping`'s rows:
/// each `TEXTID_TO_STRINGID` range from its first `TextID` and first string, `units_volume`,
/// the three switch values, and `STR_EMPTY` for every other source.
fn expected(str: u32) -> StringID {
    let ranges: [(u32, u32, StringID); 13] = [
        (0x000E, 0x002D, STR_CARGO_PLURAL_NOTHING),
        (0x002E, 0x004D, STR_CARGO_SINGULAR_NOTHING),
        (0x006E, 0x008D, STR_QUANTITY_NOTHING),
        (0x008E, 0x00AD, STR_ABBREV_NOTHING),
        (0x00D1, 0x00E0, STR_COLOUR_DARK_BLUE),
        (0x200F, 0x201F, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1),
        (0x2036, 0x2041, STR_TOWN_BUILDING_NAME_COTTAGES_1),
        (0x2059, 0x205C, STR_TOWN_BUILDING_NAME_IGLOO_1),
        (0x4802, 0x4826, STR_INDUSTRY_NAME_COAL_MINE),
        (0x482D, 0x482E, STR_NEWS_INDUSTRY_CONSTRUCTION),
        (0x4832, 0x4834, STR_NEWS_INDUSTRY_CLOSURE_GENERAL),
        (
            0x4835,
            0x4838,
            STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        ),
        (
            0x4839,
            0x483A,
            STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL,
        ),
    ];
    let units_volume = [
        STR_ITEMS,
        STR_PASSENGERS,
        STR_TONS,
        STR_BAGS,
        STR_LITERS,
        STR_ITEMS,
        STR_CRATES,
        STR_TONS,
        STR_TONS,
        STR_TONS,
        STR_TONS,
        STR_BAGS,
        STR_TONS,
        STR_TONS,
        STR_TONS,
        STR_BAGS,
        STR_TONS,
        STR_TONS,
        STR_BAGS,
        STR_LITERS,
        STR_TONS,
        STR_LITERS,
        STR_TONS,
        STR_ITEMS,
        STR_BAGS,
        STR_LITERS,
        STR_TONS,
        STR_ITEMS,
        STR_TONS,
        STR_ITEMS,
        STR_LITERS,
        STR_ITEMS,
    ];
    for (first, last, string) in ranges {
        if (first..=last).contains(&str) {
            return StringID::from_base(string.base() + (str - first));
        }
    }
    if (0x004E..=0x006D).contains(&str) {
        return units_volume[(str - 0x004E) as usize];
    }
    match str {
        0x4830 => STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
        0x4831 => STR_ERROR_FOREST_CAN_ONLY_BE_PLANTED,
        0x483B => STR_ERROR_CAN_ONLY_BE_POSITIONED,
        _ => STR_EMPTY,
    }
}

/// Every source outside the band `IsInsideMM(str, 0xD000, 0xD7FF)` asserts against, which
/// leaves `0xD7FF` out, maps as the original does, and
/// each unknown nonzero source logs its line at level 0.
#[test]
fn ttdp_string_ids_map_as_the_original_lists_them() {
    crate::debug::tests::take();
    let mut tested = 0;
    let mut unknown = 0;
    for str in (0..0x10000).filter(|str| !(0xD000..0xD7FF).contains(str)) {
        let mapped = ttdp_string_id_to_ottd_string_id_mapping(GRFStringID::from_base(str));
        assert_eq!(mapped, expected(str), "source {str:#06x}");
        tested += 1;
        if mapped == STR_EMPTY && str != 0 {
            unknown += 1;
        }
    }
    assert_eq!(tested, 63_489);
    let lines = crate::debug::tests::take();
    assert_eq!(lines.len(), unknown);
    let line = |str: u32| {
        format!(
            "Unknown StringID 0x{str:04X} remapped to STR_EMPTY. Please open a Feature Request if you need it"
        )
        .into_bytes()
    };
    assert_eq!(lines[0], ("grf".to_owned(), 0, line(1)));
    assert_eq!(lines[lines.len() - 1], ("grf".to_owned(), 0, line(0xFFFF)));
}

/// The calls of the recording mappings: capture and string, under the test lock.
static CALLS: std::sync::Mutex<Vec<(usize, StringID)>> = std::sync::Mutex::new(Vec::new());

/// The calls recorded so far.
fn calls() -> Vec<(usize, StringID)> {
    CALLS.lock().unwrap().clone()
}

/// A mapping that records its calls.
fn record_call(_: &Shared, capture: *mut c_void, str: StringID) {
    CALLS.lock().unwrap().push((capture.addr(), str));
}

extern "C" fn grf_file_id(_: *const c_void) -> u32 {
    0x1234_5678
}

/// `AddStringForMapping` calls its function with `STR_UNDEFINED` at once; `FinaliseStringMapping` calls each function in insertion order with
/// the mapped string, a member mapped twice ending at the later one, and leaves the list empty.
#[test]
#[allow(
    unsafe_code,
    reason = "the stand-in file and the process-wide list, under the test lock"
)]
fn mappings_call_at_once_and_finalise_in_insertion_order() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let shared: &'static Shared = Box::leak(Box::new(Shared {
        grf_file_id,
        ..crate::test_tables::SHARED
    }));
    // The record the stub stands for: only `grf_file_id` receives its address.
    let record = 0_u8;
    // SAFETY: `record` is live for the test, and only `grf_file_id`, which does not read it,
    // receives the pointer (`GRFFileRef::of`'s stand-in case).
    let file = unsafe { GRFFileRef::of(shared, (&raw const record).cast::<GRFFile>()) };
    take_targets();
    CALLS.lock().unwrap().clear();

    let recording = |capture: usize| MappingFunc {
        call: record_call,
        capture: std::ptr::without_provenance_mut(capture),
    };
    add_string_for_mapping_func(file, GRFStringID::from_base(0x000E), recording(1));
    assert_eq!(calls(), [(1, STR_UNDEFINED)]);
    add_string_for_mapping_func(file, GRFStringID::from_base(0x4830), recording(2));
    let mut member = StringID::from_base(7);
    add_string_for_mapping(file, GRFStringID::from_base(0x004F), &raw mut member);
    assert_eq!(member, STR_UNDEFINED);
    add_string_for_mapping(file, GRFStringID::from_base(0x0050), &raw mut member);
    add_string_for_mapping_func(file, GRFStringID::from_base(0), recording(3));

    CALLS.lock().unwrap().clear();
    finalise_string_mapping(shared);
    assert_eq!(
        calls(),
        [
            (1, STR_CARGO_PLURAL_NOTHING),
            (2, STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY),
            (3, STR_EMPTY),
        ]
    );
    assert_eq!(member, STR_TONS);
    // SAFETY: As above.
    assert!(unsafe { &*STRING_TO_GRF_MAPPING.get() }.0.is_empty());
}

/// The list is the process's, as the original's static is: a mapping of a GRF-local string
/// added on one thread maps, by the file's ID it recorded, when a second thread finalises
/// after the first has finished.
#[test]
#[allow(
    unsafe_code,
    reason = "the stand-in file and the process-wide tables, under the test lock"
)]
fn a_mapping_added_on_one_thread_finalises_on_another() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    take_targets();
    CALLS.lock().unwrap().clear();
    let services = crate::newgrf_text::test_services();
    crate::newgrf_text::clean_up_strings();
    let text = crate::newgrf_text::add_grf_string(
        &services,
        &crate::newgrf_text::AddGRFString {
            grfid: 0x1234_5678,
            stringid: GRFStringID::from_base(0xD000),
            langid_to_add: 0x7F,
            new_scheme: true,
            allow_newlines: false,
            text_to_add: b"Callback",
            def_string: STR_UNDEFINED,
        },
    );
    assert_ne!(text, STR_UNDEFINED);
    let shared = || -> &'static Shared {
        Box::leak(Box::new(Shared {
            grf_file_id,
            ..crate::test_tables::SHARED
        }))
    };

    std::thread::spawn(move || {
        // The record the stub stands for: only `grf_file_id` receives its address.
        let record = 0_u8;
        // SAFETY: `record` is live for the thread, and only `grf_file_id`, which does not
        // read it, receives the pointer (`GRFFileRef::of`'s stand-in case).
        let file = unsafe { GRFFileRef::of(shared(), (&raw const record).cast::<GRFFile>()) };
        // Bit 0x400 of a callback text is masked out when it maps.
        let func = MappingFunc {
            call: record_call,
            capture: std::ptr::without_provenance_mut(1),
        };
        add_string_for_mapping_func(file, GRFStringID::from_base(0xD400), func);
    })
    .join()
    .unwrap();
    assert_eq!(calls(), [(1, STR_UNDEFINED)]);
    std::thread::spawn(move || finalise_string_mapping(shared()))
        .join()
        .unwrap();
    assert_eq!(calls(), [(1, STR_UNDEFINED), (1, text)]);
    crate::newgrf_text::clean_up_strings();
}
