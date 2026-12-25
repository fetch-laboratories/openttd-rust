/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `PSAC` over a stand-in storage pool: the rows' indices and the pool's two refusals.
use super::PSAC;
use crate::newgrf_storage::{
    PersistentStorage, PersistentStorageArray, PersistentStorageID, PersistentStorageRecord,
    PersistentStorageRef, Services, test_storage,
};
use crate::pool::fixture::TestPool;
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, CH_TABLE, FILE_I32, FILE_U32, TestCodec, array, field, gamma,
};
use crate::saveload::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

type Pool = TestPool<PersistentStorageID, PersistentStorageArray<256>, PersistentStorage>;

/// The pool of the running test.
static POOL: AtomicPtr<Pool> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn can_allocate_item() -> u8 {
    1
}

/// `new (PersistentStorageID(index)) PersistentStorage(0, GSF_INVALID, TileIndex{})` over the
/// test's pool, with a leaked shell.
#[expect(unsafe_code, reason = "the running test's pool")]
extern "C" fn new_storage_at(index: u32) -> *mut PersistentStorageRecord {
    let record = test_storage(0, 0xFF, 0);
    // SAFETY: the new storage; the test owns the pool for the call.
    unsafe {
        let shell = PersistentStorageRef::of_live(record.cast()).shell();
        (*POOL.load(Ordering::SeqCst)).insert(index as usize, shell, record.cast());
    }
    record
}

/// `GetRustSpriteGroupServices()` with the storage table of `table`.
fn sprite_groups(table: *const Services) -> *const crate::newgrf_spritegroup::Services {
    Box::into_raw(Box::new(
        crate::newgrf_spritegroup::TEST_TABLE.with_storage(table),
    ))
}

/// The sprite group table of the running test.
static SPRITE_GROUPS: AtomicPtr<crate::newgrf_spritegroup::Services> =
    AtomicPtr::new(std::ptr::null_mut());
extern "C" fn test_sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    SPRITE_GROUPS.load(Ordering::SeqCst)
}

extern "C" fn unused_random(_: *mut c_void) -> u32 {
    unreachable!()
}

/// What a load left in the pool: each storage's index, `grfid` and values.
type Rows = Vec<(usize, u32, Vec<i32>)>;

/// `PSAC` of `chunk` in a file of `version`, over an empty pool: the load and the storages it
/// left.
#[expect(unsafe_code, reason = "loads of the test pool's live records")]
fn load(version: SaveLoadVersion, chunk: &[u8]) -> (crate::saveload::test_codec::Loaded, Rows) {
    let codec = TestCodec::new(version);
    let mut pool = Box::new(Pool::new(0xFF000));
    POOL.store(&raw mut *pool, Ordering::SeqCst);
    let table = Box::new(Services {
        can_allocate_item,
        new_storage_at,
        pool: pool.descriptor_slot(),
        ..Services::TEST_TABLE
    });
    SPRITE_GROUPS.store(
        sprite_groups(&raw const *table).cast_mut(),
        Ordering::SeqCst,
    );
    let shared = Box::new(crate::services::Services {
        sprite_groups: test_sprite_groups,
        ..crate::services::fixture(std::ptr::null_mut(), unused_random)
    });
    let services = OpenTTDSaveLoadServices {
        shared: &raw const *shared,
        ..codec.services()
    };
    let loaded = TestCodec::load_with(&services, &PSAC, chunk);
    let rows = (0..pool.slots_len())
        .filter(|&index| !pool.slot(index).shell.is_null())
        .map(|index| {
            // SAFETY: a live slot's record is a live storage.
            let ps = unsafe { PersistentStorageRef::of_live(pool.slot(index).record.cast()) };
            (
                index,
                ps.grfid(),
                (0..256).map(|pos| ps.get_value(pos)).collect(),
            )
        })
        .collect();
    POOL.store(std::ptr::null_mut(), Ordering::SeqCst);
    (loaded, rows)
}

/// The table header of `_storage_desc`, the first field of type `grfid_type`.
fn header(grfid_type: u8) -> Vec<u8> {
    [
        field(grfid_type, b"grfid"),
        field(FILE_U32 | 0x10, b"storage"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index, `grfid` and the storage's values, as many as given.
fn row(index: Option<u32>, grfid: u32, length: usize, values: &[i32]) -> Vec<u8> {
    let mut bytes = index.map(|index| gamma(index as usize)).unwrap_or_default();
    bytes.extend(grfid.to_be_bytes());
    bytes.extend(gamma(length));
    for value in values {
        bytes.extend(value.to_be_bytes());
    }
    bytes
}

/// 256 values with `first` and `last` at the ends.
fn values(first: i32, last: i32) -> Vec<i32> {
    let mut values = vec![0; 256];
    (values[0], values[255]) = (first, last);
    values
}

/// `PSAC` loads sparse rows at their indices with their GRF IDs and values. It rejects an index
/// at `PersistentStorageID::End`, a high-bit index (reported as its unsigned value) and a
/// repeated index with the pool's messages, and keeps the rows loaded before.
#[test]
fn psac_rejects_out_of_range_and_repeated_indices() {
    let end = 0xFF000_u32;
    let full = values(i32::MIN, i32::MAX);
    let full_row = |index, grfid| row(Some(index), grfid, 256, &full);
    for (rows, error, kept) in [
        (
            vec![full_row(2, 0x0A0B_0C0D), full_row(5, 7)],
            None,
            vec![(2, 0x0A0B_0C0D), (5, 7)],
        ),
        (
            vec![full_row(1, 3), full_row(end, 4)],
            Some(format!(
                "PersistentStorage index {end} out of range ({end})"
            )),
            vec![(1, 3)],
        ),
        (
            vec![full_row(1, 3), full_row(0x8000_0005, 4)],
            Some("PersistentStorage index 2147483653 out of range (1044480)".to_owned()),
            vec![(1, 3)],
        ),
        (
            vec![full_row(4, 3), full_row(4, 4)],
            Some("PersistentStorage index 4 already in use".to_owned()),
            vec![(4, 3)],
        ),
    ] {
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let (loaded, left) = load(
            SaveLoadVersion::SAVEGAME_VERSION,
            &array(CH_SPARSE_TABLE, Some(&header(FILE_U32)), &rows),
        );
        match &error {
            None => assert_eq!(loaded.status, Ok(())),
            Some(message) => {
                assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
                assert_eq!(String::from_utf8(loaded.error).unwrap(), *message);
            }
        }
        let expected: Rows = kept
            .into_iter()
            .map(|(index, grfid)| (index, grfid, full.clone()))
            .collect();
        assert_eq!(left, expected, "{error:?}");
    }
}

/// `PSAC` publishes each storage before reading its row: a header whose `grfid` field has the
/// wrong type fails before any storage exists; a row cut short fails after the storages of it
/// and the rows before exist, with the values it held. Before `SLV_EXTEND_PERSISTENT_STORAGE`
/// a row holds 16 values, with no length, which fill the start of the 256.
#[test]
fn psac_publishes_storages_as_it_reads_and_imports_16_values() {
    let (loaded, left) = load(
        SaveLoadVersion::SAVEGAME_VERSION,
        &array(CH_TABLE, Some(&header(FILE_I32)), &[]),
    );
    assert!(loaded.status.is_err());
    assert_eq!(left, Rows::new());

    let first = row(None, 0x3931_2345, 256, &values(i32::MIN, i32::MAX));
    let partial = row(None, 0xAABB_CCDD, 256, &[-7]);
    let (loaded, left) = load(
        SaveLoadVersion::SAVEGAME_VERSION,
        &array(CH_TABLE, Some(&header(FILE_U32)), &[&first, &partial]),
    );
    assert!(loaded.status.is_err());
    let mut partial_values = vec![0; 256];
    partial_values[0] = -7;
    assert_eq!(
        left,
        [
            (0, 0x3931_2345, values(i32::MIN, i32::MAX)),
            (1, 0xAABB_CCDD, partial_values)
        ]
    );

    let mut old = 0x3931_2345_u32.to_be_bytes().to_vec();
    let mut old_values = vec![0; 16];
    (old_values[0], old_values[15]) = (i32::MIN, -393);
    for value in &old_values {
        old.extend(value.to_be_bytes());
    }
    let (loaded, left) = load(SaveLoadVersion(200), &array(CH_ARRAY, None, &[&old]));
    assert_eq!(loaded.status, Ok(()));
    old_values.resize(256, 0);
    assert_eq!(left, [(0, 0x3931_2345, old_values)]);
}
