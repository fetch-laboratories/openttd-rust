/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `DEPT` over the production depot pool: the narrowing of a row's index, the pool's two
//! refusals and the town of a row from before the town reference.
#![deny(unsafe_code)]

use super::DEPT;
use crate::depot_base::fixture::TestDepots;
use crate::depot_base::{DepotRef, iterate_depots};
use crate::saveload::chunks::RustChunkHandler;
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_I32, FILE_STRING, FILE_U16, FILE_U32, TestCodec, array, field,
    gamma,
};
use crate::saveload::{
    SL_STATUS_CORRUPT, SLRefType, SaveLoadAction, SaveLoadVersion, int_to_reference,
    reference_to_int,
};
use crate::town::Town;
use crate::town::record::fixture::TestTowns;
use std::cell::Cell;

/// The table header of `_depot_desc`.
fn header() -> Vec<u8> {
    [
        field(FILE_U32, b"xy"),
        field(FILE_U32, b"town"),
        field(FILE_U16, b"town_cn"),
        field(FILE_STRING, b"name"),
        field(FILE_I32, b"build_date"),
        vec![0],
    ]
    .concat()
}

/// A row of the sparse table: its index and name, with fixed other members.
fn row(index: usize, name: &[u8]) -> Vec<u8> {
    [
        gamma(index),
        vec![0, 0, 0, 17, 0, 0, 0, 0, 0, 9],
        gamma(name.len()),
        name.to_vec(),
        700_000_i32.to_be_bytes().to_vec(),
    ]
    .concat()
}

/// The name of a live depot.
#[expect(unsafe_code, reason = "reads the live depot's name")]
fn name(d: DepotRef) -> Vec<u8> {
    // SAFETY: The live depot's name, copied before any other access.
    unsafe { d.name().bytes() }.to_vec()
}

/// An index converts to `uint16_t` before the pool tests it: 65536 collides with index 0,
/// and 64000 is out of range. Each refusal keeps the rows before it.
#[test]
fn dept_narrows_each_index_before_the_refusals() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (index, error) in [
        (70, None),
        (0x1_0046, None),
        (64000, Some("Depot index 64000 out of range (64000)")),
        (0x1_0000, Some("Depot index 0 already in use")),
    ] {
        let _depots = TestDepots::new();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let rows = [row(0, b"first"), row(index, b"")];
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = codec.load(&DEPT, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
        let mut kept = vec![(0, b"first".to_vec())];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((70, Vec::new()));
        }
        let depots: Vec<_> = iterate_depots()
            .map(|d| (d.index().base(), name(d)))
            .collect();
        assert_eq!(depots, kept);
        assert!(iterate_depots().all(|d| d.xy().base() == 17 && d.town_cn() == 9));
    }
}

/// Before `SLV_141` each row keeps its own town's number until pointer fixing resolves it.
#[test]
fn dept_resolves_the_town_index_before_slv_141() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _depots = TestDepots::new();
    let pool = TestTowns::new();
    let [near, far] = [3, 0x104].map(|index| pool.add_at(index, |_| ()).addr());
    let codec = TestCodec::new(SaveLoadVersion(140));
    let services = codec.services();
    // The compat table's members before `SLV_141`: tile and town index.
    let rows: [&[u8]; 2] = [&[0, 0, 0, 17, 0, 3], &[0, 0, 0, 18, 1, 4]];
    let loaded = TestCodec::load_with(&services, &DEPT, &array(CH_ARRAY, None, &rows));
    assert_eq!(loaded.status, Ok(()));
    let towns = || -> Vec<_> {
        iterate_depots()
            .map(|d| (d.xy().base(), d.town().addr()))
            .collect()
    };
    assert_eq!(towns(), [(17, 3), (18, 0x104)]);

    let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
        DEPT.fix_pointers(services)
    });
    assert_eq!(fixed.status, Ok(()));
    assert_eq!(towns(), [(17, near), (18, far)]);
}

/// `IntToReference` and `ReferenceToInt` of `REF_TOWN`: 0 is no town, a number is the town's
/// index plus one, and the whole index is tested before it narrows to a `TownID`.
#[test]
fn town_references_are_indices_plus_one_over_the_live_pool() {
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pool = TestTowns::new();
    let [first, last] = [0, 3].map(|index| pool.add_at(index, |_| ()));
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let services = codec.services();
    for (reference, expected) in [
        (0, Some(std::ptr::null_mut())),
        (1, Some(first)),
        (2, None),
        (4, Some(last)),
        (5, None),
        (65536 + 1, None),
    ] {
        let resolved = Cell::new(None);
        let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
            let t = int_to_reference(services, reference, SLRefType::REF_TOWN)?;
            resolved.set(Some(t.cast::<Town>()));
            Ok(())
        });
        assert_eq!(resolved.get(), expected, "reference {reference}");
        if expected.is_none() {
            assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(fixed.error, b"Referencing invalid Town");
        }
        let Some(t) = expected else { continue };
        let (saved, _) = codec.write(|services| {
            let number = reference_to_int(services, t.cast_const().cast(), SLRefType::REF_TOWN);
            assert_eq!(number, reference);
            Ok(())
        });
        assert_eq!(saved, Ok(()));
    }
}
