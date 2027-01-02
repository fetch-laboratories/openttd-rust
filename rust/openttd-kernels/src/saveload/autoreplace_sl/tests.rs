/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ERNW` decoded through the codec: the index errors of the renewal pool, the group
//! conversions of old savegames and the reference fixups. Expectations are
//! `autoreplace_sl.cpp`'s and `pool_func.hpp`'s.

use super::super::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_U16, FILE_U32, Loaded, TestCodec, array, field,
};
use super::super::{SL_STATUS_CORRUPT, SaveLoadAction};
use super::*;
use crate::autoreplace_base::fixture::TestEngineRenews;

/// Each renewal's index, `from`, `to` and group.
fn rows() -> Vec<(u16, u16, u16, u16)> {
    iterate()
        .map(|er| {
            (
                er.index().base(),
                er.from().base(),
                er.to().base(),
                er.group_id().base(),
            )
        })
        .collect()
}

/// A sparse table of renewals, each an index and its `from`, `to`, `next` and `group_id`.
fn sparse(rows: &[(u32, u16, u16, u32, u16)]) -> Vec<u8> {
    let header = [
        field(FILE_U16, b"from"),
        field(FILE_U16, b"to"),
        field(FILE_U32, b"next"),
        field(FILE_U16, b"group_id"),
        vec![0],
    ]
    .concat();
    let rows: Vec<Vec<u8>> = rows
        .iter()
        .map(|&(index, from, to, next, group)| {
            [
                super::super::test_codec::gamma(index as usize),
                from.to_be_bytes().to_vec(),
                to.to_be_bytes().to_vec(),
                next.to_be_bytes().to_vec(),
                group.to_be_bytes().to_vec(),
            ]
            .concat()
        })
        .collect();
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    array(CH_SPARSE_TABLE, Some(&header), &rows)
}

/// `EngineRenewID(index)` narrows the array index to 16 bits before the pool sees it: an index
/// from the pool's maximum on and one in use fail with the pool's messages, and the renewals
/// loaded before them stay.
#[test]
fn ernw_indices_narrow_then_meet_the_pools_checks() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let renews = TestEngineRenews::new();
    let services = codec.services();
    for (index, kept, error) in [
        (0x1_0002, vec![(0, 1, 2, 3), (2, 7, 8, 9)], ""),
        (
            64000,
            vec![(0, 1, 2, 3)],
            "EngineRenew index 64000 out of range (64000)",
        ),
        (
            0x1_0000,
            vec![(0, 1, 2, 3)],
            "EngineRenew index 0 already in use",
        ),
    ] {
        renews.clear();
        let Loaded {
            status, error: e, ..
        } = TestCodec::load_with(
            &services,
            &ERNW,
            &sparse(&[(0, 1, 2, 0, 3), (index, 7, 8, 0, 9)]),
        );
        assert_eq!(String::from_utf8_lossy(&e), error, "index {index}");
        assert_eq!(
            status,
            if error.is_empty() {
                Ok(())
            } else {
                Err(SL_STATUS_CORRUPT)
            }
        );
        assert_eq!(rows(), kept, "index {index}");
    }
}

/// Before `SLV_60` a renewal has no group and gets `ALL_GROUP`; from there to `SLV_71` only
/// `DEFAULT_GROUP` becomes `ALL_GROUP`; from `SLV_71` the group is kept.
#[test]
fn old_ernw_groups_become_all_group() {
    let all = GroupID::ALL_GROUP.base();
    let default = GroupID::DEFAULT_GROUP.base();
    let renews = TestEngineRenews::new();
    for (version, saved, loaded) in [
        (59_u16, None, all),
        (60, Some(default), all),
        (60, Some(4), 4),
        (70, Some(default), all),
        (71, Some(default), default),
    ] {
        renews.clear();
        let codec = TestCodec::new(SaveLoadVersion(version));
        let services = codec.services();
        // from, to, and `next` in 16 bits before `SLV_69`.
        let mut row = vec![0, 5, 0, 6];
        row.extend(vec![0; if version < 69 { 2 } else { 4 }]);
        if let Some(group) = saved {
            row.extend(group.to_be_bytes());
        }
        let result = TestCodec::load_with(&services, &ERNW, &array(CH_ARRAY, None, &[&row]));
        assert_eq!(result.status, Ok(()), "version {version}");
        assert_eq!(rows(), [(0, 5, 6, loaded)], "version {version}");
    }
}

/// `FixPointers` turns each `next` into the renewal it names, a null reference into null, and
/// a reference to a hole into the original's error.
#[test]
fn fix_pointers_links_the_renewals() {
    let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
    let renews = TestEngineRenews::new();
    let services = codec.services();
    for (reference, valid) in [(3, true), (2, false)] {
        renews.clear();
        let loaded = TestCodec::load_with(
            &services,
            &ERNW,
            &sparse(&[(0, 1, 2, reference, 3), (2, 7, 8, 0, 9)]),
        );
        assert_eq!(loaded.status, Ok(()));
        let fixed = TestCodec::read_with(&services, SaveLoadAction::SLA_PTRS, &[], |services| {
            ERNW.fix_pointers(services)
        });
        if !valid {
            assert_eq!(fixed.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(fixed.error, b"Referencing invalid EngineRenew");
            continue;
        }
        assert_eq!(fixed.status, Ok(()));
        let record = |index| {
            ENGINE_RENEW_POOL
                .get_if_valid(EngineRenewID::from_base(index))
                .expect("valid renewal")
        };
        let first = EngineRenewRef::of(record(0)).expect("renewal 0");
        assert_eq!(first.next(), record(2));
        assert!(
            EngineRenewRef::of(first.next())
                .expect("renewal 2")
                .next()
                .is_null()
        );
    }
}
