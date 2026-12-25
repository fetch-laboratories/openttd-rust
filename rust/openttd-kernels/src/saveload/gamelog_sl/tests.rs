/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the `GLOG` chunk against rows written from `gamelog_sl.cpp`, through the production
//! codec over hand-built bytes. The test holds `GLOBAL_LOCK`, which serializes the process-wide
//! log, then the codec's.

use super::super::SL_STATUS_CORRUPT;
use super::super::test_codec::{
    CH_ARRAY, CH_TABLE, FILE_I8, FILE_I32, FILE_STRING, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32,
    FILE_U64, TestCodec, array, field, gamma, riff,
};
use super::*;

/// The file type of an array of bytes.
const FILE_U8_ARRAY: u8 = FILE_U8 | 0x10;
const TICK: u64 = 0x1_2345_6789;
const GRF: GRFIdentifier = GRFIdentifier {
    grfid: 0x0102_0304,
    md5sum: *b"0123456789abcdef",
};

/// The bytes of a change's record in a file of `version`, members in order.
type Record = Vec<u8>;

/// One change of each type, in the order of the types, with its record's bytes in a file of
/// `version`.
fn changes(version: u16) -> Vec<(LoggedChange, Record)> {
    // Fixed arrays carry their length from `SLV_SAVELOAD_LIST_LENGTH` on.
    let bytes = |bytes: &[u8]| {
        let length = if version >= 293 {
            gamma(bytes.len())
        } else {
            Vec::new()
        };
        [length, bytes.to_vec()].concat()
    };
    let u32s = |values: &[u32]| values.iter().flat_map(|v| v.to_be_bytes()).collect();
    let grf = || [GRF.grfid.to_be_bytes().to_vec(), bytes(&GRF.md5sum)].concat();
    // The array before `SLV_STRING_GAMELOG` ends its text with a NUL; what follows is lost.
    let (text, text_bytes) = if version >= 314 {
        (&b"a text of more bytes"[..], bytes(b"a text of more bytes"))
    } else {
        (&b"15.2"[..], bytes(b"15.2\0lost bytes"))
    };
    vec![
        (
            LoggedChange::Mode(LoggedChangeMode {
                mode: 1,
                landscape: crate::landscape_type::LandscapeType::Toyland,
            }),
            vec![1, 3],
        ),
        (
            LoggedChange::Revision(LoggedChangeRevision {
                text: text.to_vec(),
                newgrf: 0x1F08_0001,
                slver: 0x0102,
                modified: 2,
            }),
            [text_bytes, vec![0x1F, 8, 0, 1, 1, 2, 2]].concat(),
        ),
        (
            LoggedChange::OldVersion(LoggedChangeOldVersion {
                r#type: 3,
                version: 0x0102_0304,
            }),
            u32s(&[3, 0x0102_0304]),
        ),
        (
            LoggedChange::SettingChanged(LoggedChangeSettingChanged {
                name: b"a.b".to_vec(),
                oldval: -2,
                newval: 7,
            }),
            [vec![3], b"a.b".to_vec(), u32s(&[u32::MAX - 1, 7])].concat(),
        ),
        (LoggedChange::GRFAdd(GRF), grf()),
        (
            LoggedChange::GRFRemoved(LoggedChangeGRFRemoved { grfid: 5 }),
            u32s(&[5]),
        ),
        (LoggedChange::GRFChanged(GRF), grf()),
        (
            LoggedChange::GRFParameterChanged(LoggedChangeGRFParameterChanged { grfid: 6 }),
            u32s(&[6]),
        ),
        (
            LoggedChange::GRFMoved(LoggedChangeGRFMoved {
                grfid: 7,
                offset: -1,
            }),
            u32s(&[7, u32::MAX]),
        ),
        (
            LoggedChange::GRFBug(LoggedChangeGRFBug {
                data: 0x0102_0304_0506_0708,
                grfid: 8,
                bug: crate::newgrf_config::GRFBug::VehCapacity,
            }),
            [vec![1, 2, 3, 4, 5, 6, 7, 8], u32s(&[8]), vec![4]].concat(),
        ),
        (
            LoggedChange::EmergencySave,
            // `is_emergency_save`, from `SLV_RIFF_TO_ARRAY` on.
            if version >= 294 { vec![1] } else { Vec::new() },
        ),
    ]
}

/// The members of a struct: the file type and name of each.
type Fields<'a> = &'a [(u8, &'a [u8])];

/// The headers of a file of `version` with table headers.
fn header(version: u16) -> Vec<u8> {
    let text = if version >= 314 {
        FILE_STRING
    } else {
        FILE_U8_ARRAY
    };
    let structs: [(&[u8], Fields); 11] = [
        (
            b"mode",
            &[(FILE_U8, b"mode.mode"), (FILE_U8, b"mode.landscape")],
        ),
        (
            b"revision",
            &[
                (text, b"revision.text"),
                (FILE_U32, b"revision.newgrf"),
                (FILE_U16, b"revision.slver"),
                (FILE_U8, b"revision.modified"),
            ],
        ),
        (
            b"oldver",
            &[(FILE_U32, b"oldver.type"), (FILE_U32, b"oldver.version")],
        ),
        (
            b"setting",
            &[
                (FILE_STRING, b"setting.name"),
                (FILE_I32, b"setting.oldval"),
                (FILE_I32, b"setting.newval"),
            ],
        ),
        (
            b"grfadd",
            &[
                (FILE_U32, b"grfadd.grfid"),
                (FILE_U8_ARRAY, b"grfadd.md5sum"),
            ],
        ),
        (b"grfrem", &[(FILE_U32, b"grfrem.grfid")]),
        (
            b"grfcompat",
            &[
                (FILE_U32, b"grfcompat.grfid"),
                (FILE_U8_ARRAY, b"grfcompat.md5sum"),
            ],
        ),
        (b"grfparam", &[(FILE_U32, b"grfparam.grfid")]),
        (
            b"grfmove",
            &[(FILE_U32, b"grfmove.grfid"), (FILE_I32, b"grfmove.offset")],
        ),
        (
            b"grfbug",
            &[
                (FILE_U64, b"grfbug.data"),
                (FILE_U32, b"grfbug.grfid"),
                (FILE_U8, b"grfbug.bug"),
            ],
        ),
        (b"emergency", &[(FILE_I8, b"is_emergency_save")]),
    ];
    let mut header = [
        field(FILE_U8, b"at"),
        field(if version >= 300 { FILE_U64 } else { FILE_U16 }, b"tick"),
        field(FILE_STRUCT, b"action"),
        vec![0],
        field(FILE_U8, b"ct"),
    ]
    .concat();
    for (name, _) in structs {
        header.extend(field(FILE_STRUCT, name));
    }
    header.push(0);
    for (_, fields) in structs {
        for &(file_type, name) in fields {
            header.extend(field(file_type, name));
        }
        header.push(0);
    }
    header
}

/// The chunk of a file of `version`, after its ID, that holds one action of type `at` with
/// every change.
fn chunk(version: u16, at: u8) -> Vec<u8> {
    let tick = TICK.to_be_bytes();
    let tick = if version >= 300 {
        &tick[..]
    } else {
        &tick[6..]
    };
    let mut row = [&[at][..], tick].concat();
    let changes = changes(version);
    if version >= 294 {
        row.extend(gamma(changes.len()));
    }
    for (ct, (_, record)) in changes.iter().enumerate() {
        row.push(ct as u8);
        for of in 0..changes.len() {
            // Whether each struct follows, from `SLV_SAVELOAD_LIST_LENGTH` on.
            if version >= 293 {
                row.push((of == ct).into());
            }
            if of == ct {
                row.extend(record);
            }
        }
    }
    match version {
        ..294 => riff(&[row, vec![0xFF, 0xFF]].concat()),
        294 => array(CH_ARRAY, None, &[&row]),
        295.. => array(CH_TABLE, Some(&header(version)), &[&row]),
    }
}

/// Every change type loads from each format the chunk ever had, and the current format saves
/// the bytes it loaded. The preview loads the same bytes and leaves the live log alone. A
/// table's `at` is not checked.
#[test]
fn every_change_loads_from_each_format() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let current = SaveLoadVersion::SAVEGAME_VERSION.0;
    let mut codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    for version in [98, 292, 293, 294, 295, 299, 300, 313, 314, current] {
        codec.set_version(SaveLoadVersion(version));
        crate::gamelog::tests::clear();
        let at = if version >= 294 { 0x42 } else { 1 };
        let bytes = chunk(version, at);
        // `riff` ends with a byte past the chunk.
        let unread = usize::from(version < 294);

        let checked = TestCodec::load_check_with(&codec.services(), &GLOG, &bytes);
        assert_eq!(
            (checked.status, checked.unread),
            (Ok(()), unread),
            "{version}"
        );
        assert_eq!(crate::gamelog::tests::logged(), []);

        let loaded = codec.load(&GLOG, &bytes);
        assert_eq!(
            (loaded.status, loaded.unread),
            (Ok(()), unread),
            "{version}"
        );
        let expected: Vec<_> = changes(version).into_iter().map(|(lc, _)| lc).collect();
        assert_eq!(
            crate::gamelog::tests::logged(),
            [(GamelogActionType::from_underlying(at), expected)],
            "{version}"
        );
        let tick = if version >= 300 { TICK } else { TICK & 0xFFFF };
        assert_eq!(crate::gamelog::tests::ticks(), [tick]);

        if version == current {
            let (status, saved) = codec.save(&GLOG);
            assert_eq!(status, Ok(()));
            assert_eq!(saved, [b"GLOG", &*bytes].concat());
        }
    }
    crate::gamelog::tests::clear();
}

/// The errors of the three type checks.
#[test]
fn an_unknown_type_is_corrupt() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let mut codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let row = [vec![1, 0, 0], gamma(1), vec![11]].concat();
    let cases: [(u16, Vec<u8>, &[u8]); 3] = [
        (98, riff(&[7, 0xFF]), b"Invalid gamelog action type"),
        (98, riff(&[1, 0, 0, 11]), b"Invalid gamelog change type"),
        (
            294,
            array(CH_ARRAY, None, &[&row]),
            b"Invalid gamelog action type",
        ),
    ];
    for (version, bytes, error) in cases {
        codec.set_version(SaveLoadVersion(version));
        crate::gamelog::tests::clear();
        let loaded = codec.load(&GLOG, &bytes);
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, error);
    }
    crate::gamelog::tests::clear();
}
