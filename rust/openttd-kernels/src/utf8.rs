/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/utf8.hpp` / `.cpp` FFI exports and oracle tests over `openttd-core::utf8`.

pub use openttd_core::utf8::{Decoded, Encoded, at_byte, decode, encode, next, previous};

/// Borrow input for one ABI call, accepting null only for an empty view.
///
/// # Safety
/// This is the byte-span contract of every export that borrows a read-only pointer and length
/// through this function.
/// Nonempty input must address `length` readable initialized bytes in one allocation,
/// remain valid and unmodified for this borrow, and have length at most `isize::MAX`.
/// Read-only overlapping inputs are allowed. Empty input permits null and creates no
/// raw-pointer slice. Nothing is retained after the call.
#[allow(unsafe_code)]
pub unsafe fn borrow<'a>(data: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        return &[];
    }
    // SAFETY: The ABI caller supplies the documented readable, immutable span.
    unsafe { std::slice::from_raw_parts(data, length) }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustUtf8Encoded" ["probe"] => Encoded {
        bytes,
        length,
    };
    "OpenTTDRustUtf8Decoded" ["probe"] => Decoded {
        length,
        codepoint,
    };
}

/// `EncodeUtf8` for C++. Surrogates are accepted; an invalid codepoint gives zero length and
/// zero bytes.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_encode_utf8(codepoint: u32) -> Encoded {
    encode(codepoint)
}

/// `DecodeUtf8` (`core/utf8.hpp`) for C++: the first sequence, without examining trailing
/// bytes or rejecting surrogates.
///
/// # Safety
/// `data` and `length` meet [`borrow`]'s byte-span contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_decode_utf8(data: *const u8, length: usize) -> Decoded {
    // SAFETY: The byte-span contract of this function.
    decode(unsafe { borrow(data, length) })
}

/// `Utf8View::iterator::operator++` for C++.
///
/// # Safety
/// `data` and `length` meet [`borrow`]'s byte-span contract, and `position < length`; the
/// facade keeps the original's assertion.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_utf8_next(
    data: *const u8,
    length: usize,
    position: usize,
) -> usize {
    // SAFETY: The byte-span contract of this function.
    next(unsafe { borrow(data, length) }, position)
}

/// `Utf8View::iterator::operator--` for C++.
///
/// # Safety
/// `data` and `length` meet [`borrow`]'s byte-span contract, and `0 < position <= length`;
/// the facade keeps the original's assertion.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_utf8_previous(
    data: *const u8,
    length: usize,
    position: usize,
) -> usize {
    // SAFETY: The byte-span contract of this function.
    previous(unsafe { borrow(data, length) }, position)
}

/// `Utf8View::GetIterAtByte` for C++.
///
/// # Safety
/// `data` and `length` meet [`borrow`]'s byte-span contract; the facade keeps the original's
/// assertion of `offset <= length`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_utf8_at_byte(
    data: *const u8,
    length: usize,
    offset: usize,
) -> usize {
    // SAFETY: The byte-span contract of this function.
    at_byte(unsafe { borrow(data, length) }, offset)
}

/// #736: original `utf8-comparison.cpp` codec, view and consumer observations, frozen from
/// the unchanged original (see `utf8/comparison-oracle.txt`) and replayed on the Rust codec.
#[cfg(test)]
pub(crate) mod tests {
    use super::{at_byte, decode, encode, next, previous};
    use crate::oracle;
    use openttd_core::utf8::is_utf8_part;
    use std::fmt::Write as _;

    pub(crate) const ORACLE: &str = include_str!("utf8/comparison-oracle.txt");

    /// The original `EncodeUtf8` byte formula, independent of the Rust encoder, for inputs.
    pub(crate) fn original_encoding(codepoint: u32) -> Vec<u8> {
        // GB(c, s, n) extracts n bits from s; the original writes nothing from 0x110000.
        let bits = |shift: u32, count: u32| {
            u8::try_from((codepoint >> shift) & ((1 << count) - 1)).unwrap()
        };
        match codepoint {
            0..0x80 => vec![bits(0, 7)],
            0x80..0x800 => vec![0xc0 + bits(6, 5), 0x80 + bits(0, 6)],
            0x800..0x1_0000 => vec![0xe0 + bits(12, 4), 0x80 + bits(6, 6), 0x80 + bits(0, 6)],
            0x1_0000..0x11_0000 => vec![
                0xf0 + bits(18, 3),
                0x80 + bits(12, 6),
                0x80 + bits(6, 6),
                0x80 + bits(0, 6),
            ],
            _ => Vec::new(),
        }
    }

    fn join(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, " {byte}");
            text
        })
    }

    /// `Decode` line output: decoded length and codepoint (C++ `DecodeUtf8` facade).
    fn decoded(cases: &mut Vec<(String, String)>, bytes: &[u8]) {
        let result = decode(bytes);
        cases.push((
            format!("decode{}", join(bytes)),
            format!("{} {}", result.length, result.codepoint),
        ));
    }

    /// The probe's codec section: encode with every prefix/corruption/trailing decode, then
    /// every single byte with `IsUtf8Part`, then the malformed decode list.
    pub(crate) fn codec_cases() -> Vec<(String, String)> {
        const BOUNDARIES: [u32; 25] = [
            0,
            1,
            0x7e,
            0x7f,
            0x80,
            0x81,
            0x7fe,
            0x7ff,
            0x800,
            0x801,
            0xd7ff,
            0xd800,
            0xd801,
            0xdffe,
            0xdfff,
            0xe000,
            0xfffe,
            0xffff,
            0x1_0000,
            0x1_0001,
            0x10_fffe,
            0x10_ffff,
            0x11_0000,
            0x11_0001,
            u32::MAX,
        ];
        const MALFORMED: [&[u8]; 29] = [
            b"",
            b"\0",
            b"\x80",
            b"\xBF",
            b"\xC0",
            b"\xC1",
            b"\xC0\x80",
            b"\xC1\xBF",
            b"\xE0\x80\x80",
            b"\xE0\x9F\xBF",
            b"\xF0\x80\x80\x80",
            b"\xF0\x8F\xBF\xBF",
            b"\xC2",
            b"\xE1",
            b"\xE1\x80",
            b"\xF1",
            b"\xF1\x80",
            b"\xF1\x80\x80",
            b"\xF4\x8F\xBF\xBF",
            b"\xF4\x90\x80\x80",
            b"\xF5\x80\x80\x80",
            b"\xF8\x80\x80\x80",
            b"\xFF\x80",
            b"\xED\xA0\x80",
            b"\xED\xBF\xBF",
            b"a\xFF\x80",
            b"\xC2\x80\xFF",
            b"\xE0\xA0\x80\xFF",
            b"\xF0\x90\x80\x80\xFF",
        ];
        let mut cases = Vec::new();
        for codepoint in BOUNDARIES {
            // The probe prints the length, then all four buffer bytes (zero past the length).
            let encoded = encode(codepoint);
            cases.push((
                format!("encode {codepoint}"),
                format!("{}{}", encoded.length, join(&encoded.bytes)),
            ));
            // Inputs come from the original formula, so a wrong encoder fails only above.
            let original = original_encoding(codepoint);
            decoded(&mut cases, &original);
            for length in 0..original.len() {
                decoded(&mut cases, &original[..length]);
            }
            for position in 1..original.len() {
                for invalid in [0x41, 0xc0, 0xff] {
                    let mut corrupted = original.clone();
                    corrupted[position] = invalid;
                    decoded(&mut cases, &corrupted);
                }
            }
            let mut trailing = original.clone();
            trailing.extend_from_slice(b"\xFF\x80");
            decoded(&mut cases, &trailing);
        }
        for byte in 0..=u8::MAX {
            decoded(&mut cases, &[byte]);
            cases.push((
                format!("part {byte}"),
                u8::from(is_utf8_part(byte)).to_string(),
            ));
        }
        for bytes in MALFORMED {
            decoded(&mut cases, bytes);
        }
        cases
    }

    /// `Utf8View` traversal through the C++ iterator facade, which dereferences with
    /// `DecodeUtf8` (placeholder `?` on failure) and moves with the Rust cursor helpers.
    fn view(bytes: &[u8]) -> String {
        let star = |position: usize| {
            let result = decode(&bytes[position..]);
            if result.length > 0 {
                result.codepoint
            } else {
                u32::from(b'?')
            }
        };
        let mut line = String::from("forward");
        let mut position = 0;
        while position != bytes.len() {
            let _ = write!(line, " {position}:{}", star(position));
            position = next(bytes, position);
        }
        let _ = write!(line, " end={} backward", bytes.len());
        while position != 0 {
            position = previous(bytes, position);
            let _ = write!(line, " {position}:{}", star(position));
        }
        line += " normalize";
        for offset in 0..=bytes.len() {
            let _ = write!(line, " {offset}:{}", at_byte(bytes, offset));
        }
        line += " next";
        for offset in 0..bytes.len() {
            let _ = write!(line, " {offset}:{}", next(bytes, offset));
        }
        line += " previous";
        for offset in 1..=bytes.len() {
            let _ = write!(line, " {offset}:{}", previous(bytes, offset));
        }
        // NDEBUG facade: offsets at or beyond the end return end.
        let _ = write!(
            line,
            " beyond={},{}",
            at_byte(bytes, bytes.len() + 1),
            at_byte(bytes, usize::MAX)
        );
        line
    }

    #[test]
    fn codec_view_and_consumer_match_original() {
        const VIEWS: [&[u8]; 11] = [
            b"",
            b"\0",
            b"\x80\xBF\x80",
            b"\x80\x80a",
            b"a\x80\x80",
            b"\xFF\x80\x80a\x80\xF0",
            b"\xC0\x80b\xC1\xBF",
            b"\xE0\x80\x80\0\x80",
            b"\x80\xFF\x80\xE1a\xBF",
            b"\xE1\x88\xB4\x80\x80a\xFF\x80\x80b\xF0",
            b"\xE1\x88\xB4a\0b\xF0\x92\x8D\x85",
        ];
        let oracle = oracle::parse(ORACLE);
        assert_eq!(oracle::check(&oracle, "codec", codec_cases()), 782);
        let views = VIEWS
            .iter()
            .map(|bytes| (format!("view{}", join(bytes)), view(bytes)));
        assert_eq!(oracle::check(&oracle, "view", views), 11);

        // Original `StringConsumer` UTF-8 methods (unchanged header bodies over the Rust
        // decoder) advance one byte on failure, unlike the view's continuation skip.
        let binary = b"\xFF\x80\x80a";
        let first = decode(binary);
        // TryReadUtf8 advances by the decoded length only on success (zero on failure).
        let try_read = first.length;
        let read = if first.length > 0 {
            first.codepoint
        } else {
            u32::from(b'?')
        };
        let advance = first.length.max(1);
        let consumer = format!(
            "try={}:{try_read} read={read}:{advance} skip={advance} view={}",
            u8::from(first.length > 0),
            next(binary, 0)
        );
        assert_eq!(
            oracle::check(&oracle, "consumer", [(String::from("FF808061"), consumer)]),
            1
        );
    }
}
