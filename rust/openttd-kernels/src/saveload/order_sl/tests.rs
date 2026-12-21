//! Tests of `order_sl.rs`: `ORDR` and `ORDL` decoded through the codec, and the `orders`
//! struct list's load description replaced by each header.
//!
//! The fixture is an order list pool whose shells are the integers `index + 1`, each with a
//! record from the production constructor, and the orders table over it; the old order pool
//! is the production static, emptied by each test under the codec's lock.

use super::super::chunks::RustChunkHandler;
use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_STRUCT, FILE_U8, FILE_U16, TestCodec, array, field, gamma, riff,
};
use super::super::{OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadVersion, Status};
use super::{ORDL, ORDR, clear_old_orders, get_old_order};
use crate::order_type::{DestinationID, OrderListID, OrderType};
use crate::orders::{
    Leaves, NativeOrderList, OldOrderSaveLoadItem, Order, OrderList, OrderListRef,
    openttd_rust_order_list_delete, openttd_rust_order_list_new,
};
use crate::test_kit::TestPool;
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
