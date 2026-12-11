/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of what the vehicle handlers write that no scenario distinguishes: the statements a
//! failed read leaves, each sprite ID case's `IsValidImageIndex<T>` and `has_2CC`. They run
//! over the pool of `engine_loading`'s fixture, one original engine of each vehicle type, and
//! share its statics, so each takes its lock and resets what it uses.
use super::*;
use crate::engine::Lifecycle;
use crate::engine::records::{
    AircraftVehicleInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo, VehicleInfo,
};
use crate::engine_loading::tests::{FILE, Settings, engine, fixture, lock};
use crate::engine_loading::{GTED, LIST_ORDER_CHANGES, clear_mapping, resize_gted};
use crate::newgrf::GRFFile;
use crate::newgrf_bytereader::{ByteReader, NativeByteReader, Services as ReaderServices};
use std::sync::Mutex;

/// An original engine of `type`, with the record of that variant, defined by the stand-in
/// file, as the fixture's `train` builds one.
fn original(r#type: VehicleType, vehicle_info: VehicleInfo) -> Lifecycle {
    let mut e = Lifecycle::default();
    e.r#type = r#type;
    e.vehicle_info_type = r#type;
    e.bindings.grf_prop.grffile = (&raw const FILE).cast();
    e.vehicle_info = vehicle_info;
    e
}

/// The loading table over one original engine of each vehicle type, engines 0 to 3 being
/// local ID 0 of the train, road vehicle, ship and aircraft, with `_gted` sized to the pool.
fn pool() -> (&'static Services, &'static Settings) {
    let fixture = fixture(
        vec![
            original(
                VehicleType::VEH_TRAIN,
                VehicleInfo {
                    rail: RailVehicleInfo::default(),
                },
            ),
            original(
                VehicleType::VEH_ROAD,
                VehicleInfo {
                    road: RoadVehicleInfo::default(),
                },
            ),
            original(
                VehicleType::VEH_SHIP,
                VehicleInfo {
                    ship: ShipVehicleInfo::default(),
                },
            ),
            original(
                VehicleType::VEH_AIRCRAFT,
                VehicleInfo {
                    aircraft: AircraftVehicleInfo::default(),
                },
            ),
        ],
        [1, 1, 1, 1],
    );
    resize_gted(4);
    fixture
}

/// Empties what the handlers write to the loader's statics.
#[allow(unsafe_code)] // The serialized loader's static.
fn reset() {
    // SAFETY: The test holds the lock, and no pointer into `_gted` or the queue is held.
    unsafe {
        (*GTED.get()).clear();
        (*LIST_ORDER_CHANGES.get()).clear();
    }
    clear_mapping();
}

/// The reader table over a Rust [`ByteReader`], for the operations the handlers call here.
fn reads() -> ReaderServices {
    #[allow(unsafe_code)] // The test's own cursor.
    unsafe extern "C" fn byte(reader: *mut NativeByteReader, out: *mut u8) -> bool {
        // SAFETY: The test passes its cursor and an output byte.
        let cursor = unsafe { &mut *reader.cast::<ByteReader>() };
        cursor
            .read_byte()
            .map(|value| unsafe { out.write(value) })
            .is_ok()
    }
    #[allow(unsafe_code)] // The test's own cursor.
    unsafe extern "C" fn word(reader: *mut NativeByteReader, out: *mut u16) -> bool {
        // SAFETY: The test passes its cursor and an output word.
        let cursor = unsafe { &mut *reader.cast::<ByteReader>() };
        cursor
            .read_word()
            .map(|value| unsafe { out.write(value) })
            .is_ok()
    }
    use crate::test_tables::{unreachable1, unreachable2, unreachable3, unreachable5};
    ReaderServices {
        construct: unreachable3,
        has_data: unreachable2,
        peek_dword: unreachable2,
        read_bytes: unreachable3,
        read_byte: byte,
        read_word: word,
        read_dword: unreachable2,
        skip: unreachable2,
        assign_badges: unreachable3,
        read_badge_ids: unreachable5,
        skip_badges: unreachable1,
    }
}

/// A vehicle type's handler.
type Handler = fn(
    &Services,
    GRFFileRef<'_>,
    u32,
    u32,
    i32,
    &mut ByteReaderRef<'_>,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal>;

/// Runs `handler` on local ID 0 for `prop` over `bytes`, and returns its result and the bytes
/// left unread.
#[allow(unsafe_code)] // The test's own cursor and stand-in file.
fn run(
    s: &Services,
    handler: Handler,
    prop: i32,
    bytes: &[u8],
) -> (Result<ChangeInfoResult, OTTDByteReaderSignal>, usize) {
    let reads = reads();
    // SAFETY: The cursor reads `bytes`, which outlive it.
    let mut cursor = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
    // SAFETY: The cursor is exclusively borrowed for the view, and `reads` accepts it.
    let mut buf = unsafe { ByteReaderRef::new((&raw mut cursor).cast(), &reads) };
    // SAFETY: The stand-in file stands for the loader's current file.
    let grffile = unsafe { GRFFileRef::of(s.shared(), (&raw const FILE).cast()) };
    let result = handler(s, grffile, 0, 1, prop, &mut buf);
    (result, cursor.remaining())
}

/// A failed read leaves what its case stored before it, as the original's throw does: a CTT
/// list whose count read fails leaves both masks and `defaultcargo_grf`; one whose first cargo
/// read fails has cleared its own mask and, for the include list, set `defaultcargo_grf`; the
/// cargo type case sets `defaultcargo_grf` before its read fails; the track type list is
/// cleared after its count and not before; and a failed extended byte leaves one byte unread.
/// No scenario observes `_gted` after a failed read.
#[test]
#[allow(unsafe_code)] // Elements of `_gted` under the module's contract.
fn a_failed_read_leaves_what_its_case_stored_before_it() {
    let _lock = lock();
    let (s, _) = pool();
    let g = gted(EngineID::from_base(0));
    let file: *const GRFFile = (&raw const FILE).cast();
    for (prop, include) in [(0x2D, false), (0x2C, true)] {
        for bytes in [&[][..], &[2][..]] {
            // SAFETY: The module's contract.
            unsafe {
                (*g).ctt_include_mask = CargoTypes::from_base(17);
                (*g).ctt_exclude_mask = CargoTypes::from_base(23);
                (*g).defaultcargo_grf = std::ptr::null();
            }
            let (result, remaining) = run(s, rail_vehicle_change_info, prop, bytes);
            assert!(result.is_err());
            assert_eq!(remaining, 0);
            let counted = !bytes.is_empty();
            // SAFETY: The module's contract.
            unsafe {
                assert_eq!(
                    (*g).ctt_include_mask,
                    CargoTypes::from_base(if include && counted { 0 } else { 17 })
                );
                assert_eq!(
                    (*g).ctt_exclude_mask,
                    CargoTypes::from_base(if !include && counted { 0 } else { 23 })
                );
                assert_eq!(
                    (*g).defaultcargo_grf,
                    if include && counted {
                        file
                    } else {
                        std::ptr::null()
                    }
                );
            }
        }
    }

    // SAFETY: The module's contract.
    unsafe { (*g).defaultcargo_grf = std::ptr::null() };
    let (result, _) = run(s, rail_vehicle_change_info, 0x15, &[]);
    assert!(result.is_err());
    // SAFETY: The module's contract.
    assert_eq!(unsafe { (*g).defaultcargo_grf }, file);

    for bytes in [&[][..], &[2][..]] {
        // SAFETY: The module's contract.
        unsafe { (*g).railtypelabels = vec![RailTypeLabel::RAILTYPE_LABEL_RAIL] };
        let (result, remaining) = run(s, rail_vehicle_change_info, 0x34, bytes);
        assert!(result.is_err());
        assert_eq!(remaining, 0);
        // SAFETY: The module's contract.
        assert_eq!(
            unsafe { (*g).railtypelabels.len() },
            usize::from(bytes.is_empty())
        );
    }

    let (result, remaining) = run(s, rail_vehicle_change_info, 0x1A, &[0xFF, 1]);
    assert!(result.is_err());
    assert_eq!(remaining, 1);
    // SAFETY: The test holds the lock.
    assert!(unsafe { (*LIST_ORDER_CHANGES.get()).is_empty() });
    reset();
}

/// The `IsValidImageIndex<T>` slots' calls, by vehicle type and index, and their answer.
static IMAGE_CALLS: Mutex<(Vec<(VehicleType, u8)>, bool)> = Mutex::new((Vec::new(), false));

/// Records a call of `type`'s slot and returns the set answer.
fn image_call(r#type: VehicleType, image_index: u8) -> bool {
    let mut calls = IMAGE_CALLS.lock().unwrap();
    calls.0.push((r#type, image_index));
    calls.1
}
extern "C" fn train_image(image_index: u8) -> bool {
    image_call(VehicleType::VEH_TRAIN, image_index)
}
extern "C" fn road_image(image_index: u8) -> bool {
    image_call(VehicleType::VEH_ROAD, image_index)
}
extern "C" fn ship_image(image_index: u8) -> bool {
    image_call(VehicleType::VEH_SHIP, image_index)
}
extern "C" fn aircraft_image(image_index: u8) -> bool {
    image_call(VehicleType::VEH_AIRCRAFT, image_index)
}

/// Each handler's sprite ID case asks its own type's `IsValidImageIndex` and no other, with
/// the halved index, and stores the index or 0 by its answer; the custom value, 0xFD for a
/// train and 0xFF for the others, stores `CUSTOM_VEHICLE_SPRITENUM` without asking, while a
/// train's 0xFF is asked as it is. This is `IsValidNewGRFImageIndex` with the handler's choice
/// of slot; no fixture GRF sets a sprite ID.
#[test]
fn each_sprite_id_case_asks_its_own_types_image_index() {
    let _lock = lock();
    let (s, _) = pool();
    let s: &'static Services = Box::leak(Box::new(Services {
        is_valid_image_index_aircraft: aircraft_image,
        is_valid_image_index_road: road_image,
        is_valid_image_index_ship: ship_image,
        is_valid_image_index_train: train_image,
        ..*s
    }));
    let image_index = |id: u16| -> u8 {
        let e = engine(id);
        match e.r#type() {
            VehicleType::VEH_TRAIN => e.rail_veh_info().image_index(),
            VehicleType::VEH_ROAD => e.road_veh_info().image_index(),
            VehicleType::VEH_SHIP => e.ship_veh_info().image_index(),
            _ => e.aircraft_veh_info().image_index(),
        }
    };
    let cases: [(u16, VehicleType, Handler, i32, u8); 4] = [
        (
            0,
            VehicleType::VEH_TRAIN,
            rail_vehicle_change_info,
            0x12,
            0xFD,
        ),
        (
            1,
            VehicleType::VEH_ROAD,
            road_vehicle_change_info,
            0x0E,
            0xFF,
        ),
        (
            2,
            VehicleType::VEH_SHIP,
            ship_vehicle_change_info,
            0x08,
            0xFF,
        ),
        (
            3,
            VehicleType::VEH_AIRCRAFT,
            aircraft_vehicle_change_info,
            0x08,
            0xFF,
        ),
    ];
    for (id, r#type, handler, prop, custom) in cases {
        for (spriteid, answer, asked, stored) in [
            (0x10, true, Some(0x08), 0x08),
            (0x11, false, Some(0x08), 0),
            (custom, false, None, 0xFD),
        ] {
            *IMAGE_CALLS.lock().unwrap() = (Vec::new(), answer);
            let (result, _) = run(s, handler, prop, &[spriteid]);
            assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
            assert_eq!(
                IMAGE_CALLS.lock().unwrap().0,
                asked
                    .map(|index| (r#type, index))
                    .into_iter()
                    .collect::<Vec<_>>()
            );
            assert_eq!(image_index(id), stored);
        }
    }
    *IMAGE_CALLS.lock().unwrap() = (Vec::new(), false);
    let (_, _) = run(s, rail_vehicle_change_info, 0x12, &[0xFF]);
    assert_eq!(
        IMAGE_CALLS.lock().unwrap().0,
        vec![(VehicleType::VEH_TRAIN, 0xFF)]
    );
    assert_eq!(image_index(0), 0);
    reset();
}

/// The misc flags case sets `has_2CC` for `Uses2CC` and leaves it set after an engine whose
/// flags lack the bit, as the original's `|=` does; the scenario's `properties-2cc` would pass
/// with a plain store.
#[test]
fn misc_flags_set_has_2cc_and_never_clear_it() {
    let _lock = lock();
    let (s, values) = pool();
    let uses_2cc = EngineMiscFlags::from_element(EngineMiscFlag::Uses2CC).base();
    let (result, _) = run(s, rail_vehicle_change_info, 0x27, &[uses_2cc]);
    assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
    assert!(values.has_2cc.get());
    let (result, _) = run(s, road_vehicle_change_info, 0x1C, &[0]);
    assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
    assert_eq!(engine(1).info().misc_flags(), EngineMiscFlags::EMPTY);
    assert!(values.has_2cc.get());
    reset();
}
