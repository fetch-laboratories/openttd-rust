/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/bitmath_func.hpp` bit operations used by game owners.
/// `HasBit`: checks if a bit in a value is set. The `bit` value specifies the position of
/// the bit, started at the LSB and count from 0. For byte and uint32 bitsets, with C++
/// integer promotion.
/// Out-of-width shifts in C++ have no defined behavior; source-valid bit indices
/// retain the promoted expression, without adding a Rust shift-overflow panic.
pub fn has_bit(value: impl Into<u32>, bit: u8) -> bool {
    value.into() & 1_u32.wrapping_shl(u32::from(bit)) != 0
}

/// `SetBit`: set a bit in a variable. The variable is changed and the value is also
/// returned. For uint32 fields.
pub fn set_bit(value: &mut u32, bit: u8) -> u32 {
    *value |= 1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit`: clears a bit in a variable. The variable is changed and the value is also
/// returned. For uint32 fields.
pub fn clr_bit(value: &mut u32, bit: u8) -> u32 {
    *value &= !1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `HasExactlyOneBit`: test whether `value` has exactly 1 bit set. For byte-sized counts,
/// with C++ integer promotion.
pub const fn has_exactly_one_bit(value: u8) -> bool {
    value != 0 && value & value.wrapping_sub(1) == 0
}

/// `SB`: set `length` bits in `value` starting at bit `start` to `data`.
///
/// This function sets `length` bits from `value` which started as bit `start` to the value of
/// `data`. The parameters `value`, `start` and `length` work the same as the parameters of
/// `GB`. The result is saved in `value` again. Unused bits in the window provided by
/// `length` are set to 0 if the value of `data` isn't "big" enough. This is not a bug, its a
/// feature.
///
/// To avoid unexpected results the value of `data` should not use more space as the
/// provided space of `length` bits (log2); the original does not mask it, so wider bits are
/// OR-ed in above the window. Preconditions: `length < 32` and `start + length <= 32`.
/// For uint32 fields.
pub fn sb(value: &mut u32, start: u8, length: u8, data: u32) {
    *value &= !((1_u32.wrapping_shl(u32::from(length)) - 1).wrapping_shl(u32::from(start)));
    *value |= data.wrapping_shl(u32::from(start));
}

/// `SB<uint8_t>`: set `length` bits of a byte field at `start` to `data`, in its own width;
/// the original stores its promoted result back into the byte. Preconditions as [`sb`].
#[allow(
    clippy::cast_possible_truncation,
    reason = "SB<uint8_t> stores the promoted result back into the uint8_t field"
)]
pub fn sb_u8(value: &mut u8, start: u8, length: u8, data: u8) {
    let mut promoted = u32::from(*value);
    sb(&mut promoted, start, length, u32::from(data));
    *value = promoted as u8;
}

/// `SB<uint16_t>`: set `length` bits of a 16-bit field at `start` to `data`, in its own
/// width; the original stores its promoted result back into the field. Preconditions as
/// [`sb`].
#[allow(
    clippy::cast_possible_truncation,
    reason = "SB<uint16_t> stores the promoted result back into the uint16_t field"
)]
pub fn sb_u16(value: &mut u16, start: u8, length: u8, data: u16) {
    let mut promoted = u32::from(*value);
    sb(&mut promoted, start, length, u32::from(data));
    *value = promoted as u16;
}

/// `SB<uint64_t>`: set `length` bits of a 64-bit value at `start` to `data`, in its own
/// width. Preconditions: `length < 64` and `start + length <= 64`.
pub fn sb_u64(value: &mut u64, start: u8, length: u8, data: u64) {
    *value &= !((1_u64.wrapping_shl(u32::from(length)) - 1).wrapping_shl(u32::from(start)));
    *value |= data.wrapping_shl(u32::from(start));
}

/// `AB`: add `i` to the `n`-bit window of `x` starting at bit `s`. An overflow does not
/// affect the following bits of the window and is simply ignored. For uint32 fields.
/// Preconditions: `n < 32` and `s + n <= 32`.
pub fn ab(x: &mut u32, s: u8, n: u8, i: u32) -> u32 {
    let mask = (1_u32.wrapping_shl(u32::from(n)) - 1).wrapping_shl(u32::from(s));
    *x = (*x & !mask) | (x.wrapping_add(i.wrapping_shl(u32::from(s))) & mask);
    *x
}

/// `AssignBit`: assigns a single bit in a variable. The variable is changed and the value is
/// also returned. For promoted integer fields.
pub fn assign_bit(value: &mut u32, bit: u8, enabled: bool) -> u32 {
    sb(value, bit, 1, u32::from(enabled));
    *value
}

/// `AssignBit<uint8_t>`: [`assign_bit`] on a byte field. `SB<T>` computes in the promoted
/// width and stores back into `T`, so the narrowing keeps every source-valid bit.
#[allow(
    clippy::cast_possible_truncation,
    reason = "AssignBit<uint8_t> stores SB's promoted result back into the uint8_t field"
)]
pub fn assign_bit8(value: &mut u8, bit: u8, enabled: bool) -> u8 {
    let mut promoted = u32::from(*value);
    assign_bit(&mut promoted, bit, enabled);
    *value = promoted as u8;
    *value
}

/// `AssignBit<uint16_t>`: [`assign_bit`] on a uint16 field. `SB<T>` computes in the promoted
/// width and stores back into `T`, so the narrowing keeps every source-valid bit.
#[allow(
    clippy::cast_possible_truncation,
    reason = "AssignBit<uint16_t> stores SB's promoted result back into the uint16_t field"
)]
pub fn assign_bit16(value: &mut u16, bit: u8, enabled: bool) -> u16 {
    let mut promoted = u32::from(*value);
    assign_bit(&mut promoted, bit, enabled);
    *value = promoted as u16;
    *value
}

/// `GB`: fetch `count` bits from `value`, started at bit `start`.
///
/// This function can be used to fetch `count` bits from the value `value`. The `start` value
/// set the start position to read. The start position is count from the LSB and starts at
/// 0. The result starts at a LSB, as this isn't just an and-bitmask but also some
/// bit-shifting operations. `GB(0xFF, 2, 1)` will so return 0x01 (0000 0001) instead of
/// 0x04 (0000 0100). Preconditions: `count < 32` and `start + count <= 32`.
///
/// For a 32-bit promoted input. Native defined inputs retain their result;
/// wrapping shifts avoid introducing a panic for the native out-of-width domain.
pub const fn gb(value: u32, start: u8, count: u8) -> u32 {
    value.wrapping_shr(start as u32) & (1_u32.wrapping_shl(count as u32).wrapping_sub(1))
}

/// `GB<uint16_t>`: fetch `count` bits at `start` of a 16-bit field. The original computes
/// its mask in the promoted `int` width, so a full 16-bit field keeps every bit; the result
/// fits the field. Preconditions: `1 <= count <= 16` and `start + count <= 16`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GB of a uint16_t field yields at most 16 significant bits"
)]
pub const fn gb_u16(value: u16, start: u8, count: u8) -> u16 {
    gb(value as u32, start, count) as u16
}

/// `GB<uint8_t>`: fetch `count` bits at `start` of a byte field, in its own width.
/// Preconditions: `1 <= count <= 8` and `start + count <= 8`.
pub const fn gb_u8(value: u8, start: u8, count: u8) -> u8 {
    value.wrapping_shr(start as u32) & (u8::MAX >> (8 - count))
}

/// `GB<uint64_t>`: fetch `count` bits at `start` in the original 64-bit domain.
/// Source-valid shifts retain the same mask and result as [`gb`].
pub const fn gb_u64(value: u64, start: u8, count: u8) -> u32 {
    let bits = (value.wrapping_shr(start as u32)
        & (1_u64.wrapping_shl(count as u32).wrapping_sub(1)))
    .to_le_bytes();
    // GB returns uint even when its input and mask use uint64_t.
    u32::from_le_bytes([bits[0], bits[1], bits[2], bits[3]])
}

/// `GB<size_t>`: fetch `count` bits at `start` in the native unsigned domain.
/// Source-valid shifts retain the same mask and result as [`gb`].
pub const fn gb_usize(value: usize, start: u8, count: u8) -> u32 {
    let bits = (value.wrapping_shr(start as u32)
        & (1_usize.wrapping_shl(count as u32).wrapping_sub(1)))
    .to_le_bytes();
    // GB returns uint on both 32-bit and 64-bit hosts.
    u32::from_le_bytes([bits[0], bits[1], bits[2], bits[3]])
}

/// `KillFirstBit`: clear the first bit in an integer. This function returns a value where
/// the first bit (from LSB) is cleared. So, 110100 returns 110000, 000001 returns 000000,
/// etc. For the byte-sized track bitsets.
#[allow(
    clippy::cast_possible_truncation,
    reason = "KillFirstBit returns its own T; clearing a bit cannot widen the input byte"
)]
pub const fn kill_first_bit(value: u8) -> u8 {
    kill_first_bit_u32(value as u32) as u8
}

/// `KillFirstBit` for the word-sized trackdir bitsets.
#[allow(
    clippy::cast_possible_truncation,
    reason = "KillFirstBit returns its own T; clearing a bit cannot widen the input word"
)]
pub const fn kill_first_bit_u16(value: u16) -> u16 {
    kill_first_bit_u32(value as u32) as u16
}

/// `KillFirstBit` for script-visible unsigned track masks.
pub const fn kill_first_bit_u32(value: u32) -> u32 {
    value & value.wrapping_sub(1)
}

/// `HasAtMostOneBit`: test whether `value` has at most 1 bit set. The original's
/// `value - 1` promotes byte-sized values to `int`, so zero has no bits set here too.
pub const fn has_at_most_one_bit(value: u64) -> bool {
    (value & value.wrapping_sub(1)) == 0
}

/// `FindFirstBit`: search the first set bit in a value. When no bit is set, it returns 0.
/// For a cargo bitmask.
#[allow(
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

/// `ToggleBit`: toggles a bit in a variable. The variable is changed and the value is also
/// returned. For promoted integer fields.
pub fn toggle_bit(value: &mut u32, bit: u8) -> u32 {
    *value ^= 1_u32.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for native `size_t` words such as `Pool::BitmapStorage`, preserving the
/// original return value.
pub fn set_bit_size(value: &mut usize, bit: u8) -> usize {
    *value |= 1_usize.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for byte-sized bitsets such as `TrackBits`, preserving the original
/// return value.
pub fn clr_bit8(value: &mut u8, bit: u8) -> u8 {
    *value &= !1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for 16-bit flag words such as `GroundVehicle::gv_flags`, preserving
/// the original return value.
pub fn clr_bit16(value: &mut u16, bit: u8) -> u16 {
    *value &= !1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for native `size_t` words such as `Pool::BitmapStorage`, preserving the
/// original return value.
pub fn clr_bit_size(value: &mut usize, bit: u8) -> usize {
    *value &= !1_usize.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for byte-sized bitsets, preserving the original return value.
pub fn set_bit8(value: &mut u8, bit: u8) -> u8 {
    *value |= 1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ToggleBit` for byte-sized values such as a `Trackdir`, preserving the original return
/// value.
pub fn toggle_bit8(value: &mut u8, bit: u8) -> u8 {
    *value ^= 1_u8.wrapping_shl(u32::from(bit));
    *value
}

/// `ToggleBit` for 16-bit values such as a callback result, preserving the original return
/// value.
pub fn toggle_bit16(value: &mut u16, bit: u8) -> u16 {
    *value ^= 1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `SetBit` for 16-bit flag words such as `GroundVehicle::gv_flags`, preserving the
/// original return value.
pub fn set_bit16(value: &mut u16, bit: u8) -> u16 {
    *value |= 1_u16.wrapping_shl(u32::from(bit));
    *value
}

/// `HasBit` for native 64-bit cargo masks.
pub fn has_bit64(value: u64, bit: u8) -> bool {
    value & 1_u64.wrapping_shl(u32::from(bit)) != 0
}

/// `SetBit` for native 64-bit cargo masks, preserving the original return value.
pub fn set_bit64(value: &mut u64, bit: u8) -> u64 {
    *value |= 1_u64.wrapping_shl(u32::from(bit));
    *value
}

/// `ClrBit` for uint64 cargo masks.
pub fn clr_bit64(value: &mut u64, bit: u8) -> u64 {
    *value &= !1_u64.wrapping_shl(u32::from(bit));
    *value
}

/// `KillFirstBit` for 64-bit bitsets.
pub const fn kill_first_bit_u64(value: u64) -> u64 {
    value & value.wrapping_sub(1)
}

/// `SetBitIterator`: iterable ensemble of each set bit in a 64-bit value.
/// The value is copied on construction; positions are visited in ascending order.
pub struct SetBitIterator {
    bitset: u64,
}
impl SetBitIterator {
    /// Copy the bitset as the original ensemble does.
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
