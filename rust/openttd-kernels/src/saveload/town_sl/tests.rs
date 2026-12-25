/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `CITY` over the production town pool: the pool's two refusals, the check of the name
//! generator, the two strings, and the lists of a file before `SLV_TOWN_SUPPLY_HISTORY`.
#![deny(unsafe_code)]

use super::CITY;
use crate::saveload::test_codec::{
    CH_SPARSE_TABLE, CH_TABLE, FILE_STRING, FILE_STRUCT, FILE_U16, FILE_U32, Loaded, TestCodec,
    array, field, gamma,
};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};
use crate::town::record::fixture::TestTowns;
use crate::town::record::{SuppliedHistory, TOWN_POOL, Town};
use std::sync::MutexGuard;

fn lock() -> MutexGuard<'static, ()> {
    crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Read each live town.
#[expect(unsafe_code, reason = "reads the production pool's live records")]
fn towns<T>(read: impl Fn(&Town) -> T) -> Vec<T> {
    TOWN_POOL
        .iter()
        // SAFETY: A live item, which nothing changes for the call.
        .map(|t| read(unsafe { &*t }))
        .collect()
}

/// The load failed with `error`.
fn assert_corrupt(loaded: &Loaded, error: &str) {
    assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
    assert_eq!(loaded.error, error.as_bytes());
}

/// `TownID(index)` narrows the row's index before the pool sees it: 65536 collides with a loaded
/// town 0. An index at `TownID::End` is out of range. Both refusals keep the rows loaded before.
#[test]
fn city_rejects_out_of_range_and_repeated_indices() {
    let _lock = lock();
    let header = [
        field(FILE_U32, b"xy"),
        field(FILE_U16, b"townnametype"),
        vec![0],
    ]
    .concat();
    let row = |index: usize, xy: u32| {
        [
            gamma(index),
            xy.to_be_bytes().to_vec(),
            0x20C0_u16.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    for (index, error) in [
        (63_999, None),
        (65_536, Some("Town index 0 already in use")),
        (64_000, Some("Town index 64000 out of range (64000)")),
    ] {
        let _towns = TestTowns::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let (first, second) = (row(0, 17), row(index, 18));
        let loaded = codec.load(
            &CITY,
            &array(CH_SPARSE_TABLE, Some(&header), &[&first, &second]),
        );
        let mut kept = vec![(0, 17)];
        if let Some(error) = error {
            assert_corrupt(&loaded, error);
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((63_999, 18));
        }
        assert_eq!(
            towns(|t| (t.index.base(), t.xy.base())),
            kept,
            "index {index}"
        );
    }
}

/// A name type is one of the 21 built-in generators from 0x20C0, an old custom name in string
/// tab 15, or anything under a GRF ID. The refused town has loaded, with its history mask.
#[test]
fn city_refuses_an_unknown_name_generator() {
    let _lock = lock();
    let header = [
        field(FILE_U32, b"townnamegrfid"),
        field(FILE_U16, b"townnametype"),
        vec![0],
    ]
    .concat();
    for (grfid, r#type, accepted) in [
        (0_u32, 0x20C0_u16, true),
        (0, 0x20D4, true),
        (0, 0x20D5, false),
        (0, 0x20BF, false),
        (0, 0x7805, true),
        (0, 0x77FF, false),
        (1, 0x20D5, true),
    ] {
        let _towns = TestTowns::new();
        let codec = TestCodec::new(SaveLoadVersion(357));
        let row = [grfid.to_be_bytes().to_vec(), r#type.to_be_bytes().to_vec()].concat();
        let loaded = codec.load(&CITY, &array(CH_TABLE, Some(&header), &[&row]));
        if accepted {
            assert_eq!(loaded.status, Ok(()), "{type:#x}");
        } else {
            assert_corrupt(&loaded, "Invalid town name generator");
        }
        assert_eq!(
            towns(|t| (t.townnametype, t.valid_history)),
            [(r#type, 0b10)]
        );
    }
}

/// A town's own name and the text a Game Script gave it. The introducer of an encoded string
/// (`SCC_ENCODED`, U+E000) stays, since `SLF_ALLOW_CONTROL` is set, and a newline loads as `?`,
/// since `SLF_ALLOW_NEWLINE` is not. A town without a name or a text has neither.
#[test]
fn city_reads_the_name_and_the_text() {
    let _lock = lock();
    let header = [
        field(FILE_U16, b"townnametype"),
        field(FILE_STRING, b"name"),
        field(FILE_STRING, b"text"),
        vec![0],
    ]
    .concat();
    let (name, text) = ("Ærø", "a\n\u{E000}41");
    let row = |name: &str, text: &str| {
        [
            0x20C0_u16.to_be_bytes().to_vec(),
            gamma(name.len()),
            name.as_bytes().to_vec(),
            gamma(text.len()),
            text.as_bytes().to_vec(),
        ]
        .concat()
    };
    let _towns = TestTowns::new();
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let rows = [row(name, text), row("", "")];
    let loaded = codec.load(
        &CITY,
        &array(CH_TABLE, Some(&header), &[&rows[0], &rows[1]]),
    );
    assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
    assert_eq!(
        towns(|t| (t.name.as_slice().to_vec(), t.text.as_slice().to_vec())),
        [(name.into(), "a?\u{E000}41".into()), (vec![], vec![])]
    );
}

/// Version 357 stores the lengths of the supplied and received lists. A supplied statistic whose
/// four values are zero gets no row, the others keep their cargo, and a received list shorter than
/// the effects leaves the rest. A longer supplied list than the cargo types is refused.
#[test]
fn city_reads_list_lengths_and_skips_empty_statistics() {
    let _lock = lock();
    let statistic = |kind: u8| {
        [
            field(kind, b"old_max"),
            field(kind, b"new_max"),
            field(kind, b"old_act"),
            field(kind, b"new_act"),
            vec![0],
        ]
        .concat()
    };
    let header = [
        field(FILE_U16, b"townnametype"),
        field(FILE_STRUCT, b"supplied"),
        field(FILE_STRUCT, b"received"),
        vec![0],
        statistic(FILE_U32),
        statistic(FILE_U16),
    ]
    .concat();
    let supplied = |values: [u32; 4]| values.map(u32::to_be_bytes).concat();
    let received = |values: [u16; 4]| values.map(u16::to_be_bytes).concat();
    let name = 0x20C0_u16.to_be_bytes().to_vec();
    let row = [
        name.clone(),
        gamma(4),
        supplied([70_000, 2, 3, 4]),
        supplied([0; 4]),
        supplied([0, 0, 0, 5]),
        supplied([0; 4]),
        gamma(2),
        received([11, 12, 13, 14]),
        received([21, 22, 23, 24]),
    ]
    .concat();
    {
        let _towns = TestTowns::new();
        let codec = TestCodec::new(SaveLoadVersion(357));
        let loaded = codec.load(&CITY, &array(CH_TABLE, Some(&header), &[&row]));
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 0));
        towns(|t| {
            let rows: Vec<_> = t
                .supplied
                .iter()
                .map(|s| {
                    assert!(
                        s.history[2..]
                            .iter()
                            .all(|h| *h == SuppliedHistory::default())
                    );
                    let month = |n: usize| (s.history[n].production, s.history[n].transported);
                    (s.cargo.base(), month(0), month(1))
                })
                .collect();
            assert_eq!(rows, [(0, (2, 4), (70_000, 3)), (2, (0, 5), (0, 0))]);
            let received = t
                .received
                .map(|r| [r.old_max, r.new_max, r.old_act, r.new_act]);
            assert_eq!(
                received,
                [
                    [11, 12, 13, 14],
                    [21, 22, 23, 24],
                    [0; 4],
                    [0; 4],
                    [0; 4],
                    [0; 4]
                ]
            );
        });
    }
    let _towns = TestTowns::new();
    let codec = TestCodec::new(SaveLoadVersion(357));
    let long = [name, gamma(65)].concat();
    let loaded = codec.load(&CITY, &array(CH_TABLE, Some(&header), &[&long]));
    assert_corrupt(&loaded, "List exceeds storage size");
}
