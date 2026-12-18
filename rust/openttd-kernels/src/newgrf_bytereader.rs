/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` buffer reader (`newgrf/newgrf_bytereader.h`, `.cpp`).
//!
//! [`ByteReader`] reads the pseudo-sprite buffer of an action Rust interprets. A failed read
//! is [`OTTDByteReaderSignal`], which returns through Rust to `DecodeSpecialSprite`. The
//! C++ class stays for Action 0x14's handler, which `parse` hands the bytes [`ByteReader::tail`]
//! names, until that handler's port.
//!
//! The reader's contract, which its constructor takes: the buffer stays readable and its
//! bytes unchanged for the reader's lifetime.

use crate::consumer::{self, SeparatorUsage};
use crate::debug::debug;

/// `OTTDByteReaderSignal`: a read past the end of the buffer.
#[derive(Clone, Copy, Debug)]
pub struct OTTDByteReaderSignal;

/// Class to read from a `NewGRF` file
pub struct ByteReader {
    data: *const u8,
    len: usize,
    pos: usize,
}
impl ByteReader {
    /// `ByteReader(data, len)`.
    ///
    /// # Safety
    /// `len` bytes at `data` stay readable and unchanged while the reader lives.
    #[allow(unsafe_code, reason = "the contract the reader's methods rely on")]
    pub(crate) const unsafe fn new(data: *const u8, len: usize) -> Self {
        Self { data, len, pos: 0 }
    }

    /// `StringConsumer`'s view of the bytes not yet read.
    #[allow(
        unsafe_code,
        reason = "a view of the buffer the constructor's contract keeps"
    )]
    fn left(&self) -> &[u8] {
        if self.pos == self.len {
            return &[];
        }
        // SAFETY: the constructor's contract keeps `len` bytes at `data` readable and
        // unchanged, and `pos < len`.
        unsafe { std::slice::from_raw_parts(self.data.add(self.pos), self.len - self.pos) }
    }

    /// `TryReadUint8`, `TryReadUint16LE` or `TryReadUint32LE`, by `width`: the
    /// position moves only on success.
    fn try_read_uint(&mut self, width: u8) -> Result<u64, OTTDByteReaderSignal> {
        let result = consumer::little_endian(self.left(), width);
        if result.length == 0 {
            return Err(OTTDByteReaderSignal);
        }
        self.pos += result.length;
        Ok(result.value_bits)
    }

    /// Read a NUL-terminated string.
    /// @returns String read from the buffer.
    pub(crate) fn read_string(&mut self) -> (*const u8, usize) {
        let data = self.position();
        let left = self.left();
        /* Terminating NUL may be missing at the end of sprite. */
        let result = consumer::until(left, &[0], SeparatorUsage::SKIP_ONE_SEPARATOR);
        self.pos += result.consumed_length;
        (data, result.result_length)
    }

    /// `ReadString`, as the bytes before the terminator, borrowed while the reader is.
    #[allow(
        unsafe_code,
        reason = "a view of the buffer the constructor's contract keeps"
    )]
    pub(crate) fn read_string_bytes(&mut self) -> &[u8] {
        let (data, len) = self.read_string();
        if len == 0 {
            return &[];
        }
        // SAFETY: the constructor's contract keeps the `len` bytes `ReadString` returned
        // readable and unchanged.
        unsafe { std::slice::from_raw_parts(data, len) }
    }

    /// `GetBytesLeft`.
    pub(crate) const fn remaining(&self) -> usize {
        self.len - self.pos
    }

    /// `HasData(count)`: whether `count` bytes are left.
    #[must_use]
    pub(crate) const fn has_data(&self, count: usize) -> bool {
        count <= self.remaining()
    }

    /// The bytes not yet read, which Action 0x14's C++ handler reads with its own C++
    /// reader. It has no original: the original's handlers take the reader itself.
    pub(crate) fn tail(&self) -> (*const u8, usize) {
        (self.position(), self.remaining())
    }

    /// The address of the cursor, which a view at the end of the buffer starts at.
    fn position(&self) -> *const u8 {
        self.data.wrapping_add(self.pos)
    }
}

impl ByteReader {
    /// `ReadBytes(size)`: the address of the next `size` bytes, which stay readable while the
    /// buffer does. A request past the end logs and consumes the rest before it fails, as
    /// `StringConsumer::Read` does.
    pub(crate) fn read_bytes(&mut self, size: usize) -> Result<*const u8, OTTDByteReaderSignal> {
        let data = self.position();
        if self.consume(size) {
            Ok(data)
        } else {
            Err(OTTDByteReaderSignal)
        }
    }

    /// Read a single byte (8 bits).
    /// @return Value read from buffer.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TryReadUint8's value, which has its width"
    )]
    pub(crate) fn read_byte(&mut self) -> Result<u8, OTTDByteReaderSignal> {
        self.try_read_uint(1).map(|value| value as u8)
    }

    /// Read a single Word (16 bits).
    /// @return Value read from buffer.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TryReadUint16LE's value, which has its width"
    )]
    pub(crate) fn read_word(&mut self) -> Result<u16, OTTDByteReaderSignal> {
        self.try_read_uint(2).map(|value| value as u16)
    }

    /// Read a single Extended Byte (8 or 16 bits).
    /// @return Value read from buffer.
    pub(crate) fn read_extended_byte(&mut self) -> Result<u16, OTTDByteReaderSignal> {
        let val = u16::from(self.read_byte()?);
        if val == 0xFF {
            self.read_word()
        } else {
            Ok(val)
        }
    }

    /// Read a single `DWord` (32 bits).
    /// @return Value read from buffer.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TryReadUint32LE's value, which has its width"
    )]
    pub(crate) fn read_dword(&mut self) -> Result<u32, OTTDByteReaderSignal> {
        self.try_read_uint(4).map(|value| value as u32)
    }

    /// Read a single `DWord` (32 bits).
    /// @note The buffer is NOT advanced.
    /// @returns Value read from buffer.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "PeekUint32LE's value, which has its width"
    )]
    pub(crate) fn peek_dword(&self) -> Result<u32, OTTDByteReaderSignal> {
        let result = consumer::little_endian(self.left(), 4);
        if result.length == 0 {
            return Err(OTTDByteReaderSignal);
        }
        Ok(result.value_bits as u32)
    }

    /// Read a value of the given number of bytes.
    /// @returns Value read from buffer.
    pub(crate) fn read_var_size(&mut self, size: u8) -> Result<u32, OTTDByteReaderSignal> {
        match size {
            1 => self.read_byte().map(u32::from),
            2 => self.read_word().map(u32::from),
            4 => self.read_dword(),
            _ => crate::services_assert::not_reached(),
        }
    }

    /// `Skip(len)`: a request past the end logs and consumes the rest before it fails, as
    /// `StringConsumer::Skip` does.
    pub(crate) fn skip(&mut self, len: usize) -> Result<(), OTTDByteReaderSignal> {
        if self.consume(len) {
            Ok(())
        } else {
            Err(OTTDByteReaderSignal)
        }
    }

    /// `StringConsumer::Read(len)` and `Skip(len)`, then the reader's test of the length:
    /// whether `len` bytes were left. Short of them, `ReadClamped` and `SkipClamped` log the
    /// shortfall and move to the end.
    fn consume(&mut self, len: usize) -> bool {
        if len <= self.remaining() {
            self.pos += len;
            return true;
        }
        let bounds = consumer::bound(self.len, self.pos, len);
        if bounds.shortfall != 0 {
            debug!(
                misc,
                0, "Source buffer too short: {} > {}", len, bounds.length
            );
        }
        self.pos = bounds.position;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::ByteReader;

    /// `ByteReader` over each length of `{0x81, 0x23, 0x45, 0x67}`, as
    /// `src/tests/newgrf_bytereader.cpp` holds the C++ reader: each read's value or
    /// failure, and the bytes left after it.
    #[test]
    #[allow(unsafe_code, reason = "readers over a local array that outlives them")]
    fn reads_leave_the_cursor_where_the_original_does() {
        let data = [0x81, 0x23, 0x45, 0x67];
        for size in 0..=data.len() {
            // SAFETY: `data` outlives each reader and is not written.
            let new = || unsafe { ByteReader::new(data.as_ptr(), size) };
            let mut byte = new();
            assert_eq!(byte.read_byte().ok(), (size >= 1).then_some(0x81));
            assert_eq!(byte.remaining(), if size >= 1 { size - 1 } else { size });
            let mut word = new();
            assert_eq!(word.read_word().ok(), (size >= 2).then_some(0x2381));
            assert_eq!(word.remaining(), if size >= 2 { size - 2 } else { size });
            let mut dword = new();
            assert_eq!(dword.read_dword().ok(), (size >= 4).then_some(0x6745_2381));
            assert_eq!(dword.remaining(), if size >= 4 { size - 4 } else { size });
            let mut extended = new();
            assert_eq!(
                extended.read_extended_byte().ok(),
                (size >= 1).then_some(0x81)
            );
            assert_eq!(extended.remaining(), size.saturating_sub(1));
            // `PeekDWord` moves nothing, whether it succeeds or fails.
            let peek = new();
            assert_eq!(peek.peek_dword().ok(), (size >= 4).then_some(0x6745_2381));
            assert_eq!(peek.remaining(), size);
            // A failed `ReadBytes` or `Skip` has consumed the rest before it fails.
            for len in [2, 4] {
                let mut bytes = new();
                let read = bytes.read_bytes(len);
                assert_eq!(read.ok(), (size >= len).then_some(data.as_ptr()));
                assert_eq!(bytes.remaining(), size.saturating_sub(len));
                let mut skip = new();
                assert_eq!(skip.skip(len).is_ok(), size >= len);
                assert_eq!(skip.remaining(), size.saturating_sub(len));
            }
        }
        let data = [0xFF, 0x34, 0x12, 0xFF, 0x34];
        // SAFETY: `data` outlives each reader and is not written.
        let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
        assert_eq!(reader.read_extended_byte().ok(), Some(0x1234));
        assert_eq!(reader.read_extended_byte().ok(), None);
        // The byte `0xFF` was read; the word that should follow it was not.
        assert_eq!(reader.remaining(), 1);
        for size in [1, 2, 4] {
            // SAFETY: `data` outlives each reader and is not written.
            let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
            let expected = [0xFF, 0x34FF, 0, 0xFF12_34FF][usize::from(size) - 1];
            assert_eq!(reader.read_var_size(size).ok(), Some(expected));
            assert_eq!(reader.remaining(), data.len() - usize::from(size));
        }
    }

    /// `ReadString` returns the bytes before the NUL and skips it; at the end of the
    /// sprite it returns the rest without one.
    #[test]
    #[allow(unsafe_code, reason = "readers over a local array that outlives them")]
    fn read_string_skips_its_terminator() {
        let data = *b"ab\0cd";
        // SAFETY: `data` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
        let (text, len) = reader.read_string();
        assert_eq!((text, len), (data.as_ptr(), 2));
        assert_eq!(reader.remaining(), 2);
        let (text, len) = reader.read_string();
        assert_eq!((text, len), (data[3..].as_ptr(), 2));
        assert_eq!(reader.remaining(), 0);
        let end = data.as_ptr().wrapping_add(data.len());
        assert_eq!(reader.read_string(), (end, 0));
        assert_eq!(reader.tail(), (end, 0));
    }

    /// `ReadVarSize`'s `default: NOT_REACHED()`: a size of 3 ends at the native
    /// unreachable path, in a child whose bound `NOT_REACHED` writes a marker and exits.
    #[test]
    #[allow(
        unsafe_code,
        reason = "binds the child's policy and reads a local array"
    )]
    fn read_var_size_three_is_not_reached() {
        const NAME: &str = "newgrf_bytereader::tests::read_var_size_three_is_not_reached";
        const EXIT: i32 = 87;
        const MARKER: &str = "newgrf_bytereader test: ReadVarSize reached NOT_REACHED";
        extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
            eprintln!("{MARKER}");
            std::process::exit(EXIT);
        }
        extern "C" fn abort_on_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            std::process::abort();
        }
        if crate::services_assert::isolate_test_ends(NAME, EXIT, MARKER) {
            return;
        }
        // `assert_with` reads only `assertions` of the bound map statics.
        let map = Box::leak(Box::new(crate::map_func::MapStatics {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            size: std::ptr::null(),
            log_x: std::ptr::null(),
            log_y: std::ptr::null(),
            assertions: true,
        }));
        let shared = Box::leak(Box::new(crate::services::Services {
            map,
            not_reached,
            ..crate::test_tables::SHARED
        }));
        // SAFETY: The leaked map statics live through the child's last assertion.
        unsafe { crate::services_assert::bind_test_policy(abort_on_failure, shared) };
        let data = [1, 2, 3];
        // SAFETY: `data` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
        let _ = reader.read_var_size(3);
        // Reaching this line would mean the unreachable path returned.
        std::process::exit(0);
    }
}
