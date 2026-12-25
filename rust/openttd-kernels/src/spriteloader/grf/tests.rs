/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Row tables that lead outside the decompressed data, where the original reads what lies there.

use super::*;
use crate::debug::tests::take;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::fileio_type::Subdirectory;
use crate::sprite_file_type::SpriteFile;
use crate::test_kit::TestDir;

/// Decode a sprite with rows of transparent pixels, one pixel wide, whose decompressed data is
/// `data`, and return its warnings.
fn decode(height: u16, data: &[u8], container_format: u8) -> Vec<Vec<u8>> {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    // The compression of plain bytes, 128 at a time at most.
    let mut compressed = Vec::new();
    for bytes in data.chunks(0x80) {
        compressed.push(bytes.len().to_le_bytes()[0] & 0x7F);
        compressed.extend(bytes);
    }
    dir.write("newgrf/a.grf", &compressed);
    let mut file = SpriteFile::new(b"a.grf", Subdirectory::NEWGRF_DIR, false);
    let source = SpriteSource {
        file: SpriteFileRef::at(&raw mut file),
        file_pos: 0,
        sprite_type: SpriteType::Normal,
        control_flags: SpriteCacheCtrlFlags::default(),
    };
    source.file.seek_to(0, SEEK_SET);
    let mut sprite = Sprite {
        height,
        width: 1,
        colours: SpriteComponents::PALETTE,
        ..Sprite::default()
    };

    take();
    crate::news_func::testing::take();
    let num = data.len().try_into().unwrap();
    let decoded =
        source.decode_single_sprite(&mut sprite, num, 0x08, ZoomLevel::Normal, container_format);
    let warnings: Vec<_> = take().into_iter().map(|(_, _, text)| text).collect();
    assert_eq!(decoded.is_ok(), warnings.is_empty());
    warnings
}

const NO_WARNING: [&[u8]; 0] = [];
const CORRUPT: &[u8] = b"[126] Loading corrupted sprite from a at position 0";

// In the row tables of these two tests each entry is the offset 128, and what lies there is one too: a
// last run without pixels. So every row is valid whose entry is in the data. Only the first warning of
// a process is shown, so each corrupt sprite has a test of its own.

#[test]
fn a_row_table_longer_than_the_data_is_corrupt() {
    let data = [0x80, 0].repeat(65);
    assert_eq!(decode(65, &data, 1), NO_WARNING);
    assert_eq!(decode(66, &data, 1), [CORRUPT]);
}

#[test]
fn a_row_table_of_long_offsets_longer_than_the_data_is_corrupt() {
    let data = [0x80, 0, 0, 0].repeat(0x4001);
    assert_eq!(decode(0x4001, &data, 2), NO_WARNING);
    assert_eq!(decode(0x4002, &data, 2), [CORRUPT]);
}

#[test]
fn a_negative_row_offset_is_corrupt() {
    let mut data = vec![0; 0x1_0000];
    data[0x100] = 0x80;
    let mut decode_at = |offset: i32| {
        data[..4].copy_from_slice(&offset.to_le_bytes());
        decode(1, &data, 2)
    };
    assert_eq!(decode_at(0x100), NO_WARNING);
    assert_eq!(decode_at(-0x100), [CORRUPT]);
}
