/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `3rdparty/fmt/format.h`: the padding of fmt that Rust's own formatting counts otherwise.

// `utf8_decode` and `compute_width` below are translated from `3rdparty/fmt/format.h`:
//
//   Formatting library for C++
//
//   Copyright (c) 2012 - present, Victor Zverovich
//
//   Permission is hereby granted, free of charge, to any person obtaining
//   a copy of this software and associated documentation files (the
//   "Software"), to deal in the Software without restriction, including
//   without limitation the rights to use, copy, modify, merge, publish,
//   distribute, sublicense, and/or sell copies of the Software, and to
//   permit persons to whom the Software is furnished to do so, subject to
//   the following conditions:
//
//   The above copyright notice and this permission notice shall be
//   included in all copies or substantial portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//   EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//   MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//   NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
//   LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
//   OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
//   WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

// A public domain branchless UTF-8 decoder by Christopher Wellons:
// https://github.com/skeeto/branchless-utf8
// Decode the next character from `s`, reporting errors. Since this is a branchless decoder,
// four bytes are read regardless of the actual length of the next character, so the buffer
// must have at least three bytes of zero padding following the end of the data stream. The
// error is non-zero if the parsed character was somehow invalid: invalid byte sequence,
// non-canonical encoding, or a surrogate half. The returned length is a guess on an error,
// but always advances at least one byte.
/// `utf8_decode` (`3rdparty/fmt/format.h`) of the four bytes at `s`: the code point, its
/// error bits and the length to the next character.
fn utf8_decode(s: [u8; 4]) -> (u32, u32, usize) {
    const MASKS: [u32; 5] = [0x00, 0x7f, 0x1f, 0x0f, 0x07];
    const MINS: [u32; 5] = [4_194_304, 0, 128, 2048, 65536];
    const SHIFTC: [u32; 5] = [0, 18, 12, 6, 0];
    const SHIFTE: [u32; 5] = [0, 6, 4, 2, 0];
    const LENGTHS: &[u8; 32] = b"\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\0\0\0\0\0\0\0\0\x02\x02\x02\x02\x03\x03\x04\0";

    let len = usize::from(LENGTHS[usize::from(s[0] >> 3)]);
    // Compute the pointer to the next character early so that the next
    // iteration can start working on the next character.
    let next = len + usize::from(len == 0);

    // Assume a four-byte character and load four bytes. Unused bits are
    // shifted out.
    let mut c = (u32::from(s[0]) & MASKS[len]) << 18;
    c |= (u32::from(s[1]) & 0x3f) << 12;
    c |= (u32::from(s[2]) & 0x3f) << 6;
    c |= u32::from(s[3]) & 0x3f;
    c >>= SHIFTC[len];

    // Accumulate the various error conditions.
    let mut e = u32::from(c < MINS[len]) << 6; // non-canonical encoding
    e |= u32::from((c >> 11) == 0x1b) << 7; // surrogate half?
    e |= u32::from(c > 0x0010_FFFF) << 8; // out of range?
    e |= (u32::from(s[1]) & 0xc0) >> 2;
    e |= (u32::from(s[2]) & 0xc0) >> 4;
    e |= u32::from(s[3]) >> 6;
    e ^= 0x2a; // top two bits of each tail byte correct?
    e >>= SHIFTE[len];

    (c, e, next)
}

/// `compute_width` (`3rdparty/fmt/format.h`): the approximate display width of a UTF-8
/// string, by which `{:>10}` pads. A wide code point counts two columns and each byte of an
/// invalid sequence one.
pub(crate) fn compute_width(s: &[u8]) -> usize {
    let width = |cp: u32| -> usize {
        1 + usize::from(
            cp >= 0x1100
                && (cp <= 0x115f // Hangul Jamo init. consonants
                    || cp == 0x2329 // LEFT-POINTING ANGLE BRACKET
                    || cp == 0x232a // RIGHT-POINTING ANGLE BRACKET
                    // CJK ... Yi except IDEOGRAPHIC HALF FILL SPACE:
                    || (0x2e80..=0xa4cf).contains(&cp) && cp != 0x303f
                    || (0xac00..=0xd7a3).contains(&cp) // Hangul Syllables
                    || (0xf900..=0xfaff).contains(&cp) // CJK Compatibility Ideographs
                    || (0xfe10..=0xfe19).contains(&cp) // Vertical Forms
                    || (0xfe30..=0xfe6f).contains(&cp) // CJK Compatibility Forms
                    || (0xff00..=0xff60).contains(&cp) // Fullwidth Forms
                    || (0xffe0..=0xffe6).contains(&cp) // Fullwidth Forms
                    || (0x20000..=0x2fffd).contains(&cp) // CJK
                    || (0x30000..=0x3fffd).contains(&cp)
                    // Miscellaneous Symbols and Pictographs + Emoticons:
                    || (0x1f300..=0x1f64f).contains(&cp)
                    // Supplemental Symbols and Pictographs:
                    || (0x1f900..=0x1f9ff).contains(&cp)),
        )
    };
    // `for_each_codepoint`: an invalid sequence is `invalid_code_point` and advances one byte.
    let decode = |buf: [u8; 4], count: &mut usize| -> usize {
        let (cp, error, next) = utf8_decode(buf);
        *count += width(if error != 0 { u32::MAX } else { cp });
        if error != 0 { 1 } else { next }
    };
    let mut count = 0;
    let mut p = 0;
    // utf8_decode always reads blocks of 4 chars.
    if s.len() >= 4 {
        while p < s.len() - 4 + 1 {
            p += decode([s[p], s[p + 1], s[p + 2], s[p + 3]], &mut count);
        }
    }
    let left = s.len() - p;
    if left == 0 {
        return count;
    }
    let mut buf = [0u8; 7];
    buf[..left].copy_from_slice(&s[p..]);
    let mut position = 0;
    while position < left {
        position += decode(
            [
                buf[position],
                buf[position + 1],
                buf[position + 2],
                buf[position + 3],
            ],
            &mut count,
        );
    }
    count
}

#[cfg(test)]
mod tests {
    use super::compute_width;

    /// fmt's width estimate: a wide code point counts two, an invalid byte one, and a
    /// truncated sequence at the end one per byte.
    #[test]
    fn width_estimate_follows_fmt() {
        assert_eq!(compute_width(b""), 0);
        assert_eq!(compute_width(b"Plain AI"), 8);
        assert_eq!(compute_width("\u{e9}t\u{e9}".as_bytes()), 3);
        assert_eq!(compute_width("\u{4e2d}\u{6587}".as_bytes()), 4);
        assert_eq!(compute_width(b"ab\xff"), 3);
        assert_eq!(compute_width(b"abcd\xe4\xb8"), 6);
    }
}
