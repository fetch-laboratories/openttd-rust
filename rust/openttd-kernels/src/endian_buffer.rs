/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Endian-aware buffer writer and reader (`misc/endian_buffer.hpp`), for the arguments of the
//! commands Rust posts and reads.

/// The destination an [`EndianBufferWriter`] appends to: the original's `Tcont`, written
/// through its back-insert iterator.
pub(crate) trait Destination {
    /// Append `bytes` at the end.
    fn append(&mut self, bytes: &[u8]);
}

impl Destination for Vec<u8> {
    fn append(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

/// `EndianBufferWriter<Tcont>`: endian-aware buffer adapter that always writes values in little
/// endian order.
pub(crate) struct EndianBufferWriter<D: Destination = Vec<u8>> {
    /// The destination buffer.
    buffer: D,
}

impl EndianBufferWriter {
    /// `EndianBufferWriter::FromValue(data)`: the buffer `write` fills.
    pub(crate) fn from_value(write: impl FnOnce(&mut Self)) -> Vec<u8> {
        let mut writer = Self { buffer: Vec::new() };
        write(&mut writer);
        writer.buffer
    }
}

impl<D: Destination> EndianBufferWriter<D> {
    /// `EndianBufferWriter(Tcont &container)`: a writer appending to `buffer`.
    pub(crate) fn new(buffer: D) -> Self {
        Self { buffer }
    }

    /// `operator <<(bool data)`.
    pub(crate) fn write_bool(&mut self, data: bool) -> &mut Self {
        self.write_u8(u8::from(data))
    }

    /// `operator <<(const T data)` with the fundamental `Write` of a one-byte value, or of an
    /// enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u8(&mut self, value: u8) -> &mut Self {
        self.buffer.append(&[value]);
        self
    }

    /// `operator <<(const T data)` with the fundamental `Write` of a two-byte value, or of an
    /// enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u16(&mut self, value: u16) -> &mut Self {
        self.buffer.append(&value.to_le_bytes());
        self
    }

    /// `operator <<(const T data)` with the fundamental `Write` of a four-byte value, or of an
    /// enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u32(&mut self, value: u32) -> &mut Self {
        self.buffer.append(&value.to_le_bytes());
        self
    }

    /// `operator <<(const T data)` with the fundamental `Write` of an eight-byte value, or of
    /// an enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u64(&mut self, value: u64) -> &mut Self {
        self.buffer.append(&value.to_le_bytes());
        self
    }

    /// `operator <<(std::string_view data)` with its `Write`: write overload for string
    /// values. Each byte, then a `'\0'`.
    pub(crate) fn write_string(&mut self, value: &[u8]) -> &mut Self {
        self.buffer.append(value);
        self.buffer.append(&[0]);
        self
    }

    /// `operator <<(const std::variant<Targs...> &variant)` with `WriteVariant`: the
    /// alternative's index as one byte, then the alternative, which `write` writes
    /// (`std::monostate` writes nothing).
    pub(crate) fn write_variant(&mut self, index: u8, write: impl FnOnce(&mut Self)) -> &mut Self {
        self.write_u8(index);
        write(self);
        self
    }
}

/// `EndianBufferReader`: endian-aware buffer adapter that always reads values in little endian
/// order. A read past the end of the buffer yields the type's empty value.
pub(crate) struct EndianBufferReader<'a> {
    /// Reference to storage buffer.
    buffer: &'a [u8],
    /// Current read position.
    read_pos: usize,
}

impl<'a> EndianBufferReader<'a> {
    pub(crate) fn new(buffer: &'a [u8]) -> Self {
        Self {
            buffer,
            read_pos: 0,
        }
    }

    /// `operator >>(T &data)` with the fundamental `Read` of a one-byte value, or of an enum
    /// or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn read_u8(&mut self) -> u8 {
        if self.read_pos + 1 > self.buffer.len() {
            return 0;
        }
        let value = self.buffer[self.read_pos];
        self.read_pos += 1;
        value
    }

    /// `operator >>(std::string &data)` with `ReadStr`: read overload for string data. The
    /// bytes up to a `'\0'`, which is consumed, or to the end of the buffer.
    pub(crate) fn read_str(&mut self) -> &'a [u8] {
        let start = self.read_pos;
        let mut end = start;
        while self.read_pos < self.buffer.len() {
            let ch = self.read_u8();
            if ch == 0 {
                break;
            }
            end = self.read_pos;
        }
        &self.buffer[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::{EndianBufferReader, EndianBufferWriter};

    /// The reader returns what the writer wrote, then zero and the empty string past the end;
    /// a string stops at a NUL or at the end of the buffer.
    #[test]
    fn reader_returns_what_the_writer_wrote_and_empty_values_past_the_end() {
        let written = EndianBufferWriter::from_value(|w| {
            w.write_u8(0xA5).write_string(b"key\xFF").write_string(b"");
        });
        let mut reader = EndianBufferReader::new(&written);
        assert_eq!(reader.read_u8(), 0xA5);
        assert_eq!(reader.read_str(), b"key\xFF");
        assert_eq!(reader.read_str(), b"");
        assert_eq!(reader.read_u8(), 0);
        assert_eq!(reader.read_str(), b"");

        let mut unterminated = EndianBufferReader::new(b"\x02ab");
        assert_eq!(unterminated.read_u8(), 2);
        assert_eq!(unterminated.read_str(), b"ab");
        assert_eq!(unterminated.read_str(), b"");
        assert_eq!(EndianBufferReader::new(b"").read_u8(), 0);
    }

    /// A string writes each of its bytes, embedded zeros and high bytes included, then one
    /// zero, after what was written before it, as `misc/endian_buffer.hpp`'s string `Write`.
    #[test]
    fn strings_write_each_byte_then_a_zero() {
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_string(b"");
            }),
            [0]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_string(b"a\xFF\0b");
            }),
            [b'a', 0xFF, 0, b'b', 0]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_u8(0).write_string(b"key").write_string(b"");
            }),
            [0, b'k', b'e', b'y', 0, 0]
        );
    }

    /// A variant writes its alternative's index as one byte, then the alternative's own
    /// bytes, as `WriteVariant`; `std::monostate` writes the index alone. Inside a tuple it
    /// sits between the parameters before and after it.
    #[test]
    fn variants_write_the_index_then_the_alternative() {
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_variant(0, |_| {});
            }),
            [0]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_variant(1, |w| {
                    w.write_u32(0x0403_0201);
                });
            }),
            [1, 0x01, 0x02, 0x03, 0x04]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_u8(0xA0)
                    .write_variant(5, |w| {
                        w.write_u16(0xB2B1);
                    })
                    .write_string(b"z");
            }),
            [0xA0, 5, 0xB1, 0xB2, b'z', 0]
        );
    }
}
