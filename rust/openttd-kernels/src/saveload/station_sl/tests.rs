/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ROAD` over the production road stop pool: the rows' indices, the pool's two refusals and
//! the references between stops. `STNS` over a fixture station pool: the goods entries and the
//! loading queue of the formats before `STNN`.
#![deny(unsafe_code)]

use super::{ROAD, STNS};
use crate::base_station_base::{
    BaseStation, SpecializedStation, Station, Waypoint, add_facilities, goods, index, set_xy,
};
use crate::cargo_storage::CargoPacket;
use crate::cargo_type::CargoType;
use crate::cargopacket::CARGOPACKET_POOL;
use crate::raw_field::read_field;
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::saveload::chunks::RustChunkHandler;
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_U8, FILE_U32, Loaded, TestCodec, array, field, gamma,
};
use crate::saveload::vehicle_sl::tests::{Vehicles, new_vehicle_at};
use crate::saveload::{
    OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SLRefType, SaveLoadAction, SaveLoadVersion,
    int_to_reference,
};
use crate::services::Services;
use crate::station_base::GoodsEntry;
use crate::station_cmd::CommandServicesTable;
use crate::station_service::{
    loading_vehicles_begin, loading_vehicles_next, loading_vehicles_value,
};
use crate::station_type::{StationFacilities, StationFacility, StationID};
use crate::test_kit::{TestStations, leak};
use crate::tile_type::TileIndex;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::{VehicleID, VehicleType};
use std::cell::{Cell, RefCell};
use std::ptr;

/// The lock of the process-wide state, with an empty road stop pool.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    let lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(ROADSTOP_POOL.num_items(), 0);
    lock
}

/// Load a sparse table of stops, each an index, a tile and the reference to the next stop.
fn load(codec: &TestCodec, stops: &[(u32, u32, u32)]) -> Loaded {
    let header = [
        field(FILE_U32, b"xy"),
        field(FILE_U8, b"status"),
        field(FILE_U32, b"next"),
        vec![0],
    ]
    .concat();
    let rows: Vec<Vec<u8>> = stops
        .iter()
        .map(|&(index, xy, next)| {
            [
                gamma(index as usize),
                xy.to_be_bytes().to_vec(),
                vec![0x81],
                next.to_be_bytes().to_vec(),
            ]
            .concat()
        })
        .collect();
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    codec.load(&ROAD, &array(CH_SPARSE_TABLE, Some(&header), &rows))
}

/// `ROAD` narrows each index to `uint16_t` before the pool tests it, so 65536 is stop 0 and
/// collides with it. It refuses an index at `RoadStopID::End` with the pool's message, and keeps
/// the rows loaded before.
#[test]
#[expect(unsafe_code, reason = "reads the pool's live stops")]
fn road_narrows_indices_and_rejects_out_of_range_and_repeated_ones() {
    let _lock = lock();
    for (index, kept, error) in [
        (70, Some(70), None),
        (65536 + 9, Some(9), None),
        (
            64000,
            None,
            Some("RoadStop index 64000 out of range (64000)"),
        ),
        (65536, None, Some("RoadStop index 0 already in use")),
    ] {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = load(&codec, &[(0, 17, 0), (index, 18, 0)]);
        assert_eq!(loaded.error, error.unwrap_or("").as_bytes());
        assert_eq!(
            loaded.status,
            error.map_or(Ok(()), |_| Err(SL_STATUS_CORRUPT))
        );
        let stops: Vec<(u16, u32, u8)> = ROADSTOP_POOL
            .iter()
            .map(|rs| {
                (
                    read_field!(rs, index).base(),
                    read_field!(rs, xy).base(),
                    read_field!(rs, status).base(),
                )
            })
            .collect();
        let expected: Vec<_> = std::iter::once((0, 17, 0x81))
            .chain(kept.map(|index| (index, 18, 0x81)))
            .collect();
        assert_eq!(stops, expected, "index {index}");
        ROADSTOP_POOL.clean();
    }
}

/// `REF_ROADSTOPS`, which `ROAD`'s pointer fixing resolves through the pool: 0 is null,
/// `index + 1` the stop at `index`, and a free slot is refused.
#[test]
#[expect(unsafe_code, reason = "reads the pool's live stops")]
fn road_stop_references_resolve_through_the_pool() {
    let _lock = lock();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let fix = || {
        codec.read(SaveLoadAction::SLA_PTRS, &[], |services| {
            ROAD.fix_pointers(services)
        })
    };
    assert_eq!(
        load(&codec, &[(0, 17, 4), (3, 18, 1), (5, 19, 0)]).status,
        Ok(())
    );
    assert_eq!(fix().status, Ok(()));
    let stops: Vec<*mut RoadStop> = ROADSTOP_POOL.iter().collect();
    assert_eq!(
        stops
            .iter()
            .map(|&rs| read_field!(rs, next))
            .collect::<Vec<_>>(),
        [stops[1], stops[0], ptr::null_mut()]
    );
    ROADSTOP_POOL.clean();

    assert_eq!(load(&codec, &[(0, 17, 3), (3, 18, 0)]).status, Ok(()));
    let fixed = fix();
    assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(fixed.error, b"Referencing invalid RoadStop");
    ROADSTOP_POOL.clean();
}

/// The indices `T::Iterate()` visits, and those of 0 to 4 for which `T::IsValidID` holds.
fn seen<const IS_WAYPOINT: bool>(s: &crate::services::Services) -> (Vec<u16>, Vec<u16>) {
    let valid =
        |&id: &u16| SpecializedStation::<IS_WAYPOINT>::is_valid_id(s, StationID::from_base(id));
    (
        SpecializedStation::<IS_WAYPOINT>::iterate(s)
            .map(|st| index(st).base())
            .collect(),
        (0..5).filter(valid).collect(),
    )
}

/// In a pool of a station, a hole, a waypoint and a station, `Station`'s and `Waypoint`'s statics
/// see their own kind and `BaseStation`'s see both. `REF_STATION` resolves a station; it refuses
/// the hole, the waypoint and an index whose low 16 bits name a station.
#[test]
fn station_references_and_statics_tell_stations_from_waypoints() {
    let mut stations = TestStations::new();
    let mut add = |id, facility| {
        stations.add(StationID::from_base(id), |st| {
            add_facilities(st, StationFacilities::from_element(facility));
        })
    };
    let first = add(0, StationFacility::Train);
    let waypoint = add(2, StationFacility::Waypoint);
    let last = add(3, StationFacility::Train);
    let shared = crate::services::Services {
        station_pool: stations.slot(),
        ..crate::test_tables::SHARED
    };
    assert_eq!(seen::<false>(&shared), (vec![0, 3], vec![0, 3]));
    assert_eq!(seen::<true>(&shared), (vec![2], vec![2]));
    assert_eq!(
        BaseStation::iterate(&shared).collect::<Vec<_>>(),
        [first, waypoint, last]
    );
    let two = StationID::from_base(2);
    assert_eq!(Waypoint::get_if_valid(&shared, two), waypoint);
    assert_eq!(Station::get_if_valid(&shared, two), ptr::null_mut());
    // `Get` asserts the extent, not the kind.
    assert_eq!(Station::get(&shared, two), waypoint);

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let mut services = codec.services();
    services.shared = &raw const shared;
    for (reference, expected) in [
        (0, Some(ptr::null_mut())),
        (1, Some(first)),
        (2, None),
        (3, None),
        (4, Some(last)),
        (5, None),
        (65536 + 1, None),
    ] {
        let resolved = Cell::new(None);
        let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
            let st = int_to_reference(services, reference, SLRefType::REF_STATION)?;
            resolved.set(Some(st.cast::<BaseStation>()));
            Ok(())
        });
        assert_eq!(resolved.get(), expected, "reference {reference}");
        if expected.is_none() {
            assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(fixed.error, b"Referencing invalid Station");
        }
    }
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The station pool of a test of `STNS`.
    static STATIONS: RefCell<Option<TestStations>> = const { RefCell::new(None) };
}

/// `new (index) Station(tile)` in the fixture pool.
extern "C" fn new_station_at(index: StationID, tile: TileIndex) -> *mut BaseStation {
    STATIONS.with_borrow_mut(|stations| {
        let stations = stations.as_mut().expect("fixture pool");
        stations.add(index, |st| set_xy(st, tile))
    })
}

extern "C" fn station_commands() -> *const CommandServicesTable {
    leak(CommandServicesTable {
        new_station_at,
        ..crate::test_tables::STATION_COMMANDS
    })
}

/// The codec's services over an empty fixture station pool and the pool of `vehicles`.
#[expect(unsafe_code, reason = "copies the fixture's shared table")]
fn services(vehicles: &Vehicles, codec: &TestCodec) -> OpenTTDSaveLoadServices {
    let stations = TestStations::new();
    let services = vehicles.services(codec);
    // SAFETY: The fixture's leaked table, whose members are all plain pointers.
    let shared = unsafe { ptr::read(services.shared) };
    let shared = leak(Services {
        station_commands,
        station_pool: stations.slot(),
        ..shared
    });
    STATIONS.set(Some(stations));
    OpenTTDSaveLoadServices { shared, ..services }
}

/// What the rows of `STNS` give a station; every other member is zero.
#[derive(Default)]
struct OldStation<'a> {
    /// `num_specs` and `speclist`.
    specs: &'a [(u32, u8)],
    /// `loading_vehicles`, as reference numbers.
    loading_vehicles: &'a [u32],
    /// The first goods entries.
    goods: &'a [OldGoods<'a>],
}

#[derive(Clone, Copy, Default)]
struct OldGoods<'a> {
    waiting_acceptance: u16,
    cargo_source: u16,
    cargo_source_xy: u32,
    cargo_days: u8,
    cargo_feeder_share: i64,
    rating: u8,
    /// `packets`, as reference numbers.
    packets: &'a [u32],
}

/// A list of references, whose length and numbers widened in `SLV_69`.
fn references(version: u16, references: &[u32]) -> Vec<u8> {
    let number = |value: u32| {
        let bytes = value.to_be_bytes();
        bytes[if version < 69 { 2 } else { 0 }..].to_vec()
    };
    let mut bytes = number(u32::try_from(references.len()).expect("a short list"));
    bytes.extend(references.iter().flat_map(|&value| number(value)));
    bytes
}

/// The row of `station` in `STNS` at `version`, from 6 to 122: the fields of
/// `_old_station_desc` in the order of `_old_station_sl_compat`, both of `station_sl.cpp`.
fn old_station_row(version: u16, station: &OldStation<'_>) -> Vec<u8> {
    let mut row = Vec::new();
    let zeros = |row: &mut Vec<u8>, count: usize, from: u16, to: u16| {
        if (from..to).contains(&version) {
            row.resize(row.len() + count, 0);
        }
    };
    let reference = if version < 69 { 2 } else { 4 };
    // `xy`, `train_station.tile`, `airport.tile` and the dock's tile.
    zeros(&mut row, 16, 6, 216);
    zeros(&mut row, reference, 0, 363); // `town`
    zeros(&mut row, 4, 2, 363); // `train_station.w`, `.h` and `string_id`
    zeros(&mut row, 1, 84, 363); // An empty `name`.
    zeros(&mut row, 1, 103, 363); // `indtype`
    zeros(&mut row, 2, 0, 122); // `had_vehicle_of_type`
    zeros(&mut row, 1, 122, 363);
    // `time_since_load`, `time_since_unload`, `delete_ctr`, `owner`, `facilities` and
    // `airport.type`.
    zeros(&mut row, 6, 6, 363);
    zeros(&mut row, 4, 3, 46); // `airport.flags`
    zeros(&mut row, 8, 46, 363);
    zeros(&mut row, 2, 0, 26);
    zeros(&mut row, 1, 26, 363); // `last_vehicle_type`
    zeros(&mut row, 2, 3, 26);
    zeros(&mut row, 2, 3, 31); // `build_date`
    zeros(&mut row, 4, 31, 363);
    zeros(&mut row, 2 * reference, 6, 363); // `bus_stops` and `truck_stops`
    zeros(&mut row, 3, 27, 363); // `random_bits` and `waiting_triggers`
    if version >= 27 {
        row.push(u8::try_from(station.specs.len()).expect("a short list"));
    }
    if version >= 57 {
        row.extend(references(version, station.loading_vehicles));
    }
    zeros(&mut row, 32, 2, 363);
    for cargo in 0..if version < 55 { 12 } else { 32 } {
        let ge = station.goods.get(cargo).copied().unwrap_or_default();
        if version < 68 {
            row.extend(ge.waiting_acceptance.to_be_bytes());
        } else {
            row.push(0); // `status`
        }
        zeros(&mut row, 2, 51, 68);
        row.extend([0, ge.rating]);
        match version {
            0..7 => row.push(ge.cargo_source.to_be_bytes()[1]),
            7..68 => row.extend(ge.cargo_source.to_be_bytes()),
            _ => {}
        }
        if (44..68).contains(&version) {
            row.extend(ge.cargo_source_xy.to_be_bytes());
        }
        if version < 68 {
            row.push(ge.cargo_days);
        }
        row.extend([0, 0]); // `last_speed` and `last_age`
        match version {
            14..65 => row.extend(&ge.cargo_feeder_share.to_be_bytes()[4..]),
            65..68 => row.extend(ge.cargo_feeder_share.to_be_bytes()),
            _ => {}
        }
        if version >= 68 {
            row.extend(references(version, ge.packets));
        }
    }
    if version >= 27 {
        for &(grfid, localidx) in station.specs {
            row.extend(grfid.to_be_bytes());
            row.push(localidx);
        }
    }
    row
}

/// The fixture pool's station at `index`.
fn station(index: u16) -> *mut BaseStation {
    STATIONS.with_borrow(|stations| {
        let slot = stations.as_ref().expect("fixture pool").slot();
        BaseStation::get_if_valid(
            &Services {
                station_pool: slot,
                ..crate::test_tables::SHARED
            },
            StationID::from_base(index),
        )
    })
}

/// The packets of the goods entry of `cargo`, each with its next hop, in list order.
#[expect(unsafe_code, reason = "reads the loaded entry's cargo")]
fn goods_packets(st: *mut BaseStation, cargo: u8) -> Vec<(StationID, *mut CargoPacket)> {
    let ge = goods(st, CargoType::from_base(cargo));
    // SAFETY: The loaded entry's list, which nothing changes while it is read.
    let Some(list) = (unsafe { GoodsEntry::cargo(ge).as_ref() }) else {
        return Vec::new();
    };
    list.keys()
        .flat_map(|next| list.packets_for(next).map(move |cp| (next, cp)))
        .collect()
}

/// `st->loading_vehicles`.
#[expect(unsafe_code, reason = "reads the loaded station's queue")]
fn loading_vehicles(st: *mut BaseStation) -> Vec<*mut VehicleRecord> {
    let mut queue = Vec::new();
    // SAFETY: The live station's queue, which nothing changes while it is read.
    unsafe {
        let mut entry = loading_vehicles_begin(st);
        while !entry.is_null() {
            queue.push(loading_vehicles_value(entry));
            entry = loading_vehicles_next(entry);
        }
    }
    queue
}

/// Delete the packets and flows of the station's goods entries.
#[expect(unsafe_code, reason = "frees the loaded entries' data")]
fn clear_goods(st: *mut BaseStation) {
    for cargo in 0..CargoType::NUM_CARGO.base() {
        // SAFETY: The live station's entry, whose lists nothing uses any more.
        unsafe { GoodsEntry::clear_data(goods(st, CargoType::from_base(cargo))) };
    }
}

/// Before `SLV_68` a goods entry holds one packet and its acceptance in `waiting_acceptance`:
/// the count in its low 12 bits, the acceptance in bit 15. A count makes one packet for any next
/// hop and sets the rating. Before `SLV_7` the source 0xFF is no station. The rail specs follow
/// the goods, as many as `num_specs`.
#[test]
#[expect(unsafe_code, reason = "reads the loaded packets and entries")]
fn old_goods_entries_load_their_waiting_cargo_as_one_packet() {
    let vehicles = Vehicles::new();
    let mut codec = TestCodec::new(SaveLoadVersion(6));
    for (version, unknown, source_xy, feeder) in [
        (6, StationID::Invalid, 0, 0),
        (67, StationID::from_base(0xFF), 70_000, -9),
    ] {
        codec.set_version(SaveLoadVersion(version));
        let services = services(&vehicles, &codec);
        let entry = |waiting_acceptance, cargo_source| OldGoods {
            waiting_acceptance,
            cargo_source,
            cargo_source_xy: 70_000,
            cargo_days: 3,
            cargo_feeder_share: -9,
            ..OldGoods::default()
        };
        let row = old_station_row(
            version,
            &OldStation {
                specs: &[(0x1234_5678, 9), (0, 0)],
                goods: &[entry(0x8011, 0xFF), entry(0x0005, 4), entry(0xF000, 4)],
                ..OldStation::default()
            },
        );
        let bytes = array(CH_ARRAY, None, &[&row, &row]);
        let loaded = TestCodec::load_with(&services, &STNS, &bytes);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0), "{version}");

        let st = station(1);
        let packets: Vec<_> = (0..4).flat_map(|cargo| goods_packets(st, cargo)).collect();
        let read: Vec<_> = packets
            .iter()
            .map(|&(next, cp)| {
                (
                    next,
                    read_field!(cp, count),
                    read_field!(cp, first_station),
                    read_field!(cp, periods_in_transit),
                    read_field!(cp, source_xy),
                    read_field!(cp, feeder_share),
                )
            })
            .collect();
        let any = StationID::Invalid;
        assert_eq!(
            read,
            [
                (any, 17, unknown.base(), 3, source_xy, feeder),
                (any, 5, 4, 3, source_xy, feeder)
            ]
        );
        let status = |cargo| GoodsEntry::status(goods(st, CargoType::from_base(cargo))).base();
        // Acceptance is bit 0 and the rating bit 1.
        assert_eq!([status(0), status(1), status(2), status(3)], [3, 2, 1, 0]);

        let specs = crate::base_station_base::speclist(st);
        let specs: Vec<_> = (0..specs.size())
            .map(|i| (specs.get(i).grfid, specs.get(i).localidx))
            .collect();
        let expected: &[(u32, u16)] = &[(0x1234_5678, 9), (0, 0)];
        assert_eq!(specs, if version < 27 { &[] } else { expected });
        clear_goods(station(0));
        clear_goods(st);
    }
}

/// From `SLV_68` to `SLV_183` a goods entry's packets are one list without next hops, and a
/// loading queue holds references: both load as reference numbers in their order, and pointer
/// fixing resolves them, the packets for any next hop.
#[test]
fn old_packet_lists_and_loading_queues_load_as_references_and_resolve() {
    let vehicles = Vehicles::new();
    let codec = TestCodec::new(SaveLoadVersion(120));
    let services = services(&vehicles, &codec);
    let made: Vec<_> = [0, 2]
        .map(|index| new_vehicle_at(VehicleType::VEH_TRAIN, VehicleID::from_base(index)))
        .to_vec();
    let packets: Vec<_> = (1..4)
        .map(|count| {
            assert!(CARGOPACKET_POOL.can_allocate(1));
            CargoPacket::create_loaded(
                &crate::test_tables::SHARED,
                count,
                0,
                StationID::from_base(count),
                TileIndex::from_base(0),
                0,
            )
        })
        .collect();
    let row = old_station_row(
        120,
        &OldStation {
            loading_vehicles: &[3, 1],
            goods: &[
                OldGoods {
                    packets: &[3, 1],
                    ..OldGoods::default()
                },
                OldGoods {
                    rating: 7,
                    ..OldGoods::default()
                },
                OldGoods {
                    packets: &[2],
                    ..OldGoods::default()
                },
            ],
            ..OldStation::default()
        },
    );
    let loaded = TestCodec::load_with(&services, &STNS, &array(CH_ARRAY, None, &[&row]));
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let st = station(0);
    let any = StationID::Invalid;
    let raw = |number| (any, ptr::without_provenance_mut(number));
    assert_eq!(goods_packets(st, 0), [raw(3), raw(1)]);
    assert_eq!(goods_packets(st, 1), []);
    assert_eq!(GoodsEntry::rating(goods(st, CargoType::from_base(1))), 7);
    assert_eq!(goods_packets(st, 2), [raw(2)]);
    assert_eq!(
        loading_vehicles(st),
        [3, 1].map(ptr::without_provenance_mut)
    );

    let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
        STNS.fix_pointers(services)
    });
    assert_eq!(fixed.status, Ok(()));
    assert_eq!(goods_packets(st, 0), [(any, packets[2]), (any, packets[0])]);
    assert_eq!(goods_packets(st, 1), []);
    assert_eq!(goods_packets(st, 2), [(any, packets[1])]);
    assert_eq!(loading_vehicles(st), [made[1], made[0]]);
    clear_goods(st);
}

/// A load that ends inside the loading queue keeps the entries read so far and the null entry the
/// list grew by before the missing reference, as the original's `std::list` does.
#[test]
fn a_failed_load_keeps_the_queue_it_read() {
    let vehicles = Vehicles::new();
    let codec = TestCodec::new(SaveLoadVersion(120));
    let services = services(&vehicles, &codec);
    let row = old_station_row(
        120,
        &OldStation {
            loading_vehicles: &[3, 1, 5],
            ..OldStation::default()
        },
    );
    let bytes = array(CH_ARRAY, None, &[&row]);
    // The null fields, the 32 empty goods entries of nine bytes each, and the end of the array
    // follow the queue.
    let queue_end = bytes.len() - 1 - 32 * 9 - 32;
    let loaded = TestCodec::load_with(&services, &STNS, &bytes[..queue_end - 4]);
    assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(
        loading_vehicles(station(0)),
        [3, 1, 0].map(ptr::without_provenance_mut)
    );
}
