/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `BaseBitSet` operations from `openttd-core`.

#[doc(inline)]
pub use openttd_core::base_bitset_type::BaseBitSet;
pub(crate) use openttd_core::base_bitset_type::{
    flip_u16, get_nth_set_bit, reset, reset_u8, reset_u16, set, set_u8, set_u16, test,
};
pub(crate) use openttd_core::{impl_bitset_ops, impl_enum_bitset};

#[cfg(test)]
mod tests {
    /// Pinned `core/base_bitset_type.hpp:141-144` shifts `1ULL`: a byte set with every
    /// storage bit set tests its eight elements true and elements 8 to 63 false.
    #[test]
    fn byte_sets_test_at_the_original_width() {
        use crate::road::{RoadTypeFlag, RoadTypeFlags};
        use crate::tile_cmd::{VehicleEnterTileState, VehicleEnterTileStates};
        for element in 0..64_u8 {
            let expected = element < 8;
            assert_eq!(super::test(0xff, element), expected, "element {element}");
            assert_eq!(
                RoadTypeFlags::from_base(0xff).test(RoadTypeFlag::from_underlying(element)),
                expected,
                "RoadTypeFlags element {element}"
            );
            assert_eq!(
                VehicleEnterTileStates::from_base(0xff)
                    .test(VehicleEnterTileState::from_underlying(element)),
                expected,
                "VehicleEnterTileStates element {element}"
            );
        }
    }

    /// Pinned `core/base_bitset_type.hpp:51-55` shifts `1ULL` and stores to `Tstorage`: a
    /// one-element `u8` set (`RoadStopCallbackMasks`) and `u16` set (`VehicleCallbackMasks`)
    /// hold the element's bit below their width and are empty from it up to 63.
    #[test]
    fn single_element_sets_store_at_the_original_width() {
        use crate::newgrf_callbacks::{
            RoadStopCallbackMask, RoadStopCallbackMasks, VehicleCallbackMask, VehicleCallbackMasks,
        };
        for element in 0..64_u8 {
            let byte =
                RoadStopCallbackMasks::from_element(RoadStopCallbackMask::from_underlying(element));
            let expected_byte = if element < 8 { 1_u8 << element } else { 0 };
            assert_eq!(byte.base(), expected_byte, "u8 set element {element}");
            let word =
                VehicleCallbackMasks::from_element(VehicleCallbackMask::from_underlying(element));
            let expected_word = if element < 16 { 1_u16 << element } else { 0 };
            assert_eq!(word.base(), expected_word, "u16 set element {element}");
            assert_eq!(
                super::set(0, element),
                1_u64 << element,
                "u64 element {element}"
            );
        }
    }
}
