/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of damaged bitmaps, whose readers must neither leave the bitmap nor loop without end.
//! What sound and damaged files mean is compared in `tools/simulation/heightmap_files.py`.

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::fileio_type::Subdirectory;
use crate::test_kit::TestDir;

/// The header of a bitmap of 9 by 5 pixels.
fn header(bpp: u16, compression: u32) -> Vec<u8> {
    let palette = if bpp == 24 { 0 } else { 4 << bpp };
    let mut data = b"BM\0\0\0\0\0\0\0\0".to_vec();
    data.extend(u32::to_le_bytes(54 + palette));
    for value in [40, 9, 5] {
        data.extend(u32::to_le_bytes(value));
    }
    data.extend([1, 0]);
    data.extend(bpp.to_le_bytes());
    data.extend(compression.to_le_bytes());
    data.resize(54 + palette as usize, 0);
    data
}

/// Each reader takes any bytes: some of the pseudo-random ones form each escape at each place.
#[test]
fn any_pixels_are_read_or_refused() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let mut state = 1405_u32;
    let mut random = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
        state >> 16
    };
    for (bpp, compression) in [(1, 0), (4, 0), (8, 0), (24, 0), (8, 1), (4, 2), (8, 2)] {
        let mut read = 0;
        for _ in 0..300 {
            let mut data = header(bpp, compression);
            for _ in 0..random() % 400 {
                // Small numbers are the escapes and their arguments.
                let value = random().to_le_bytes()[0];
                data.push(if value < 0xC0 { value % 6 } else { value });
            }
            dir.write("scenario/heightmap/a.bmp", &data);
            let mut file =
                RandomAccessFile::new(b"a.bmp", Subdirectory::HEIGHTMAP_DIR).expect("the file");
            let (info, _) = bmp_read_header(&mut file).expect("a sound header");
            assert_eq!((info.width, info.height), (9, 5));
            read += u32::from(bmp_read_bitmap(&mut file, &info).is_some());
        }
        assert!((1..300).contains(&read), "{bpp} {compression}: {read}");
    }
}
