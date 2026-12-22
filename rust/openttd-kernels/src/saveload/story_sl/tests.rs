/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `STPE` and `STPA` over the production pools: the next sort value each leaves.
#![deny(unsafe_code)]

use super::{STPA, STPE};
use crate::objectives::fixture::TestObjectives;
use crate::saveload::chunks::RustChunkHandler;
use crate::saveload::test_codec::{
    CH_TABLE, FILE_STRING, FILE_U8, FILE_U16, FILE_U32, TestCodec, array, field,
};
use crate::saveload::{SL_STATUS_CORRUPT, SaveLoadVersion};
use crate::story_base::{
    STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL, set_story_page_element_next_sort_value,
    set_story_page_next_sort_value, story_page_element_next_sort_value, story_page_next_sort_value,
};

/// Each chunk sets its own counter to the largest sort value plus one: 1 for an empty chunk,
/// and 0 after `UINT32_MAX`. A load that fails leaves the counter alone.
#[test]
fn story_chunks_set_the_next_sort_value() {
    let _pools = TestObjectives::new();
    let elements = [
        field(FILE_U32, b"sort_value"),
        field(FILE_U16, b"page"),
        field(FILE_U8, b"type"),
        field(FILE_U32, b"referenced_id"),
        field(FILE_STRING, b"text"),
        vec![0],
    ]
    .concat();
    let pages = [
        field(FILE_U32, b"sort_value"),
        field(FILE_U32, b"date"),
        field(FILE_U8, b"company"),
        field(FILE_STRING, b"title"),
        vec![0],
    ]
    .concat();
    // Both rows hold a sort value, then members whose sizes differ, then a one-byte text.
    let row = |sort: u32, middle: usize| {
        [sort.to_be_bytes().to_vec(), vec![0; middle], vec![1, b't']].concat()
    };
    let chunks: [(&'static dyn RustChunkHandler, &[u8], usize); 2] =
        [(&STPE, &elements, 7), (&STPA, &pages, 5)];
    for (element, (handler, header, middle)) in [true, false].into_iter().zip(chunks) {
        for (sorts, expected) in [
            (vec![7, 40, 12], 41),
            (vec![u32::MAX, 3], 0),
            (Vec::new(), 1),
        ] {
            STORY_PAGE_ELEMENT_POOL.clean();
            STORY_PAGE_POOL.clean();
            set_story_page_element_next_sort_value(1000);
            set_story_page_next_sort_value(1000);
            let rows: Vec<Vec<u8>> = sorts.iter().map(|sort| row(*sort, middle)).collect();
            let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
            let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
            let bytes = array(CH_TABLE, Some(header), &rows);
            assert_eq!(codec.load(handler, &bytes).status, Ok(()));
            let counters = (
                story_page_element_next_sort_value(),
                story_page_next_sort_value(),
            );
            let wanted = if element {
                (expected, 1000)
            } else {
                (1000, expected)
            };
            assert_eq!(counters, wanted);
            if !sorts.is_empty() {
                // The same rows again: the first is refused, before the counter's store.
                set_story_page_element_next_sort_value(1000);
                set_story_page_next_sort_value(1000);
                assert_eq!(codec.load(handler, &bytes).status, Err(SL_STATUS_CORRUPT));
                assert_eq!(story_page_element_next_sort_value(), 1000);
                assert_eq!(story_page_next_sort_value(), 1000);
            }
        }
    }
}
