//! Tests of the script save stream's loading against expectations written from
//! `script_instance.cpp`'s `Load`, `LoadEmpty` and `LoadObjects(ScriptData *)`, through the
//! production codec over hand-built bytes.

use super::*;
use crate::saveload::SL_STATUS_CORRUPT;
use crate::saveload::test_codec::TestCodec;

/// `SQSL_INT`, `SQSL_STRING`, `SQSL_ARRAY`, `SQSL_TABLE`, `SQSL_BOOL`, `SQSL_NULL`,
/// `SQSL_INSTANCE` and `SQSL_ARRAY_TABLE_END` as file bytes.
const INT: u8 = 0x00;
const STRING: u8 = 0x01;
const ARRAY: u8 = 0x02;
const TABLE: u8 = 0x03;
const BOOL: u8 = 0x04;
const NULL: u8 = 0x05;
const INSTANCE: u8 = 0x06;
const END: u8 = 0xFF;

/// An item as `(kind, value, string)`.
type Item = (u8, i64, Vec<u8>);

/// The items of a loaded list.
fn items(data: &ScriptData) -> Vec<Item> {
    data.items
        .iter()
        .map(|item| (item.kind.0, item.value, item.string.to_vec()))
        .collect()
}

/// `ScriptInstance::Load(version)` over `bytes` of a file of `file_version`: the codec's
/// outcome and the list.
fn load_bytes(
    file_version: SaveLoadVersion,
    version: i32,
    bytes: &[u8],
) -> (crate::saveload::test_codec::Loaded, Option<ScriptData>) {
    let codec = TestCodec::new(file_version);
    let mut data = None;
    let loaded = codec.read_load(bytes, |services| {
        data = load(services, version)?;
        Ok(())
    });
    (loaded, data)
}

/// `Load` starts the list with the version, then holds each item in file order, nested
/// arrays and tables included, each container followed by its end marker; the string is
/// read through its length byte and an integer as eight bytes.
#[test]
fn load_builds_every_item_type_after_the_version() {
    let bytes = [
        &[1, TABLE, STRING, 1, b'k', INT][..],
        &(-5i64).to_be_bytes(),
        &[ARRAY, BOOL, 1, BOOL, 0, NULL, INSTANCE, END, END],
    ]
    .concat();
    let (loaded, data) = load_bytes(SaveLoadVersion::SAVEGAME_VERSION, 7, &bytes);
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(loaded.unread, 0);
    let data = data.expect("something was saved");
    assert_eq!(data.front, 0);
    let t = |kind: u8| (kind, 0, vec![]);
    assert_eq!(
        items(&data),
        [
            (INT, 7, vec![]),
            t(TABLE),
            (STRING, 0, b"k".to_vec()),
            (INT, -5, vec![]),
            t(ARRAY),
            (BOOL, 1, vec![]),
            (BOOL, 0, vec![]),
            t(NULL),
            t(INSTANCE),
            t(END),
            t(END),
        ]
    );
}

/// Before `SLV_SCRIPT_INT64` an integer is four bytes, sign-extended to 64 bits.
#[test]
fn an_integer_before_script_int64_is_widened() {
    let bytes = [&[1, INT][..], &(-2i32).to_be_bytes()].concat();
    let (loaded, data) = load_bytes(SaveLoadVersion::SLV_TABLE_CHUNKS, 3, &bytes);
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(loaded.unread, 0);
    assert_eq!(
        items(&data.expect("something was saved")),
        [(INT, 3, vec![]), (INT, -2, vec![])]
    );
}

/// A string is made valid as `StrMakeValid` makes it: a byte that starts no UTF-8
/// character is skipped, and a control character becomes a question mark.
#[test]
fn an_invalid_string_byte_is_replaced() {
    let (loaded, data) = load_bytes(
        SaveLoadVersion::SAVEGAME_VERSION,
        0,
        &[1, STRING, 4, b'a', 0xFF, 0x01, b'b'],
    );
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(
        items(&data.expect("something was saved"))[1],
        (STRING, 0, b"a?b".to_vec())
    );
}

/// An unknown type byte is corrupt, and no list is returned.
#[test]
fn an_unknown_type_is_invalid_script_data() {
    let (loaded, data) = load_bytes(SaveLoadVersion::SAVEGAME_VERSION, 4, &[1, ARRAY, 0x07]);
    assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(loaded.error, b"Invalid script data type");
    assert!(data.is_none());
}

/// `LoadEmpty` and `Load(-1)` read the same bytes and keep nothing; a zero first byte is all
/// there is to read, for them and for `Load`.
#[test]
fn load_empty_and_load_of_no_version_consume_the_data() {
    let bytes = [
        &[1, TABLE, STRING, 1, b'k', INT][..],
        &9i64.to_be_bytes(),
        &[END],
    ]
    .concat();
    let (loaded, data) = load_bytes(SaveLoadVersion::SAVEGAME_VERSION, -1, &bytes);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    assert!(data.is_none());

    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let loaded = codec.read_load(&bytes, load_empty);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    let loaded = codec.read_load(&[0, TABLE], load_empty);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 1));
    drop(codec);

    let (loaded, data) = load_bytes(SaveLoadVersion::SAVEGAME_VERSION, 5, &[0, TABLE]);
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 1));
    assert!(data.is_none());
}
