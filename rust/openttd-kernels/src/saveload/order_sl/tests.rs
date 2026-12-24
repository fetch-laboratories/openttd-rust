//! Tests of `order_sl.rs`: `BKOR`, `ORDR` and `ORDL` decoded through the codec, and the `orders`
//! struct list's load description replaced by each header.
//!
//! The fixture is an order list pool whose shells are the integers `index + 1`, each with a
//! record from the production constructor, and the orders table over it; the old order pool
//! is the production static, emptied by each test under the codec's lock.

use super::super::chunks::RustChunkHandler;
use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32, TestCodec, array, field, gamma,
    riff,
};
use super::super::{
    OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadVersion, SavegameType, Status,
};
use super::{BKOR, ORDL, ORDR, clear_old_orders, get_old_order};
use crate::group_type::GroupID;
use crate::order_type::OrderStopLocation;
use crate::order_type::{DestinationID, OrderListID, OrderType};
use crate::orders::tests::{TestBackups, consist, leaves, push, set_network, share, vehicle};
use crate::orders::{
    Leaves, NativeOrderList, OldOrderSaveLoadItem, Order, OrderList, OrderListRef,
    openttd_rust_backup_create, openttd_rust_order_list_delete, openttd_rust_order_list_new,
};
use crate::test_kit::TestPool;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleType;
use std::cell::RefCell;
use std::ptr;

type Pool = TestPool<OrderListID, OrderList, NativeOrderList>;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static POOL: RefCell<Option<Pool>> = const { RefCell::new(None) };
}

/// `new (OrderListID(index)) OrderList()`: a production record at `index`, whose shell is the
/// integer `index + 1`.
#[expect(unsafe_code, reason = "names the fresh record's shell")]
extern "C" fn allocate_list_at(index: u16) -> *mut OrderList {
    let record = openttd_rust_order_list_new();
    let shell = ptr::without_provenance_mut::<NativeOrderList>(usize::from(index) + 1);
    // SAFETY: The fresh record, which nothing else reaches yet.
    unsafe { (*record).shell = shell };
    POOL.with_borrow_mut(|pool| {
        pool.as_mut()
            .expect("fixture pool")
            .insert(usize::from(index), shell, record);
    });
    record
}

/// The order list pool of one test and the orders table over it; dropping it frees the
/// records.
struct Lists {
    table: Box<Leaves>,
}

impl Lists {
    fn new() -> Self {
        let pool = Pool::new(usize::from(OrderListID::End.base()));
        let slot = pool.descriptor_slot();
        POOL.set(Some(pool));
        Self {
            table: Box::new(Leaves {
                allocate_list_at,
                pool: slot,
                ..Leaves::TEST_TABLE
            }),
        }
    }

    /// The codec's services with this table.
    fn services(&self, codec: &TestCodec) -> OpenTTDSaveLoadServices {
        OpenTTDSaveLoadServices {
            orders: &raw const *self.table,
            ..codec.services()
        }
    }
}

/// The live list at `index`, if any.
fn live_list(index: usize) -> Option<OrderListRef> {
    POOL.with_borrow(|pool| {
        let slot = pool.as_ref().expect("fixture pool").slot(index);
        (!slot.record.is_null()).then(|| OrderListRef::of(slot.record.cast()))
    })
}

/// The indices of the live lists.
fn live_indices() -> Vec<usize> {
    POOL.with_borrow(|pool| {
        let pool = pool.as_ref().expect("fixture pool");
        (0..pool.slots_len())
            .filter(|&index| !pool.slot(index).shell.is_null())
            .collect()
    })
}

/// The destination of each order of the list at `index`.
fn destinations(index: usize) -> Vec<u16> {
    let list = live_list(index).expect("live list");
    (0..list.len())
        .map(|i| list.order(i).view().get_destination().base())
        .collect()
}

impl Drop for Lists {
    #[expect(unsafe_code, reason = "frees the fixture's records")]
    fn drop(&mut self) {
        let pool = POOL.take().expect("fixture pool");
        for index in 0..pool.slots_len() {
            let record = pool.slot(index).record;
            if !record.is_null() {
                // SAFETY: The fixture's own record, which nothing reaches any more.
                unsafe { openttd_rust_order_list_delete(record.cast()) };
            }
        }
    }
}

/// `ChunkHandler::FixPointers` of `handler` with `services`.
fn fix_pointers(services: &OpenTTDSaveLoadServices, handler: &dyn RustChunkHandler) -> Status {
    TestCodec::read_with(services, SaveLoadAction::SLA_PTRS, &[], |services| {
        handler.fix_pointers(services)
    })
    .status
}

/// The staged old order at one-based `ref_index`: its type, flags, destination and next.
#[expect(unsafe_code, reason = "reads a staged old order")]
fn old_order(ref_index: usize) -> (u8, u8, u16, u32) {
    let item = get_old_order(ref_index);
    // SAFETY: A staged item; the test's codec lock serializes the old order pool.
    let OldOrderSaveLoadItem { next, order, .. } = unsafe { *item };
    (order.r#type, order.flags, order.dest, next)
}

/// The number of staged old orders.
#[expect(unsafe_code, reason = "reads the old order pool's length")]
fn old_order_count() -> usize {
    // SAFETY: As `old_order`.
    unsafe { (*super::OLD_ORDER_SAVELOAD_POOL.get()).length }
}

/// The `ORDL` table header of the current version, with the `orders` struct's fields in
/// `fields`' order.
fn ordl_header(fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut header = [field(FILE_STRUCT, b"orders"), vec![0]].concat();
    for &(file_type, name) in fields {
        header.extend(field(file_type, name));
    }
    header.push(0);
    header
}

/// The `orders` struct's fields in `SlOrders::description`'s order.
const ORDER_FIELDS: [(u8, &[u8]); 7] = [
    (FILE_U8, b"type"),
    (FILE_U8, b"flags"),
    (FILE_U16, b"dest"),
    (FILE_U8, b"refit_cargo"),
    (FILE_U16, b"wait_time"),
    (FILE_U16, b"travel_time"),
    (FILE_U16, b"max_speed"),
];

/// `ORDL`'s load narrows a row's `int` index to the `uint16_t` of `OrderListID` before the
/// pool sees it, then refuses an index at `OrderListID::End` and a repeated index with the
/// pool's messages; the lists loaded before an error stay.
#[test]
fn ordl_load_narrows_the_index_and_refuses_the_pools_errors() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let header = ordl_header(&ORDER_FIELDS);
    let empty_list = gamma(0);
    // Rows at `indices`, each an empty list, after the empty elements of the gaps.
    let chunk = |indices: &[usize]| {
        let mut rows: Vec<&[u8]> = Vec::new();
        let mut next = 0;
        for &index in indices {
            rows.extend(std::iter::repeat_n(&[][..], index - next));
            rows.push(&empty_list);
            next = index + 1;
        }
        array(CH_TABLE, Some(&header), &rows)
    };

    let lists = Lists::new();
    let loaded = TestCodec::load_with(&lists.services(&codec), &ORDL, &chunk(&[0, 1, 0x1_0005]));
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(live_indices(), [0, 1, 5]);
    drop(lists);

    let lists = Lists::new();
    let loaded = TestCodec::load_with(&lists.services(&codec), &ORDL, &chunk(&[0, 64000]));
    assert!(loaded.status.is_err());
    assert_eq!(loaded.error, b"OrderList index 64000 out of range (64000)");
    assert_eq!(live_indices(), [0]);
    drop(lists);

    let lists = Lists::new();
    let loaded = TestCodec::load_with(&lists.services(&codec), &ORDL, &chunk(&[0, 0x1_0000]));
    assert!(loaded.status.is_err());
    assert_eq!(loaded.error, b"OrderList index 0 already in use");
    assert_eq!(live_indices(), [0]);
}

/// `ORDR` in its three forms: orders packed in 16 bits before version 5, read byte for byte
/// in version 0 and big-endian after it, and in 32 bits before 5.2, each followed by the
/// `next` links, set on the item before each order that is not `OT_NOTHING`; and the rows
/// of a version before table headers through the compat table, `next` as saved.
#[test]
#[expect(unsafe_code, reason = "reads a staged old order")]
fn ordr_loads_its_three_forms_into_the_old_order_pool() {
    // Type 1 to 3, flags 0 or 1, the orders 3, nothing, 5 and 7.
    let packed16: [u16; 4] = [0x0301, 0x0000, 0x0512, 0x0703];
    let mut codec = TestCodec::new(SaveLoadVersion(0));
    let expected = [(1, 0, 3, 0), (0, 0, 0, 3), (2, 1, 5, 4), (3, 0, 7, 0)];
    for (version, bytes) in [
        (0, packed16.map(u16::to_ne_bytes).concat()),
        (4, packed16.map(u16::to_be_bytes).concat()),
    ] {
        codec.set_version(SaveLoadVersion(version));
        clear_old_orders();
        let loaded = codec.load(&ORDR, &riff(&bytes));
        assert_eq!(loaded.status, Ok(()), "version {version}");
        assert_eq!(old_order_count(), 4, "version {version}");
        for (i, &order) in expected.iter().enumerate() {
            assert_eq!(old_order(i + 1), order, "version {version} item {i}");
        }
    }

    // Type, flags, then the destination, from bit 16.
    let packed32: [u32; 3] = [0x0009_0101, 0x000A_0102, 0x0000_0000];
    codec.set_version(SaveLoadVersion(5));
    clear_old_orders();
    let loaded = codec.load(&ORDR, &riff(&packed32.map(u32::to_be_bytes).concat()));
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(old_order_count(), 3);
    // A valid second item gives the first `next` 2; the first item has no predecessor.
    assert_eq!(old_order(1), (1, 1, 9, 2));
    assert_eq!(old_order(2), (2, 1, 10, 0));
    assert_eq!(old_order(3), (0, 0, 0, 0));

    // Version 200: `next` in 32 bits, the refit cargo and times; no null bytes.
    codec.set_version(SaveLoadVersion(200));
    clear_old_orders();
    let row = |r#type: u8, dest: u16, next: u32| -> Vec<u8> {
        [
            vec![r#type, 0],
            dest.to_be_bytes().to_vec(),
            next.to_be_bytes().to_vec(),
            vec![0xFE],
            7u16.to_be_bytes().to_vec(),
            8u16.to_be_bytes().to_vec(),
            9u16.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let (first, second) = (row(1, 20, 2), row(2, 30, 0));
    let loaded = codec.load(&ORDR, &array(CH_ARRAY, None, &[&first, &[], &second]));
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(old_order_count(), 3);
    assert_eq!(old_order(1), (1, 0, 20, 2));
    assert_eq!(old_order(2), (0, 0, 0, 0));
    assert_eq!(old_order(3), (2, 0, 30, 0));
    // SAFETY: As `old_order`.
    let order = unsafe { (*get_old_order(3)).order };
    assert_eq!(
        (
            order.refit_cargo,
            order.wait_time,
            order.travel_time,
            order.max_speed
        ),
        (0xFE, 7, 8, 9)
    );
    clear_old_orders();
}

/// `ORDL` before `SLV_ORDERS_OWNED_BY_ORDERLIST`: `first` lands in the record's
/// `old_order_index`, and pointer fixing collects the staged orders along `first` and each
/// `next`, in chain order rather than index order, stopping at reference 0; a list whose
/// `first` is 0 stays empty.
#[test]
fn ordl_before_owned_orders_collects_the_old_order_chain() {
    let codec = TestCodec::new(SaveLoadVersion(200));
    clear_old_orders();
    let row = |dest: u16, next: u32| -> Vec<u8> {
        [
            vec![1, 0],
            dest.to_be_bytes().to_vec(),
            next.to_be_bytes().to_vec(),
            vec![0xFF],
            0u16.to_be_bytes().to_vec(),
            0u16.to_be_bytes().to_vec(),
            0xFFFFu16.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let (one, two, three) = (row(10, 3), row(20, 0), row(30, 2));
    let loaded = codec.load(&ORDR, &array(CH_ARRAY, None, &[&one, &two, &three]));
    assert_eq!(loaded.status, Ok(()));

    let lists = Lists::new();
    let services = lists.services(&codec);
    let (chained, empty) = (1u32.to_be_bytes(), 0u32.to_be_bytes());
    let loaded = TestCodec::load_with(
        &services,
        &ORDL,
        &array(CH_ARRAY, None, &[&chained, &empty]),
    );
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(live_indices(), [0, 1]);
    assert_eq!(live_list(0).unwrap().old_order_index(), 1);
    assert_eq!(live_list(1).unwrap().old_order_index(), 0);
    assert_eq!(destinations(0), Vec::<u16>::new());

    assert_eq!(fix_pointers(&services, &ORDL), Ok(()));
    assert_eq!(destinations(0), [10, 30, 20]);
    assert_eq!(destinations(1), Vec::<u16>::new());
    let first = live_list(0).unwrap().order(0).view();
    assert!(first.equals(Order::new(1, 0, DestinationID::from_base(10)).view()));
    drop(lists);
    clear_old_orders();
}

/// Each `ORDL` header replaces the `orders` struct's load description: two loads whose
/// headers list the struct's fields in different orders each decode their own rows.
#[test]
fn each_ordl_header_replaces_the_orders_load_description() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    // `dest`, `type`, `flags`, then the rest.
    let reordered = [
        ORDER_FIELDS[2],
        ORDER_FIELDS[0],
        ORDER_FIELDS[1],
        ORDER_FIELDS[3],
        ORDER_FIELDS[4],
        ORDER_FIELDS[5],
        ORDER_FIELDS[6],
    ];
    let order_bytes = |fields: &[(u8, &[u8])], r#type: u8, dest: u16| -> Vec<u8> {
        let mut bytes = Vec::new();
        for &(_, name) in fields {
            match name {
                b"type" => bytes.push(r#type),
                b"flags" => bytes.push(0),
                b"refit_cargo" => bytes.push(0xFF),
                b"dest" => bytes.extend(dest.to_be_bytes()),
                b"max_speed" => bytes.extend(0xFFFFu16.to_be_bytes()),
                _ => bytes.extend(0u16.to_be_bytes()),
            }
        }
        bytes
    };
    for (fields, dest) in [(&ORDER_FIELDS, 0x0102), (&reordered, 0x0304)] {
        let lists = Lists::new();
        let row = [
            gamma(2),
            order_bytes(fields, 1, dest),
            order_bytes(fields, 6, dest + 1),
        ]
        .concat();
        let header = ordl_header(fields);
        let loaded = TestCodec::load_with(
            &lists.services(&codec),
            &ORDL,
            &array(CH_TABLE, Some(&header), &[&row]),
        );
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(destinations(0), [dest, dest + 1]);
        let list = live_list(0).unwrap();
        assert!(
            list.order(0)
                .view()
                .equals(Order::new(1, 0, DestinationID::from_base(dest)).view())
        );
        assert!(
            list.order(1)
                .view()
                .equals(Order::new(6, 0, DestinationID::from_base(dest + 1)).view())
        );
    }
}

/// `UnpackOldOrder`: a TTD(Patch) order packed as `OT_NOTHING` with a nonzero flags or
/// destination becomes `OT_DUMMY`, keeping the destination; the zero sentinel stays `OT_NOTHING`, and any other
/// packed order unpacks as `UnpackVersion4Order` does.
#[test]
fn unpack_old_order_makes_invalid_nothing_orders_dummies() {
    let fields = |o: Order| (o.r#type, o.flags, o.dest);
    let dummy = OrderType::OT_DUMMY.to_underlying();
    assert_eq!(fields(super::unpack_old_order(0x0000)), (0, 0, 0));
    // `MakeDummy` writes the type and flags and keeps the destination.
    assert_eq!(fields(super::unpack_old_order(0x0010)), (dummy, 0, 0));
    assert_eq!(fields(super::unpack_old_order(0x0500)), (dummy, 0, 5));
    assert_eq!(fields(super::unpack_old_order(0x0512)), (2, 1, 5));
}

/// A `BKOR` chunk of the current version whose table holds only `user`: a row for each of
/// `rows`' indices and users, after the empty elements of the gaps.
fn bkor_chunk(rows: &[(usize, u32)]) -> Vec<u8> {
    let header = [field(FILE_U32, b"user"), vec![0]].concat();
    let mut elements = Vec::new();
    for &(index, user) in rows {
        elements.resize(index, Vec::new());
        elements.push(user.to_be_bytes().to_vec());
    }
    let elements: Vec<&[u8]> = elements.iter().map(Vec::as_slice).collect();
    array(CH_TABLE, Some(&header), &elements)
}

/// The slot, `index` member and user of each live backup.
fn live_backups(backups: &TestBackups) -> Vec<(usize, u8, u32)> {
    backups
        .live()
        .iter()
        .map(|&(slot, _)| {
            let ob = backups.at(slot);
            (slot, ob.index.base(), ob.user)
        })
        .collect()
}

/// `BKOR`'s load narrows a row's `int` index to the `uint8_t` of `OrderBackupID` before the
/// pool sees it, then refuses an index at `OrderBackupID::End` and a repeated index with the
/// pool's messages; the backups loaded before an error stay. A loaded backup's `index` is 0
/// in whatever slot it sits; one `Backup` makes has its slot's index.
#[test]
fn bkor_load_narrows_the_index_and_refuses_the_pools_errors() {
    for (rows, error, live) in [
        (
            &[(0, 7), (1, 8), (0x105, 9)][..],
            &b""[..],
            &[(0, 0, 7), (1, 0, 8), (5, 0, 9)][..],
        ),
        (
            &[(0, 7), (255, 8)],
            b"BackupOrder index 255 out of range (255)",
            &[(0, 0, 7)],
        ),
        (
            &[(0, 7), (0x100, 8)],
            b"BackupOrder index 0 already in use",
            &[(0, 0, 7)],
        ),
    ] {
        let backups = TestBackups::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = codec.load(&BKOR, &bkor_chunk(rows));
        assert_eq!(loaded.status.is_ok(), error.is_empty());
        assert_eq!(loaded.error, error);
        assert_eq!(live_backups(&backups), live);
    }

    let backups = TestBackups::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    assert_eq!(codec.load(&BKOR, &bkor_chunk(&[(0, 7)])).status, Ok(()));
    let fixture = leaves();
    openttd_rust_backup_create(vehicle(0, VehicleType::VEH_ROAD), 8, fixture.leaves);
    assert_eq!(live_backups(&backups), [(0, 0, 7), (1, 1, 8)]);
}

/// `BKOR` of version 179: the compat table skips the two bytes that stood for `clone`, the
/// service interval narrows from four bytes, the vehicle flags widen from one, and `orders`
/// is the reference of the first staged old order, whose chain pointer fixing moves into the
/// backup; a backup whose reference is 0 stays empty.
#[test]
fn bkor_before_version_180_reads_the_old_fields_and_order_chain() {
    let backups = TestBackups::new();
    let codec = TestCodec::new(SaveLoadVersion(179));
    clear_old_orders();
    let order = |dest: u16, next: u32| -> Vec<u8> {
        [
            vec![1, 0],
            dest.to_be_bytes().to_vec(),
            next.to_be_bytes().to_vec(),
            vec![0xFF, 0], // the refit cargo and its dropped subtype
            0u16.to_be_bytes().to_vec(),
            0u16.to_be_bytes().to_vec(),
            0xFFFFu16.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let (one, two, three) = (order(10, 3), order(20, 0), order(30, 2));
    let loaded = codec.load(&ORDR, &array(CH_ARRAY, None, &[&one, &two, &three]));
    assert_eq!(loaded.status, Ok(()));

    let backup = |user: u32, orders: u32| -> Vec<u8> {
        [
            user.to_be_bytes().to_vec(),
            0x1234u32.to_be_bytes().to_vec(),
            0x0506u16.to_be_bytes().to_vec(),
            0xABCD_0096u32.to_be_bytes().to_vec(),
            gamma(2),
            b"No".to_vec(),
            vec![0xEE, 0xEE],
            vec![3, 4],
            500u32.to_be_bytes().to_vec(),
            (-6i32).to_be_bytes().to_vec(),
            700i32.to_be_bytes().to_vec(),
            vec![0x88],
            orders.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let (chained, empty) = (backup(1, 1), backup(2, 0));
    let loaded = codec.load(&BKOR, &array(CH_ARRAY, None, &[&chained, &empty]));
    assert_eq!(loaded.status, Ok(()));
    let ob = backups.at(0);
    assert_eq!(
        (ob.user, ob.tile, ob.group, ob.old_order_index),
        (
            1,
            TileIndex::from_base(0x1234),
            GroupID::from_base(0x0506),
            1
        )
    );
    assert_eq!(ob.name, b"No");
    assert!(ob.clone.is_null());
    let c = &ob.consist;
    assert_eq!((c.service_interval, c.vehicle_flags), (0x96, 0x88));
    assert_eq!((c.cur_real_order_index, c.cur_implicit_order_index), (3, 4));
    assert_eq!(
        (c.current_order_time, c.lateness_counter, c.timetable_start),
        (500, -6, 700)
    );
    assert_eq!(ob.orders.length, 0);

    assert_eq!(fix_pointers(&codec.services(), &BKOR), Ok(()));
    assert_eq!(backup_destinations(&backups, 0), [10, 30, 20]);
    assert_eq!(backup_destinations(&backups, 1), Vec::<u16>::new());
    clear_old_orders();
}

/// The destination of each order of the backup in `slot`.
#[expect(unsafe_code, reason = "reads a live backup's orders")]
fn backup_destinations(backups: &TestBackups, slot: usize) -> Vec<u16> {
    let orders = &backups.at(slot).orders;
    (0..orders.length)
        // SAFETY: An index below the length names a live stored order.
        .map(|i| unsafe { (*orders.data.add(i)).dest })
        .collect()
}

/// `BKOR`'s save writes the header alone unless the game is a network server, whose rows
/// decode back to the backups `Backup` made: one with its orders and name, one that shares its
/// orders with another vehicle. A loaded backup is written under its `index` 0, not its slot.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's live consist")]
fn bkor_saves_its_backups_as_a_network_server_only() {
    let mut backups = TestBackups::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let fixture = leaves();
    let services = OpenTTDSaveLoadServices {
        orders: fixture.leaves,
        ..codec.services()
    };
    let first = vehicle(0, VehicleType::VEH_ROAD);
    let second = vehicle(1, VehicleType::VEH_ROAD);
    first.set_tile(TileIndex::from_base(5));
    second.set_tile(TileIndex::from_base(6));
    crate::orders::tests::set_name(0, b"Alpha");
    // SAFETY: The fixture's own consist, with no other access live.
    unsafe {
        (*consist(first)).service_interval = 0x1234;
        (*consist(first)).timetable_start = 0x1_0000_0002;
    }
    push(Order::new(1, 0, DestinationID::from_base(40)));
    push(Order::new(2, 0, DestinationID::from_base(41)));
    share(&[first]);
    openttd_rust_backup_create(first, 101, fixture.leaves);
    share(&[first, second]);
    openttd_rust_backup_create(second, 102, fixture.leaves);

    let save = |networking, server| {
        set_network(networking, server);
        let (status, bytes) = TestCodec::save_with(&services, &BKOR);
        assert_eq!(status, Ok(()));
        // `load_with` takes the chunk after its ID.
        bytes[4..].to_vec()
    };
    let header_alone = save(false, false);
    assert_eq!(save(true, false), header_alone);
    assert_eq!(save(false, true), header_alone);
    let saved = save(true, true);
    backups.clear();

    assert_eq!(
        TestCodec::load_with(&services, &BKOR, &header_alone).status,
        Ok(())
    );
    assert_eq!(live_backups(&backups), []);
    assert_eq!(
        TestCodec::load_with(&services, &BKOR, &saved).status,
        Ok(())
    );
    assert_eq!(fix_pointers(&services, &BKOR), Ok(()));
    assert_eq!(live_backups(&backups), [(0, 0, 101), (1, 0, 102)]);
    let (one, two) = (backups.at(0), backups.at(1));
    assert_eq!((one.tile.base(), two.tile.base()), (5, 6));
    assert_eq!(one.name, b"Alpha");
    assert_eq!(two.name, b"");
    assert_eq!(one.consist.service_interval, 0x1234);
    assert_eq!(one.consist.timetable_start, 0x1_0000_0002);
    assert!(one.clone.is_null());
    assert!(ptr::eq(two.clone, first.0.as_ptr()));
    assert_eq!(backup_destinations(&backups, 0), [40, 41]);
    assert_eq!(backup_destinations(&backups, 1), Vec::<u16>::new());

    // Only the backup in slot 1 is left: its row stands at index 0.
    crate::orders::openttd_rust_backup_clear_user(TileIndex::INVALID_TILE.base(), 101);
    assert_eq!(live_backups(&backups), [(1, 0, 102)]);
    let saved = save(true, true);
    backups.clear();
    assert_eq!(
        TestCodec::load_with(&services, &BKOR, &saved).status,
        Ok(())
    );
    assert_eq!(live_backups(&backups), [(0, 0, 102)]);
}

/// `AfterLoadGame`'s `SLV_117` and `SLV_190` statements: station orders stop at the far end
/// and other orders keep their location; the timetabled flags follow the nonzero times, and
/// the list's timetabled duration then counts them.
#[test]
fn afterload_converts_the_orders_of_every_list() {
    let lists = Lists::new();
    let times = |r#type, travel_time, wait_time| Order {
        wait_time,
        travel_time,
        ..Order::new(r#type, 0, DestinationID::from_base(1))
    };
    // A station order with both times, a depot order with only a travel time, in two lists.
    for index in [0, 2] {
        let list = OrderListRef::of(allocate_list_at(index));
        list.orders().push_back(times(1, 100, 20));
        list.orders().push_back(times(2, 3, 0));
    }

    crate::afterload::openttd_rust_afterload_station_order_stop_location(&lists.table);
    crate::afterload::openttd_rust_afterload_order_timetabled_flags(&lists.table);
    for index in [0, 2] {
        let list = live_list(index).expect("live list");
        let (station, depot) = (list.order(0).view(), list.order(1).view());
        assert_eq!(station.stop_location(), OrderStopLocation::FarEnd);
        assert_eq!(depot.stop_location(), OrderStopLocation::from_underlying(0));
        assert!(station.is_travel_timetabled() && station.is_wait_timetabled());
        assert!(depot.is_travel_timetabled() && !depot.is_wait_timetabled());
        assert_eq!(list.get_timetable_total_duration(), 123);
    }
}

/// `AfterLoadGame` keeps the backups only of a network client that loaded a save of version
/// 192 or later.
#[test]
fn afterload_keeps_the_backups_of_a_network_client_only() {
    for (networking, server, version, kept) in [
        (true, false, 192, true),
        (true, false, 191, false),
        (true, true, 192, false),
        (false, false, 192, false),
    ] {
        let backups = TestBackups::new();
        let _codec = TestCodec::new(SaveLoadVersion(version));
        let fixture = leaves();
        for (index, user) in [(0, 1), (1, 2)] {
            openttd_rust_backup_create(vehicle(index, VehicleType::VEH_ROAD), user, fixture.leaves);
        }
        set_network(networking, server);
        crate::afterload::openttd_rust_afterload_clear_order_backups(fixture.leaves);
        assert_eq!(
            backups.live().len(),
            if kept { 2 } else { 0 },
            "networking {networking}, server {server}, version {version}"
        );
    }
}

/// `Order::ConvertFromOldSavegame` over the sixteen values of the old flags' low half, for each
/// type it tells apart. The expected bytes are the pinned original's bit layout worked out by
/// hand: `type` holds the stop location in bits 4..5 and the non-stop type in bits 6..7;
/// `flags` holds a stop's unload type in bits 0..2 and load type in bits 4..6, a depot's cause
/// in bits 0..2 and action in bits 3..6.
#[test]
fn convert_from_old_savegame_moves_every_flag() {
    /// `type`'s non-stop bits without and with old flag 8, from the savegame's plain meaning.
    const PLAIN: [u8; 2] = [0x00, 0x40];
    /// The same where stations are only reached on purpose (`TTDPatch`'s non-stop handling).
    const PATCH: [u8; 2] = [0x40, 0xC0];
    /// A stop's `flags` for old flags 0..7, a full load being `FullLoad`.
    const FULL: [u8; 8] = [0x00, 0x02, 0x41, 0x42, 0x20, 0x22, 0x41, 0x42];
    /// The same, a full load being `FullLoadAny`.
    const FULL_ANY: [u8; 8] = [0x00, 0x02, 0x41, 0x42, 0x30, 0x32, 0x41, 0x42];
    const DEPOT: [u8; 8] = [0x00, 0x00, 0x02, 0x02, 0x08, 0x08, 0x03, 0x03];
    /// `SGT_OTTD`.
    const OTTD: SavegameType = SavegameType::from_underlying(3);

    // The version, `_savegame_type`, `sg_new_nonstop`, `new_nonstop`, `sg_full_load_any`.
    for (version, savegame, sg_new_nonstop, new_nonstop, sg_full_load_any, nonstop, stop) in [
        (22, OTTD, false, false, false, PLAIN, FULL),
        (22, OTTD, false, true, false, PLAIN, FULL),
        (22, OTTD, true, false, false, PATCH, FULL),
        (22, OTTD, false, false, true, PLAIN, FULL_ANY),
        (21, OTTD, false, false, false, PLAIN, FULL_ANY),
        (21, OTTD, false, true, false, PATCH, FULL_ANY),
        (
            0,
            SavegameType::SGT_TTD,
            false,
            true,
            false,
            PLAIN,
            FULL_ANY,
        ),
        (
            0,
            SavegameType::SGT_TTO,
            false,
            true,
            false,
            PLAIN,
            FULL_ANY,
        ),
        (
            0,
            SavegameType::SGT_TTDP2,
            false,
            true,
            false,
            PATCH,
            FULL_ANY,
        ),
        (
            0,
            SavegameType::SGT_TTD,
            true,
            false,
            false,
            PATCH,
            FULL_ANY,
        ),
    ] {
        let _codec = TestCodec::new(SaveLoadVersion(version));
        let settings = crate::settings_type::SettingAddresses {
            new_nonstop: &raw const new_nonstop,
            sg_full_load_any: &raw const sg_full_load_any,
            sg_new_nonstop: &raw const sg_new_nonstop,
            ..crate::settings_type::SettingAddresses::NULL
        };
        let shared = crate::services::Services {
            settings: &raw const settings,
            ..crate::test_tables::SHARED
        };
        // The order type, the stop location it gets and its flags.
        for (kind, location, flags) in [
            (OrderType::OT_GOTO_STATION, 0x20, stop),
            (OrderType::OT_LOADING, 0x00, stop),
            (OrderType::OT_GOTO_DEPOT, 0x00, DEPOT),
            (OrderType::OT_DUMMY, 0x00, [0; 8]),
        ] {
            for old in 0..16_u8 {
                let mut order = Order::new(kind.to_underlying(), old, DestinationID::from_base(9));
                super::convert_from_old_savegame(order.edit(), &shared, savegame);
                assert_eq!(
                    (order.r#type, order.flags, order.dest),
                    (
                        kind.to_underlying() | location | nonstop[usize::from(old >> 3)],
                        flags[usize::from(old & 7)],
                        9
                    ),
                    "version {version}, {savegame:?}, {kind:?}, flags {old}"
                );
            }
        }
    }
}

/// `AfterLoadGame`'s `SLV_94` statement: unload type 3 becomes a transfer that does not load, in
/// a list and in a vehicle's current order, and other orders keep both types.
#[test]
fn afterload_makes_unload_type_3_a_transfer_without_loading() {
    let lists = Lists::new();
    let list = OrderListRef::of(allocate_list_at(0));
    // Load type `FullLoad` with unload types 3 and 1.
    for flags in [0x23, 0x21] {
        let order = Order::new(1, flags, DestinationID::from_base(1));
        list.orders().push_back(order);
    }
    let fixture = leaves();
    let converted = vehicle(0, VehicleType::VEH_SHIP);
    let kept = vehicle(1, VehicleType::VEH_SHIP);
    crate::orders::current_order(converted).copy_assign(Order::new(
        3,
        0x23,
        DestinationID::from_base(1),
    ));
    crate::orders::current_order(kept).copy_assign(Order::new(
        3,
        0x21,
        DestinationID::from_base(1),
    ));
    let table = Leaves {
        pool: lists.table.pool,
        ..*fixture.leaves
    };

    crate::afterload::vehicles::openttd_rust_afterload_unload_transfer(&table);

    let flags = |index| live_list(0).expect("live list").order(index).view().flags();
    assert_eq!((flags(0), flags(1)), (0x42, 0x21));
    assert_eq!(
        (
            converted.current_order().flags(),
            kept.current_order().flags()
        ),
        (0x42, 0x21)
    );
}
