/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Heightmap PNG/BMP codec oracle tests covering all 210 inputs of `heightmap_files.py`
//! (`codec-oracle.txt`, captured from pinned `OpenTTD` 15.3 via `tools/oracle-capture.py heightmap_codec`).

use super::*;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::news_func::testing::{Effect, encoded, error_message, take};
use crate::oracle;
use crate::test_kit::TestDir;

const ORACLE: &str = include_str!("codec-oracle.txt");

const W: usize = 9;
const H: usize = 5;
const W_U32: u32 = 9;
const H_U32: u32 = 5;

const BLACK_WHITE: &[[u8; 3]] = &[[0, 0, 0], [255, 255, 255]];

fn grey16() -> Vec<[u8; 3]> {
    (0..16_u8).map(|i| [17 * i, 17 * i, 17 * i]).collect()
}

fn colour16() -> Vec<[u8; 3]> {
    (0..16_u8)
        .map(|i| [255 - 16 * i, 40 + 8 * i, i.wrapping_mul(90)])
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

#[derive(Clone, Copy)]
struct BmpSpec {
    size: u32,
    planes: u16,
    compression: u32,
    colours: Option<u32>,
    gap: i32,
}

impl BmpSpec {
    const PLAIN: Self = Self {
        size: 40,
        planes: 1,
        compression: 0,
        colours: None,
        gap: 0,
    };
}

fn bmp_header(width: u32, height: u32, bpp: u16, palette: &[[u8; 3]], spec: BmpSpec) -> Vec<u8> {
    let colours = spec
        .colours
        .unwrap_or_else(|| u32::try_from(palette.len()).expect("palette len"));
    let mut info = Vec::new();
    let mut table = Vec::new();
    if spec.size == 12 {
        info.extend_from_slice(&spec.size.to_le_bytes());
        info.extend_from_slice(&u16::try_from(width).expect("os2 width").to_le_bytes());
        info.extend_from_slice(&u16::try_from(height).expect("os2 height").to_le_bytes());
        info.extend_from_slice(&spec.planes.to_le_bytes());
        info.extend_from_slice(&bpp.to_le_bytes());
        for &[r, g, b] in palette {
            table.extend_from_slice(&[b, g, r]);
        }
    } else {
        info.extend_from_slice(&spec.size.to_le_bytes());
        info.extend_from_slice(&width.to_le_bytes());
        info.extend_from_slice(&height.to_le_bytes());
        info.extend_from_slice(&spec.planes.to_le_bytes());
        info.extend_from_slice(&bpp.to_le_bytes());
        info.extend_from_slice(&spec.compression.to_le_bytes());
        info.extend_from_slice(&0_u32.to_le_bytes());
        info.extend_from_slice(&0_i32.to_le_bytes());
        info.extend_from_slice(&0_i32.to_le_bytes());
        info.extend_from_slice(&colours.to_le_bytes());
        info.extend_from_slice(&0_u32.to_le_bytes());
        let target = usize::try_from(spec.size).expect("header size");
        if info.len() < target {
            info.resize(target, 0);
        }
        for &[r, g, b] in palette {
            table.extend_from_slice(&[b, g, r, 0]);
        }
    }
    let base_offset = 14 + info.len() + table.len();
    let offset = u32::try_from(i64::try_from(base_offset).expect("offset") + i64::from(spec.gap))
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

fn plain_bmp(bpp: u16, palette: &[[u8; 3]], width: usize, spec: BmpSpec) -> Vec<u8> {
    let limit = if bpp == 24 { 256 } else { 1_usize << bpp };
    let mut out = bmp_header(
        u32::try_from(width).expect("width"),
        H_U32,
        bpp,
        palette,
        spec,
    );
    out.extend_from_slice(&bmp_pixels(bpp, &grid(limit, width, H)));
    out
}

fn rle_bmp(bpp: u16, stream: &[u8]) -> Vec<u8> {
    let palette = if bpp == 8 { colour256() } else { colour16() };
    let compression = if bpp == 8 { 1 } else { 2 };
    let mut out = bmp_header(
        W_U32,
        H_U32,
        bpp,
        &palette,
        BmpSpec {
            compression,
            ..BmpSpec::PLAIN
        },
    );
    out.extend_from_slice(stream);
    out
}

fn bmp_valid_inputs(
    g16: &[[u8; 3]],
    c16: &[[u8; 3]],
    c256: &[[u8; 3]],
    eight: &[u8],
    out: &mut Vec<(String, Option<Vec<u8>>)>,
) {
    let os2 = BmpSpec {
        size: 12,
        ..BmpSpec::PLAIN
    };
    out.extend([
        (
            "mono.bmp".into(),
            Some(plain_bmp(1, BLACK_WHITE, 8, BmpSpec::PLAIN)),
        ),
        (
            "mono-odd.bmp".into(),
            Some(plain_bmp(1, BLACK_WHITE, W, BmpSpec::PLAIN)),
        ),
        (
            "colour16.bmp".into(),
            Some(plain_bmp(4, c16, W, BmpSpec::PLAIN)),
        ),
        (
            "grey16.bmp".into(),
            Some(plain_bmp(4, g16, W, BmpSpec::PLAIN)),
        ),
        ("colour256.bmp".into(), Some(eight.to_vec())),
        (
            "rgb.bmp".into(),
            Some(plain_bmp(24, &[], W, BmpSpec::PLAIN)),
        ),
    ]);
    for width in 1..=4 {
        out.push((
            format!("rgb-{width}.bmp"),
            Some(plain_bmp(24, &[], width, BmpSpec::PLAIN)),
        ));
    }
    let mut two16 = bmp_header(W_U32, H_U32, 4, &c16[..2], BmpSpec::PLAIN);
    two16.extend_from_slice(&bmp_pixels(4, &grid(2, W, H)));
    out.push(("two-of-16.bmp".into(), Some(two16)));
    let mut two256 = bmp_header(W_U32, H_U32, 8, &c256[..2], BmpSpec::PLAIN);
    two256.extend_from_slice(&bmp_pixels(8, &grid(2, W, H)));
    out.push(("two-of-256.bmp".into(), Some(two256)));
    out.extend([
        (
            "all-colours.bmp".into(),
            Some(plain_bmp(
                8,
                c256,
                W,
                BmpSpec {
                    colours: Some(0),
                    ..BmpSpec::PLAIN
                },
            )),
        ),
        ("os2-256.bmp".into(), Some(plain_bmp(8, c256, W, os2))),
        ("os2-16.bmp".into(), Some(plain_bmp(4, c16, W, os2))),
        ("os2-rgb.bmp".into(), Some(plain_bmp(24, &[], W, os2))),
        (
            "long-header.bmp".into(),
            Some(plain_bmp(
                8,
                c256,
                W,
                BmpSpec {
                    size: 108,
                    ..BmpSpec::PLAIN
                },
            )),
        ),
    ]);
    let mut gap_bmp = bmp_header(
        W_U32,
        H_U32,
        8,
        c256,
        BmpSpec {
            gap: 6,
            ..BmpSpec::PLAIN
        },
    );
    gap_bmp.extend_from_slice(&[0; 6]);
    gap_bmp.extend_from_slice(&bmp_pixels(8, &grid(256, W, H)));
    out.push(("gap.bmp".into(), Some(gap_bmp)));
}

fn bmp_rle_inputs(out: &mut Vec<(String, Option<Vec<u8>>)>) {
    let (line, end, long) = (b"\x00\x00", b"\x00\x01", b"\x0c\x4b");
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
        let whole: Vec<u8> = [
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
        ]
        .concat();
        let mut unended = Vec::new();
        for _ in 0..4 {
            unended.extend_from_slice(long);
            unended.extend_from_slice(line);
        }
        unended.extend_from_slice(long);
        let early_end = [three, line, b"\x02\x44", end].concat();
        let delta = [
            b"\x02\x11\x00\x02\x03\x01\x02\x22\x00\x02\x00\x02\x02\x33".as_slice(),
            end,
        ]
        .concat();
        let data_overrun = [b"\x06\x11".as_slice(), four, end].concat();
        let too_many_lines = [line.repeat(5).as_slice(), end].concat();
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
}

fn bmp_refused_inputs(c256: &[[u8; 3]], eight: &[u8], out: &mut Vec<(String, Option<Vec<u8>>)>) {
    out.push((
        "truncated.bmp".into(),
        Some(eight[..eight.len() - 20].to_vec()),
    ));
    let mut header_only = b"BM".to_vec();
    header_only.resize(22, 0);
    out.push(("header.bmp".into(), Some(header_only)));
    let mut sig = b"BN".to_vec();
    sig.extend_from_slice(&eight[2..]);
    out.push(("signature.bmp".into(), Some(sig)));
    out.push((
        "header-size.bmp".into(),
        Some(plain_bmp(
            8,
            c256,
            W,
            BmpSpec {
                size: 8,
                ..BmpSpec::PLAIN
            },
        )),
    ));
    let mut odd = eight.to_vec();
    odd[14] = 0x0d;
    out.push(("header-odd.bmp".into(), Some(odd)));
    out.push((
        "planes.bmp".into(),
        Some(plain_bmp(
            8,
            c256,
            W,
            BmpSpec {
                planes: 2,
                ..BmpSpec::PLAIN
            },
        )),
    ));
    let mut depth16 = bmp_header(W_U32, H_U32, 16, &[], BmpSpec::PLAIN);
    depth16.resize(depth16.len() + 100, 0);
    out.push(("depth16.bmp".into(), Some(depth16)));
    out.push((
        "compression3.bmp".into(),
        Some(plain_bmp(
            8,
            c256,
            W,
            BmpSpec {
                compression: 3,
                ..BmpSpec::PLAIN
            },
        )),
    ));
    out.push((
        "compressed-mono.bmp".into(),
        Some(plain_bmp(
            1,
            BLACK_WHITE,
            W,
            BmpSpec {
                compression: 1,
                ..BmpSpec::PLAIN
            },
        )),
    ));
    let mut pal_long = bmp_header(W_U32, H_U32, 4, &c256[..17], BmpSpec::PLAIN);
    pal_long.extend_from_slice(&bmp_pixels(4, &grid(16, W, H)));
    out.push(("palette-long.bmp".into(), Some(pal_long)));
    out.push((
        "offset.bmp".into(),
        Some(plain_bmp(
            8,
            c256,
            W,
            BmpSpec {
                gap: -1,
                ..BmpSpec::PLAIN
            },
        )),
    ));
    let mut wide = bmp_header(8193, 1, 1, &[[0, 0, 0], [9, 9, 9]], BmpSpec::PLAIN);
    wide.resize(wide.len() + 1028, 0);
    out.push(("wide.bmp".into(), Some(wide)));
    let mut top_down = bmp_header(W_U32, H_U32.wrapping_neg(), 8, c256, BmpSpec::PLAIN);
    top_down.extend_from_slice(&bmp_pixels(8, &grid(256, W, H)));
    out.push(("top-down.bmp".into(), Some(top_down)));
    out.push((
        "no-width.bmp".into(),
        Some(bmp_header(0, H_U32, 8, c256, BmpSpec::PLAIN)),
    ));
    out.push(("missing.bmp".into(), None));
}

fn bmp_inputs() -> Vec<(String, Option<Vec<u8>>)> {
    let (g16, c16, c256) = (grey16(), colour16(), colour256());
    let eight = plain_bmp(8, &c256, W, BmpSpec::PLAIN);
    let mut out = Vec::new();
    bmp_valid_inputs(&g16, &c16, &c256, &eight, &mut out);
    bmp_rle_inputs(&mut out);
    bmp_refused_inputs(&c256, &eight, &mut out);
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

    fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend_from_slice(&kind);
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
                3 => a.midpoint(b),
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
            png_chunk(*b"IHDR", &data)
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
            png_chunk(*b"PLTE", &data)
        }

        fn file(&self, ov: FileOverrides) -> Vec<u8> {
            let mut out = SIGNATURE.to_vec();
            out.extend_from_slice(
                &ov.header
                    .unwrap_or_else(|| self.header(&HeaderOverrides::default())),
            );
            out.extend_from_slice(&ov.plte.unwrap_or_else(|| self.plte()));
            out.extend_from_slice(&ov.before);
            out.extend_from_slice(
                &ov.idat
                    .unwrap_or_else(|| png_chunk(*b"IDAT", &zlib_compress(&self.raw()))),
            );
            out.extend_from_slice(&ov.after);
            out.extend_from_slice(&ov.end.unwrap_or_else(|| png_chunk(*b"IEND", b"")));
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
            out.extend_from_slice(&png_chunk(*b"IDAT", part));
        }
        out
    }

    struct PngFixtures {
        grey: PngImage,
        colours: PngImage,
        rgb: PngImage,
        sound: Vec<u8>,
        raw_bytes: Vec<u8>,
        stream: Vec<u8>,
    }

    fn read_pngs(out: &mut Vec<(String, Option<Vec<u8>>)>) {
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
                row.push(u16::from(state.to_le_bytes()[2]));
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
        out.push((
            "noise.png".into(),
            Some(noise.file(FileOverrides::default())),
        ));
        for (name, palette) in [
            ("palette-grey16.png", grey16()),
            ("palette-colour16.png", colour16()),
        ] {
            let img = PngImage {
                width: W,
                height: H,
                depth: 4,
                colour: PALETTE,
                samples: grid(16, W, H),
                palette: Some(palette),
                interlaced: false,
                filters: vec![0],
            };
            out.push((name.into(), Some(img.file(FileOverrides::default()))));
        }
    }

    impl FileOverrides {
        fn header(v: Vec<u8>) -> Self {
            Self {
                header: Some(v),
                ..Default::default()
            }
        }
        fn plte(v: Vec<u8>) -> Self {
            Self {
                plte: Some(v),
                ..Default::default()
            }
        }
        fn before(v: Vec<u8>) -> Self {
            Self {
                before: v,
                ..Default::default()
            }
        }
        fn idat(v: Vec<u8>) -> Self {
            Self {
                idat: Some(v),
                ..Default::default()
            }
        }
        fn after(v: Vec<u8>) -> Self {
            Self {
                after: v,
                ..Default::default()
            }
        }
        fn end(v: Vec<u8>) -> Self {
            Self {
                end: Some(v),
                ..Default::default()
            }
        }
    }

    fn push_files(
        out: &mut Vec<(String, Option<Vec<u8>>)>,
        img: &PngImage,
        cases: impl IntoIterator<Item = (&'static str, FileOverrides)>,
    ) {
        for (name, ov) in cases {
            out.push((name.into(), Some(img.file(ov))));
        }
    }

    fn refused_framing(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let idat = png_chunk(*b"IDAT", &fx.stream);
        let end = png_chunk(*b"IEND", b"");
        let mut corrupt = SIGNATURE.to_vec();
        corrupt.resize(SIGNATURE.len() + 24, 0);
        let sig = [&[0x88_u8][..], &fx.sound[1..]].concat();
        let mut line_ends = fx.sound.clone();
        let pos = line_ends
            .windows(2)
            .position(|w| w == b"\r\n")
            .expect("CRLF in signature");
        line_ends.remove(pos);
        out.extend([
            ("corrupt.png".into(), Some(corrupt)),
            ("signature.png".into(), Some(sig)),
            ("line-ends.png".into(), Some(line_ends)),
            ("empty.png".into(), Some(Vec::new())),
        ]);
        let def_hdr = fx.grey.header(&HeaderOverrides::default());
        let side_hdr = fx.grey.header(&HeaderOverrides {
            width: Some(1 << 31),
            ..Default::default()
        });
        push_files(
            out,
            &fx.grey,
            [
                (
                    "chunk-length.png",
                    FileOverrides::before(b"\x80\x00\x00\x00tEXt".to_vec()),
                ),
                (
                    "chunk-name.png",
                    FileOverrides::before(png_chunk(*b"t3Xt", b"")),
                ),
                (
                    "header-crc.png",
                    FileOverrides::header(damaged(def_hdr.clone())),
                ),
            ],
        );
        push_files(
            out,
            &fx.colours,
            [(
                "palette-crc.png",
                FileOverrides::plte(damaged(fx.colours.plte())),
            )],
        );
        push_files(
            out,
            &fx.grey,
            [
                ("data-crc.png", FileOverrides::idat(damaged(idat))),
                ("end-crc.png", FileOverrides::end(damaged(end))),
                (
                    "critical.png",
                    FileOverrides::before(png_chunk(*b"ABCD", b"xyz")),
                ),
                (
                    "critical-behind.png",
                    FileOverrides::after(png_chunk(*b"ABCD", b"xyz")),
                ),
                ("header-twice.png", FileOverrides::before(def_hdr.clone())),
                ("header-behind.png", FileOverrides::after(def_hdr)),
                (
                    "header-length.png",
                    FileOverrides::header(png_chunk(*b"IHDR", &[0; 12])),
                ),
                ("header-side.png", FileOverrides::header(side_hdr)),
            ],
        );
    }

    fn refused_headers(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut add = |name: &str, edit: fn(&mut HeaderOverrides)| {
            let mut ov = HeaderOverrides::default();
            edit(&mut ov);
            out.push((
                name.into(),
                Some(fx.grey.file(FileOverrides::header(fx.grey.header(&ov)))),
            ));
        };
        add("no-width.png", |o| o.width = Some(0));
        add("no-height.png", |o| o.height = Some(0));
        add("width-limit.png", |o| o.width = Some(1_000_001));
        add("height-limit.png", |o| o.height = Some(1_000_001));
        add("depth.png", |o| o.depth = Some(3));
        add("colour-type.png", |o| o.colour = Some(5));
        add("depth-of-rgb.png", |o| {
            o.depth = Some(4);
            o.colour = Some(RGB);
        });
        add("depth-of-palette.png", |o| {
            o.depth = Some(16);
            o.colour = Some(PALETTE);
        });
        add("interlace.png", |o| o.interlace = Some(2));
        add("compression.png", |o| o.compression = Some(1));
        add("filter-method.png", |o| o.filter = Some(1));
        add("all-of-header.png", |o| {
            *o = HeaderOverrides {
                width: Some(0),
                height: Some(0),
                depth: Some(0),
                colour: Some(7),
                compression: Some(9),
                filter: Some(9),
                interlace: Some(9),
            };
        });
    }

    fn refused_palettes(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut huge_plte = 9_000_000_u32.to_be_bytes().to_vec();
        huge_plte.extend_from_slice(b"PLTE");
        out.extend([
            (
                "no-palette.png".into(),
                Some(fx.colours.file(FileOverrides {
                    plte: Some(Vec::new()),
                    ..Default::default()
                })),
            ),
            (
                "palette-long.png".into(),
                Some(fx.colours.file(FileOverrides {
                    plte: Some(png_chunk(*b"PLTE", &[0; 771])),
                    ..Default::default()
                })),
            ),
            (
                "palette-uneven.png".into(),
                Some(fx.colours.file(FileOverrides {
                    plte: Some(png_chunk(*b"PLTE", &[0; 10])),
                    ..Default::default()
                })),
            ),
            (
                "palette-empty.png".into(),
                Some(fx.colours.file(FileOverrides {
                    plte: Some(png_chunk(*b"PLTE", b"")),
                    ..Default::default()
                })),
            ),
            (
                "palette-empty-rgb.png".into(),
                Some(fx.rgb.file(FileOverrides {
                    plte: Some(png_chunk(*b"PLTE", b"")),
                    ..Default::default()
                })),
            ),
            (
                "palette-twice.png".into(),
                Some(fx.colours.file(FileOverrides {
                    before: fx.colours.plte(),
                    ..Default::default()
                })),
            ),
            (
                "palette-behind.png".into(),
                Some(fx.colours.file(FileOverrides {
                    after: fx.colours.plte(),
                    ..Default::default()
                })),
            ),
            (
                "palette-twice-grey.png".into(),
                Some(fx.grey.file(FileOverrides {
                    plte: Some(fx.colours.plte()),
                    after: fx.colours.plte(),
                    ..Default::default()
                })),
            ),
            (
                "palette-huge.png".into(),
                Some(fx.colours.file(FileOverrides {
                    plte: Some(huge_plte),
                    ..Default::default()
                })),
            ),
        ]);
    }

    fn refused_streams(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut window: u16 = 0x88 << 8;
        window += 31 - window % 31;
        let filter5_raw = [b"\x05".as_slice(), &fx.raw_bytes[1..]].concat();
        let win_stream = [window.to_be_bytes().as_slice(), &fx.stream[2..]].concat();
        let dict_stream = [b"\x78\xbb\x00\x00\x00\x01".as_slice(), &fx.stream[2..]].concat();
        let hdr_stream = [b"\x78\x9d".as_slice(), &fx.stream[2..]].concat();
        let dmg_stream = [&fx.stream[..2], b"\x07".as_slice(), &fx.stream[3..]].concat();
        let interrupted = [
            png_chunk(*b"IDAT", &fx.stream[..9]),
            png_chunk(*b"tIME", &[0; 7]),
            png_chunk(*b"IDAT", &fx.stream[9..]),
        ]
        .concat();
        let bad_cksum = [&fx.stream[..fx.stream.len() - 1], b"\x00".as_slice()].concat();
        let rows_short = zlib_compress(&fx.raw_bytes[..fx.raw_bytes.len() - 1]);
        for (name, idat) in [
            (
                "filter5.png",
                png_chunk(*b"IDAT", &zlib_compress(&filter5_raw)),
            ),
            ("window.png", png_chunk(*b"IDAT", &win_stream)),
            ("dictionary.png", png_chunk(*b"IDAT", &dict_stream)),
            ("stream-header.png", png_chunk(*b"IDAT", &hdr_stream)),
            ("stream-damaged.png", png_chunk(*b"IDAT", &dmg_stream)),
            (
                "stream-short.png",
                png_chunk(*b"IDAT", &fx.stream[..fx.stream.len() - 9]),
            ),
            ("rows-short.png", png_chunk(*b"IDAT", &rows_short)),
            (
                "stream-unended.png",
                png_chunk(*b"IDAT", &fx.stream[..fx.stream.len() - 4]),
            ),
            ("stream-interrupted.png", interrupted),
            ("checksum.png", png_chunk(*b"IDAT", &bad_cksum)),
        ] {
            out.push((
                name.into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(idat),
                    ..Default::default()
                })),
            ));
        }
        push_files(
            out,
            &fx.grey,
            [(
                "no-end.png",
                FileOverrides {
                    end: Some(Vec::new()),
                    ..Default::default()
                },
            )],
        );
        out.extend([
            ("cut-in-header.png".into(), Some(fx.sound[..20].to_vec())),
            (
                "cut-in-data.png".into(),
                Some(fx.sound[..fx.sound.len() - 20].to_vec()),
            ),
        ]);
    }

    fn refused_sizes_and_order(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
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
                idat: Some(png_chunk(*b"IDAT", &fx.stream)),
                ..Default::default()
            })),
        ));
        let wide_row: Vec<u16> = (0..8193).map(|i| u16::from(i % 2 == 0)).collect();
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

        for name in ["PLTE", "IDAT", "IEND"].into_iter().chain(KNOWN_ANCILLARY) {
            let tag: [u8; 4] = name.as_bytes().try_into().expect("4-byte tag");
            let mut hdr = png_chunk(tag, &[0; 3]);
            hdr.extend_from_slice(&fx.grey.header(&HeaderOverrides::default()));
            out.push((
                format!("{name}-first.png"),
                Some(fx.grey.file(FileOverrides {
                    header: Some(hdr),
                    ..Default::default()
                })),
            ));
        }
    }

    fn accepted_ancillary_and_palettes(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut unk_hdr = png_chunk(*b"prVt", b"x");
        unk_hdr.extend_from_slice(&fx.grey.header(&HeaderOverrides::default()));
        let mut iccp = b"profile\0\0".to_vec();
        iccp.resize(iccp.len() + 100, 0);
        let anc_before = [
            png_chunk(*b"gAMA", &[0; 3]),
            png_chunk(*b"sBIT", &[0; 7]),
            png_chunk(*b"eXIf", b"none of it"),
            png_chunk(*b"iCCP", &iccp),
            png_chunk(*b"zTXt", b"key\0\0not a stream"),
            png_chunk(*b"tRNS", &[0; 1]),
        ]
        .concat();
        let two_pltes = [fx.colours.plte(), fx.colours.plte()].concat();
        let cut_pal: Vec<u8> = colour256()[90..120]
            .iter()
            .flat_map(|c| c.iter().copied())
            .collect();
        push_files(
            out,
            &fx.grey,
            [
                (
                    "text.png",
                    FileOverrides::before(png_chunk(*b"tEXt", b"Title\0Hills")),
                ),
                ("unknown-first.png", FileOverrides::header(unk_hdr)),
                (
                    "text-crc.png",
                    FileOverrides::before(damaged(png_chunk(*b"tEXt", b"Title\0Hills"))),
                ),
                (
                    "unknown-crc.png",
                    FileOverrides::after(damaged(png_chunk(*b"prVt", b"x"))),
                ),
            ],
        );
        push_files(
            out,
            &fx.rgb,
            [(
                "ancillary-content.png",
                FileOverrides {
                    before: anc_before,
                    after: png_chunk(*b"pHYs", &[0; 9]),
                    ..Default::default()
                },
            )],
        );
        push_files(
            out,
            &fx.grey,
            [(
                "palette-in-grey.png",
                FileOverrides::plte(png_chunk(*b"PLTE", &[0; 5])),
            )],
        );
        push_files(
            out,
            &fx.rgb,
            [
                ("palette-in-rgb.png", FileOverrides::plte(fx.colours.plte())),
                (
                    "palette-long-rgb.png",
                    FileOverrides::plte(png_chunk(*b"PLTE", &[0; 771])),
                ),
                (
                    "palette-uneven-rgb.png",
                    FileOverrides::plte(png_chunk(*b"PLTE", &[0; 4])),
                ),
                ("palettes-behind-rgb.png", FileOverrides::after(two_pltes)),
                (
                    "palette-behind-crc.png",
                    FileOverrides::after(damaged(fx.colours.plte())),
                ),
            ],
        );
        push_files(
            out,
            &fx.colours,
            [(
                "palette-cut.png",
                FileOverrides::plte(png_chunk(*b"PLTE", &cut_pal)),
            )],
        );
    }

    fn accepted_pieces_and_streams(fx: &PngFixtures, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut behind = fx.grey.file(FileOverrides::default());
        behind.resize(behind.len() + 9, 0);
        let one_byte_parts: Vec<&[u8]> = fx.stream.chunks(1).collect();
        let stream_more = [fx.stream.as_slice(), b"more"].concat();
        let mut long_raw = fx.raw_bytes.clone();
        long_raw.resize(long_raw.len() + 3000, 0);
        let long_stream = zlib_compress(&long_raw);
        let behind_text = [
            png_chunk(*b"tEXt", b"Title\0Hills"),
            pieces(&[b"", b"more"]),
        ]
        .concat();
        out.extend([
            (
                "end-data.png".into(),
                Some(fx.grey.file(FileOverrides {
                    end: Some(png_chunk(*b"IEND", b"data")),
                    ..Default::default()
                })),
            ),
            ("behind-end.png".into(), Some(behind)),
            (
                "pieces.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&one_byte_parts)),
                    ..Default::default()
                })),
            ),
            (
                "empty-pieces.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[
                        b"",
                        &fx.stream[..20],
                        b"",
                        b"",
                        &fx.stream[20..],
                        b"",
                    ])),
                    ..Default::default()
                })),
            ),
            (
                "checksum-behind.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[&fx.stream[..fx.stream.len() - 4], b"\0\0\0\0"])),
                    ..Default::default()
                })),
            ),
            (
                "checksum-split.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[&fx.stream[..fx.stream.len() - 2], b"\0\0"])),
                    ..Default::default()
                })),
            ),
            (
                "stream-long.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[&stream_more])),
                    ..Default::default()
                })),
            ),
            (
                "rows-long.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[&long_stream])),
                    ..Default::default()
                })),
            ),
            (
                "data-behind.png".into(),
                Some(fx.grey.file(FileOverrides {
                    idat: Some(pieces(&[&fx.stream, b"more"])),
                    ..Default::default()
                })),
            ),
            (
                "data-behind-text.png".into(),
                Some(fx.grey.file(FileOverrides {
                    after: behind_text,
                    ..Default::default()
                })),
            ),
        ]);
    }

    pub(super) fn all() -> Vec<(String, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        read_pngs(&mut out);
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
        let sound = grey.file(FileOverrides::default());
        let raw_bytes = grey.raw();
        let stream = zlib_compress(&raw_bytes);
        let fx = PngFixtures {
            grey,
            colours,
            rgb,
            sound,
            raw_bytes,
            stream,
        };
        refused_framing(&fx, &mut out);
        refused_headers(&fx, &mut out);
        refused_palettes(&fx, &mut out);
        refused_streams(&fx, &mut out);
        refused_sizes_and_order(&fx, &mut out);
        accepted_ancillary_and_palettes(&fx, &mut out);
        accepted_pieces_and_streams(&fx, &mut out);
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
        (
            crate::table::strings::STR_ERROR_PNGMAP_IMAGE_TYPE,
            "PNG_TYPE",
        ),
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

#[cfg(feature = "zlib")]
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

/// All 210 PNG and BMP inputs match pinned `OpenTTD` 15.3 dimensions, decoded greyscale pixel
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
        let dft = if std::path::Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            DetailedFileType::DFT_HEIGHTMAP_PNG
        } else {
            DetailedFileType::DFT_HEIGHTMAP_BMP
        };
        take();
        let (dims, dim_said) =
            png::capture_stderr(|| get_heightmap_dimensions(dft, name.as_bytes()));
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

/// Without the `zlib` feature, every BMP input still matches the pinned `OpenTTD` 15.3 oracle.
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
