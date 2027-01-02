/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Heightmap PNG/BMP codec oracle tests covering all 210 inputs of `heightmap_files.py`
//! (`codec-oracle.txt`, captured from pinned OpenTTD 15.3 via `tools/oracle-capture.py heightmap_codec`).

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::news_func::testing::{Effect, encoded, error_message, take};
use crate::oracle;
use crate::test_kit::TestDir;

const ORACLE: &str = include_str!("codec-oracle.txt");

const W: usize = 9;
const H: usize = 5;

const BLACK_WHITE: &[[u8; 3]] = &[[0, 0, 0], [255, 255, 255]];

fn grey16() -> Vec<[u8; 3]> {
    (0..16_u8).map(|i| [17 * i, 17 * i, 17 * i]).collect()
}

fn colour16() -> Vec<[u8; 3]> {
    (0..16_u8)
        .map(|i| {
            [
                255 - 16 * i,
                40 + 8 * i,
                ((u16::from(i) * 90) % 256) as u8,
            ]
        })
        .collect()
}

fn colour256() -> Vec<[u8; 3]> {
    (0..=255_u8)
        .map(|i| [i, i.wrapping_mul(5), 255 - i])
        .collect()
}

fn grid(limit: usize, width: usize, height: usize) -> Vec<Vec<u16>> {
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| u16::try_from((x * 7 + y * 13) % limit).expect("sample fits u16"))
                .collect()
        })
        .collect()
}

fn packed(row: &[u16], depth: usize) -> Vec<u8> {
    if depth == 16 {
        let mut out = Vec::with_capacity(row.len() * 2);
        for &v in row {
            out.extend_from_slice(&v.to_be_bytes());
        }
        return out;
    }
    if depth == 8 {
        return row
            .iter()
            .map(|&v| u8::try_from(v).expect("8-bit sample"))
            .collect();
    }
    let mut out = Vec::new();
    let mut byte = 0_u8;
    let mut used = 0_usize;
    for &v in row {
        let v = u8::try_from(v).expect("sub-byte sample");
        byte = (byte << depth) | v;
        used += depth;
        if used == 8 {
            out.push(byte);
            byte = 0;
            used = 0;
        }
    }
    if used > 0 {
        out.push(byte << (8 - used));
    }
    out
}

fn bmp_header(
    width: u32,
    height: u32,
    bpp: u16,
    palette: &[[u8; 3]],
    size: u32,
    planes: u16,
    compression: u32,
    colours: u32,
    gap: i32,
) -> Vec<u8> {
    let mut info = Vec::new();
    let mut table = Vec::new();
    if size == 12 {
        info.extend_from_slice(&size.to_le_bytes());
        info.extend_from_slice(&u16::try_from(width).expect("os2 width").to_le_bytes());
        info.extend_from_slice(&u16::try_from(height).expect("os2 height").to_le_bytes());
        info.extend_from_slice(&planes.to_le_bytes());
        info.extend_from_slice(&bpp.to_le_bytes());
        for &[r, g, b] in palette {
            table.extend_from_slice(&[b, g, r]);
        }
    } else {
        info.extend_from_slice(&size.to_le_bytes());
        info.extend_from_slice(&width.to_le_bytes());
        info.extend_from_slice(&height.to_le_bytes());
        info.extend_from_slice(&planes.to_le_bytes());
        info.extend_from_slice(&bpp.to_le_bytes());
        info.extend_from_slice(&compression.to_le_bytes());
        info.extend_from_slice(&0_u32.to_le_bytes());
        info.extend_from_slice(&0_i32.to_le_bytes());
        info.extend_from_slice(&0_i32.to_le_bytes());
        info.extend_from_slice(&colours.to_le_bytes());
        info.extend_from_slice(&0_u32.to_le_bytes());
        let target = usize::try_from(size).expect("header size");
        if info.len() < target {
            info.resize(target, 0);
        }
        for &[r, g, b] in palette {
            table.extend_from_slice(&[b, g, r, 0]);
        }
    }
    let base_offset = 14 + info.len() + table.len();
    let offset = u32::try_from(i64::try_from(base_offset).expect("offset") + i64::from(gap))
        .expect("non-negative offset");
    let mut out = Vec::with_capacity(base_offset);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&info);
    out.extend_from_slice(&table);
    out
}

fn bmp_pixels(bpp: u16, indices: &[Vec<u16>]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for row in indices.iter().rev() {
        let line = if bpp == 24 {
            let mut l = Vec::with_capacity(row.len() * 3);
            for &v in row {
                let v = u8::try_from(v).expect("24-bit pixel");
                l.extend_from_slice(&[v, v.wrapping_mul(3), v.wrapping_mul(7)]);
            }
            l
        } else {
            packed(row, usize::from(bpp))
        };
        let pad = (4 - (line.len() % 4)) % 4;
        pixels.extend_from_slice(&line);
        pixels.resize(pixels.len() + pad, 0);
    }
    pixels
}

fn plain_bmp(
    bpp: u16,
    palette: &[[u8; 3]],
    width: usize,
    size: u32,
    planes: u16,
    compression: u32,
    colours: Option<u32>,
    gap: i32,
) -> Vec<u8> {
    let limit = if bpp == 24 { 256 } else { 1_usize << bpp };
    let colours = colours.unwrap_or_else(|| u32::try_from(palette.len()).expect("palette len"));
    let mut out = bmp_header(
        u32::try_from(width).expect("width"),
        u32::try_from(H).expect("height"),
        bpp,
        palette,
        size,
        planes,
        compression,
        colours,
        gap,
    );
    out.extend_from_slice(&bmp_pixels(bpp, &grid(limit, width, H)));
    out
}

fn rle_bmp(bpp: u16, stream: &[u8]) -> Vec<u8> {
    let palette = if bpp == 8 { colour256() } else { colour16() };
    let compression = if bpp == 8 { 1 } else { 2 };
    let mut out = bmp_header(
        u32::try_from(W).expect("width"),
        u32::try_from(H).expect("height"),
        bpp,
        &palette,
        40,
        1,
        compression,
        u32::try_from(palette.len()).expect("palette len"),
        0,
    );
    out.extend_from_slice(stream);
    out
}

fn bmp_inputs() -> Vec<(String, Option<Vec<u8>>)> {
    let g16 = grey16();
    let c16 = colour16();
    let c256 = colour256();
    let eight = plain_bmp(8, &c256, W, 40, 1, 0, None, 0);
    let mut out: Vec<(String, Option<Vec<u8>>)> = vec![
        (
            "mono.bmp".into(),
            Some(plain_bmp(1, BLACK_WHITE, 8, 40, 1, 0, None, 0)),
        ),
        (
            "mono-odd.bmp".into(),
            Some(plain_bmp(1, BLACK_WHITE, W, 40, 1, 0, None, 0)),
        ),
        (
            "colour16.bmp".into(),
            Some(plain_bmp(4, &c16, W, 40, 1, 0, None, 0)),
        ),
        (
            "grey16.bmp".into(),
            Some(plain_bmp(4, &g16, W, 40, 1, 0, None, 0)),
        ),
        ("colour256.bmp".into(), Some(eight.clone())),
        (
            "rgb.bmp".into(),
            Some(plain_bmp(24, &[], W, 40, 1, 0, None, 0)),
        ),
    ];
    for width in 1..=4 {
        out.push((
            format!("rgb-{width}.bmp"),
            Some(plain_bmp(24, &[], width, 40, 1, 0, None, 0)),
        ));
    }
    let mut two16 = bmp_header(W as u32, H as u32, 4, &c16[..2], 40, 1, 0, 2, 0);
    two16.extend_from_slice(&bmp_pixels(4, &grid(2, W, H)));
    out.push(("two-of-16.bmp".into(), Some(two16)));
    let mut two256 = bmp_header(W as u32, H as u32, 8, &c256[..2], 40, 1, 0, 2, 0);
    two256.extend_from_slice(&bmp_pixels(8, &grid(2, W, H)));
    out.push(("two-of-256.bmp".into(), Some(two256)));
    out.push((
        "all-colours.bmp".into(),
        Some(plain_bmp(8, &c256, W, 40, 1, 0, Some(0), 0)),
    ));
    out.push((
        "os2-256.bmp".into(),
        Some(plain_bmp(8, &c256, W, 12, 1, 0, None, 0)),
    ));
    out.push((
        "os2-16.bmp".into(),
        Some(plain_bmp(4, &c16, W, 12, 1, 0, None, 0)),
    ));
    out.push((
        "os2-rgb.bmp".into(),
        Some(plain_bmp(24, &[], W, 12, 1, 0, None, 0)),
    ));
    out.push((
        "long-header.bmp".into(),
        Some(plain_bmp(8, &c256, W, 108, 1, 0, None, 0)),
    ));
    let mut gap_bmp = bmp_header(W as u32, H as u32, 8, &c256, 40, 1, 0, 256, 6);
    gap_bmp.extend_from_slice(&[0; 6]);
    gap_bmp.extend_from_slice(&bmp_pixels(8, &grid(256, W, H)));
    out.push(("gap.bmp".into(), Some(gap_bmp)));

    let line = b"\x00\x00";
    let end = b"\x00\x01";
    let long = b"\x0c\x4b";
    for bpp in [4_u16, 8] {
        let five: &[u8] = if bpp == 4 {
            b"\x00\x05\x12\x34\x50\x00"
        } else {
            b"\x00\x05\x01\x02\x03\x04\x05\x00"
        };
        let four: &[u8] = if bpp == 4 {
            b"\x00\x04\x67\x89"
        } else {
            b"\x00\x04\x06\x07\x08\x09"
        };
        let three: &[u8] = if bpp == 4 {
            b"\x00\x03\xab\xc0"
        } else {
            b"\x00\x03\x0a\x0b\x0c\x00"
        };
        let mut whole = Vec::new();
        for part in [
            five,
            b"\x04\x21",
            line,
            long,
            line,
            b"\x01\x35",
            five,
            b"\x03\x7e",
            line,
            four,
            five,
            line,
            b"\x05\x9d",
            four,
            end,
        ] {
            whole.extend_from_slice(part);
        }
        let mut unended = Vec::new();
        for _ in 0..4 {
            unended.extend_from_slice(long);
            unended.extend_from_slice(line);
        }
        unended.extend_from_slice(long);
        let mut early_end = Vec::new();
        early_end.extend_from_slice(three);
        early_end.extend_from_slice(line);
        early_end.extend_from_slice(b"\x02\x44");
        early_end.extend_from_slice(end);
        let mut delta = Vec::new();
        delta.extend_from_slice(b"\x02\x11\x00\x02\x03\x01\x02\x22\x00\x02\x00\x02\x02\x33");
        delta.extend_from_slice(end);
        let mut data_overrun = Vec::new();
        data_overrun.extend_from_slice(b"\x06\x11");
        data_overrun.extend_from_slice(four);
        data_overrun.extend_from_slice(end);
        let mut too_many_lines = Vec::new();
        for _ in 0..5 {
            too_many_lines.extend_from_slice(line);
        }
        too_many_lines.extend_from_slice(end);
        let cases: [(&str, Vec<u8>); 11] = [
            ("whole", whole),
            ("unended", unended),
            ("early-end", early_end),
            ("delta", delta),
            ("delta-aside", b"\x00\x02\x09\x00\x00\x01".to_vec()),
            ("delta-below", b"\x00\x02\x00\x05\x00\x01".to_vec()),
            ("delta-cut", b"\x00\x02".to_vec()),
            ("data-overrun", data_overrun),
            ("data-cut", b"\x00\x05\x12".to_vec()),
            ("too-many-lines", too_many_lines),
            ("cut", five.to_vec()),
        ];
        for (name, stream) in cases {
            out.push((format!("rle{bpp}-{name}.bmp"), Some(rle_bmp(bpp, &stream))));
        }
    }

    out.push(("truncated.bmp".into(), Some(eight[..eight.len() - 20].to_vec())));
    let mut header_only = b"BM".to_vec();
    header_only.resize(22, 0);
    out.push(("header.bmp".into(), Some(header_only)));
    let mut sig = b"BN".to_vec();
    sig.extend_from_slice(&eight[2..]);
    out.push(("signature.bmp".into(), Some(sig)));
    out.push((
        "header-size.bmp".into(),
        Some(plain_bmp(8, &c256, W, 8, 1, 0, None, 0)),
    ));
    let mut odd = eight.clone();
    odd[14] = 0x0d;
    out.push(("header-odd.bmp".into(), Some(odd)));
    out.push((
        "planes.bmp".into(),
        Some(plain_bmp(8, &c256, W, 40, 2, 0, None, 0)),
    ));
    let mut depth16 = bmp_header(W as u32, H as u32, 16, &[], 40, 1, 0, 0, 0);
    depth16.resize(depth16.len() + 100, 0);
    out.push(("depth16.bmp".into(), Some(depth16)));
    out.push((
        "compression3.bmp".into(),
        Some(plain_bmp(8, &c256, W, 40, 1, 3, None, 0)),
    ));
    out.push((
        "compressed-mono.bmp".into(),
        Some(plain_bmp(1, BLACK_WHITE, W, 40, 1, 1, None, 0)),
    ));
    let mut pal_long = bmp_header(W as u32, H as u32, 4, &c256[..17], 40, 1, 0, 17, 0);
    pal_long.extend_from_slice(&bmp_pixels(4, &grid(16, W, H)));
    out.push(("palette-long.bmp".into(), Some(pal_long)));
    out.push((
        "offset.bmp".into(),
        Some(plain_bmp(8, &c256, W, 40, 1, 0, None, -1)),
    ));
    let mut wide = bmp_header(8193, 1, 1, &[[0, 0, 0], [9, 9, 9]], 40, 1, 0, 2, 0);
    wide.resize(wide.len() + 1028, 0);
    out.push(("wide.bmp".into(), Some(wide)));
    let mut top_down = bmp_header(
        W as u32,
        (H as u32).wrapping_neg(),
        8,
        &c256,
        40,
        1,
        0,
        256,
        0,
    );
    top_down.extend_from_slice(&bmp_pixels(8, &grid(256, W, H)));
    out.push(("top-down.bmp".into(), Some(top_down)));
    out.push((
        "no-width.bmp".into(),
        Some(bmp_header(0, H as u32, 8, &c256, 40, 1, 0, 256, 0)),
    ));
    out.push(("missing.bmp".into(), None));
    out
}

#[cfg(feature = "zlib")]
mod png_inputs {
    use super::*;
    use crate::zlib::{DEFAULT_COMPRESSION, Deflate, Flush, MAX_WBITS, Status, crc32};

    const GREY: u8 = 0;
    const RGB: u8 = 2;
    const PALETTE: u8 = 3;
    const GREY_ALPHA: u8 = 4;
    const RGBA: u8 = 6;
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const ADAM7: [(usize, usize, usize, usize); 7] = [
        (0, 0, 8, 8),
        (4, 0, 8, 8),
        (0, 4, 4, 8),
        (2, 0, 4, 4),
        (0, 2, 2, 4),
        (1, 0, 2, 2),
        (0, 1, 1, 2),
    ];
    const KNOWN_ANCILLARY: [&str; 18] = [
        "bKGD", "cHRM", "eXIf", "gAMA", "hIST", "iCCP", "iTXt", "oFFs", "pCAL", "pHYs", "sBIT",
        "sCAL", "sPLT", "sRGB", "tEXt", "tIME", "tRNS", "zTXt",
    ];

    fn channels_of(colour: u8) -> usize {
        match colour {
            GREY | PALETTE => 1,
            RGB => 3,
            GREY_ALPHA => 2,
            RGBA => 4,
            _ => unreachable!(),
        }
    }

    fn zlib_compress(input: &[u8]) -> Vec<u8> {
        let mut stream = Deflate::new(DEFAULT_COMPRESSION, MAX_WBITS).expect("deflateInit");
        let mut out = Vec::new();
        let mut buf = [0_u8; 4096];
        let mut pos = 0;
        loop {
            let step = stream.deflate(&input[pos..], &mut buf, Flush::FINISH);
            pos += step.read;
            out.extend_from_slice(&buf[..step.written]);
            if step.status == Status::STREAM_END {
                break;
            }
            assert_eq!(step.status, Status::OK, "zlib deflate failed");
        }
        out
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend_from_slice(kind);
        body.extend_from_slice(data);
        let crc = crc32(0, &body);
        let mut out = Vec::with_capacity(12 + data.len());
        out.extend_from_slice(&u32::try_from(data.len()).expect("chunk len").to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    fn damaged(mut chunk: Vec<u8>) -> Vec<u8> {
        *chunk.last_mut().expect("non-empty chunk") ^= 1;
        chunk
    }

    fn paeth(a: u8, b: u8, c: u8) -> u8 {
        let p = i32::from(a) + i32::from(b) - i32::from(c);
        let pa = (p - i32::from(a)).abs();
        let pb = (p - i32::from(b)).abs();
        let pc = (p - i32::from(c)).abs();
        if pa <= pb && pa <= pc {
            a
        } else if pb <= pc {
            b
        } else {
            c
        }
    }

    fn filtered(kind: u8, row: &[u8], above: &[u8], step: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + row.len());
        out.push(kind);
        if kind == 0 {
            out.extend_from_slice(row);
            return out;
        }
        for (i, &value) in row.iter().enumerate() {
            let a = if i >= step { row[i - step] } else { 0 };
            let c = if i >= step { above[i - step] } else { 0 };
            let b = above[i];
            let guess = match kind {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => unreachable!(),
            };
            out.push(value.wrapping_sub(guess));
        }
        out
    }

    #[derive(Clone)]
    struct PngImage {
        width: usize,
        height: usize,
        depth: usize,
        colour: u8,
        samples: Vec<Vec<u16>>,
        palette: Option<Vec<[u8; 3]>>,
        interlaced: bool,
        filters: Vec<u8>,
    }

    #[derive(Default)]
    struct HeaderOverrides {
        width: Option<u32>,
        height: Option<u32>,
        depth: Option<u8>,
        colour: Option<u8>,
        compression: Option<u8>,
        filter: Option<u8>,
        interlace: Option<u8>,
    }

    #[derive(Default)]
    struct FileOverrides {
        header: Option<Vec<u8>>,
        plte: Option<Vec<u8>>,
        before: Vec<u8>,
        idat: Option<Vec<u8>>,
        after: Vec<u8>,
        end: Option<Vec<u8>>,
    }

    impl PngImage {
        fn header(&self, ov: &HeaderOverrides) -> Vec<u8> {
            let mut data = Vec::with_capacity(13);
            data.extend_from_slice(
                &ov.width
                    .unwrap_or_else(|| u32::try_from(self.width).expect("width"))
                    .to_be_bytes(),
            );
            data.extend_from_slice(
                &ov.height
                    .unwrap_or_else(|| u32::try_from(self.height).expect("height"))
                    .to_be_bytes(),
            );
            data.push(ov.depth.unwrap_or(u8::try_from(self.depth).expect("depth")));
            data.push(ov.colour.unwrap_or(self.colour));
            data.push(ov.compression.unwrap_or(0));
            data.push(ov.filter.unwrap_or(0));
            data.push(ov.interlace.unwrap_or(u8::from(self.interlaced)));
            png_chunk(b"IHDR", &data)
        }

        fn passes(&self) -> Vec<Vec<Vec<u16>>> {
            let ch = channels_of(self.colour);
            if !self.interlaced {
                return vec![self.samples.clone()];
            }
            let mut all = Vec::with_capacity(7);
            for (left, top, across, down) in ADAM7 {
                let cols: Vec<usize> = (left..self.width).step_by(across).collect();
                let mut rows = Vec::new();
                if !cols.is_empty() {
                    for row in self.samples.iter().skip(top).step_by(down) {
                        let mut out = Vec::with_capacity(cols.len() * ch);
                        for &x in &cols {
                            out.extend_from_slice(&row[x * ch..(x + 1) * ch]);
                        }
                        rows.push(out);
                    }
                }
                all.push(rows);
            }
            all
        }

        fn raw(&self) -> Vec<u8> {
            let step = (channels_of(self.colour) * self.depth / 8).max(1);
            let mut out = Vec::new();
            for (number, rows) in self.passes().into_iter().enumerate() {
                let mut above = Vec::new();
                for (n, samples) in rows.iter().enumerate() {
                    let row = packed(samples, self.depth);
                    if above.is_empty() {
                        above.resize(row.len(), 0);
                    }
                    let kind = self.filters[(n + number) % self.filters.len()];
                    out.extend_from_slice(&filtered(kind, &row, &above, step));
                    above = row;
                }
            }
            out
        }

        fn plte(&self) -> Vec<u8> {
            let Some(pal) = &self.palette else {
                return Vec::new();
            };
            let mut data = Vec::with_capacity(pal.len() * 3);
            for &c in pal {
                data.extend_from_slice(&c);
            }
            png_chunk(b"PLTE", &data)
        }

        fn file(&self, ov: FileOverrides) -> Vec<u8> {
            let mut out = SIGNATURE.to_vec();
            out.extend_from_slice(&ov.header.unwrap_or_else(|| self.header(&HeaderOverrides::default())));
            out.extend_from_slice(&ov.plte.unwrap_or_else(|| self.plte()));
            out.extend_from_slice(&ov.before);
            out.extend_from_slice(&ov.idat.unwrap_or_else(|| png_chunk(b"IDAT", &zlib_compress(&self.raw()))));
            out.extend_from_slice(&ov.after);
            out.extend_from_slice(&ov.end.unwrap_or_else(|| png_chunk(b"IEND", b"")));
            out
        }
    }

    fn picture(
        width: usize,
        height: usize,
        depth: usize,
        colour: u8,
        interlaced: bool,
    ) -> PngImage {
        let ch = channels_of(colour);
        let limit = 1_usize << depth;
        let mut samples: Vec<Vec<u16>> = (0..height)
            .map(|y| {
                (0..width * ch)
                    .map(|x| u16::try_from((x * 37 + y * y * 11 + x * y) % limit).expect("sample"))
                    .collect()
            })
            .collect();
        if depth == 16 {
            for row in &mut samples {
                for v in row {
                    *v = u16::try_from((usize::from(*v) * 1237) % limit).expect("16-bit sample");
                }
            }
        }
        let palette = (colour == PALETTE).then(|| colour256()[..limit].to_vec());
        PngImage {
            width,
            height,
            depth,
            colour,
            samples,
            palette,
            interlaced,
            filters: vec![4, 3, 2, 1, 0],
        }
    }

    fn pieces(parts: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in parts {
            out.extend_from_slice(&png_chunk(b"IDAT", part));
        }
        out
    }

    pub(super) fn all() -> Vec<(String, Option<Vec<u8>>)> {
        let mut out: Vec<(String, Option<Vec<u8>>)> = Vec::new();

        // 1. read_pngs()
        let kinds: &[(u8, usize, &str)] = &[
            (GREY, 1, "grey"),
            (GREY, 2, "grey"),
            (GREY, 4, "grey"),
            (GREY, 8, "grey"),
            (GREY, 16, "grey"),
            (PALETTE, 1, "palette"),
            (PALETTE, 2, "palette"),
            (PALETTE, 4, "palette"),
            (PALETTE, 8, "palette"),
            (RGB, 8, "rgb"),
            (RGB, 16, "rgb"),
            (GREY_ALPHA, 8, "grey-alpha"),
            (GREY_ALPHA, 16, "grey-alpha"),
            (RGBA, 8, "rgba"),
            (RGBA, 16, "rgba"),
        ];
        for &(colour, depth, kind_name) in kinds {
            for interlaced in [false, true] {
                let suffix = if interlaced { "-interlaced" } else { "" };
                let img = picture(11, 13, depth, colour, interlaced);
                out.push((
                    format!("{kind_name}{depth}{suffix}.png"),
                    Some(img.file(FileOverrides::default())),
                ));
            }
        }
        for width in 1..=5 {
            for height in 1..=5 {
                let depth = [1, 2, 4, 8][(width + height) % 4];
                let img = picture(width, height, depth, GREY, true);
                out.push((
                    format!("interlaced-{width}x{height}.png"),
                    Some(img.file(FileOverrides::default())),
                ));
            }
        }
        let mut state = 1405_u32;
        let mut noise_samples = Vec::with_capacity(150);
        for _ in 0..150 {
            let mut row = Vec::with_capacity(150);
            for _ in 0..150 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                row.push(u16::from(((state >> 16) & 0xFF) as u8));
            }
            noise_samples.push(row);
        }
        let noise = PngImage {
            width: 150,
            height: 150,
            depth: 8,
            colour: GREY,
            samples: noise_samples,
            palette: None,
            interlaced: false,
            filters: vec![0],
        };
        out.push(("noise.png".into(), Some(noise.file(FileOverrides::default()))));
        let pal_grey16 = PngImage {
            width: W,
            height: H,
            depth: 4,
            colour: PALETTE,
            samples: grid(16, W, H),
            palette: Some(grey16()),
            interlaced: false,
            filters: vec![0],
        };
        out.push((
            "palette-grey16.png".into(),
            Some(pal_grey16.file(FileOverrides::default())),
        ));
        let pal_col16 = PngImage {
            width: W,
            height: H,
            depth: 4,
            colour: PALETTE,
            samples: grid(16, W, H),
            palette: Some(colour16()),
            interlaced: false,
            filters: vec![0],
        };
        out.push((
            "palette-colour16.png".into(),
            Some(pal_col16.file(FileOverrides::default())),
        ));

        let grey = PngImage {
            width: W,
            height: H,
            depth: 8,
            colour: GREY,
            samples: grid(256, W, H),
            palette: None,
            interlaced: false,
            filters: vec![0],
        };
        let colours = PngImage {
            width: W,
            height: H,
            depth: 4,
            colour: PALETTE,
            samples: grid(16, W, H),
            palette: Some(colour16()),
            interlaced: false,
            filters: vec![0],
        };
        let rgb = picture(W, H, 8, RGB, false);

        // 2. refused_pngs()
        let sound = grey.file(FileOverrides::default());
        let raw = grey.raw();
        let stream = zlib_compress(&raw);
        let idat = png_chunk(b"IDAT", &stream);
        let end = png_chunk(b"IEND", b"");
        let mut window: u16 = 0x88 << 8;
        window += 31 - window % 31;

        let mut corrupt = SIGNATURE.to_vec();
        corrupt.resize(SIGNATURE.len() + 24, 0);
        out.push(("corrupt.png".into(), Some(corrupt)));
        let mut sig = vec![0x88];
        sig.extend_from_slice(&sound[1..]);
        out.push(("signature.png".into(), Some(sig)));
        let mut line_ends = sound.clone();
        let pos = line_ends
            .windows(2)
            .position(|w| w == b"\r\n")
            .expect("CRLF in signature");
        line_ends.remove(pos);
        out.push(("line-ends.png".into(), Some(line_ends)));
        out.push(("empty.png".into(), Some(Vec::new())));
        out.push((
            "chunk-length.png".into(),
            Some(grey.file(FileOverrides {
                before: b"\x80\x00\x00\x00tEXt".to_vec(),
                ..Default::default()
            })),
        ));
        out.push((
            "chunk-name.png".into(),
            Some(grey.file(FileOverrides {
                before: png_chunk(b"t3Xt", b""),
                ..Default::default()
            })),
        ));
        out.push((
            "header-crc.png".into(),
            Some(grey.file(FileOverrides {
                header: Some(damaged(grey.header(&HeaderOverrides::default()))),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-crc.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(damaged(colours.plte())),
                ..Default::default()
            })),
        ));
        out.push((
            "data-crc.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(damaged(idat)),
                ..Default::default()
            })),
        ));
        out.push((
            "end-crc.png".into(),
            Some(grey.file(FileOverrides {
                end: Some(damaged(end)),
                ..Default::default()
            })),
        ));
        out.push((
            "critical.png".into(),
            Some(grey.file(FileOverrides {
                before: png_chunk(b"ABCD", b"xyz"),
                ..Default::default()
            })),
        ));
        out.push((
            "critical-behind.png".into(),
            Some(grey.file(FileOverrides {
                after: png_chunk(b"ABCD", b"xyz"),
                ..Default::default()
            })),
        ));
        out.push((
            "header-twice.png".into(),
            Some(grey.file(FileOverrides {
                before: grey.header(&HeaderOverrides::default()),
                ..Default::default()
            })),
        ));
        out.push((
            "header-behind.png".into(),
            Some(grey.file(FileOverrides {
                after: grey.header(&HeaderOverrides::default()),
                ..Default::default()
            })),
        ));
        out.push((
            "header-length.png".into(),
            Some(grey.file(FileOverrides {
                header: Some(png_chunk(b"IHDR", &[0; 12])),
                ..Default::default()
            })),
        ));
        out.push((
            "header-side.png".into(),
            Some(grey.file(FileOverrides {
                header: Some(grey.header(&HeaderOverrides {
                    width: Some(1 << 31),
                    ..Default::default()
                })),
                ..Default::default()
            })),
        ));
        let invalid_hdrs: [(&str, HeaderOverrides); 12] = [
            (
                "no-width.png",
                HeaderOverrides {
                    width: Some(0),
                    ..Default::default()
                },
            ),
            (
                "no-height.png",
                HeaderOverrides {
                    height: Some(0),
                    ..Default::default()
                },
            ),
            (
                "width-limit.png",
                HeaderOverrides {
                    width: Some(1_000_001),
                    ..Default::default()
                },
            ),
            (
                "height-limit.png",
                HeaderOverrides {
                    height: Some(1_000_001),
                    ..Default::default()
                },
            ),
            (
                "depth.png",
                HeaderOverrides {
                    depth: Some(3),
                    ..Default::default()
                },
            ),
            (
                "colour-type.png",
                HeaderOverrides {
                    colour: Some(5),
                    ..Default::default()
                },
            ),
            (
                "depth-of-rgb.png",
                HeaderOverrides {
                    depth: Some(4),
                    colour: Some(RGB),
                    ..Default::default()
                },
            ),
            (
                "depth-of-palette.png",
                HeaderOverrides {
                    depth: Some(16),
                    colour: Some(PALETTE),
                    ..Default::default()
                },
            ),
            (
                "interlace.png",
                HeaderOverrides {
                    interlace: Some(2),
                    ..Default::default()
                },
            ),
            (
                "compression.png",
                HeaderOverrides {
                    compression: Some(1),
                    ..Default::default()
                },
            ),
            (
                "filter-method.png",
                HeaderOverrides {
                    filter: Some(1),
                    ..Default::default()
                },
            ),
            (
                "all-of-header.png",
                HeaderOverrides {
                    width: Some(0),
                    height: Some(0),
                    depth: Some(0),
                    colour: Some(7),
                    compression: Some(9),
                    filter: Some(9),
                    interlace: Some(9),
                },
            ),
        ];
        for (name, ov) in invalid_hdrs {
            out.push((
                name.into(),
                Some(grey.file(FileOverrides {
                    header: Some(grey.header(&ov)),
                    ..Default::default()
                })),
            ));
        }
        out.push((
            "no-palette.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(Vec::new()),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-long.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &[0; 771])),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-uneven.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &[0; 10])),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-empty.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", b"")),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-empty-rgb.png".into(),
            Some(rgb.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", b"")),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-twice.png".into(),
            Some(colours.file(FileOverrides {
                before: colours.plte(),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-behind.png".into(),
            Some(colours.file(FileOverrides {
                after: colours.plte(),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-twice-grey.png".into(),
            Some(grey.file(FileOverrides {
                plte: Some(colours.plte()),
                after: colours.plte(),
                ..Default::default()
            })),
        ));
        let mut huge_plte = 9_000_000_u32.to_be_bytes().to_vec();
        huge_plte.extend_from_slice(b"PLTE");
        out.push((
            "palette-huge.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(huge_plte),
                ..Default::default()
            })),
        ));
        let mut filter5_raw = vec![5];
        filter5_raw.extend_from_slice(&raw[1..]);
        out.push((
            "filter5.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &zlib_compress(&filter5_raw))),
                ..Default::default()
            })),
        ));
        let mut win_stream = window.to_be_bytes().to_vec();
        win_stream.extend_from_slice(&stream[2..]);
        out.push((
            "window.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &win_stream)),
                ..Default::default()
            })),
        ));
        let mut dict_stream = b"\x78\xbb\x00\x00\x00\x01".to_vec();
        dict_stream.extend_from_slice(&stream[2..]);
        out.push((
            "dictionary.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &dict_stream)),
                ..Default::default()
            })),
        ));
        let mut hdr_stream = b"\x78\x9d".to_vec();
        hdr_stream.extend_from_slice(&stream[2..]);
        out.push((
            "stream-header.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &hdr_stream)),
                ..Default::default()
            })),
        ));
        let mut dmg_stream = stream[..2].to_vec();
        dmg_stream.push(0x07);
        dmg_stream.extend_from_slice(&stream[3..]);
        out.push((
            "stream-damaged.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &dmg_stream)),
                ..Default::default()
            })),
        ));
        out.push((
            "stream-short.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &stream[..stream.len() - 9])),
                ..Default::default()
            })),
        ));
        out.push((
            "rows-short.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &zlib_compress(&raw[..raw.len() - 1]))),
                ..Default::default()
            })),
        ));
        out.push((
            "stream-unended.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &stream[..stream.len() - 4])),
                ..Default::default()
            })),
        ));
        let mut interrupted = png_chunk(b"IDAT", &stream[..9]);
        interrupted.extend_from_slice(&png_chunk(b"tIME", &[0; 7]));
        interrupted.extend_from_slice(&png_chunk(b"IDAT", &stream[9..]));
        out.push((
            "stream-interrupted.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(interrupted),
                ..Default::default()
            })),
        ));
        let mut bad_cksum = stream[..stream.len() - 1].to_vec();
        bad_cksum.push(0);
        out.push((
            "checksum.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &bad_cksum)),
                ..Default::default()
            })),
        ));
        out.push((
            "no-end.png".into(),
            Some(grey.file(FileOverrides {
                end: Some(Vec::new()),
                ..Default::default()
            })),
        ));
        out.push(("cut-in-header.png".into(), Some(sound[..20].to_vec())));
        out.push((
            "cut-in-data.png".into(),
            Some(sound[..sound.len() - 20].to_vec()),
        ));
        let wide_dmg = PngImage {
            width: 8193,
            height: 1,
            depth: 8,
            colour: GREY,
            samples: vec![vec![7; 8193]],
            palette: None,
            interlaced: false,
            filters: vec![0],
        };
        out.push((
            "wide-damaged.png".into(),
            Some(wide_dmg.file(FileOverrides {
                idat: Some(png_chunk(b"IDAT", &stream)),
                ..Default::default()
            })),
        ));
        let mut wide_row = Vec::with_capacity(8193);
        for i in 0..8193 {
            wide_row.push(if i % 2 == 0 { 1 } else { 0 });
        }
        let wide = PngImage {
            width: 8193,
            height: 1,
            depth: 1,
            colour: GREY,
            samples: vec![wide_row],
            palette: None,
            interlaced: false,
            filters: vec![0],
        };
        out.push(("wide.png".into(), Some(wide.file(FileOverrides::default()))));
        let high_int = PngImage {
            width: 1,
            height: 8193,
            depth: 8,
            colour: GREY,
            samples: vec![vec![7]; 8193],
            palette: None,
            interlaced: true,
            filters: vec![0],
        };
        out.push((
            "high-interlaced.png".into(),
            Some(high_int.file(FileOverrides::default())),
        ));
        out.push(("missing.png".into(), None));

        for name in ["PLTE", "IDAT", "IEND"]
            .into_iter()
            .chain(KNOWN_ANCILLARY)
        {
            let tag: [u8; 4] = name.as_bytes().try_into().expect("4-byte tag");
            let mut hdr = png_chunk(&tag, &[0; 3]);
            hdr.extend_from_slice(&grey.header(&HeaderOverrides::default()));
            out.push((
                format!("{name}-first.png"),
                Some(grey.file(FileOverrides {
                    header: Some(hdr),
                    ..Default::default()
                })),
            ));
        }

        // 3. accepted_pngs()
        out.push((
            "text.png".into(),
            Some(grey.file(FileOverrides {
                before: png_chunk(b"tEXt", b"Title\0Hills"),
                ..Default::default()
            })),
        ));
        let mut unk_hdr = png_chunk(b"prVt", b"x");
        unk_hdr.extend_from_slice(&grey.header(&HeaderOverrides::default()));
        out.push((
            "unknown-first.png".into(),
            Some(grey.file(FileOverrides {
                header: Some(unk_hdr),
                ..Default::default()
            })),
        ));
        out.push((
            "text-crc.png".into(),
            Some(grey.file(FileOverrides {
                before: damaged(png_chunk(b"tEXt", b"Title\0Hills")),
                ..Default::default()
            })),
        ));
        out.push((
            "unknown-crc.png".into(),
            Some(grey.file(FileOverrides {
                after: damaged(png_chunk(b"prVt", b"x")),
                ..Default::default()
            })),
        ));
        let mut anc_before = Vec::new();
        anc_before.extend_from_slice(&png_chunk(b"gAMA", &[0; 3]));
        anc_before.extend_from_slice(&png_chunk(b"sBIT", &[0; 7]));
        anc_before.extend_from_slice(&png_chunk(b"eXIf", b"none of it"));
        let mut iccp = b"profile\0\0".to_vec();
        iccp.resize(iccp.len() + 100, 0);
        anc_before.extend_from_slice(&png_chunk(b"iCCP", &iccp));
        anc_before.extend_from_slice(&png_chunk(b"zTXt", b"key\0\0not a stream"));
        anc_before.extend_from_slice(&png_chunk(b"tRNS", &[0; 1]));
        out.push((
            "ancillary-content.png".into(),
            Some(rgb.file(FileOverrides {
                before: anc_before,
                after: png_chunk(b"pHYs", &[0; 9]),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-in-grey.png".into(),
            Some(grey.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &[0; 5])),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-in-rgb.png".into(),
            Some(rgb.file(FileOverrides {
                plte: Some(colours.plte()),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-long-rgb.png".into(),
            Some(rgb.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &[0; 771])),
                ..Default::default()
            })),
        ));
        out.push((
            "palette-uneven-rgb.png".into(),
            Some(rgb.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &[0; 4])),
                ..Default::default()
            })),
        ));
        let mut two_pltes = colours.plte();
        two_pltes.extend_from_slice(&colours.plte());
        out.push((
            "palettes-behind-rgb.png".into(),
            Some(rgb.file(FileOverrides {
                after: two_pltes,
                ..Default::default()
            })),
        ));
        out.push((
            "palette-behind-crc.png".into(),
            Some(rgb.file(FileOverrides {
                after: damaged(colours.plte()),
                ..Default::default()
            })),
        ));
        let cut_pal: Vec<u8> = colour256()[90..120]
            .iter()
            .flat_map(|c| c.iter().copied())
            .collect();
        out.push((
            "palette-cut.png".into(),
            Some(colours.file(FileOverrides {
                plte: Some(png_chunk(b"PLTE", &cut_pal)),
                ..Default::default()
            })),
        ));
        out.push((
            "end-data.png".into(),
            Some(grey.file(FileOverrides {
                end: Some(png_chunk(b"IEND", b"data")),
                ..Default::default()
            })),
        ));
        let mut behind = grey.file(FileOverrides::default());
        behind.resize(behind.len() + 9, 0);
        out.push(("behind-end.png".into(), Some(behind)));
        let one_byte_parts: Vec<&[u8]> = stream.chunks(1).collect();
        out.push((
            "pieces.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&one_byte_parts)),
                ..Default::default()
            })),
        ));
        out.push((
            "empty-pieces.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[b"", &stream[..20], b"", b"", &stream[20..], b""])),
                ..Default::default()
            })),
        ));
        out.push((
            "checksum-behind.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[&stream[..stream.len() - 4], b"\0\0\0\0"])),
                ..Default::default()
            })),
        ));
        out.push((
            "checksum-split.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[&stream[..stream.len() - 2], b"\0\0"])),
                ..Default::default()
            })),
        ));
        let mut stream_more = stream.clone();
        stream_more.extend_from_slice(b"more");
        out.push((
            "stream-long.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[&stream_more])),
                ..Default::default()
            })),
        ));
        let mut long_raw = raw;
        long_raw.resize(long_raw.len() + 3000, 0);
        let long_stream = zlib_compress(&long_raw);
        out.push((
            "rows-long.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[&long_stream])),
                ..Default::default()
            })),
        ));
        out.push((
            "data-behind.png".into(),
            Some(grey.file(FileOverrides {
                idat: Some(pieces(&[&stream, b"more"])),
                ..Default::default()
            })),
        ));
        let mut behind_text = png_chunk(b"tEXt", b"Title\0Hills");
        behind_text.extend_from_slice(&pieces(&[b"", b"more"]));
        out.push((
            "data-behind-text.png".into(),
            Some(grey.file(FileOverrides {
                after: behind_text,
                ..Default::default()
            })),
        ));

        out
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    h
}

fn error_name(bytes: &[u8]) -> &'static str {
    let table: [(StringID, &'static str); 7] = [
        #[cfg(feature = "zlib")]
        (STR_ERROR_PNGMAP, "PNGMAP"),
        #[cfg(not(feature = "zlib"))]
        (crate::table::strings::STR_ERROR_PNGMAP, "PNGMAP"),
        (STR_ERROR_BMPMAP, "BMPMAP"),
        (STR_ERROR_PNGMAP_FILE_NOT_FOUND, "NOT_FOUND"),
        #[cfg(feature = "zlib")]
        (STR_ERROR_PNGMAP_MISC, "MISC"),
        #[cfg(not(feature = "zlib"))]
        (crate::table::strings::STR_ERROR_PNGMAP_MISC, "MISC"),
        (crate::table::strings::STR_ERROR_PNGMAP_IMAGE_TYPE, "PNG_TYPE"),
        (STR_ERROR_HEIGHTMAP_TOO_LARGE, "TOO_LARGE"),
        (STR_ERROR_BMPMAP_IMAGE_TYPE, "BMP_TYPE"),
    ];
    for (id, name) in table {
        if bytes == encoded(id.base(), &[]) {
            return name;
        }
    }
    "OTHER"
}

fn format_errors(effects: Vec<Effect>) -> String {
    let mut out = Vec::new();
    for effect in effects {
        if let Effect::ShowErrorMessage {
            summary_msg,
            detailed_msg,
            wl,
            ..
        } = effect
        {
            out.push(format!(
                "{wl}:{}:{}",
                error_name(&summary_msg),
                error_name(&detailed_msg)
            ));
        }
    }
    if out.is_empty() {
        "-".to_owned()
    } else {
        out.join(",")
    }
}

fn format_stderr(lines: &[String]) -> String {
    if lines.is_empty() {
        "-".to_owned()
    } else {
        lines.join(" | ")
    }
}

#[test]
fn dimension_limits_and_greyscale_follow_the_original() {
    assert!(is_valid_heightmap_dimension(1, 1));
    assert!(is_valid_heightmap_dimension(8192, 8192));
    assert!(!is_valid_heightmap_dimension(8193, 1));
    assert!(!is_valid_heightmap_dimension(0, 5));
    assert!(!is_valid_heightmap_dimension(5, 0));
    assert!(!is_valid_heightmap_dimension(1, 8193));
    for (rgb, grey) in [
        ([0, 0, 0], 0),
        ([255, 255, 255], 255),
        ([255, 0, 0], 76),
        ([0, 255, 0], 149),
        ([0, 0, 255], 29),
    ] {
        assert_eq!(rgb_to_greyscale(rgb[0], rgb[1], rgb[2]), grey);
    }
}

/// The console, which the scenario reads, joins the summary and the detail.
#[test]
fn a_missing_file_is_an_error_with_a_summary_and_a_detail() {
    take();
    let missing = b"generation-missing";
    let types = [
        (DetailedFileType::DFT_HEIGHTMAP_BMP, STR_ERROR_BMPMAP),
        #[cfg(feature = "zlib")]
        (DetailedFileType::DFT_HEIGHTMAP_PNG, STR_ERROR_PNGMAP),
    ];
    for (dft, summary) in types {
        assert_eq!(get_heightmap_dimensions(dft, missing), None);
        let detail = encoded(STR_ERROR_PNGMAP_FILE_NOT_FOUND.base(), &[]);
        let wl = WarningLevel::WL_ERROR.to_underlying();
        let error = error_message(encoded(summary.base(), &[]), detail, wl);
        assert_eq!(take(), [error]);
    }
}

/// All 210 PNG and BMP inputs match pinned OpenTTD 15.3 dimensions, decoded greyscale pixel
/// FNV-1a hashes, error summaries/details, and `libpng` stderr lines (`codec-oracle.txt`).
#[cfg(feature = "zlib")]
#[test]
fn heightmap_codecs_match_original_oracle() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let sections = oracle::parse(ORACLE);
    let mut inputs = png_inputs::all();
    inputs.extend(bmp_inputs());
    assert_eq!(inputs.len(), 210);

    let mut cases = Vec::with_capacity(inputs.len());
    let mut dim_stderrs = Vec::with_capacity(inputs.len());
    let mut load_stderrs = Vec::with_capacity(inputs.len());

    for (name, data) in inputs {
        let rel = format!("scenario/heightmap/{name}");
        if let Some(bytes) = data {
            dir.write(&rel, &bytes);
        }
        let dft = if name.ends_with(".png") {
            DetailedFileType::DFT_HEIGHTMAP_PNG
        } else {
            DetailedFileType::DFT_HEIGHTMAP_BMP
        };
        take();
        let (dims, dim_said) = png::capture_stderr(|| get_heightmap_dimensions(dft, name.as_bytes()));
        let dim_err = format_errors(take());
        let (dim_ok, x, y) = match dims {
            Some((w, h)) => (1, w, h),
            None => (0, u32::MAX, u32::MAX),
        };

        take();
        let (loaded, load_said) =
            png::capture_stderr(|| read_height_map(dft, name.as_bytes(), true));
        let load_err = format_errors(take());
        let (load_ok, lx, ly, len, hash) = match loaded {
            Some(img) => (1, img.width, img.height, img.map.len(), fnv1a(&img.map)),
            None => (0, u32::MAX, u32::MAX, 0, 0),
        };

        cases.push((
            name.clone(),
            format!(
                "{name} {dim_ok} {x} {y} {dim_err} {load_ok} {lx} {ly} {len} {hash:016x} {load_err}"
            ),
        ));
        dim_stderrs.push((name.clone(), format_stderr(&dim_said)));
        load_stderrs.push((name, format_stderr(&load_said)));
    }

    assert_eq!(oracle::check(&sections, "case", cases), 210);
    assert_eq!(oracle::check(&sections, "dim-stderr", dim_stderrs), 210);
    assert_eq!(oracle::check(&sections, "load-stderr", load_stderrs), 210);
}

/// Without the `zlib` feature, every BMP input still matches the pinned OpenTTD 15.3 oracle.
#[cfg(not(feature = "zlib"))]
#[test]
fn bmp_heightmap_codec_matches_original_oracle() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let sections = oracle::parse(ORACLE);
    let case_section = sections.get("case").expect("case section");
    let bmps = bmp_inputs();
    let start = case_section.len() - bmps.len();
    for (offset, (name, data)) in bmps.into_iter().enumerate() {
        let rel = format!("scenario/heightmap/{name}");
        if let Some(bytes) = data {
            dir.write(&rel, &bytes);
        }
        take();
        let dims = get_heightmap_dimensions(DetailedFileType::DFT_HEIGHTMAP_BMP, name.as_bytes());
        let dim_err = format_errors(take());
        let (dim_ok, x, y) = match dims {
            Some((w, h)) => (1, w, h),
            None => (0, u32::MAX, u32::MAX),
        };
        take();
        let loaded = read_height_map(DetailedFileType::DFT_HEIGHTMAP_BMP, name.as_bytes(), true);
        let load_err = format_errors(take());
        let (load_ok, lx, ly, len, hash) = match loaded {
            Some(img) => (1, img.width, img.height, img.map.len(), fnv1a(&img.map)),
            None => (0, u32::MAX, u32::MAX, 0, 0),
        };
        let got = format!(
            "{name} {dim_ok} {x} {y} {dim_err} {load_ok} {lx} {ly} {len} {hash:016x} {load_err}"
        );
        let want = case_section.case(start + offset).expect("oracle BMP case");
        assert_eq!(got, want, "BMP oracle mismatch for {name}");
    }
}
