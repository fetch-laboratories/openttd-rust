/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SIGN` over the production sign pool: the narrowing of a row's index, the pool's two
//! refusals, the owner rules of old versions and a name stored by its string ID.
#![deny(unsafe_code)]

use super::SIGN;
use crate::fileio_type::AbstractFileType;
use crate::saveload::strings_sl::{initialize_old_names, reset_old_names, with_old_names};
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_I32, FILE_STRING, FILE_U8, TestCodec, array, field, gamma,
};
use crate::saveload::{OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SaveLoadVersion};
use crate::signs_base::fixture::TestSigns;
use crate::signs_base::{SignRef, iterate_signs};
use crate::test_kit::leak;
use std::cell::Cell;
use std::ffi::c_void;

/// The table header of `_sign_desc`.
fn header() -> Vec<u8> {
    [
        field(FILE_STRING, b"name"),
        field(FILE_I32, b"x"),
        field(FILE_I32, b"y"),
        field(FILE_U8, b"owner"),
        field(FILE_I32, b"z"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index and name, with fixed other members.
fn row(index: usize, name: &[u8]) -> Vec<u8> {
    [
        gamma(index),
        gamma(name.len()),
        name.to_vec(),
        vec![0, 0, 0, 16, 0, 0, 0, 32, 3, 0, 0, 0, 8],
    ]
    .concat()
}

/// The name of a live sign.
#[expect(unsafe_code, reason = "reads the live sign's name")]
fn name(si: SignRef) -> Vec<u8> {
    // SAFETY: The live sign's name, copied before any other access.
    unsafe { (*si.0).name.to_vec() }
}

/// An index converts to `uint16_t` before the pool tests it: 65536 collides with index 0,
/// and 64000 is out of range. Each refusal keeps the rows before it.
#[test]
fn sign_narrows_each_index_before_the_refusals() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (index, error) in [
        (70, None),
        (0x1_0046, None),
        (64000, Some("Sign index 64000 out of range (64000)")),
        (0x1_0000, Some("Sign index 0 already in use")),
    ] {
        let _signs = TestSigns::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let rows = [row(0, b"first"), row(index, b"")];
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = codec.load(&SIGN, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
        let mut kept = vec![(0, b"first".to_vec())];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((70, Vec::new()));
        }
        let signs: Vec<_> = iterate_signs()
            .map(|si| (si.index().base(), name(si)))
            .collect();
        assert_eq!(signs, kept);
        assert!(iterate_signs().all(|si| (si.x(), si.y(), si.owner().base()) == (16, 32, 3)));
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// `_file_to_saveload.ftype.abstract`.
    static FILE_TYPE: Cell<AbstractFileType> = const { Cell::new(AbstractFileType::FT_SAVEGAME) };
    /// The session table over [`FILE_TYPE`].
    static SESSION: &'static crate::session::Services = leak(crate::session::Services {
        file_to_saveload_abstract: FILE_TYPE.with(Cell::as_ptr),
        ..crate::test_tables::SESSION
    });
    static POST: &'static crate::command_post::Services = leak(crate::command_post::Services {
        session,
        ..crate::test_tables::COMMAND_POST
    });
}
extern "C" fn session() -> &'static crate::session::Services {
    SESSION.with(|s| *s)
}
extern "C" fn command_post() -> &'static crate::command_post::Services {
    POST.with(|p| *p)
}

/// The owners each version's rows load with, from the raw owners 3, `OWNER_NONE` (16) and
/// `INVALID_OWNER` (255): before 6.1 every sign is `OWNER_NONE`, before `SLV_83` an invalid
/// owner is, and before `SLV_171` a scenario's `OWNER_NONE` is `OWNER_DEITY` (18). Before
/// `SLV_84` the name is the old custom name its string ID names, or empty.
#[test]
fn sign_owners_and_names_follow_the_version() {
    extern "C" fn unused_random(_: *mut c_void) -> u32 {
        unreachable!()
    }
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (version, file_type, owners) in [
        (6, AbstractFileType::FT_SAVEGAME, [16, 16, 16]),
        (6, AbstractFileType::FT_SCENARIO, [18, 18, 18]),
        (82, AbstractFileType::FT_SAVEGAME, [3, 16, 16]),
        (82, AbstractFileType::FT_SCENARIO, [3, 18, 18]),
        (170, AbstractFileType::FT_SAVEGAME, [3, 16, 255]),
        (170, AbstractFileType::FT_SCENARIO, [3, 18, 255]),
    ] {
        let _signs = TestSigns::new();
        let codec = TestCodec::new(SaveLoadVersion(version));
        FILE_TYPE.set(file_type);
        initialize_old_names();
        with_old_names(|names| names[5] = b"Old".to_vec());
        let shared = crate::services::Services {
            command_post,
            ..crate::services::fixture(std::ptr::null_mut(), unused_random)
        };
        let services = OpenTTDSaveLoadServices {
            shared: &raw const shared,
            ..codec.services()
        };
        // The compat table's members: name, x, y, owner and z. String ID 0x7805 is the old
        // custom name 5, and 5 is none.
        let rows: Vec<Vec<u8>> = [(3, 0x7805_u16), (16, 5), (255, 0x7805)]
            .into_iter()
            .map(|(owner, id)| {
                let name = if version < 84 {
                    id.to_be_bytes().to_vec()
                } else {
                    vec![3, b'N', b'e', b'w']
                };
                let z: &[u8] = if version < 164 { &[8] } else { &[0, 0, 0, 8] };
                [&name, &[0, 0, 0, 16, 0, 0, 0, 32, owner][..], z].concat()
            })
            .collect();
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = TestCodec::load_with(&services, &SIGN, &array(CH_ARRAY, None, &rows));
        reset_old_names();
        assert_eq!(loaded.status, Ok(()));
        let names: [&[u8]; 3] = if version < 84 {
            [b"Old", b"", b"Old"]
        } else {
            [b"New", b"New", b"New"]
        };
        assert!(iterate_signs().map(name).eq(names), "version {version}");
        assert!(
            iterate_signs().map(|si| si.owner().base()).eq(owners),
            "version {version}, expected {owners:?}"
        );
    }
}
