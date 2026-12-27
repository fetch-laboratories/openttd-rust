/* Altered from libpng, whose notice and licence stand below. */
//! PNG files: the parts of libpng that the game uses, over the installed zlib. [`read`] reads a
//! heightmap and [`write`](mod@write) writes a screenshot.
//!
//! The game observes more than the pixels: which damaged files are refused, what the library
//! prints about them, and the bytes of the files that it writes. So the order of its reads, its
//! calls of zlib and its checks is kept.
//!
//! What is here and in `png/` was ported from libpng 1.6.43 (`png.c`, `pngerror.c`, `pngread.c`,
//! `pngrio.c`, `pngrtran.c`, `pngrutil.c`, `pngset.c`, `pngwio.c`, `pngwrite.c` and
//! `pngwutil.c`). This is an altered version, not the original software: it has only what the game
//! uses, in Rust. The notice and the licence of libpng, from its file `LICENSE`:
//!
//! ```text
//! COPYRIGHT NOTICE, DISCLAIMER, and LICENSE
//! =========================================
//!
//! PNG Reference Library License version 2
//! ---------------------------------------
//!
//!  * Copyright (c) 1995-2024 The PNG Reference Library Authors.
//!  * Copyright (c) 2018-2024 Cosmin Truta.
//!  * Copyright (c) 2000-2002, 2004, 2006-2018 Glenn Randers-Pehrson.
//!  * Copyright (c) 1996-1997 Andreas Dilger.
//!  * Copyright (c) 1995-1996 Guy Eric Schalnat, Group 42, Inc.
//!
//! The software is supplied "as is", without warranty of any kind,
//! express or implied, including, without limitation, the warranties
//! of merchantability, fitness for a particular purpose, title, and
//! non-infringement.  In no event shall the Copyright owners, or
//! anyone distributing the software, be liable for any damages or
//! other liability, whether in contract, tort or otherwise, arising
//! from, out of, or in connection with the software, or the use or
//! other dealings in the software, even if advised of the possibility
//! of such damage.
//!
//! Permission is hereby granted to use, copy, modify, and distribute
//! this software, or portions hereof, for any purpose, without fee,
//! subject to the following restrictions:
//!
//!  1. The origin of this software must not be misrepresented; you
//!     must not claim that you wrote the original software.  If you
//!     use this software in a product, an acknowledgment in the product
//!     documentation would be appreciated, but is not required.
//!
//!  2. Altered source versions must be plainly marked as such, and must
//!     not be misrepresented as being the original software.
//!
//!  3. This Copyright notice may not be removed or altered from any
//!     source or altered source distribution.
//!
//!
//! PNG Reference Library License version 1 (for libpng 0.5 through 1.6.35)
//! -----------------------------------------------------------------------
//!
//! libpng versions 1.0.7, July 1, 2000, through 1.6.35, July 15, 2018 are
//! Copyright (c) 2000-2002, 2004, 2006-2018 Glenn Randers-Pehrson, are
//! derived from libpng-1.0.6, and are distributed according to the same
//! disclaimer and license as libpng-1.0.6 with the following individuals
//! added to the list of Contributing Authors:
//!
//!     Simon-Pierre Cadieux
//!     Eric S. Raymond
//!     Mans Rullgard
//!     Cosmin Truta
//!     Gilles Vollant
//!     James Yu
//!     Mandar Sahastrabuddhe
//!     Google Inc.
//!     Vadim Barkov
//!
//! and with the following additions to the disclaimer:
//!
//!     There is no warranty against interference with your enjoyment of
//!     the library or against infringement.  There is no warranty that our
//!     efforts or the library will fulfill any of your particular purposes
//!     or needs.  This library is provided with all faults, and the entire
//!     risk of satisfactory quality, performance, accuracy, and effort is
//!     with the user.
//!
//! Some files in the "contrib" directory and some configure-generated
//! files that are distributed with libpng have other copyright owners, and
//! are released under other open source licenses.
//!
//! libpng versions 0.97, January 1998, through 1.0.6, March 20, 2000, are
//! Copyright (c) 1998-2000 Glenn Randers-Pehrson, are derived from
//! libpng-0.96, and are distributed according to the same disclaimer and
//! license as libpng-0.96, with the following individuals added to the
//! list of Contributing Authors:
//!
//!     Tom Lane
//!     Glenn Randers-Pehrson
//!     Willem van Schaik
//!
//! libpng versions 0.89, June 1996, through 0.96, May 1997, are
//! Copyright (c) 1996-1997 Andreas Dilger, are derived from libpng-0.88,
//! and are distributed according to the same disclaimer and license as
//! libpng-0.88, with the following individuals added to the list of
//! Contributing Authors:
//!
//!     John Bowler
//!     Kevin Bracey
//!     Sam Bushell
//!     Magnus Holmgren
//!     Greg Roelofs
//!     Tom Tanner
//!
//! Some files in the "scripts" directory have other copyright owners,
//! but are released under this license.
//!
//! libpng versions 0.5, May 1995, through 0.88, January 1996, are
//! Copyright (c) 1995-1996 Guy Eric Schalnat, Group 42, Inc.
//!
//! For the purposes of this copyright and license, "Contributing Authors"
//! is defined as the following set of individuals:
//!
//!     Andreas Dilger
//!     Dave Martindale
//!     Guy Eric Schalnat
//!     Paul Schmidt
//!     Tim Wegner
//!
//! The PNG Reference Library is supplied "AS IS".  The Contributing
//! Authors and Group 42, Inc. disclaim all warranties, expressed or
//! implied, including, without limitation, the warranties of
//! merchantability and of fitness for any purpose.  The Contributing
//! Authors and Group 42, Inc. assume no liability for direct, indirect,
//! incidental, special, exemplary, or consequential damages, which may
//! result from the use of the PNG Reference Library, even if advised of
//! the possibility of such damage.
//!
//! Permission is hereby granted to use, copy, modify, and distribute this
//! source code, or portions hereof, for any purpose, without fee, subject
//! to the following restrictions:
//!
//!  1. The origin of this source code must not be misrepresented.
//!
//!  2. Altered versions must be plainly marked as such and must not
//!     be misrepresented as being the original source.
//!
//!  3. This Copyright notice may not be removed or altered from any
//!     source or altered source distribution.
//!
//! The Contributing Authors and Group 42, Inc. specifically permit,
//! without fee, and encourage the use of this source code as a component
//! to supporting the PNG file format in commercial products.  If you use
//! this source code in a product, acknowledgment is not required but would
//! be appreciated.
//! ```

pub(crate) mod read;
pub(crate) mod write;

use crate::zlib::Status;
use std::ffi::CStr;

/// The first eight bytes of a file.
const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
/// `PNG_UINT_31_MAX`: the largest length of a chunk, and side of an image.
const UINT_31_MAX: u32 = 0x7FFF_FFFF;
/// `PNG_USER_WIDTH_MAX` and `PNG_USER_HEIGHT_MAX`.
const USER_SIDE_MAX: u32 = 1_000_000;
/// `PNG_MAX_PALETTE_LENGTH`.
const MAX_PALETTE_LENGTH: u32 = 256;

/// The name of a chunk, four letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChunkName([u8; 4]);
impl ChunkName {
    const IDAT: Self = Self(*b"IDAT");
    const IEND: Self = Self(*b"IEND");
    const IHDR: Self = Self(*b"IHDR");
    const PLTE: Self = Self(*b"PLTE");
    const TEXT: Self = Self(*b"tEXt");
    const ZTXT: Self = Self(*b"zTXt");

    /// `PNG_CHUNK_ANCILLARY`: whether an image can be shown without the chunk.
    const fn is_ancillary(self) -> bool {
        self.0[0] & 0x20 != 0
    }

    /// `png_check_chunk_name`: whether each character is a letter.
    fn is_valid(self) -> bool {
        self.0.iter().all(u8::is_ascii_alphabetic)
    }

    /// `png_format_buffer`: a message about the chunk, whose name shows what is no letter in hex.
    fn message(self, text: &str) -> String {
        let name = self.0.iter().map(|&c| {
            if c.is_ascii_alphabetic() {
                char::from(c).to_string()
            } else {
                format!("[{c:02X}]")
            }
        });
        format!("{}: {text}", name.collect::<String>())
    }
}

/// `color_type` of an image: the kind of its pixels.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ColourType(u8);
impl ColourType {
    /// `PNG_COLOR_TYPE_RGB`.
    const RGB: Self = Self(2);
    /// `PNG_COLOR_TYPE_PALETTE`.
    const PALETTE: Self = Self(3);
    /// `PNG_COLOR_TYPE_GRAY_ALPHA`.
    const GRAY_ALPHA: Self = Self(4);
    /// `PNG_COLOR_TYPE_RGB_ALPHA`.
    const RGB_ALPHA: Self = Self(6);

    /// `PNG_COLOR_MASK_COLOR`: whether the pixels have colours.
    const fn is_coloured(self) -> bool {
        self.0 & 2 != 0
    }

    /// The samples of a pixel; an invalid type has 1.
    const fn channels(self) -> usize {
        match self {
            Self::RGB => 3,
            Self::GRAY_ALPHA => 2,
            Self::RGB_ALPHA => 4,
            _ => 1,
        }
    }
}

/// The contents of `IHDR`.
#[derive(Clone, Copy, Debug)]
struct Header {
    width: u32,
    height: u32,
    /// The bits of a sample.
    bit_depth: u8,
    colour_type: ColourType,
    compression_type: u8,
    filter_type: u8,
    interlace_type: u8,
}

/// What `png_check_IHDR` says after its reasons.
const INVALID_HEADER: &str = "Invalid IHDR data";

impl Header {
    /// `png_check_IHDR`: each reason to refuse the image, in the library's order. There is none
    /// for a sound header; the others end with the error [`INVALID_HEADER`].
    fn problems(&self) -> impl Iterator<Item = &'static str> {
        let depth = self.bit_depth;
        let combined = match self.colour_type {
            ColourType::PALETTE => depth > 8,
            ColourType::RGB | ColourType::GRAY_ALPHA | ColourType::RGB_ALPHA => depth < 8,
            _ => false,
        };
        [
            (self.width == 0, "Image width is zero in IHDR"),
            (self.width > UINT_31_MAX, "Invalid image width in IHDR"),
            (
                self.width > USER_SIDE_MAX,
                "Image width exceeds user limit in IHDR",
            ),
            (self.height == 0, "Image height is zero in IHDR"),
            (self.height > UINT_31_MAX, "Invalid image height in IHDR"),
            (
                self.height > USER_SIDE_MAX,
                "Image height exceeds user limit in IHDR",
            ),
            (
                !matches!(depth, 1 | 2 | 4 | 8 | 16),
                "Invalid bit depth in IHDR",
            ),
            (
                matches!(self.colour_type.0, 1 | 5 | 7..),
                "Invalid color type in IHDR",
            ),
            (combined, "Invalid color type/bit depth combination in IHDR"),
            (self.interlace_type >= 2, "Unknown interlace method in IHDR"),
            (
                self.compression_type != 0,
                "Unknown compression method in IHDR",
            ),
            (self.filter_type != 0, "Unknown filter method in IHDR"),
            // Those of MNG are not for a file with the signature of PNG.
            (self.filter_type != 0, "Invalid filter method in IHDR"),
        ]
        .into_iter()
        .filter_map(|(refused, reason)| refused.then_some(reason))
    }

    /// `PNG_ROWBYTES`: the size of a row of `width` pixels.
    fn row_bytes(&self, width: u32) -> usize {
        let bits = self.colour_type.channels() * usize::from(self.bit_depth);
        // A pixel has at most 64 bits and a row 1,000,000 pixels.
        (width as usize * bits).div_ceil(8)
    }
}

/// `png_zstream_error`: the text for what zlib returned; its own has priority.
fn zlib_message(message: Option<&'static CStr>, status: Status) -> &'static str {
    if let Some(message) = message.and_then(|message| message.to_str().ok()) {
        return message;
    }
    match status {
        Status::STREAM_END => "unexpected end of LZ stream",
        Status::NEED_DICT => "missing LZ dictionary",
        Status::STREAM_ERROR => "bad parameters to zlib",
        Status::DATA_ERROR => "damaged LZ stream",
        Status::MEM_ERROR => "insufficient memory",
        Status::BUF_ERROR => "truncated",
        _ => "unexpected zlib return code",
    }
}
