/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Endian-aware buffer writer (`misc/endian_buffer.hpp`), for the arguments of the commands
//! Rust posts.

/// `EndianBufferWriter<std::vector<uint8_t>>`: endian-aware buffer adapter that always writes
/// values in little endian order.
pub(crate) struct EndianBufferWriter {
    /// The destination buffer.
    buffer: Vec<u8>,
}

impl EndianBufferWriter {
    /// `EndianBufferWriter::FromValue(data)`: the buffer `write` fills.
    pub(crate) fn from_value(write: impl FnOnce(&mut Self)) -> Vec<u8> {
        let mut writer = Self { buffer: Vec::new() };
        write(&mut writer);
        writer.buffer
    }

    /// `operator <<(bool data)`.
    pub(crate) fn write_bool(&mut self, data: bool) -> &mut Self {
        self.write_u8(u8::from(data))
    }

    /// `operator <<(const T data)` with the fundamental `Write` of a one-byte value, or of an
    /// enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u8(&mut self, value: u8) -> &mut Self {
        self.buffer.push(value);
        self
    }

    /// `operator <<(const T data)` with the fundamental `Write` of a four-byte value, or of an
    /// enum or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn write_u32(&mut self, value: u32) -> &mut Self {
        self.buffer.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// `operator <<(std::string_view data)` with its `Write`: write overload for string
    /// values. Each byte, then a `'\0'`.
    pub(crate) fn write_string(&mut self, value: &[u8]) -> &mut Self {
        self.buffer.extend_from_slice(value);
        self.buffer.push(0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::EndianBufferWriter;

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
}
