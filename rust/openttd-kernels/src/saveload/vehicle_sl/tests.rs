//! `VEHS` over a fixture vehicle pool, whose shells are the integers `index + 1` and whose
//! records come from the production constructor: the paths of the formats before
//! `SLV_PATH_CACHE_FORMAT`, and a cargo list through save, load and pointer fixing.

use super::super::chunks::RustChunkHandler;
use super::super::descriptor::StructHandler;
use super::super::test_codec::{
    CH_SPARSE_TABLE, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32, TestCodec, array, field, gamma,
};
use super::super::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadAction, SaveLoadVersion};
use super::{SL_VEHICLE_SHIP, VEHS, append_packet, road_path, ship_path};
use crate::cargo_storage::tests::{Packets, packets};
use crate::cargo_storage::{CargoList, CargoPacket};
use crate::cargopacket::CARGOPACKET_POOL;
use crate::orders::Leaves;
use crate::raw_field::{read_field, write_field};
use crate::services::{ByteSpan, Services};
use crate::station_type::StationID;
use crate::test_kit::{TestPool, leak};
use crate::tile_type::TileIndex;
use crate::track_type::Trackdir;
use crate::vehicle::VehicleRef;
use crate::vehicle::occupancy::fixture::{assert_tile_hash_empty, free_vehicle};
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::{OpenTTDVehicleShell, VehicleRecord};
use crate::vehicle_type::{VehicleID, VehicleType};
use std::cell::RefCell;
use std::ptr;

type Pool = TestPool<VehicleID, VehicleRecord, OpenTTDVehicleShell>;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static POOL: RefCell<Option<Pool>> = const { RefCell::new(None) };
}

/// `NewVehicleAt`: a production record at `index`.
#[expect(unsafe_code, reason = "writes the fresh record's index")]
pub(in super::super) extern "C" fn new_vehicle_at(
    kind: VehicleType,
    index: VehicleID,
) -> *mut VehicleRecord {
    let slot = index.base() as usize;
    let shell = ptr::without_provenance_mut(slot + 1);
    let record = VehicleRecord::new(shell, kind);
    write_field!(record, index, index);
    POOL.with_borrow_mut(|pool| {
        pool.as_mut()
            .expect("fixture pool")
            .insert(slot, shell, record);
    });
    record
}

/// The fixture pool's vehicle at `index`, if any.
pub(in super::super) fn vehicle(index: usize) -> Option<VehicleRef> {
    POOL.with_borrow(|pool| {
        let pool = pool.as_ref().expect("fixture pool");
        (index < pool.slots_len())
            .then(|| VehicleRef::of_nullable(pool.slot(index).record.cast()))
            .flatten()
    })
}

/// `Vehicle::Iterate(from)` of the fixture pool.
pub(in super::super) extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    let length = POOL.with_borrow(|pool| pool.as_ref().expect("fixture pool").slots_len());
    (from as usize..length).find_map(vehicle)
}

/// The vehicle and packet pools of one test; dropping it deletes the vehicles with the packets
/// they carry. It is made before the test's codec.
pub(in super::super) struct Vehicles {
    pub(in super::super) scheduler: &'static SchedulerServices,
    _packets: Packets,
}

impl Vehicles {
    pub(in super::super) fn new() -> Self {
        let packets = packets();
        let pool = Pool::new(VehicleID::End.base() as usize);
        let scheduler = leak(SchedulerServices {
            new_vehicle_at,
            pool: pool.descriptor_slot(),
            ..SchedulerServices::TEST_TABLE
        });
        POOL.set(Some(pool));
        Self {
            scheduler,
            _packets: packets,
        }
    }

    /// The codec's services over the fixture pool.
    pub(in super::super) fn services(&self, codec: &TestCodec) -> OpenTTDSaveLoadServices {
        OpenTTDSaveLoadServices {
            orders: leak(Leaves {
                scheduler: self.scheduler,
                ..crate::test_tables::ORDERS
            }),
            shared: leak(Services {
                sprite_groups: super::super::test_codec::test_sprite_groups,
                vehicle_next,
                ..crate::test_tables::SHARED
            }),
            ..codec.services()
        }
    }

    /// `delete v` of every vehicle, which `AfterLoadVehiclesPhase2` may have put in the hash.
    #[expect(unsafe_code, reason = "frees the fixture's records")]
    fn clear() {
        POOL.with_borrow_mut(|pool| {
            let pool = pool.as_mut().expect("fixture pool");
            for index in 0..pool.slots_len() {
                let record = pool.slot(index).record;
                if !record.is_null() {
                    // SAFETY: The fixture's own record, which nothing reaches any more; its
                    // `_packets` holds `GLOBAL_LOCK`, which serializes the hash.
                    unsafe { free_vehicle(record.cast()) };
                }
            }
            pool.clear();
        });
        assert_tile_hash_empty();
    }
}

impl Drop for Vehicles {
    fn drop(&mut self) {
        Self::clear();
        POOL.take();
    }
}

/// A file type with the length field of a list.
const LIST: u8 = 0x10;

/// The `VEHS` header of a file whose rows hold the type and the struct `name` of `fields`.
fn header(name: &[u8], fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut header = [field(FILE_U8, b"type"), field(FILE_STRUCT, name), vec![0]].concat();
    for &(file_type, name) in fields {
        header.extend(field(file_type, name));
    }
    header.push(0);
    header
}

/// The start of a row: its index, its type and the mark of a present struct.
fn row(index: usize, kind: VehicleType) -> Vec<u8> {
    [gamma(index), vec![kind.to_underlying(), 1]].concat()
}

/// From `SLV_ROADVEH_PATH_CACHE` to `SLV_PATH_CACHE_FORMAT` a road vehicle's trackdirs and tiles
/// are two vectors, taken from the front. The path holds them from the back; vectors of
/// different sizes leave it empty, and the next vehicle's own vectors replace them.
#[test]
#[expect(unsafe_code, reason = "reads the loaded vehicles' paths")]
fn road_path_vectors_load_reversed_and_unequal_ones_are_ignored() {
    let vehicles = Vehicles::new();
    let codec = TestCodec::new(SaveLoadVersion(345));
    let header = header(
        b"roadveh",
        &[
            (FILE_U8 | LIST, b"path.td"),
            (FILE_U32 | LIST, b"path.tile"),
        ],
    );
    let path = |index, trackdirs: &[u8], tiles: &[u32]| {
        let mut row = row(index, VehicleType::VEH_ROAD);
        row.extend(gamma(trackdirs.len()));
        row.extend(trackdirs);
        row.extend(gamma(tiles.len()));
        row.extend(tiles.iter().flat_map(|tile| tile.to_be_bytes()));
        row
    };
    let rows = [
        path(2, &[1, 2, 3], &[10, 11, 70_000]),
        path(5, &[1, 2], &[10]),
        path(6, &[8], &[12]),
    ];
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let loaded = TestCodec::load_with(
        &vehicles.services(&codec),
        &VEHS,
        &array(CH_SPARSE_TABLE, Some(&header), &rows),
    );
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let path = |index| -> Vec<(u8, u32)> {
        // SAFETY: A live road vehicle's path, which nothing changes while it is read.
        unsafe { &*road_path(vehicle(index).expect("loaded vehicle")) }
            .iter()
            .map(|element| (element.trackdir, element.tile))
            .collect()
    };
    assert_eq!(path(2), [(3, 70_000), (2, 11), (1, 10)]);
    assert_eq!(path(5), []);
    assert_eq!(path(6), [(8, 12)]);
}

/// From `SLV_SHIP_PATH_CACHE` to `SLV_PATH_CACHE_FORMAT` a ship's trackdirs load reversed. An
/// older save has none, and its ship gets those of the last ship that had them, as in the
/// original, whose vector is a static that only a present field replaces.
#[test]
#[expect(unsafe_code, reason = "reads the loaded vehicles' paths")]
fn ship_path_vector_loads_reversed_and_stays_for_older_saves() {
    let vehicles = Vehicles::new();
    let mut codec = TestCodec::new(SaveLoadVersion(345));
    let services = vehicles.services(&codec);
    let row = [
        row(3, VehicleType::VEH_SHIP),
        gamma(3),
        vec![0, 9, 13], // TRACKDIR_X_NE, TRACKDIR_Y_NW and TRACKDIR_RIGHT_N
    ]
    .concat();
    let header = header(b"ship", &[(FILE_U8 | LIST, b"path")]);
    let bytes = array(CH_SPARSE_TABLE, Some(&header), &[&row]);
    assert_eq!(
        TestCodec::load_with(&services, &VEHS, &bytes).status,
        Ok(())
    );
    let path = |v| -> Vec<u8> {
        // SAFETY: A live ship's path, which nothing changes while it is read.
        unsafe { &*ship_path(v) }
            .iter()
            .map(|trackdir| Trackdir::to_underlying(*trackdir))
            .collect()
    };
    assert_eq!(path(vehicle(3).expect("loaded ship")), [13, 9, 0]);

    codec.set_version(SaveLoadVersion(202));
    let older = new_vehicle_at(VehicleType::VEH_SHIP, VehicleID::from_base(4));
    SL_VEHICLE_SHIP.load_description().set(Vec::new());
    let loaded = TestCodec::read_with(&services, SaveLoadAction::SLA_LOAD, &[], |services| {
        SL_VEHICLE_SHIP.load(services, older.cast())
    });
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(path(VehicleRef::of(older)), [13, 9, 0]);
}

/// A ship's path saves and loads element by element in the current format, each load changing
/// only its own element. The trackdirs are those of the native path case this replaces.
#[test]
#[expect(unsafe_code, reason = "fills and reads the fixture ship's path")]
fn a_ship_path_saves_and_loads_element_by_element() {
    let vehicles = Vehicles::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let services = vehicles.services(&codec);
    let expected = [Trackdir::INVALID_TRACKDIR, Trackdir::from_underlying(13)];
    let made = VehicleRef::of(new_vehicle_at(
        VehicleType::VEH_SHIP,
        VehicleID::from_base(2),
    ));
    // SAFETY: The live ship's path, which nothing else reaches.
    unsafe { (*ship_path(made)).extend(expected) };

    let (status, bytes) = TestCodec::save_with(&services, &VEHS);
    assert_eq!(status, Ok(()));
    Vehicles::clear();
    let loaded = TestCodec::load_with(&services, &VEHS, &bytes[4..]);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    // SAFETY: The loaded ship's path, which nothing changes while it is compared.
    let path = unsafe { &*ship_path(vehicle(2).expect("loaded ship")) };
    assert_eq!(*path, expected);
}

/// A chunk that ends inside a vehicle's struct fails the load, and the vehicle keeps the members
/// and the path elements read before the end, as the original's loads in place leave them.
#[test]
#[expect(unsafe_code, reason = "reads the loaded vehicles' states and path")]
fn a_failed_load_keeps_what_it_read() {
    /// Load the one row `row`, cut off after its last byte.
    fn load_cut(header: &[u8], row: &[u8]) -> Vehicles {
        let vehicles = Vehicles::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        // The row's length counts ten bytes that the file does not hold.
        let whole = [row, &[0; 10]].concat();
        let bytes = array(CH_SPARSE_TABLE, Some(header), &[&whole]);
        let cut = &bytes[..bytes.len() - 11];
        let loaded = TestCodec::load_with(&vehicles.services(&codec), &VEHS, cut);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        vehicles
    }

    let fields: [(u8, &[u8]); 2] = [
        (FILE_U16, b"animation_state"),
        (FILE_U8, b"animation_substate"),
    ];
    let mut effect = row(1, VehicleType::VEH_EFFECT);
    effect.extend([0, 31]);
    let vehicles = load_cut(&header(b"effect", &fields), &effect);
    let state = vehicle(1).expect("loaded vehicle").effect();
    assert_eq!(read_field!(state, animation_state), 31);
    assert_eq!(read_field!(state, animation_substate), 0);
    drop(vehicles);

    let mut header = header(b"roadveh", &[(FILE_U8, b"state"), (FILE_STRUCT, b"path")]);
    header.extend(field(FILE_U8, b"trackdir"));
    header.extend(field(FILE_U32, b"tile"));
    header.push(0);
    let mut road = row(1, VehicleType::VEH_ROAD);
    road.push(7);
    road.extend(gamma(2));
    road.extend([1, 0, 0, 0, 17, 9]); // One element and the next one's trackdir.
    let _vehicles = load_cut(&header, &road);
    let v = vehicle(1).expect("loaded vehicle");
    assert_eq!(read_field!(v.road(), fields.state), 7);
    // SAFETY: The loaded vehicle's path, which nothing changes while it is read.
    let path: Vec<_> = unsafe { &*road_path(v) }
        .iter()
        .map(|element| (element.trackdir, element.tile))
        .collect();
    assert_eq!(path, [(1, 17), (9, TileIndex::INVALID_TILE.base())]);
}

/// The packets of `v`'s list, in order.
#[expect(unsafe_code, reason = "reads the live vehicle's list")]
fn list_packets(v: VehicleRef) -> Vec<*mut CargoPacket> {
    // SAFETY: The live vehicle's list, which nothing changes while it is read.
    unsafe { &*v.cargo() }.packets().collect()
}

/// `v->cargo.action_counts`.
#[expect(unsafe_code, reason = "reads the live vehicle's list")]
fn action_counts(v: VehicleRef) -> [u32; 4] {
    // SAFETY: As `list_packets`.
    unsafe { (*v.cargo().cast::<CargoList>()).fields.action_counts }
}

/// A saved vehicle's packets and action counts load in their order: the packets as reference
/// numbers, which pointer fixing resolves. Saving and fixing leave the rest of the list and
/// the name alone.
#[test]
#[expect(unsafe_code, reason = "edits the fixture vehicle's list")]
fn a_cargo_list_survives_save_load_and_pointer_fixing() {
    let vehicles = Vehicles::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let services = vehicles.services(&codec);
    let v = VehicleRef::of(new_vehicle_at(
        VehicleType::VEH_TRAIN,
        VehicleID::from_base(7),
    ));
    v.set_name(ByteSpan::of(b"Mallard"));
    // Packets of three origins, which do not merge, in the pool's slots 0 to 2.
    let made: Vec<_> = [3_u16, 5, 7]
        .into_iter()
        .map(|station| {
            assert!(CARGOPACKET_POOL.can_allocate(1));
            let cp = CargoPacket::create_loaded(
                &crate::test_tables::SHARED,
                station,
                1,
                StationID::from_base(station),
                TileIndex::from_base(u32::from(station)),
                0,
            );
            append_packet(v, cp);
            cp
        })
        .collect();
    assert_eq!(list_packets(v), made);
    // SAFETY: The live vehicle's list, which nothing else reaches.
    unsafe { (*v.cargo().cast::<CargoList>()).fields.action_counts = [1, 2, 8, 4] };

    let (status, bytes) = TestCodec::save_with(&services, &VEHS);
    assert_eq!(status, Ok(()));
    assert_eq!(list_packets(v), made, "a save changes no list");

    // SAFETY: As above; the packets stay in their pool.
    unsafe { (*v.cargo().cast::<CargoList>()).on_clean_pool() };
    Vehicles::clear();
    let loaded = TestCodec::load_with(&services, &VEHS, &bytes[4..]);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let v = vehicle(7).expect("loaded vehicle");
    let references: Vec<_> = list_packets(v).iter().map(|cp| cp.addr()).collect();
    assert_eq!(references, [1, 2, 3]);

    let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
        VEHS.fix_pointers(services)
    });
    assert_eq!(fixed.status, Ok(()));
    assert_eq!(list_packets(v), made);
    assert_eq!(action_counts(v), [1, 2, 8, 4]);
    // SAFETY: The live record's name, which nothing changes while it is compared.
    assert_eq!(unsafe { v.name().bytes() }, b"Mallard");
}
