/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LEAT` and `LEAE` over the production pools: the narrowing of a table row's index to the
//! table ID's one byte, and an element row from when the rating was saved unsigned.
#![deny(unsafe_code)]

use super::{LEAE, LEAT};
use crate::league_base::{
    LEAGUE_TABLE_ELEMENT_POOL, LEAGUE_TABLE_POOL, LeagueTableElement, league_table_index,
};
use crate::league_type::LinkType;
use crate::objectives::fixture::TestObjectives;
use crate::saveload::test_codec::{
    CH_SPARSE_TABLE, CH_TABLE, FILE_STRING, FILE_U8, FILE_U32, FILE_U64, TestCodec, array, field,
    gamma,
};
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

/// Before `SLV_LINKGRAPH_EDGES` the rating's file type is unsigned; its 64 bits load as the
/// signed rating, and the members after it stay in step.
#[test]
#[expect(unsafe_code, reason = "reads the live element of the test")]
fn leae_reads_the_unsigned_rating_of_older_saves() {
    let _pools = TestObjectives::new();
    let header = [
        field(FILE_U8, b"table"),
        field(FILE_U64, b"rating"),
        field(FILE_U8, b"company"),
        field(FILE_STRING, b"text"),
        field(FILE_STRING, b"score"),
        field(FILE_U8, b"link.type"),
        field(FILE_U32, b"link.target"),
        vec![0],
    ]
    .concat();
    let row = |rating: u64| {
        [
            vec![4],
            rating.to_be_bytes().to_vec(),
            vec![2, 1, b't', 2, b's', b'c', 3, 0, 0, 0, 9],
        ]
        .concat()
    };
    let codec = TestCodec::new(SaveLoadVersion(303));
    let rows = [row(0xFEDC_BA98_7654_3210), row(0x0123_4567_89AB_CDEF)];
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let loaded = codec.load(&LEAE, &array(CH_TABLE, Some(&header), &rows));
    assert_eq!(loaded.status, Ok(()));
    let ratings: Vec<i64> = LEAGUE_TABLE_ELEMENT_POOL
        .iter()
        .map(|lte: *mut LeagueTableElement| {
            // SAFETY: A live item of the pool, which nothing changes during the read.
            let lte = unsafe { &*lte };
            assert_eq!((lte.table.base(), lte.company.base()), (4, 2));
            assert_eq!(
                (lte.text.as_slice(), lte.score.as_slice()),
                (&b"t"[..], &b"sc"[..])
            );
            assert_eq!((lte.link.r#type, lte.link.target), (LinkType::LT_TOWN, 9));
            lte.rating
        })
        .collect();
    assert_eq!(ratings, [-0x0123_4567_89AB_CDF0, 0x0123_4567_89AB_CDEF]);
}
