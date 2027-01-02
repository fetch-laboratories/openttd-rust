/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/utf8.hpp` / `.cpp` byte codec and iterator positions.
//!
//! The original `char32_t` domain includes surrogate codepoints; it is not Rust `char`.

use crate::bitmath_func::{gb, has_bit};

/// By-value UTF-8 encoding result. Unused bytes are zero, including on failure.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoded {
    /// Four bytes of storage, of which only `length` bytes are part of the encoding.
    pub bytes: [u8; 4],
    /// Encoded length, or zero for values at or above U+110000.
    pub length: usize,
}

/// By-value first-sequence decoding result; both fields are zero on failure.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// Number of bytes in the first sequence.
    pub length: usize,
    /// Original 32-bit codepoint, including surrogates.
    pub codepoint: u32,
}

/// `IsUtf8Part`: checks whether the byte is a UTF-8 continuation byte.
#[must_use]
pub fn is_utf8_part(byte: u8) -> bool {
    gb(u32::from(byte), 6, 2) == 2
}

/// `EncodeUtf8`: encodes a codepoint into up to four UTF-8 bytes.
///
/// Surrogates are accepted; values at or above U+110000 yield zero length.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's implicit conversions of bounded parts to char"
)]
pub fn encode(codepoint: u32) -> Encoded {
    // Every conversion is bounded by the branch threshold or an explicit mask.
    let mut result = Encoded {
        bytes: [0; 4],
        length: 0,
    };
    let part = |shift: u8| 0x80 + gb(codepoint, shift, 6) as u8;
    if codepoint < 0x80 {
        result.bytes[0] = codepoint as u8;
        result.length = 1;
    } else if codepoint < 0x800 {
        result.bytes[0] = 0xc0 + gb(codepoint, 6, 5) as u8;
        result.bytes[1] = part(0);
        result.length = 2;
    } else if codepoint < 0x10000 {
        result.bytes[0] = 0xe0 + gb(codepoint, 12, 4) as u8;
        result.bytes[1] = part(6);
        result.bytes[2] = part(0);
        result.length = 3;
    } else if codepoint < 0x0011_0000 {
        result.bytes[0] = 0xf0 + gb(codepoint, 18, 3) as u8;
        result.bytes[1] = part(12);
        result.bytes[2] = part(6);
        result.bytes[3] = part(0);
        result.length = 4;
    }
    result
}

/// `DecodeUtf8`: decodes the first UTF-8 sequence in `bytes`.
///
/// Zero length denotes invalid input. Encoded surrogates are accepted as in the original.
#[must_use]
pub fn decode(bytes: &[u8]) -> Decoded {
    let valid = |length, codepoint| Decoded { length, codepoint };
    if !bytes.is_empty() && !has_bit(u32::from(bytes[0]), 7) {
        /* Single byte character: 0xxxxxxx */
        return valid(1, u32::from(bytes[0]));
    } else if bytes.len() >= 2 && gb(u32::from(bytes[0]), 5, 3) == 6 {
        if is_utf8_part(bytes[1]) {
            /* Double byte character: 110xxxxx 10xxxxxx */
            let codepoint = gb(u32::from(bytes[0]), 0, 5) << 6 | gb(u32::from(bytes[1]), 0, 6);
            if codepoint >= 0x80 {
                return valid(2, codepoint);
            }
        }
    } else if bytes.len() >= 3 && gb(u32::from(bytes[0]), 4, 4) == 14 {
        if is_utf8_part(bytes[1]) && is_utf8_part(bytes[2]) {
            /* Triple byte character: 1110xxxx 10xxxxxx 10xxxxxx */
            let codepoint = gb(u32::from(bytes[0]), 0, 4) << 12
                | gb(u32::from(bytes[1]), 0, 6) << 6
                | gb(u32::from(bytes[2]), 0, 6);
            if codepoint >= 0x800 {
                return valid(3, codepoint);
            }
        }
    } else if bytes.len() >= 4
        && gb(u32::from(bytes[0]), 3, 5) == 30
        && is_utf8_part(bytes[1])
        && is_utf8_part(bytes[2])
        && is_utf8_part(bytes[3])
    {
        /* 4 byte character: 11110xxx 10xxxxxx 10xxxxxx 10xxxxxx */
        let codepoint = gb(u32::from(bytes[0]), 0, 3) << 18
            | gb(u32::from(bytes[1]), 0, 6) << 12
            | gb(u32::from(bytes[2]), 0, 6) << 6
            | gb(u32::from(bytes[3]), 0, 6);
        if (0x10000..=0x0010_ffff).contains(&codepoint) {
            return valid(4, codepoint);
        }
    }
    valid(0, 0)
}

/// `Utf8View::iterator::operator++`: skips continuation bytes, including malformed runs.
#[must_use]
pub fn next(bytes: &[u8], position: usize) -> usize {
    // The C++ facade asserts position < length, so this increment cannot overflow.
    let mut position = position + 1;
    while position < bytes.len() && is_utf8_part(bytes[position]) {
        position += 1;
    }
    position
}

/// `Utf8View::iterator::operator--`: moves to the start of the preceding codepoint.
#[must_use]
pub fn previous(bytes: &[u8], position: usize) -> usize {
    // The C++ facade asserts position > 0; its iterator has position <= length.
    let mut position = position - 1;
    while position > 0 && is_utf8_part(bytes[position]) {
        position -= 1;
    }
    position
}

/// `Utf8View::GetIterAtByte`: sanitizes an offset to the start of its codepoint.
#[must_use]
pub fn at_byte(bytes: &[u8], offset: usize) -> usize {
    if offset >= bytes.len() {
        return bytes.len();
    }
    /* Sanitize iterator to point to the start of a codepoint. */
    // offset < length bounds offset + 1. This intentionally scans malformed runs.
    previous(bytes, offset + 1)
}

#[cfg(test)]
mod tests {
    use super::{Decoded, at_byte, decode, encode, is_utf8_part, next, previous};

    #[test]
    fn round_trips_multibyte_and_rejects_out_of_range() {
        let encoded = encode(0xE000);
        assert_eq!(encoded.length, 3);
        let decoded = decode(&encoded.bytes[..encoded.length]);
        assert_eq!(decoded.length, 3);
        assert_eq!(decoded.codepoint, 0xE000);
        assert!(is_utf8_part(encoded.bytes[1]));
        assert!(!is_utf8_part(encoded.bytes[0]));
        assert_eq!(encode(0x11_0000).length, 0);
        assert_eq!(next(&encoded.bytes[..encoded.length], 0), 3);
        assert_eq!(previous(&encoded.bytes[..encoded.length], 3), 0);
    }

    #[test]
    fn utf8_view_empty() {
        let bytes = b"";
        assert_eq!(
            decode(bytes),
            Decoded {
                length: 0,
                codepoint: 0
            }
        );
        assert_eq!(at_byte(bytes, 0), 0);
    }

    #[test]
    fn utf8_view_invalid() {
        /* "\u1234\x80\x80" "a\xFF\x80\x80\x80\x80\x80" "b\xF0" */
        let bytes = b"\xE1\x88\xB4\x80\x80a\xFF\x80\x80\x80\x80\x80b\xF0";
        assert_eq!(bytes.len(), 14);

        let expected: [(usize, Decoded); 5] = [
            (
                0,
                Decoded {
                    length: 3,
                    codepoint: 0x1234,
                },
            ),
            (
                5,
                Decoded {
                    length: 1,
                    codepoint: u32::from(b'a'),
                },
            ),
            (
                6,
                Decoded {
                    length: 0,
                    codepoint: 0,
                },
            ),
            (
                12,
                Decoded {
                    length: 1,
                    codepoint: u32::from(b'b'),
                },
            ),
            (
                13,
                Decoded {
                    length: 0,
                    codepoint: 0,
                },
            ),
        ];

        let mut forward = Vec::new();
        let mut position = 0;
        while position < bytes.len() {
            forward.push((position, decode(&bytes[position..])));
            position = next(bytes, position);
        }
        assert_eq!(position, 14);
        assert_eq!(forward, expected);

        let mut backward = Vec::new();
        while position > 0 {
            position = previous(bytes, position);
            backward.push((position, decode(&bytes[position..])));
        }
        assert_eq!(position, 0);
        backward.reverse();
        assert_eq!(backward, expected);
    }

    #[test]
    fn utf8_view_iterate() {
        /* "\u1234a\0b\U00012345" */
        let bytes = b"\xE1\x88\xB4a\0b\xF0\x92\x8D\x85";
        assert_eq!(bytes.len(), 10);

        let expected: [(usize, usize, u32); 5] = [
            (0, 3, 0x1234),
            (3, 1, u32::from(b'a')),
            (4, 1, 0),
            (5, 1, u32::from(b'b')),
            (6, 4, 0x0001_2345),
        ];

        let mut forward = Vec::new();
        let mut position = 0;
        while position < bytes.len() {
            let decoded = decode(&bytes[position..]);
            forward.push((position, decoded.length, decoded.codepoint));
            position = next(bytes, position);
        }
        assert_eq!(position, 10);
        assert_eq!(forward, expected);

        let mut backward = Vec::new();
        while position > 0 {
            position = previous(bytes, position);
            let decoded = decode(&bytes[position..]);
            backward.push((position, decoded.length, decoded.codepoint));
        }
        assert_eq!(position, 0);
        backward.reverse();
        assert_eq!(backward, expected);
    }
}
