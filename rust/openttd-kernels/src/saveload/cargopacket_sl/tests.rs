/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CAPA` over the production packet pool: the rows' indices and the pool's two refusals; the
//! packet references other chunks hold; and `CargoPacket::AfterLoad`'s version branches.
#![deny(unsafe_code)]

use super::{CAPA, after_load};
use crate::cargo_storage::tests::{Packets, list, packets};
use crate::cargo_storage::{
    CargoList, StationCargoList, VehicleCargoList, openttd_rust_cargo_list_destroy,
    openttd_rust_cargo_list_insert,
};
use crate::cargopacket::{CARGOPACKET_POOL, CargoPacket, MoveToAction};
use crate::map_func::fixture::TestMap;
use crate::raw_field::{read_field, write_field};
use crate::saveload::test_codec::{
    CH_SPARSE_TABLE, FILE_I16, FILE_U8, FILE_U16, FILE_U32, TestCodec, array, field, gamma,
};
use crate::saveload::{
    SL_STATUS_CORRUPT, SLRefType, SaveLoadAction, SaveLoadVersion, int_to_reference,
};
use crate::station::{BaseStation, Station};
use crate::station_type::StationID;
use crate::test_kit::leak;
use crate::tile_type::TileIndex;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::VehicleRecord;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;

/// `SLE_FILE_I64`, the file type of `feeder_share`.
const FILE_I64: u8 = 7;

/// The table header of `_cargopacket_desc`.
fn header() -> Vec<u8> {
    [
        field(FILE_U16, b"source"),
        field(FILE_U32, b"source_xy"),
        field(FILE_U16, b"loaded_at_xy"),
        field(FILE_U16, b"count"),
        field(FILE_U16, b"periods_in_transit"),
        field(FILE_I64, b"feeder_share"),
        field(FILE_U8, b"source_type"),
        field(FILE_U16, b"source_id"),
        field(FILE_I16, b"travelled.x"),
        field(FILE_I16, b"travelled.y"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index and count, with fixed other members.
fn row(index: u32, count: u16) -> Vec<u8> {
    [
        gamma(index as usize),
        5_u16.to_be_bytes().to_vec(),
        1234_u32.to_be_bytes().to_vec(),
        6_u16.to_be_bytes().to_vec(),
        count.to_be_bytes().to_vec(),
        300_u16.to_be_bytes().to_vec(),
        (-7_i64).to_be_bytes().to_vec(),
        vec![2],
        8_u16.to_be_bytes().to_vec(),
        (-9_i16).to_be_bytes().to_vec(),
        10_i16.to_be_bytes().to_vec(),
    ]
    .concat()
}

/// `CAPA` loads each row at its index, every member from its own column. It refuses an index at
/// `CargoPacketID::End`, a negative index other than -1 (reported as its unsigned value) and a
/// repeated index with the pool's messages, and keeps the rows loaded before.
#[test]
#[expect(unsafe_code, reason = "reads the pool's live packets")]
fn capa_rejects_out_of_range_and_repeated_indices() {
    let _pool = packets();
    for (index, error) in [
        (70, None),
        (
            0x00FF_F000,
            Some("CargoPacket index 16773120 out of range (16773120)"),
        ),
        (
            0x8000_0005,
            Some("CargoPacket index 2147483653 out of range (16773120)"),
        ),
        (3, Some("CargoPacket index 3 already in use")),
    ] {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let rows = [row(3, 17), row(index, 18)];
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = codec.load(&CAPA, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
        let mut kept = vec![(3, 17)];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((index, 18));
        }
        let made: Vec<(u32, u16)> = CARGOPACKET_POOL
            .iter()
            .map(|cp| (read_field!(cp, index).base(), read_field!(cp, count)))
            .collect();
        assert_eq!(made, kept, "index {index}");
        let first = CARGOPACKET_POOL.iter().next().expect("the first row");
        // SAFETY: A live packet of the pool; the copy ends the read.
        let cp = unsafe { *first };
        assert_eq!(
            (cp.first_station, cp.source_xy, cp.next_hop),
            (5, 1234, 6),
            "station, tile and hop"
        );
        assert_eq!((cp.periods_in_transit, cp.feeder_share), (300, -7));
        assert_eq!((cp.source_type, cp.source_id), (2, 8));
        assert_eq!((cp.travelled_x, cp.travelled_y), (-9, 10));
        CARGOPACKET_POOL.clean();
    }
}

/// `REF_CARGO_PACKET` resolves 0 to null and `index + 1` to the packet at `index`; it refuses a
/// free slot and an index past the pool's extent.
#[test]
fn packet_references_resolve_through_the_pool() {
    let _pool = packets();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let rows = [row(3, 17), row(5, 18)];
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let loaded = codec.load(&CAPA, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
    assert_eq!(loaded.status, Ok(()));
    let made: Vec<*mut CargoPacket> = CARGOPACKET_POOL.iter().collect();
    for (reference, expected) in [
        (0, Some(ptr::null_mut())),
        (4, Some(made[0])),
        (5, None),
        (6, Some(made[1])),
        (7, None),
    ] {
        let resolved = Cell::new(None);
        let fixed = codec.read(SaveLoadAction::SLA_PTRS, &[], |services| {
            let cp = int_to_reference(services, reference, SLRefType::REF_CARGO_PACKET)?;
            resolved.set(Some(cp.cast::<CargoPacket>()));
            Ok(())
        });
        assert_eq!(resolved.get(), expected, "reference {reference}");
        if expected.is_none() {
            assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(fixed.error, b"Referencing invalid CargoPacket");
        }
    }
    CARGOPACKET_POOL.clean();
}

/// Station 5's sign tile, the only station; 6 is a waypoint and 9 does not exist.
const STATION_XY: TileIndex = tile(10, 20);
/// The vehicle's tile.
const VEHICLE_TILE: TileIndex = tile(3, 4);
const INVALID: u32 = TileIndex::INVALID_TILE.base();

const fn tile(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(x + 64 * y)
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static VEHICLE: Cell<*mut VehicleRecord> = const { Cell::new(ptr::null_mut()) };
    static VEHICLE_LIST: Cell<*mut CargoList> = const { Cell::new(ptr::null_mut()) };
    static STATION_LIST: Cell<*mut CargoList> = const { Cell::new(ptr::null_mut()) };
    static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
        const { Cell::new(ptr::null()) };
}

/// The opaque shell of station 5.
fn station_shell() -> *mut BaseStation {
    ptr::without_provenance_mut(5)
}
/// `Station::GetIfValid`: null for the waypoint, as for no station.
extern "C" fn station_if_valid(id: StationID) -> *mut BaseStation {
    if id.base() == 5 {
        station_shell()
    } else {
        ptr::null_mut()
    }
}
#[expect(unsafe_code, reason = "calls the visitor with its own context")]
extern "C" fn for_each_station(context: *mut c_void, visit: crate::services::StationVisitor) {
    let st: *const Station = station_shell().cast();
    // SAFETY: The caller's visitor and context.
    unsafe { visit(context, st, ptr::null_mut(), 5) };
}
extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}
/// Only cargo 2 has data at the station.
extern "C" fn station_cargo(st: *mut BaseStation, cargo: u8) -> *const StationCargoList {
    assert_eq!(st, station_shell());
    if cargo == 2 {
        StationCargoList::of(STATION_LIST.get())
    } else {
        ptr::null()
    }
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    (from == 0).then(|| VehicleRef::of(VEHICLE.get()))
}
#[expect(unsafe_code, reason = "implements the unsafe resolver slot")]
unsafe extern "C" fn vehicle_index(_: *mut VehicleRecord) -> u32 {
    0
}
#[expect(unsafe_code, reason = "implements the unsafe resolver slot")]
unsafe extern "C" fn vehicle_cargo(_: *mut VehicleRecord) -> *const VehicleCargoList {
    VehicleCargoList::of(VEHICLE_LIST.get())
}

/// A packet as an old save loads it, in no vehicle: its first station, source tile, count and
/// periods.
fn loaded_packet(first_station: u16, source_xy: u32, count: u16, periods: u16) -> *mut CargoPacket {
    assert!(CARGOPACKET_POOL.can_allocate(1));
    CARGOPACKET_POOL.allocate(&crate::test_tables::SHARED, |index| CargoPacket {
        first_station,
        source_xy,
        count,
        periods_in_transit: periods,
        ..CargoPacket::new(index)
    })
}

/// A packet after the conversion: its source tile, first station and travelled vector.
type Converted = (u32, u16, (i16, i16));

/// Run `AfterLoad` for a save of `version` on a vehicle at (3, 4) with two packets, the first
/// from station 5 and with no source tile, the second from the waypoint 6 and tile (1, 2); and
/// on station 5 at (10, 20) with two, from the missing station 9 and tile (12, 25), and from
/// station 5 and its own tile. The lists' cached fields are what an old save leaves: none but
/// a reserved vehicle unit.
#[expect(
    unsafe_code,
    reason = "builds and frees the lists, the packets and the vehicle"
)]
fn converted(_: &Packets, version: SaveLoadVersion) -> ([Converted; 4], [(u32, u64); 2], [u32; 4]) {
    let codec = TestCodec::new(version);
    let _map = TestMap::new(6, 6);
    crate::base_station_base::testing::set_xy(|st| {
        assert_eq!(st, station_shell().cast_const());
        STATION_XY
    });
    let vehicle = VehicleRecord::new(ptr::null_mut(), crate::vehicle_type::VehicleType::VEH_TRAIN);
    write_field!(vehicle, tile, VEHICLE_TILE);
    VEHICLE.set(vehicle);
    VEHICLE_LIST.set(list(true));
    STATION_LIST.set(list(false));

    let resolver = leak(crate::newgrf_station::Services::cargo_fixture(
        ptr::null(),
        station_cargo,
    ));
    let links = leak(crate::station_service::Links {
        station_resolver: resolver,
        vehicle_resolver: leak(crate::newgrf_vehicle::test_table_with_members(
            vehicle_index,
            vehicle_cargo,
        )),
        ..crate::test_tables::STATION_LINKS
    });
    CATCHMENT.set(leak(crate::station::CatchmentServices {
        station_if_valid,
        visits: leak(crate::vehicle::visits::Services {
            links,
            ..crate::test_tables::VISITS
        }),
        ..crate::test_tables::CATCHMENT
    }));
    let shared = crate::services::Services {
        for_each_station,
        map: crate::map_func::fixture::statics(),
        station_catchment,
        vehicle_next,
        ..crate::test_tables::SHARED
    };

    let made = [
        loaded_packet(5, INVALID, 2, 3),
        loaded_packet(6, tile(1, 2).base(), 4, 5),
        loaded_packet(9, tile(12, 25).base(), 7, 1),
        loaded_packet(5, STATION_XY.base(), 8, 2),
    ];
    // SAFETY: The live lists and packets created above, freed once at the end.
    unsafe {
        let (vehicle_list, station_list) = (VEHICLE_LIST.get(), STATION_LIST.get());
        for cp in &made[..2] {
            openttd_rust_cargo_list_insert(vehicle_list, 0, *cp);
        }
        for cp in &made[2..] {
            openttd_rust_cargo_list_insert(station_list, 30, *cp);
        }
        (*vehicle_list).fields.action_counts = [0, 0, 0, 1];

        after_load(&shared);

        let packets = made.map(|cp| {
            let cp = *cp;
            (
                cp.source_xy,
                cp.first_station,
                (cp.travelled_x, cp.travelled_y),
            )
        });
        // NOSAVE: whether each is in a vehicle, in an asserting build.
        if crate::services_assert::asserting() {
            assert_eq!(made.map(|cp| (*cp).in_vehicle), [1, 1, 0, 0]);
        }
        let caches = [vehicle_list, station_list].map(|l| {
            let fields = (*l).fields;
            (fields.count, fields.cargo_periods_in_transit)
        });
        let actions = (*vehicle_list).fields.action_counts;
        openttd_rust_cargo_list_destroy(vehicle_list);
        openttd_rust_cargo_list_destroy(station_list);
        VehicleRecord::delete(vehicle);
        drop(codec);
        (packets, caches, actions)
    }
}

/// `CargoPacket::AfterLoad` at the last version of each of its branches, on the packets and
/// lists `converted` makes. The expected values are worked from `saveload/cargopacket_sl.cpp`.
#[test]
fn after_load_converts_at_each_version_gate() {
    const GONE: u16 = StationID::Invalid.base();
    let pool = packets();
    let tile = |x, y| tile(x, y).base();
    let keep = |count: u32| {
        let mut actions = [0; 4];
        actions[usize::from(MoveToAction::MTA_KEEP.to_underlying())] = count;
        actions
    };
    let rebuilt = [(6, 26), (15, 23)];

    // 43: each source tile is its station's, or the vehicle's or station's own where there is
    // none; the lists' caches are already correct, and the vehicle keeps all it counts.
    assert_eq!(
        converted(&pool, SaveLoadVersion(43)),
        (
            [
                (tile(10, 20), 5, (10, 20)),
                (tile(3, 4), GONE, (3, 4)),
                (tile(10, 20), GONE, (0, 0)),
                (tile(10, 20), 5, (0, 0)),
            ],
            [(0, 0), (0, 0)],
            keep(0),
        )
    );
    // 119: the source tiles are the save's; a first station that is not a station, the
    // waypoint included, becomes invalid; the caches are rebuilt.
    let estimated = |waypoint, missing| {
        [
            (INVALID, 5, (0, 0)),
            (tile(1, 2), waypoint, (1, 2)),
            (tile(12, 25), missing, (2, 5)),
            (tile(10, 20), 5, (0, 0)),
        ]
    };
    assert_eq!(
        converted(&pool, SaveLoadVersion(119)),
        (estimated(GONE, GONE), rebuilt, keep(6))
    );
    // 180: the first stations are the save's.
    assert_eq!(
        converted(&pool, SaveLoadVersion(180)),
        (estimated(6, 9), rebuilt, keep(6))
    );
    // The version before SLV_CARGO_TRAVELLED: the designations are the save's too.
    assert_eq!(
        converted(&pool, SaveLoadVersion(318)),
        (estimated(6, 9), rebuilt, [0, 0, 0, 1])
    );
    // From SLV_CARGO_TRAVELLED on, only the caches are rebuilt.
    let mut saved = estimated(6, 9);
    for packet in &mut saved {
        packet.2 = (0, 0);
    }
    assert_eq!(
        converted(&pool, SaveLoadVersion::SLV_CARGO_TRAVELLED),
        (saved, rebuilt, [0, 0, 0, 1])
    );
}
