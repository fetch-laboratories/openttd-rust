/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `StringConsumer`'s searches and the cursor over them (`core/string_consumer.hpp`/`.cpp`).

use crate::integer::{self, INTEGER_NEGATIVE_HEX_OUT_OF_RANGE, INTEGER_OUT_OF_RANGE};
use crate::utf8;

/// `StringConsumer::SeparatorUsage`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeparatorUsage(i32);
crate::impl_underlying!(SeparatorUsage, i32; from_underlying);
impl SeparatorUsage {
    /// Read all consecutive separators, and include them all in the result
    pub const READ_ALL_SEPARATORS: Self = Self(0);
    /// Read one separator, and include it in the result
    pub const READ_ONE_SEPARATOR: Self = Self(1);
    /// Keep the separator in the data as next value to be read.
    pub const KEEP_SEPARATOR: Self = Self(2);
    /// Read and discard one separator, do not include it in the result.
    pub const SKIP_ONE_SEPARATOR: Self = Self(3);
    /// Read and discard all consecutive separators, do not include any in the result.
    pub const SKIP_ALL_SEPARATORS: Self = Self(4);
}

/// Separator policies distinguish returned bytes from cursor advancement.
#[repr(C)]
#[derive(Debug)]
pub struct SeparatorResult {
    /// Length of the view returned by peek/read.
    pub result_length: usize,
    /// Bytes consumed by read/skip.
    pub consumed_length: usize,
}

/// `PeekIf`, `ReadIf` and `SkipIf`'s check: whether the data starts with `pattern`.
#[must_use]
pub fn prefix(bytes: &[u8], pattern: &[u8]) -> bool {
    bytes.starts_with(pattern)
}

/// `StringConsumer::Find`: find first occurrence of `str`; `npos` (`usize::MAX`) if
/// not found.
#[must_use]
pub fn find(bytes: &[u8], str: &[u8]) -> usize {
    if str.is_empty() {
        /* An empty string is found at the start. */
        return 0;
    }
    bytes
        .windows(str.len())
        .position(|window| window == str)
        .unwrap_or(usize::MAX)
}

/// `StringConsumer::FindCharIn`: find first occurrence of any 8-bit char in `chars`;
/// `npos` (`usize::MAX`) if not found.
#[must_use]
pub fn find_char_in(bytes: &[u8], chars: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| chars.contains(byte))
        .unwrap_or(usize::MAX)
}

/// `StringConsumer::FindCharNotIn`: find first occurrence of any 8-bit char not in
/// `chars`; `npos` (`usize::MAX`) if not found.
#[must_use]
pub fn find_char_not_in(bytes: &[u8], chars: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| !chars.contains(byte))
        .unwrap_or(usize::MAX)
}

/// `PeekUntil`'s result and `ReadUntil` and `SkipUntil`'s consumed length for the
/// separator `str` and usage `sep`.
#[must_use]
pub fn until(bytes: &[u8], str: &[u8], sep: SeparatorUsage) -> SeparatorResult {
    let start = find(bytes, str);
    if start == usize::MAX {
        return SeparatorResult {
            result_length: bytes.len(),
            consumed_length: bytes.len(),
        };
    }
    let mut end = start;
    match sep {
        SeparatorUsage::READ_ALL_SEPARATORS | SeparatorUsage::SKIP_ALL_SEPARATORS => {
            while bytes[end..].starts_with(str) {
                end += str.len();
            }
        }
        SeparatorUsage::READ_ONE_SEPARATOR | SeparatorUsage::SKIP_ONE_SEPARATOR => {
            end += str.len();
        }
        // KEEP_SEPARATOR, and any other value, take the original `default`.
        SeparatorUsage::KEEP_SEPARATOR | SeparatorUsage(_) => {}
    }
    SeparatorResult {
        result_length: if matches!(
            sep,
            SeparatorUsage::READ_ALL_SEPARATORS | SeparatorUsage::READ_ONE_SEPARATOR
        ) {
            end
        } else {
            start
        },
        consumed_length: end,
    }
}

/// An integer type [`StringConsumer`] reads: the `T` of the original's templates.
pub trait Integer: Copy + Default {
    /// The width in bits.
    const WIDTH: u8;
    /// Whether the type is signed.
    const SIGNED: bool;
    /// The value with these bits, zero-extended from [`Self::WIDTH`].
    fn from_bits(bits: u64) -> Self;
}

macro_rules! impl_integer {
    ($($integer:ty),+) => {
        $(impl Integer for $integer {
            #[expect(clippy::cast_possible_truncation, reason = "the width the original passes as uint8_t is at most 64")]
            const WIDTH: u8 = <$integer>::BITS as u8;
            const SIGNED: bool = <$integer>::MIN != 0;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the original's cast and bit_cast of the parsed bits to T"
            )]
            fn from_bits(bits: u64) -> Self {
                bits as Self
            }
        })+
    };
}
impl_integer!(i32, u8, u16, u32, usize);
impl Integer for i64 {
    const WIDTH: u8 = 64;
    const SIGNED: bool = true;
    fn from_bits(bits: u64) -> Self {
        bits.cast_signed()
    }
}
impl Integer for u64 {
    const WIDTH: u8 = 64;
    const SIGNED: bool = false;
    fn from_bits(bits: u64) -> Self {
        bits
    }
}

/// Parse data from a string / buffer.
#[derive(Clone, Copy, Debug)]
pub struct StringConsumer<'a> {
    src: &'a [u8],
}

impl<'a> StringConsumer<'a> {
    /// Construct parser with data from string.
    #[must_use]
    pub const fn new(src: &'a [u8]) -> Self {
        Self { src }
    }

    /// `AnyBytesLeft`: check whether any bytes left to read.
    #[must_use]
    pub const fn any_bytes_left(&self) -> bool {
        !self.src.is_empty()
    }

    /// `Read(len)`, and `Read(npos)`: a `len` past the end reads all remaining bytes.
    fn read(&mut self, len: usize) -> &'a [u8] {
        let (result, rest) = self.src.split_at(len.min(self.src.len()));
        self.src = rest;
        result
    }

    /// `Read(npos)`: read all remaining bytes.
    pub fn read_all(&mut self) -> &'a [u8] {
        self.read(usize::MAX)
    }

    /// `ReadIf`: check whether the next data matches `str`, and skip it.
    pub fn read_if(&mut self, str: &[u8]) -> bool {
        let matched = prefix(self.src, str);
        if matched {
            self.read(str.len());
        }
        matched
    }

    /// `ReadCharIf`: check whether the next 8-bit char matches `c`, and skip it.
    pub fn read_char_if(&mut self, c: u8) -> bool {
        let matched = self.src.first() == Some(&c);
        if matched {
            self.read(1);
        }
        matched
    }

    /// `TryReadUtf8`: try to read a UTF-8 character, and then advance reader.
    pub fn try_read_utf8(&mut self) -> Option<u32> {
        let decoded = utf8::decode(self.src);
        if decoded.length == 0 {
            return None;
        }
        self.read(decoded.length);
        Some(decoded.codepoint)
    }

    /// `Read(len)`: read the next `len` bytes, or all remaining ones where fewer are left; then
    /// `log_error` takes the text of `StringConsumer::LogError`. A `len` of `npos`
    /// (`usize::MAX`) reads all remaining bytes.
    pub fn read_len(&mut self, len: usize, log_error: impl FnOnce(&str)) -> &'a [u8] {
        if len != usize::MAX && len > self.src.len() {
            log_error(&format!(
                "Source buffer too short: {len} > {}",
                self.src.len()
            ));
        }
        self.read(len)
    }

    /// `ReadUint8`: read binary `uint8`, and advance the reader. Without enough data the value is
    /// zero, and `log_error` takes the text of `StringConsumer::LogError`.
    pub fn read_uint8(&mut self, log_error: impl FnOnce(&str)) -> u8 {
        self.read_len(1, log_error).first().copied().unwrap_or(0)
    }

    /// `ReadUint16LE`: read binary `uint16` using little endian, and advance the reader, even if
    /// not enough data was present; then the value is zero, and `log_error` takes the text of
    /// `StringConsumer::LogError`.
    pub fn read_uint16_le(&mut self, log_error: impl FnOnce(&str)) -> u16 {
        match *self.read_len(2, log_error) {
            [low, high] => u16::from_le_bytes([low, high]),
            _ => 0,
        }
    }

    /// `ReadUtf8`: read a UTF-8 character, and advance the reader, even if no valid data was
    /// present; then the character is the default `?`. `log_error` takes the text of
    /// `StringConsumer::LogError`, at the end of the data.
    pub fn read_utf8(&mut self, log_error: impl FnOnce(&str)) -> u32 {
        self.read_utf8_or(u32::from(b'?'), log_error)
    }

    /// `ReadUtf8(def)`: as [`Self::read_utf8`], with the default `def`.
    pub fn read_utf8_or(&mut self, def: u32, log_error: impl FnOnce(&str)) -> u32 {
        self.try_read_utf8().unwrap_or_else(|| {
            self.read_len(1, log_error); // advance at least one byte
            def
        })
    }

    /// `PeekUtf8If`: check whether the next UTF-8 char matches `c`.
    #[must_use]
    pub fn peek_utf8_if(&self, c: u32) -> bool {
        let decoded = utf8::decode(self.src);
        decoded.length > 0 && decoded.codepoint == c
    }

    /// `ReadUntilUtf8`: read data until the first occurrence of the UTF-8 char `c`, and advance
    /// the reader. `sep` says whether to include/exclude `c` from the result, and/or skip it.
    pub fn read_until_utf8(&mut self, c: u32, sep: SeparatorUsage) -> &'a [u8] {
        let encoded = utf8::encode(c);
        let lengths = until(self.src, &encoded.bytes[..encoded.length], sep);
        let result = &self.src[..lengths.result_length];
        self.read(lengths.consumed_length);
        result
    }

    /// `ReadUtf8If`: check whether the next UTF-8 char matches `c`, and skip it.
    pub fn read_utf8_if(&mut self, c: u32) -> bool {
        let decoded = utf8::decode(self.src);
        let matched = decoded.length > 0 && decoded.codepoint == c;
        if matched {
            self.read(decoded.length);
        }
        matched
    }

    /// `ReadUntilCharNotIn`: read 8-bit chars, while they are in `chars`, until they are not;
    /// and advance reader.
    pub fn read_until_char_not_in(&mut self, chars: &[u8]) -> &'a [u8] {
        self.read(find_char_not_in(self.src, chars))
    }

    /// `SkipUntilCharIn`: skip 8-bit chars, while they are not in `chars`, until they are.
    pub fn skip_until_char_in(&mut self, chars: &[u8]) {
        self.read(find_char_in(self.src, chars));
    }

    /// `ReadUntilCharIn`: read 8-bit chars, while they are not in `chars`, until they are; and
    /// advance reader.
    pub fn read_until_char_in(&mut self, chars: &[u8]) -> &'a [u8] {
        self.read(find_char_in(self.src, chars))
    }

    /// `SkipUntilCharNotIn`: skip 8-bit chars, while they are in `chars`, until they are not.
    pub fn skip_until_char_not_in(&mut self, chars: &[u8]) {
        self.read(find_char_not_in(self.src, chars));
    }

    /// `ReadUntilChar`: read data until the first occurrence of 8-bit char `c`, and advance
    /// reader. `sep` says whether to include/exclude `c` from the result, and/or skip it.
    pub fn read_until_char(&mut self, c: u8, sep: SeparatorUsage) -> &'a [u8] {
        let lengths = until(self.src, &[c], sep);
        let result = &self.src[..lengths.result_length];
        self.read(lengths.consumed_length);
        result
    }

    /// `SkipUntilChar`: skip data until the first occurrence of 8-bit char `c`. `sep` says
    /// whether to also skip `c`.
    pub fn skip_until_char(&mut self, c: u8, sep: SeparatorUsage) {
        self.read(until(self.src, &[c], sep).consumed_length);
    }

    /// `TryReadIntegerBase`: try to read and parse an integer in number `base`, and then advance
    /// the reader. If `base == 0`, then a prefix `0x` decides between base 16 or base 10.
    ///
    /// The parser rejects leading whitespace and unary plus.
    pub fn try_read_integer_base<T: Integer>(&mut self, base: u8) -> Option<T> {
        let result = integer::parse(self.src, base, T::WIDTH, T::SIGNED, false);
        if result.length == 0 {
            return None;
        }
        self.read(integer::skip(self.src, base));
        Some(T::from_bits(result.value_bits))
    }

    /// `ReadIntegerBase`: read and parse an integer in number `base`, and advance the reader,
    /// even if no valid data was present; then the value is zero, unless `log_error`
    /// (`StringConsumer::LogError`) ends the read as the build tools' does.
    ///
    /// # Errors
    /// The error of `log_error`.
    pub fn read_integer_base<T: Integer, E>(
        &mut self,
        base: u8,
        log_error: impl FnOnce(Vec<u8>) -> Result<(), E>,
    ) -> Result<T, E> {
        let result = integer::parse(self.src, base, T::WIDTH, T::SIGNED, false);
        if result.error_kind != 0 {
            let (part, rest) = self.src[result.error_offset..].split_at(result.error_length);
            log_error(if result.error_kind == INTEGER_NEGATIVE_HEX_OUT_OF_RANGE {
                [b"Integer out of range: '", part, b"'"].concat()
            } else {
                let kind: &[u8] = if result.error_kind == INTEGER_OUT_OF_RANGE {
                    b"Integer out of range"
                } else {
                    b"Cannot parse integer"
                };
                [kind, b": '", part, b"'+'", &rest[..rest.len().min(4)], b"'"].concat()
            })?;
        }
        self.read(integer::skip(self.src, base)); // always advance
        Ok(if result.length > 0 {
            T::from_bits(result.value_bits)
        } else {
            T::default()
        })
    }
}
