/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Historical sanitation decisions and borrowed in-place write progression.

use crate::string_type::StringValidationSettings;
use crate::utf8;
pub use openttd_core::string_validation::{
    DEFAULT_SETTINGS, Step, make_valid, make_valid_into, step, str_make_valid, valid,
};

/// Write position is unchanged on overtake; C++ performs fatal dispatch afterward.
#[repr(C)]
pub struct Write {
    pub position: usize,
    pub accepted: u8,
}

/// `StrMakeValid(str)` of a string of at most `N` bytes, in place as the original's short
/// string is: no decision writes more bytes than it consumes, so the result fits. Returns
/// the buffer and the result's length.
pub fn str_make_valid_fixed<const N: usize>(bytes: &[u8]) -> ([u8; N], usize) {
    let mut output = [0; N];
    let mut length = 0;
    make_valid_into(bytes, DEFAULT_SETTINGS, |bytes| {
        output[length..length + bytes.len()].copy_from_slice(bytes);
        length += bytes.len();
    });
    (output, length)
}

/// Capacity uses the current external consumer, including native unsigned wrap.
pub fn write_plan(position: usize, consumed: usize, length: usize) -> Write {
    if length > consumed.wrapping_sub(position) {
        Write {
            position,
            accepted: 0,
        }
    } else {
        Write {
            position: position.wrapping_add(length),
            accepted: 1,
        }
    }
}

/// `StrMakeValidInPlace`: scans the string for invalid characters and replaces them with a question
/// mark, if `settings` do not have them ignored. Returns the length of the valid string at its
/// start, or nothing where the builder overtakes its consumer, which the original does not reach.
pub fn make_valid_in_place(str: &mut [u8], settings: StringValidationSettings) -> Option<usize> {
    let mut consumed = 0;
    let mut written = 0;
    while consumed < str.len() {
        let step = step(&str[consumed..], settings);
        consumed += step.consumed;
        if step.stopped != 0 {
            break;
        }
        let output = &step.output.bytes[..step.output.length];
        let write = write_plan(written, consumed, output.len());
        if write.accepted == 0 {
            return None;
        }
        str[written..write.position].copy_from_slice(output);
        written = write.position;
    }
    Some(written)
}

/// `StrMakeValidInPlace(char *)`: as [`make_valid_in_place`], of a terminated string, which stays
/// one. Returns what is left of it.
///
/// # Safety
/// `str` is a terminated string that nothing else uses during the life of the result.
#[cfg(any(unix, test))]
#[expect(unsafe_code, reason = "borrows the caller's string")]
pub(crate) unsafe fn str_make_valid_in_place<'a>(
    str: *mut std::ffi::c_char,
    settings: StringValidationSettings,
) -> &'a [u8] {
    // SAFETY: This function's contract.
    let bytes = unsafe {
        let length = std::ffi::CStr::from_ptr(str).to_bytes().len();
        std::slice::from_raw_parts_mut(str.cast::<u8>(), length)
    };
    let written = make_valid_in_place(bytes, settings);
    let written = written.unwrap_or_else(|| crate::services_assert::not_reached());
    /* Add NUL terminator, if we ended up with less bytes than before */
    if let Some(end) = bytes.get_mut(written) {
        *end = 0;
    }
    &bytes[..written]
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDValidationStep" ["probe"] => Step {
        consumed,
        output,
        stopped,
    };
    "OpenTTDInplaceWrite" ["probe"] => Write {
        position,
        accepted,
    };
}

/// One step of `StrMakeValid` for C++.
///
/// # Safety
/// `bytes` and `length` meet [`utf8::borrow`]'s byte-span contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_validation_step(
    bytes: *const u8,
    length: usize,
    settings: u8,
) -> Step {
    // SAFETY: The byte-span contract of this function.
    let bytes = unsafe { utf8::borrow(bytes, length) };
    step(bytes, StringValidationSettings::from_base(settings))
}

/// `StrValid` for C++.
///
/// # Safety
/// `bytes` and `length` meet [`utf8::borrow`]'s byte-span contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_validation_valid(bytes: *const u8, length: usize) -> u8 {
    // SAFETY: The byte-span contract of this function.
    let bytes = unsafe { utf8::borrow(bytes, length) };
    u8::from(valid(bytes))
}

/// `InPlaceBuilder::PutBuffer` for C++: check the consumer's live capacity, copy in the
/// original's forward order, then commit.
///
/// # Safety
/// The `string_validation_ffi.h` contract: with the capacity accepted, `length` source bytes
/// are readable and `position..position + length` of the destination is writable, the output
/// start lies outside a nonempty source range, and a zero length accesses neither pointer.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that copies between raw byte ranges")]
pub unsafe extern "C" fn openttd_rust_inplace_write(
    destination: *mut u8,
    position: usize,
    consumed: usize,
    source: *const u8,
    length: usize,
) -> Write {
    let result = write_plan(position, consumed, length);
    if result.accepted != 0 {
        for index in 0..length {
            // SAFETY: The range contract of this function. No slice is formed over the
            // ranges, which may overlap; the read ends before the write.
            let byte = unsafe { source.add(index).read() };
            // SAFETY: The range contract of this function.
            unsafe { destination.add(position + index).write(byte) };
        }
    }
    result
}

/// #736: original `utf8-comparison.cpp` validation, `StrValid` and in-place replacement
/// observations, frozen from the unchanged original (`utf8/comparison-oracle.txt`).
#[cfg(test)]
mod tests {
    use super::{make_valid, make_valid_in_place, str_make_valid_in_place, valid};
    use crate::oracle;
    use crate::utf8::tests::{ORACLE, original_encoding};
    use std::fmt::Write as _;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
    }

    /// One `InPlaceReplacement`: its consumer cursor and span, and its builder position.
    /// Copies and assignment keep each builder bound to its own consumer, as in C++.
    #[derive(Clone, Copy)]
    struct Pair {
        read: usize,
        span: usize,
        written: usize,
    }

    impl Pair {
        fn new(span: usize) -> Self {
            Self {
                read: 0,
                span,
                written: 0,
            }
        }

        /// `StringConsumer::Skip` within the span (all probe skips fit).
        fn skip(&mut self, length: usize) {
            assert!(length <= self.span - self.read);
            self.read += length;
        }

        /// `InPlaceBuilder::PutBuffer` through the production export; false is the C++
        /// facade's `NOT_REACHED` after an overtake, which leaves the position unchanged.
        #[allow(unsafe_code)]
        fn put(&mut self, buffer: *mut u8, source: *const u8, length: usize) -> bool {
            // SAFETY: Both pointers address the probe's live test buffers; accepted writes
            // stay within the consumer span, matching the export's contract.
            let result = unsafe {
                super::openttd_rust_inplace_write(buffer, self.written, self.read, source, length)
            };
            if result.accepted == 0 {
                return false;
            }
            self.written = result.position;
            true
        }

        fn put_bytes(&mut self, buffer: &mut [u8], bytes: &[u8]) -> bool {
            self.put(buffer.as_mut_ptr(), bytes.as_ptr(), bytes.len())
        }

        /// The probe's `Pair` line: read, written, unused (native wrap), any-unused, buffer.
        fn line(&self, buffer: &[u8]) -> String {
            format!(
                "{} {} {} {} {}/",
                self.read,
                self.written,
                self.read.wrapping_sub(self.written),
                u8::from(self.read > self.written),
                hex(buffer)
            )
        }
    }

    fn corpus() -> Vec<Vec<u8>> {
        const BOUNDARIES: [u32; 23] = [
            0, 1, 9, 10, 13, 0x1e, 0x1f, 0x20, 0x7f, 0x80, 0xd7ff, 0xd800, 0xdfff, 0xe000, 0xe001,
            0xe002, 0xe003, 0xe004, 0xe1ff, 0xe200, 0xe2ff, 0xe300, 0x10_ffff,
        ];
        let mut corpus: Vec<Vec<u8>> = [
            &b""[..],
            b"plain",
            b"\r\n\r\t\n",
            b"\0tail",
            b"a\0bad\xFF",
            b"\x80\xBF\xC0\x80",
            b"\xE0\x80\x80",
            b"\xF0\x80\x80\x80",
            b"a\xC2",
            b"\xE1\x80",
            b"\xF1\x80\x80",
            b"\xF4\x90\x80\x80",
            b"x\xFF\x80y",
            b"\xED\xA0\x80\xED\xBF\xBF",
        ]
        .map(<[u8]>::to_vec)
        .to_vec();
        let mut mixed = b"a\r\n\r\t\n".to_vec();
        for codepoint in BOUNDARIES {
            let bytes = original_encoding(codepoint);
            if codepoint != 0 {
                mixed.extend_from_slice(&bytes);
            }
            corpus.push(bytes);
        }
        corpus.push(mixed);
        corpus
    }

    /// One validation row: the `string_view`, in-place `std::string` and in-place `char *` results.
    #[expect(unsafe_code, reason = "passes a local terminated string")]
    fn validation_case(input: &[u8], settings: u8) -> String {
        let settings = crate::string_type::StringValidationSettings::from_base(settings);
        // StrMakeValid(std::string_view): the same loop appending to a string.
        let output = make_valid(input, settings);
        // StrMakeValidInPlace(std::string &): empty returns early; erase tail.
        let mut inplace = input.to_vec();
        let written = make_valid_in_place(&mut inplace, settings).unwrap();
        inplace.truncate(written);
        // StrMakeValidInPlace(char *): strlen span, then a NUL if bytes remain.
        let mut cstring = input.to_vec();
        cstring.extend_from_slice(b"\0T!");
        // SAFETY: The buffer holds a NUL, and nothing uses it until the call returns.
        unsafe { str_make_valid_in_place(cstring.as_mut_ptr().cast(), settings) };
        format!("{}/{}/{}/", hex(&output), hex(&inplace), hex(&cstring))
    }

    #[test]
    #[cfg_attr(
        not(target_pointer_width = "64"),
        ignore = "oracle captured from the original on 64-bit GNU/Linux; its size_t-dependent outputs differ on 32-bit targets"
    )]
    fn validation_and_in_place_replacement_match_original() {
        let oracle = oracle::parse(ORACLE);
        let corpus = corpus();
        let mut cases = Vec::new();
        for flags in 0..16_u8 {
            for unknown in [0, 0xf0] {
                // Unknown settings bits reach Rust unchanged; the original ignores them.
                let settings = flags | unknown;
                cases.extend(corpus.iter().enumerate().map(|(index, input)| {
                    (
                        format!("settings {settings} corpus {index}"),
                        validation_case(input, settings),
                    )
                }));
            }
        }
        assert_eq!(oracle::check(&oracle, "validation", cases), 1216);

        let checks = corpus.iter().enumerate().map(|(index, input)| {
            let mut terminated = input.clone();
            terminated.extend_from_slice(b"\0\xFFtail");
            (
                format!("corpus {index}"),
                format!(
                    "{} {}",
                    u8::from(valid(input)),
                    u8::from(valid(&terminated))
                ),
            )
        });
        assert_eq!(oracle::check(&oracle, "valid", checks), 38);
        assert_eq!(oracle::check(&oracle, "inplace", in_place_cases()), 12);
    }

    /// The probe's `InPlaceReplacement` copy/assign/overlap/wrap/overtake sequence.
    fn in_place_cases() -> Vec<(String, String)> {
        let mut cases = Vec::new();
        let mut buffer = *b"abcdefgh";
        let mut first = Pair::new(8);
        first.skip(4);
        assert!(first.put_bytes(&mut buffer, b"12"));
        let mut copy = first;
        first.skip(2);
        assert!(first.put_bytes(&mut buffer, b"A"));
        assert!(copy.put_bytes(&mut buffer, b"B"));
        copy.skip(1);
        assert!(copy.put_bytes(&mut buffer, b"C"));
        cases.push(("pair-first".into(), first.line(&buffer)));
        cases.push(("pair-copy".into(), copy.line(&buffer)));
        // Assignment copies the consumer and the builder's buffer/position.
        let mut assigned = first;
        assigned.skip(1);
        assert!(assigned.put_bytes(&mut buffer, b"D"));
        cases.push(("pair-assigned".into(), assigned.line(&buffer)));
        cases.push(("pair-self".into(), first.line(&buffer)));
        cases.push(("pair-copy-after".into(), copy.line(&buffer)));
        // No move constructor: std::move(copy) copies.
        let mut rvalue = copy;
        rvalue.skip(1);
        assert!(rvalue.put_bytes(&mut buffer, b"E"));
        cases.push(("pair-rvalue".into(), rvalue.line(&buffer)));
        cases.push(("pair-rvalue-source".into(), copy.line(&buffer)));

        let mut buffer = *b"abcdefgh";
        let mut pair = Pair::new(8);
        pair.skip(6);
        // Defined left overlap: source buffer[2..6] written from offset zero.
        let base = buffer.as_mut_ptr();
        // Both pointers derive from one base, so the overlapping copy aliases soundly.
        let source = base.wrapping_add(2).cast_const();
        assert!(pair.put(base, source, 4));
        cases.push(("left-overlap".into(), pair.line(&buffer)));
        // A reassigned consumer exposes the native subtraction wrap in capacity.
        pair.read = 0;
        pair.skip(1);
        assert!(pair.put_bytes(&mut buffer, b"Z"));
        cases.push(("live-wrap-capacity".into(), pair.line(&buffer)));

        let mut buffer = *b"abcd";
        let mut pair = Pair::new(4);
        let overtaken = !pair.put_bytes(&mut buffer, b"X");
        cases.push(("overtake".into(), u8::from(overtaken).to_string()));
        cases.push(("overtake-state".into(), pair.line(&buffer)));
        assert!(pair.put_bytes(&mut buffer, b""));
        cases.push(("zero-write".into(), pair.line(&buffer)));
        cases
    }
}
