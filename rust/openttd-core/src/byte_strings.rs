/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure byte-slice trimming helpers from `string_func.h` and `core/string_consumer.hpp`.

/// `StringConsumer::WHITESPACE_NO_NEWLINE`.
pub const WHITESPACE_NO_NEWLINE: &[u8] = b"\t\x0B\x0C\r ";
/// `StringConsumer::WHITESPACE_OR_NEWLINE`.
pub const WHITESPACE_OR_NEWLINE: &[u8] = b"\t\n\x0B\x0C\r ";

/// Offsets for the C++ source substring; zero length selects a default null view.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimResult {
    /// First byte retained; zero when all bytes are trimmed.
    pub offset: usize,
    /// Retained length; zero means all trimmed or empty input.
    pub length: usize,
}

/// `StrTrimView`: returns the offset and length of the trimmed byte span.
#[must_use]
pub fn trim_view_offsets(bytes: &[u8], set: &[u8]) -> TrimResult {
    let Some(first) = bytes.iter().position(|byte| !set.contains(byte)) else {
        return TrimResult {
            offset: 0,
            length: 0,
        };
    };
    let last = bytes
        .iter()
        .rposition(|byte| !set.contains(byte))
        .unwrap_or(first);
    TrimResult {
        offset: first,
        length: last - first + 1,
    }
}

/// `StrTrimView` as a borrowed subslice of `bytes`.
#[must_use]
pub fn trim_view<'a>(bytes: &'a [u8], set: &[u8]) -> &'a [u8] {
    let span = trim_view_offsets(bytes, set);
    &bytes[span.offset..span.offset + span.length]
}

#[cfg(test)]
mod tests {
    use super::{
        TrimResult, WHITESPACE_NO_NEWLINE, WHITESPACE_OR_NEWLINE, trim_view, trim_view_offsets,
    };

    #[test]
    fn trims_expected_whitespace_sets() {
        assert_eq!(trim_view(b" \tfoo\n ", WHITESPACE_NO_NEWLINE), b"foo\n");
        assert_eq!(trim_view(b" \tfoo\n ", WHITESPACE_OR_NEWLINE), b"foo");
        assert_eq!(
            trim_view_offsets(b"   ", WHITESPACE_NO_NEWLINE),
            TrimResult {
                offset: 0,
                length: 0
            }
        );
    }

    #[test]
    fn str_trim_view_vectors() {
        const CASES: [(&[u8], &[u8], TrimResult); 7] = [
            (
                b"a",
                b"a",
                TrimResult {
                    offset: 0,
                    length: 1,
                },
            ),
            (
                b"  a",
                b"a",
                TrimResult {
                    offset: 2,
                    length: 1,
                },
            ),
            (
                b"a  ",
                b"a",
                TrimResult {
                    offset: 0,
                    length: 1,
                },
            ),
            (
                b"  a   ",
                b"a",
                TrimResult {
                    offset: 2,
                    length: 1,
                },
            ),
            (
                b"  a  b  c  ",
                b"a  b  c",
                TrimResult {
                    offset: 2,
                    length: 7,
                },
            ),
            (
                b"   ",
                b"",
                TrimResult {
                    offset: 0,
                    length: 0,
                },
            ),
            (
                b"  \r\x0c\t  ",
                b"",
                TrimResult {
                    offset: 0,
                    length: 0,
                },
            ),
        ];
        for (input, expected, expected_offsets) in CASES {
            assert_eq!(trim_view(input, WHITESPACE_NO_NEWLINE), expected);
            assert_eq!(
                trim_view_offsets(input, WHITESPACE_NO_NEWLINE),
                expected_offsets
            );
        }
    }
}
