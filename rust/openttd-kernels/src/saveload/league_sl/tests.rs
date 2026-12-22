/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LEAT` over the production league table pool: the narrowing of a row's index to the
//! table ID's one byte.
#![deny(unsafe_code)]

use super::LEAT;
use crate::league_base::{LEAGUE_TABLE_POOL, league_table_index};
use crate::objectives::fixture::TestObjectives;
use crate::saveload::test_codec::{CH_SPARSE_TABLE, FILE_STRING, TestCodec, array, field, gamma};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};

/// An index converts to `uint8_t` before the pool tests it: 256 collides with index 0, and
/// 255 is out of range. Each refusal keeps the row before it.
#[test]
fn leat_narrows_each_index_before_the_refusals() {
    let _pools = TestObjectives::new();
    let header = [
        field(FILE_STRING, b"title"),
        field(FILE_STRING, b"header"),
        field(FILE_STRING, b"footer"),
        vec![0],
    ]
    .concat();
    let row = |index: usize| [gamma(index), vec![1, b't', 0, 1, b'f']].concat();
    for (index, error) in [
        (255, "LeagueTable index 255 out of range (255)"),
        (256, "LeagueTable index 0 already in use"),
    ] {
        LEAGUE_TABLE_POOL.clean();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let loaded = codec.load(
            &LEAT,
            &array(CH_SPARSE_TABLE, Some(&header), &[&row(0), &row(index)]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, error.as_bytes());
        let kept: Vec<u8> = LEAGUE_TABLE_POOL
            .iter()
            .map(|lt| league_table_index(lt).base())
            .collect();
        assert_eq!(kept, [0]);
    }
}
