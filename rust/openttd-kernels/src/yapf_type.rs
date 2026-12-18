/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types used by YAPF (`pathfinder/yapf/yapf_type.hpp`).

/// Enum used in `PfCalcCost()` to see why was the segment closed.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct EndSegmentReason(u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class EndSegmentReason` (pathfinder/yapf/yapf_type.hpp)"
)]
impl EndSegmentReason {
    /* The following reasons can be saved into cached segment */
    /// Track ends here.
    pub(crate) const DeadEnd: Self = Self(0);
    /// The next tile has a different rail type than our tiles.
    pub(crate) const RailType: Self = Self(1);
    /// Infinite loop detected.
    pub(crate) const InfiniteLoop: Self = Self(2);
    /// The segment is too long (possible infinite loop).
    pub(crate) const SegmentTooLong: Self = Self(3);
    /// The next tile contains a choice (the track splits to more than one segments).
    pub(crate) const ChoiceFollows: Self = Self(4);
    /// Stop in the depot (could be a target next time).
    pub(crate) const Depot: Self = Self(5);
    /// Waypoint encountered (could be a target next time).
    pub(crate) const Waypoint: Self = Self(6);
    /// Station encountered (could be a target next time).
    pub(crate) const Station: Self = Self(7);
    /// Safe waiting position found (could be a target).
    pub(crate) const SafeTile: Self = Self(8);

    /* The following reasons are used only internally by PfCalcCost().
     *  They should not be found in the cached segment. */
    /// The path is too long (searching for the nearest depot in the given radius).
    pub(crate) const PathTooLong: Self = Self(9);
    /// First signal was 2-way and it was red.
    pub(crate) const FirstTwoWayRed: Self = Self(10);
    /// We have just passed the last look-ahead signal.
    #[allow(
        dead_code,
        reason = "the original's vocabulary; PfCalcCost never sets it"
    )]
    pub(crate) const LookAheadEnd: Self = Self(11);
    /// We have just reached the destination.
    #[allow(
        dead_code,
        reason = "the original's vocabulary; PfCalcCost never sets it"
    )]
    pub(crate) const TargetReached: Self = Self(12);
}

/// `EndSegmentReasons`: `EnumBitSet<EndSegmentReason, uint16_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EndSegmentReasons(u16);
crate::strong_typedef_type::impl_base!(EndSegmentReasons, u16; base, #[cfg(test)] from_base);

impl EndSegmentReasons {
    /// The set of the given reasons.
    #[must_use]
    pub(crate) const fn of(reasons: &[EndSegmentReason]) -> Self {
        let mut bits = 0_u16;
        let mut i = 0;
        while i < reasons.len() {
            bits = crate::base_bitset_type::set_u16(bits, reasons[i].0);
            i += 1;
        }
        Self(bits)
    }
    /// `Set`: add a reason.
    #[inline]
    pub(crate) fn set(&mut self, reason: EndSegmentReason) {
        self.0 = crate::base_bitset_type::set_u16(self.0, reason.0);
    }
    /// `Set`: add every reason of a set.
    #[inline]
    pub(crate) fn set_all(&mut self, reasons: Self) {
        self.0 |= reasons.0;
    }
    /// `Test`: whether a reason is set.
    #[inline]
    #[must_use]
    pub(crate) const fn test(self, reason: EndSegmentReason) -> bool {
        crate::base_bitset_type::test(self.0 as u64, reason.0)
    }
    /// `Reset`: remove a reason.
    #[inline]
    pub(crate) fn reset(&mut self, reason: EndSegmentReason) {
        self.0 = crate::base_bitset_type::reset_u16(self.0, reason.0);
    }
    /// `Any()`: whether any reason is set.
    #[inline]
    #[must_use]
    pub(crate) const fn any(self) -> bool {
        self.0 != 0
    }
    /// `Any(other)`: whether any reason of `other` is set.
    #[inline]
    #[must_use]
    pub(crate) const fn any_of(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl std::ops::BitAnd for EndSegmentReasons {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl crate::dbg_helpers::EnumBitSet for EndSegmentReasons {
    #[inline]
    fn is_empty(self) -> bool {
        self.0 == 0
    }
    #[inline]
    fn test_index(self, i: u8) -> bool {
        self.test(EndSegmentReason(i))
    }
    #[inline]
    fn reset_index(&mut self, i: u8) {
        self.reset(EndSegmentReason(i));
    }
}

/// `ValueStr(EndSegmentReasons)`.
impl crate::dbg_helpers::ValueStr for EndSegmentReasons {
    fn value_str(self) -> String {
        const END_SEGMENT_REASON_NAMES: [&str; 13] = [
            "DEAD_END",
            "RAIL_TYPE",
            "INFINITE_LOOP",
            "SEGMENT_TOO_LONG",
            "CHOICE_FOLLOWS",
            "DEPOT",
            "WAYPOINT",
            "STATION",
            "SAFE_TILE",
            "PATH_TOO_LONG",
            "FIRST_TWO_WAY_RED",
            "LOOK_AHEAD_END",
            "TARGET_REACHED",
        ];
        format!(
            "0x{:04X} ({})",
            self.0,
            crate::dbg_helpers::compose_name(self, &END_SEGMENT_REASON_NAMES, "UNK")
        )
    }
}

/* What reasons mean that the target can be found and needs to be detected. */
pub(crate) const ESRF_POSSIBLE_TARGET: EndSegmentReasons = EndSegmentReasons::of(&[
    EndSegmentReason::Depot,
    EndSegmentReason::Waypoint,
    EndSegmentReason::Station,
    EndSegmentReason::SafeTile,
]);

/* What reasons can be stored back into cached segment. */
pub(crate) const ESRF_CACHED_MASK: EndSegmentReasons = EndSegmentReasons::of(&[
    EndSegmentReason::DeadEnd,
    EndSegmentReason::RailType,
    EndSegmentReason::InfiniteLoop,
    EndSegmentReason::SegmentTooLong,
    EndSegmentReason::ChoiceFollows,
    EndSegmentReason::Depot,
    EndSegmentReason::Waypoint,
    EndSegmentReason::Station,
    EndSegmentReason::SafeTile,
]);

/* Reasons to abort pathfinding in this direction. */
pub(crate) const ESRF_ABORT_PF_MASK: EndSegmentReasons = EndSegmentReasons::of(&[
    EndSegmentReason::DeadEnd,
    EndSegmentReason::PathTooLong,
    EndSegmentReason::InfiniteLoop,
    EndSegmentReason::FirstTwoWayRed,
]);

#[cfg(test)]
mod tests {
    use super::{ESRF_ABORT_PF_MASK, ESRF_CACHED_MASK, ESRF_POSSIBLE_TARGET};

    #[test]
    fn masks_hold_the_bits_of_yapf_type_hpp() {
        // Bit positions follow the declaration order of `EndSegmentReason` in
        // the original `yapf_type.hpp`: DeadEnd 0 ... SafeTile 8, PathTooLong 9,
        // FirstTwoWayRed 10.
        assert_eq!(ESRF_POSSIBLE_TARGET.base(), 0b1_1110_0000);
        assert_eq!(ESRF_CACHED_MASK.base(), 0b1_1111_1111);
        assert_eq!(ESRF_ABORT_PF_MASK.base(), 0b110_0000_0101);
    }
}
