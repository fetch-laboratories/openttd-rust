/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/bitmath_func.hpp` bit operations shared across workspace crates.

/// `HasBit`: checks if a bit in a value is set.
///
/// The `bit` value specifies the position of the bit, starting at the LSB and counting from 0.
/// For byte and `uint32_t` bitsets with C++ integer promotion; wrapping shifts avoid introducing
/// a Rust shift-overflow panic for out-of-width inputs.
#[must_use]
pub fn has_bit(value: impl Into<u32>, bit: u8) -> bool {
    value.into() & 1_u32.wrapping_shl(u32::from(bit)) != 0
}

/// `SetBit`: sets a bit in a `uint32_t` variable and returns the updated value.
pub fn set_bit(value: &mut u32, bit: u8) -> u32 {
    *value |= 1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit`: clears a bit in a `uint32_t` variable and returns the updated value.
pub fn clr_bit(value: &mut u32, bit: u8) -> u32 {
    *value &= !1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `HasExactlyOneBit`: tests whether `value` has exactly 1 bit set.
#[must_use]
pub fn has_exactly_one_bit(value: impl Into<u32>) -> bool {
    let value = value.into();
    value != 0 && value & value.wrapping_sub(1) == 0
}

/// `SB`: sets `length` bits in `value` starting at bit `start` to `data`.
///
/// Unused bits in the window provided by `length` are set to 0 if the value of `data` isn't
/// "big" enough. The original does not mask `data`, so wider bits are OR-ed in above the window.
/// Preconditions: `length < 32` and `start + length <= 32`.
pub fn sb(value: &mut u32, start: u8, length: u8, data: u32) {
    *value &= !((1_u32.wrapping_shl(u32::from(length)) - 1).wrapping_shl(u32::from(start)));
    *value |= data.wrapping_shl(u32::from(start));
}

/// `SB<uint8_t>`: sets `length` bits of a byte field at `start` to `data`.
///
/// The original stores its promoted result back into the byte. Preconditions as [`sb`].
#[expect(
    clippy::cast_possible_truncation,
    reason = "SB<uint8_t> stores the promoted result back into the uint8_t field"
)]
pub fn sb_u8(value: &mut u8, start: u8, length: u8, data: u8) {
    let mut promoted = u32::from(*value);
    sb(&mut promoted, start, length, u32::from(data));
    *value = promoted as u8;
}

/// `SB<uint16_t>`: sets `length` bits of a 16-bit field at `start` to `data`.
///
/// The original stores its promoted result back into the field. Preconditions as [`sb`].
#[expect(
    clippy::cast_possible_truncation,
    reason = "SB<uint16_t> stores the promoted result back into the uint16_t field"
)]
pub fn sb_u16(value: &mut u16, start: u8, length: u8, data: u16) {
    let mut promoted = u32::from(*value);
    sb(&mut promoted, start, length, u32::from(data));
    *value = promoted as u16;
}

/// `SB<uint64_t>`: sets `length` bits of a 64-bit value at `start` to `data`.
///
/// Preconditions: `length < 64` and `start + length <= 64`.
pub fn sb_u64(value: &mut u64, start: u8, length: u8, data: u64) {
    *value &= !((1_u64.wrapping_shl(u32::from(length)) - 1).wrapping_shl(u32::from(start)));
    *value |= data.wrapping_shl(u32::from(start));
}

/// `AB`: adds `i` to the `n`-bit window of `x` starting at bit `s`.
///
/// An overflow does not affect the following bits of the window and is ignored.
/// Preconditions: `n < 32` and `s + n <= 32`.
pub fn ab(x: &mut u32, s: u8, n: u8, i: u32) -> u32 {
    let mask = (1_u32.wrapping_shl(u32::from(n)) - 1).wrapping_shl(u32::from(s));
    *x = (*x & !mask) | (x.wrapping_add(i.wrapping_shl(u32::from(s))) & mask);
    *x
}

/// `AssignBit`: assigns a single bit in a `uint32_t` variable and returns it.
pub fn assign_bit(value: &mut u32, bit: u8, enabled: bool) -> u32 {
    sb(value, bit, 1, u32::from(enabled));
    *value
}

/// `AssignBit<uint8_t>`: [`assign_bit`] on a byte field.
#[expect(
    clippy::cast_possible_truncation,
    reason = "AssignBit<uint8_t> stores SB's promoted result back into the uint8_t field"
)]
pub fn assign_bit8(value: &mut u8, bit: u8, enabled: bool) -> u8 {
    let mut promoted = u32::from(*value);
    assign_bit(&mut promoted, bit, enabled);
    *value = promoted as u8;
    *value
}

/// `AssignBit<uint16_t>`: [`assign_bit`] on a `uint16_t` field.
#[expect(
    clippy::cast_possible_truncation,
    reason = "AssignBit<uint16_t> stores SB's promoted result back into the uint16_t field"
)]
pub fn assign_bit16(value: &mut u16, bit: u8, enabled: bool) -> u16 {
    let mut promoted = u32::from(*value);
    assign_bit(&mut promoted, bit, enabled);
    *value = promoted as u16;
    *value
}

/// `GB`: fetches `count` bits from `value`, starting at bit `start`.
///
/// `GB(0xFF, 2, 1)` returns `0x01` instead of `0x04`. Preconditions: `count < 32` and
/// `start + count <= 32`. Wrapping shifts avoid introducing a panic for out-of-width inputs.
#[must_use]
pub const fn gb(value: u32, start: u8, count: u8) -> u32 {
    value.wrapping_shr(start as u32) & (1_u32.wrapping_shl(count as u32).wrapping_sub(1))
}

/// `GB<uint16_t>`: fetches `count` bits at `start` of a 16-bit field.
///
/// Computes its mask in the promoted `int` width so a full 16-bit field keeps every bit.
/// Preconditions: `1 <= count <= 16` and `start + count <= 16`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GB of a uint16_t field yields at most 16 significant bits"
)]
pub const fn gb_u16(value: u16, start: u8, count: u8) -> u16 {
    gb(value as u32, start, count) as u16
}

/// `GB<uint8_t>`: fetches `count` bits at `start` of a byte field.
///
/// Preconditions: `1 <= count <= 8` and `start + count <= 8`.
#[must_use]
pub const fn gb_u8(value: u8, start: u8, count: u8) -> u8 {
    value.wrapping_shr(start as u32) & (u8::MAX >> (8 - count))
}

/// `GB<uint64_t>`: fetches `count` bits at `start` in the 64-bit domain.
#[must_use]
pub const fn gb_u64(value: u64, start: u8, count: u8) -> u32 {
    let bits = (value.wrapping_shr(start as u32)
        & (1_u64.wrapping_shl(count as u32).wrapping_sub(1)))
    .to_le_bytes();
    // GB returns uint even when its input and mask use uint64_t.
    u32::from_le_bytes([bits[0], bits[1], bits[2], bits[3]])
}

/// `GB<size_t>`: fetches `count` bits at `start` in the native unsigned domain.
#[must_use]
pub const fn gb_usize(value: usize, start: u8, count: u8) -> u32 {
    let bits = (value.wrapping_shr(start as u32)
        & (1_usize.wrapping_shl(count as u32).wrapping_sub(1)))
    .to_le_bytes();
    // GB returns uint on both 32-bit and 64-bit hosts.
    u32::from_le_bytes([bits[0], bits[1], bits[2], bits[3]])
}

/// `KillFirstBit`: clears the lowest set bit in a byte.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "KillFirstBit returns its own T; clearing a bit cannot widen the input byte"
)]
pub const fn kill_first_bit(value: u8) -> u8 {
    kill_first_bit_u32(value as u32) as u8
}

/// `KillFirstBit` for word-sized trackdir bitsets.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "KillFirstBit returns its own T; clearing a bit cannot widen the input word"
)]
pub const fn kill_first_bit_u16(value: u16) -> u16 {
    kill_first_bit_u32(value as u32) as u16
}

/// `KillFirstBit` for script-visible unsigned track masks.
#[must_use]
pub const fn kill_first_bit_u32(value: u32) -> u32 {
    value & value.wrapping_sub(1)
}

/// `HasAtMostOneBit`: tests whether `value` has at most 1 bit set.
#[must_use]
pub const fn has_at_most_one_bit(value: u64) -> bool {
    (value & value.wrapping_sub(1)) == 0
}

/// `FindFirstBit`: returns the lowest set bit position, or 0 when empty.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "FindFirstBit returns uint8_t; a uint64 bit position is at most 63"
)]
pub const fn find_first_bit(value: u64) -> u8 {
    if value == 0 {
        0
    } else {
        value.trailing_zeros() as u8
    }
}

/// `FindLastBit`: search the last set bit in a value. When no bit is set, it returns 0.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "FindLastBit returns uint8_t; a uint64 bit position is at most 63"
)]
pub const fn find_last_bit(value: u64) -> u8 {
    if value == 0 { 0 } else { value.ilog2() as u8 }
}

/// `ToggleBit`: toggles a bit in a `uint32_t` variable and returns it.
pub fn toggle_bit(value: &mut u32, bit: u8) -> u32 {
    *value ^= 1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `ToggleBit` for a `uint64_t` variable.
pub fn toggle_bit64(value: &mut u64, bit: u8) -> u64 {
    *value ^= 1_u64.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for native `size_t` words such as `Pool::BitmapStorage`.
pub fn set_bit_size(value: &mut usize, bit: u8) -> usize {
    *value |= 1_usize.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for byte-sized bitsets such as `TrackBits`.
pub fn clr_bit8(value: &mut u8, bit: u8) -> u8 {
    *value &= !1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for 16-bit flag words such as `GroundVehicle::gv_flags`.
pub fn clr_bit16(value: &mut u16, bit: u8) -> u16 {
    *value &= !1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for native `size_t` words such as `Pool::BitmapStorage`.
pub fn clr_bit_size(value: &mut usize, bit: u8) -> usize {
    *value &= !1_usize.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for byte-sized bitsets.
pub fn set_bit8(value: &mut u8, bit: u8) -> u8 {
    *value |= 1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ToggleBit` for byte-sized values such as a `Trackdir`.
pub fn toggle_bit8(value: &mut u8, bit: u8) -> u8 {
    *value ^= 1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ToggleBit` for 16-bit values such as a callback result.
pub fn toggle_bit16(value: &mut u16, bit: u8) -> u16 {
    *value ^= 1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for 16-bit flag words such as `GroundVehicle::gv_flags`.
pub fn set_bit16(value: &mut u16, bit: u8) -> u16 {
    *value |= 1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `HasBit` for native 64-bit cargo masks.
#[must_use]
pub fn has_bit64(value: u64, bit: u8) -> bool {
    value & 1_u64.wrapping_shl(u32::from(bit)) != 0
}

/// `SetBit` for native 64-bit cargo masks.
pub fn set_bit64(value: &mut u64, bit: u8) -> u64 {
    *value |= 1_u64.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for `uint64_t` cargo masks.
pub fn clr_bit64(value: &mut u64, bit: u8) -> u64 {
    *value &= !1_u64.wrapping_shl(u32::from(bit));
    *value
}

/// `KillFirstBit` for 64-bit bitsets.
#[must_use]
pub const fn kill_first_bit_u64(value: u64) -> u64 {
    value & value.wrapping_sub(1)
}

/// `SetBitIterator`: iterates over each set bit position in ascending order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetBitIterator {
    bitset: u64,
}

impl SetBitIterator {
    /// Copies the bitset as the original ensemble does.
    #[must_use]
    pub const fn new(bitset: u64) -> Self {
        Self { bitset }
    }
}

impl Iterator for SetBitIterator {
    type Item = u8;

    fn next(&mut self) -> Option<Self::Item> {
        if self.bitset == 0 {
            return None;
        }
        let bitpos = find_first_bit(self.bitset);
        self.bitset = kill_first_bit_u64(self.bitset);
        Some(bitpos)
    }
}

#[cfg(test)]
mod tests {
    /// `HasAtMostOneBit` is `(value & (value - 1)) == 0`: zero and one bit pass, two fail.
    #[test]
    fn has_at_most_one_bit_matches_original() {
        assert!(super::has_at_most_one_bit(0));
        assert!(super::has_at_most_one_bit(0b100));
        assert!(!super::has_at_most_one_bit(0b1100));
    }

    /// `GB<uint16_t>` masks in the promoted width: a full-width read returns the field.
    #[test]
    fn gb_u16_keeps_a_full_width_field() {
        assert_eq!(super::gb_u16(0xA55A, 0, 16), 0xA55A);
        assert_eq!(super::gb_u16(0xA55A, 4, 8), 0x55);
        assert_eq!(super::gb_u16(0xA55A, 12, 4), 0xA);
    }
}
