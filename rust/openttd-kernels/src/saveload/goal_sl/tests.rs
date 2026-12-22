/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GOAL` over the production goal pool: the narrowing of a row's index, the pool's two
//! refusals and a row from before the progress and completed members.
#![deny(unsafe_code)]

use super::GOAL;
use crate::goal_base::{GOAL_POOL, Goal};
use crate::goal_type::GoalType;
use crate::objectives::fixture::TestObjectives;
use crate::saveload::test_codec::{
    CH_ARRAY, CH_SPARSE_TABLE, FILE_I8, FILE_STRING, FILE_U16, FILE_U32, TestCodec, array, field,
    gamma,
};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};

/// The table header of `_goals_desc`.
fn header() -> Vec<u8> {
    [
        field(FILE_U16, b"company"),
        field(FILE_U16, b"type"),
        field(FILE_U32, b"dst"),
        field(FILE_STRING, b"text"),
        field(FILE_STRING, b"progress"),
        field(FILE_I8, b"completed"),
        vec![0],
    ]
    .concat()
}

/// A row's members up to its text: company 3, a town destination 17.
fn members(text: &[u8]) -> Vec<u8> {
    [
        vec![0, 3, 0, 3, 0, 0, 0, 17],
        gamma(text.len()),
        text.to_vec(),
    ]
    .concat()
}

/// A row of the sparse table: its index and text, with fixed other members.
fn row(index: usize, text: &[u8]) -> Vec<u8> {
    [gamma(index), members(text), vec![2, b'5', b'%', 1]].concat()
}

/// Read each goal between accesses of the pool.
#[expect(unsafe_code, reason = "reads the live goals of the test")]
fn goals<T>(read: impl Fn(&Goal) -> T) -> Vec<T> {
    // SAFETY: Live items of the pool, which nothing changes during the read.
    GOAL_POOL.iter().map(|g| read(unsafe { &*g })).collect()
}

/// An index converts to `uint16_t` before the pool tests it: 65536 collides with index 0,
/// and 64000 is out of range. Each refusal keeps the rows before it.
#[test]
fn goal_narrows_each_index_before_the_refusals() {
    let _pools = TestObjectives::new();
    for (index, error) in [
        (70, None),
        (0x1_0046, None),
        (64000, Some("Goal index 64000 out of range (64000)")),
        (0x1_0000, Some("Goal index 0 already in use")),
    ] {
        GOAL_POOL.clean();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let rows = [row(0, b"first"), row(index, b"")];
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let loaded = codec.load(&GOAL, &array(CH_SPARSE_TABLE, Some(&header()), &rows));
        let mut kept = vec![(0, b"first".to_vec())];
        if let Some(error) = error {
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, error.as_bytes());
        } else {
            assert_eq!(loaded.status, Ok(()));
            kept.push((70, Vec::new()));
        }
        assert_eq!(goals(|g| (g.index.base(), g.text.to_vec())), kept);
        assert!(
            goals(|g| {
                g.company.base() == 3
                    && g.r#type == GoalType::GT_TOWN
                    && g.dst == 17
                    && g.progress.as_slice() == b"5%"
                    && g.completed
            })
            .into_iter()
            .all(|same| same)
        );
    }
}

/// Before `SLV_182` a row ends at its text, so the goal keeps an empty progress and is not
/// completed.
#[test]
fn goal_rows_before_slv_182_have_no_progress() {
    let _pools = TestObjectives::new();
    let codec = TestCodec::new(SaveLoadVersion(181));
    let (first, second) = (members(b"first"), members(b"second"));
    let loaded = codec.load(&GOAL, &array(CH_ARRAY, None, &[&first, &second]));
    assert_eq!(loaded.status, Ok(()));
    assert_eq!(
        goals(|g| (
            g.index.base(),
            g.text.to_vec(),
            g.progress.is_empty(),
            g.completed
        )),
        [
            (0, b"first".to_vec(), true, false),
            (1, b"second".to_vec(), true, false)
        ]
    );
}
