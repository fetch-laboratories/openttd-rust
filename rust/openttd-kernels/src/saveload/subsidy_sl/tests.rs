/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SUBS` over the production subsidy pool: the row layouts before each version that changed
//! them, the narrowing of a row's index and the pool's two refusals.
#![deny(unsafe_code)]

use super::SUBS;
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_U8, TestCodec, array, field, gamma,
};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};
use crate::subsidy_base::SUBSIDY_POOL;
use crate::subsidy_base::fixture::TestSubsidies;
use std::sync::MutexGuard;

fn lock() -> MutexGuard<'static, ()> {
    crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Each live subsidy: index, cargo, remaining months, company, and the ID and type of the
/// source and of the destination.
type Row = (u16, u8, u16, u8, [(u16, u8); 2]);

#[expect(unsafe_code, reason = "reads the production pool's live records")]
fn subsidies() -> Vec<Row> {
    SUBSIDY_POOL
        .iter()
        .map(|s| {
            // SAFETY: A live item, which nothing changes for the call.
            let s = unsafe { &*s };
            (
                s.index.base(),
                s.cargo_type.base(),
                s.remaining,
                s.awarded.base(),
                [s.src, s.dst].map(|end| (end.id.base(), end.r#type.to_underlying())),
            )
        })
        .collect()
}

/// Up to version 4 the IDs are one byte, up to 124 there is no company and no type, and up to
/// 291 the months are one byte. A member the row lacks keeps the record's default.
#[test]
fn subs_reads_the_layouts_before_versions_5_125_and_292() {
    let _lock = lock();
    let cases: [(u16, &[u8], Row); 4] = [
        (
            4,
            &[7, 200, 250, 251],
            (0, 7, 200, 255, [(250, 0), (251, 0)]),
        ),
        (
            124,
            &[7, 200, 1, 2, 3, 4],
            (0, 7, 200, 255, [(0x0102, 0), (0x0304, 0)]),
        ),
        (
            291,
            &[7, 200, 14, 1, 0, 1, 2, 3, 4],
            (0, 7, 200, 14, [(0x0102, 1), (0x0304, 0)]),
        ),
        (
            292,
            &[7, 5, 6, 14, 1, 0, 1, 2, 3, 4],
            (0, 7, 0x0506, 14, [(0x0102, 1), (0x0304, 0)]),
        ),
    ];
    for (version, row, expected) in cases {
        let _subsidies = TestSubsidies::new();
        let codec = TestCodec::new(SaveLoadVersion(version));
        let loaded = codec.load(&SUBS, &array(CH_ARRAY, None, &[row]));
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0), "{version}");
        assert_eq!(subsidies(), [expected], "{version}");
    }
}

/// `SubsidyID(index)` narrows the row's index before the pool sees it: 65536 collides with a
/// loaded subsidy 0. An index at `SubsidyID::End` is out of range. Both refusals keep the rows
/// loaded before.
#[test]
fn subs_rejects_out_of_range_and_repeated_indices() {
    let _lock = lock();
    let header = [field(FILE_U8, b"cargo_type"), vec![0]].concat();
    for (index, error) in [
        (255, None),
        (65_536, Some("Subsidy index 0 already in use")),
        (256, Some("Subsidy index 256 out of range (256)")),
    ] {
        let _subsidies = TestSubsidies::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let (first, second) = (
            [gamma(0), vec![3]].concat(),
            [gamma(index), vec![4]].concat(),
        );
        let loaded = codec.load(
            &SUBS,
            &array(CH_SPARSE_TABLE, Some(&header), &[&first, &second]),
        );
        let mut kept = vec![(0, 3, 0, 255, [(0, 0); 2])];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((255, 4, 0, 255, [(0, 0); 2]));
        }
        assert_eq!(subsidies(), kept, "index {index}");
    }
}
