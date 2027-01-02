/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of what the vehicle handlers write that no scenario distinguishes: the statements a
//! failed read leaves, each sprite ID case's `IsValidImageIndex<T>` and `has_2CC`. They run
//! over the pool of `engine_loading`'s fixture, one original engine of each vehicle type, and
//! share its statics, so each resets what it uses.
use super::*;
use crate::engine::Lifecycle;
use crate::engine::records::{
    AircraftVehicleInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo, VehicleInfo,
};
use crate::engine_loading::tests::{engine, file, fixture};
use crate::engine_loading::{GTED, LIST_ORDER_CHANGES, clear_mapping, resize_gted};
use crate::newgrf::GRFFile;

/// An original engine of `type`, with the record of that variant, defined by the stand-in
/// file, as the fixture's `train` builds one.
fn original(r#type: VehicleType, vehicle_info: VehicleInfo) -> Lifecycle {
    let mut e = Lifecycle::default();
    e.r#type = r#type;
    e.vehicle_info_type = r#type;
    e.bindings.grf_prop.grffile = file().cast();
    e.vehicle_info = vehicle_info;
    e
}

/// The loading table over one original engine of each vehicle type, engines 0 to 3 being
/// local ID 0 of the train, road vehicle, ship and aircraft, with `_gted` sized to the pool.
fn pool() -> (
    &'static Services,
    &'static crate::settings_type::GameSettings,
) {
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
    // SAFETY: The process runs one test, and no pointer into `_gted` or the queue is held.
    unsafe {
        (*GTED.get()).clear();
        (*LIST_ORDER_CHANGES.get()).clear();
    }
    clear_mapping();
}

/// A vehicle type's handler.
type Handler = fn(
    &Services,
    GRFFileRef<'_>,
    u32,
    u32,
    i32,
    &mut ByteReader,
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
    // SAFETY: The reader reads `bytes`, which outlive it.
    let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
    // SAFETY: The fixture's file is live for the process and stands for the loader's current file.
    let grffile = unsafe { GRFFileRef::of(s.shared(), file()) };
    let result = handler(s, grffile, 0, 1, prop, &mut buf);
    (result, buf.remaining())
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
    let (s, _) = pool();
    let g = gted(EngineID::from_base(0));
    let file: *const GRFFile = file();
    for (prop, include) in [(0x2D, false), (0x2C, true)] {
        for bytes in [&[][..], &[2][..]] {
            // SAFETY: The module's contract.
            unsafe {
                (*g).ctt_include_mask = CargoTypes::from_base(17);
                (*g).ctt_exclude_mask = CargoTypes::from_base(23);
                (*g).defaultcargo_grf = std::ptr::null();
            }
            let (result, remaining) = run(s, rail_vehicle_change_info, prop, bytes);
            result.unwrap_err();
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
    result.unwrap_err();
    // SAFETY: The module's contract.
    assert_eq!(unsafe { (*g).defaultcargo_grf }, file);

    for bytes in [&[][..], &[2][..]] {
        // SAFETY: The module's contract.
        unsafe { (*g).railtypelabels = vec![RailTypeLabel::RAILTYPE_LABEL_RAIL] };
        let (result, remaining) = run(s, rail_vehicle_change_info, 0x34, bytes);
        result.unwrap_err();
        assert_eq!(remaining, 0);
        // SAFETY: The module's contract.
        assert_eq!(
            unsafe { (*g).railtypelabels.len() },
            usize::from(bytes.is_empty())
        );
    }

    let (result, remaining) = run(s, rail_vehicle_change_info, 0x1A, &[0xFF, 1]);
    result.unwrap_err();
    assert_eq!(remaining, 1);
    // SAFETY: The process runs one test.
    assert!(unsafe { (*LIST_ORDER_CHANGES.get()).is_empty() });
    reset();
}

/// Each handler's sprite ID case asks its own type's `IsValidImageIndex`, with the halved
/// index, and stores the index or 0 by its answer: the types have 74, 63, 4 and 26 sprites. The
/// custom value, 0xFD for a train and 0xFF for the others, stores `CUSTOM_VEHICLE_SPRITENUM`,
/// while a train's 0xFF is asked as it is. This is `IsValidNewGRFImageIndex` with the handler's
/// choice of type; no fixture GRF sets a sprite ID.
#[test]
fn each_sprite_id_case_asks_its_own_types_image_index() {
    let (s, _) = pool();
    let image_index = |id: u16| -> u8 {
        let e = engine(id);
        match e.r#type() {
            VehicleType::VEH_TRAIN => e.rail_veh_info().image_index(),
            VehicleType::VEH_ROAD => e.road_veh_info().image_index(),
            VehicleType::VEH_SHIP => e.ship_veh_info().image_index(),
            _ => e.aircraft_veh_info().image_index(),
        }
    };
    let cases: [(u16, Handler, i32, u8, u8); 4] = [
        (0, rail_vehicle_change_info, 0x12, 74, 0xFD),
        (1, road_vehicle_change_info, 0x0E, 63, 0xFF),
        (2, ship_vehicle_change_info, 0x08, 4, 0xFF),
        (3, aircraft_vehicle_change_info, 0x08, 26, 0xFF),
    ];
    for (id, handler, prop, sprites, custom) in cases {
        for (spriteid, stored) in [
            (2 * sprites - 2, sprites - 1),
            (2 * sprites, 0),
            (2 * sprites - 1, sprites - 1),
            (custom, 0xFD),
        ] {
            let (result, _) = run(s, handler, prop, &[spriteid]);
            assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
            assert_eq!(image_index(id), stored, "engine {id}, sprite {spriteid}");
        }
    }
    let (_, _) = run(s, rail_vehicle_change_info, 0x12, &[0xFF]);
    assert_eq!(image_index(0), 0);
    reset();
}

/// The misc flags case sets `has_2CC` for `Uses2CC` and leaves it set after an engine whose
/// flags lack the bit, as the original's `|=` does; the scenario's `properties-2cc` would pass
/// with a plain store.
#[test]
fn misc_flags_set_has_2cc_and_never_clear_it() {
    crate::newgrf::testing::reset_loaded_features();
    let (s, _) = pool();
    let uses_2cc = EngineMiscFlags::from_element(EngineMiscFlag::Uses2CC).base();
    let (result, _) = run(s, rail_vehicle_change_info, 0x27, &[uses_2cc]);
    assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
    assert!(crate::newgrf::has_2cc());
    let (result, _) = run(s, road_vehicle_change_info, 0x1C, &[0]);
    assert_eq!(result.ok(), Some(ChangeInfoResult::CIR_SUCCESS));
    assert_eq!(engine(1).info().misc_flags(), EngineMiscFlags::EMPTY);
    assert!(crate::newgrf::has_2cc());
    reset();
}

/// Truncated Action 0 callback mask over a 2-engine range (`[0xA5]`): updates the first engine's
/// low byte (`0x220 -> 0x2A5`), leaves the second untouched, returns `OTTDByteReaderSignal`, and
/// leaves 0 unread bytes.
#[test]
#[expect(unsafe_code, reason = "the test's own byte reader over stack bytes")]
fn callback_mask_partial_range_updates_first_and_leaves_second_untouched() {
    use crate::newgrf_callbacks::VehicleCallbackMasks;

    let mut first = Lifecycle::default();
    let mut second = Lifecycle::default();
    let first_ref = EngineRef::of(&raw mut first);
    let second_ref = EngineRef::of(&raw mut second);
    first_ref
        .info()
        .set_callback_mask(VehicleCallbackMasks::from_base(0x0220));
    second_ref
        .info()
        .set_callback_mask(VehicleCallbackMasks::from_base(0x0110));
    let bytes = [0xA5_u8];
    // SAFETY: `bytes` outlives `buf`.
    let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
    let mut results = Vec::new();
    for e in [first_ref, second_ref] {
        results.push(read_callback_mask_byte(e.info(), 0, &mut buf));
    }
    assert_eq!(results[0].ok(), Some(()));
    assert_eq!(results[1].ok(), None);
    assert_eq!(buf.remaining(), 0);
    assert_eq!(
        first_ref.info().callback_mask(),
        VehicleCallbackMasks::from_base(0x02A5)
    );
    assert_eq!(
        second_ref.info().callback_mask(),
        VehicleCallbackMasks::from_base(0x0110)
    );
}

/// `RailVehicleChangeInfo` prop `0x09` maps `0xFFFF` to `0`, keeps normal speeds unchanged, and
/// signals overrun on a truncated 1-byte input.
#[test]
#[expect(unsafe_code, reason = "the test's own reader over stack bytes")]
fn decode_train_speed_maps_ffff_sentinel_to_zero() {
    for (bytes, expected) in [([0xFF_u8, 0xFF], 0_u16), ([80, 0], 80)] {
        // SAFETY: `bytes` outlives `buf`.
        let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        assert_eq!(decode_train_speed(&mut buf).ok(), Some(expected));
        assert_eq!(buf.remaining(), 0);
    }
    let short = [0xFF_u8];
    // SAFETY: `short` outlives `buf`.
    let mut buf = unsafe { ByteReader::new(short.as_ptr(), short.len()) };
    assert_eq!(decode_train_speed(&mut buf).ok(), None);
    assert_eq!(buf.remaining(), 1);
}

/// Truncated Action 0 list-position property over a 2-engine range (`[0xFF, 0xF6, 1]`): enqueues
/// extended byte `0x01F6` for the first engine, fails on the second without enqueueing, and
/// leaves 0 unread bytes.
#[test]
#[expect(unsafe_code, reason = "the test's own reader over stack bytes")]
fn read_list_position_change_partial_range_enqueues_first_and_fails_on_second() {
    let _ = crate::engine_loading::take_list_order_changes();
    let bytes = [0xFF_u8, 0xF6, 0x01];
    // SAFETY: `bytes` outlives `buf`.
    let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
    let first = EngineID::from_base(10);
    let second = EngineID::from_base(11);
    assert_eq!(read_list_position_change(first, &mut buf).ok(), Some(()));
    assert_eq!(read_list_position_change(second, &mut buf).ok(), None);
    assert_eq!(buf.remaining(), 0);
    assert_eq!(
        crate::engine_loading::take_list_order_changes(),
        vec![(first, 0x01F6)]
    );
}

/// All four vehicle Action 0 handlers route prop `0x07` through `CommonVehicleChangeInfo` and
/// publish `load_amount` (`src/newgrf/newgrf_act0.cpp:56-59`).
#[test]
fn vehicle_change_info_prop_07_sets_load_amount_for_all_classes() {
    let (s, _) = pool();
    for (index, handler) in [
        (0_u16, rail_vehicle_change_info as Handler),
        (1, road_vehicle_change_info),
        (2, ship_vehicle_change_info),
        (3, aircraft_vehicle_change_info),
    ] {
        let (result, unread) = run(s, handler, 0x07, &[7]);
        assert_eq!(
            (result.ok(), unread),
            (Some(ChangeInfoResult::CIR_SUCCESS), 0)
        );
        assert_eq!(engine(index).info().load_amount(), 7);
    }
    reset();
}
