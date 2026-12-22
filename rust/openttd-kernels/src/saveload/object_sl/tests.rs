/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `OBJS` over the production object pool: the rows' indices, the pool's two refusals and the
//! stale objects pointer fixing deletes.
#![deny(unsafe_code)]

use super::OBJS;
use crate::map_func::fixture::TestMap;
use crate::object_base::fixture::TestObjects;
use crate::object_base::iterate_objects;
use crate::object_type::ObjectType;
use crate::saveload::chunks::RustChunkHandler;
use crate::saveload::test_codec::{CH_ARRAY, CH_SPARSE_TABLE, TestCodec, array, field, gamma};
use crate::saveload::test_codec::{FILE_U8, FILE_U16, FILE_U32};
use crate::saveload::{
    OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadAction, SaveLoadVersion,
};
use crate::tile_type::{TileIndex, TileType};
use std::ffi::c_void;

/// The table header of `_object_desc`.
fn header() -> Vec<u8> {
    [
        field(FILE_U32, b"location.tile"),
        field(FILE_U8, b"location.w"),
        field(FILE_U8, b"location.h"),
        field(FILE_U32, b"town"),
        field(FILE_U32, b"build_date"),
        field(FILE_U8, b"colour"),
        field(FILE_U8, b"view"),
        field(FILE_U16, b"type"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index, tile and type, with fixed other members.
fn row(index: u32, tile: u32, r#type: u16) -> Vec<u8> {
    [
        gamma(index as usize),
        tile.to_be_bytes().to_vec(),
        vec![2, 3],
        0_u32.to_be_bytes().to_vec(),
        700_000_u32.to_be_bytes().to_vec(),
        vec![9, 1],
        r#type.to_be_bytes().to_vec(),
    ]
    .concat()
}

/// Each object's index, tile and type.
fn objects() -> Vec<(u32, u32, u16)> {
    iterate_objects()
        .map(|o| {
            (
                o.index().base(),
                o.location_tile().base(),
                o.r#type().base(),
            )
        })
        .collect()
}

/// `OBJS` loads each row at its index. It refuses an index at `ObjectID::End`, a negative
/// index other than -1 (reported as its unsigned value) and a repeated index with the pool's
/// messages, and keeps the rows loaded before.
#[test]
fn objs_rejects_out_of_range_and_repeated_indices() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (index, error) in [
        (70, None),
        (
            0x00FF_0000,
            Some("Object index 16711680 out of range (16711680)"),
        ),
        (
            0x8000_0005,
            Some("Object index 2147483653 out of range (16711680)"),
        ),
        (3, Some("Object index 3 already in use")),
    ] {
        let _objects = TestObjects::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let rows = [row(3, 17, 4), row(index, 18, 5)];
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = codec.load(&OBJS, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
        let mut kept = vec![(3, 17, 4)];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((index, 18, 5));
        }
        assert_eq!(objects(), kept, "index {index}");
        let o = iterate_objects().next().expect("the first row's object");
        assert_eq!((o.location().w, o.location().h), (2, 3));
        assert_eq!(
            (o.build_date().base(), o.colour(), o.view()),
            (700_000, 9, 1)
        );
    }
}

/// Before `SLV_148`, pointer fixing deletes an object whose tile is not an object tile and
/// goes on to the object after it, which survives with the type it was made with; a null town
/// stays null.
#[test]
fn objs_pointer_fixing_deletes_stale_objects() {
    extern "C" fn unused_random(_: *mut c_void) -> u32 {
        unreachable!()
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _objects = TestObjects::new();
    let mut map = TestMap::new(6, 6);
    map.set_tile_type(TileIndex::from_base(18), TileType::MP_OBJECT);
    let codec = TestCodec::new(SaveLoadVersion(147));
    let shared = crate::services::Services {
        map: map.shared().map,
        ..crate::services::fixture(std::ptr::null_mut(), unused_random)
    };
    let services = OpenTTDSaveLoadServices {
        shared: &raw const shared,
        ..codec.services()
    };
    // The compat table's members before `SLV_148`: tile, w, h, town and date.
    let old_row = |tile: u32| {
        [
            tile.to_be_bytes().to_vec(),
            vec![1, 1],
            0_u32.to_be_bytes().to_vec(),
            5_u32.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let (stale, live) = (old_row(17), old_row(18));
    let loaded = TestCodec::load_with(&services, &OBJS, &array(CH_ARRAY, None, &[&stale, &live]));
    assert_eq!(loaded.status, Ok(()));
    let invalid = ObjectType::INVALID_OBJECT_TYPE.base();
    assert_eq!(objects(), [(0, 17, invalid), (1, 18, invalid)]);

    let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
        OBJS.fix_pointers(services)
    });
    assert_eq!(fixed.status, Ok(()));
    assert_eq!(objects(), [(1, 18, invalid)]);
    assert!(iterate_objects().all(|o| o.town().is_null()));
}
