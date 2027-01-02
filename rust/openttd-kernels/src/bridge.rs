/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Header file for bridges (`bridge.h`): the bridge helpers it declares, whose bodies are in
//! `tunnelbridge_cmd.cpp`.
//!
//! `_bridge` is a process-wide static, which C++ reads in place through a reference bound at
//! startup. `NewGRF` loading alone changes it, outside the game loop and command execution. An
//! element never moves: the string mappings of Action 0 hold the addresses of its names until
//! `FinaliseStringMapping`. [`BridgeSpecRef`] reaches each member by one field-sized raw load or
//! store, and a reference to `sprite_table` lives only inside one accessor call.
use crate::bridge_type::{BridgePieces, BridgePillarFlags, BridgeType, NUM_BRIDGE_MIDDLE_PIECES};
use crate::direction_type::Axis;
use crate::game_state::GameState;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::industrytype::NativeVec;
use crate::landscape::apply_foundation_to_slope;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services_assert::native_assert;
use crate::slope_func::{flattening_foundation, has_slope_highest_corner, inclined_foundation};
use crate::slope_type::{Foundation, Slope};
use crate::strings_type::StringID;
use crate::table::bridge_land::ORIG_BRIDGE;
use crate::timer_game_calendar::CalendarYear;
use crate::transport_type::TransportType;

/// Maximal number of available bridge specs.
pub(crate) const MAX_BRIDGES: u32 = 13;

/// Number of sprites there are per bridge piece.
pub(crate) const SPRITES_PER_BRIDGE_PIECE: u8 = 32;

/// `AXIS_END`, as the bound of a C array.
pub(crate) const AXIS_END: usize = Axis::AXIS_END.to_underlying() as usize;
/// `NUM_BRIDGE_MIDDLE_PIECES`, as the bound of a C array.
pub(crate) const MIDDLE_PIECES: usize = NUM_BRIDGE_MIDDLE_PIECES as usize;

/// `BridgeMiddlePillarFlags`: container for bridge pillar flags for each axis of each bridge
/// middle piece.
pub type BridgeMiddlePillarFlags = [[BridgePillarFlags; AXIS_END]; MIDDLE_PIECES];

/// `BridgeSpec::ControlFlag`: internal flags about each `BridgeSpec`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ControlFlag(u8);
impl ControlFlag {
    /// Bridge has set custom pillar flags.
    pub const CUSTOM_PILLAR_FLAGS: Self = Self(0);
    /// Bridge pillar flags are not valid, i.e. only the tile layout has been modified.
    pub const INVALID_PILLAR_FLAGS: Self = Self(1);
}

/// `BridgeSpec::ControlFlags`, `EnumBitSet<ControlFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ControlFlags(u8);
crate::strong_typedef_type::impl_base!(ControlFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(ControlFlags, ControlFlag, u8; EMPTY, test, set_mut, reset_mut);

crate::abi::shared_records! {
    fn abi_record;
    /// `BridgeSpec`: struct containing information about a single bridge type.
    #[derive(Clone)]
    "BridgeSpec" ["bridge_spec"] => pub struct BridgeSpec {
        /// The year where it becomes available.
        pub avail_year: CalendarYear => "TimerGameCalendar::Year",
        /// The minimum length (not counting start and end tile).
        pub min_length: u8,
        /// The maximum length (not counting start and end tile).
        pub max_length: u16,
        /// The price multiplier.
        pub price: u16,
        /// Maximum travel speed (1 unit = 1/1.6 mph = 1 km-ish/h).
        pub speed: u16,
        /// The sprite which is used in the GUI.
        pub sprite: SpriteID,
        /// The palette which is used in the GUI.
        pub pal: PaletteID,
        /// The string that contains the bridge description.
        pub material: StringID => "StringID",
        /// Description of the bridge, when built for road or rail.
        pub transport_name: [StringID; 2] => "StringID[2]",
        /// Table of sprites for drawing the bridge.
        pub sprite_table: NativeVec<NativeVec<PalSpriteID>> => "RustVector<RustVector<PalSpriteID>>",
        /// Bit 0 set: disable drawing of far pillars.
        pub flags: u8,
        /// Control flags.
        pub ctrl_flags: ControlFlags => "BridgeSpecControlFlags",
        /// Bridge pillar flags.
        pub pillar_flags: BridgeMiddlePillarFlags => "BridgeMiddlePillarFlags",
    }
}

impl BridgeSpec {
    /// `BridgeSpec{}`.
    const DEFAULT: Self = Self {
        avail_year: CalendarYear::from_base(0),
        min_length: 0,
        max_length: 0,
        price: 0,
        speed: 0,
        sprite: 0,
        pal: 0,
        material: StringID::from_base(0),
        transport_name: [StringID::from_base(0); 2],
        sprite_table: NativeVec::new(),
        flags: 0,
        ctrl_flags: ControlFlags::EMPTY,
        pillar_flags: [[BridgePillarFlags::EMPTY; AXIS_END]; MIDDLE_PIECES],
    };
}

/// `_bridge`: the specification of all bridges.
static BRIDGE: GameState<[BridgeSpec; MAX_BRIDGES as usize]> =
    GameState::new([const { BridgeSpec::DEFAULT }; MAX_BRIDGES as usize]);

/// `_bridge`, to which C++ binds a reference; stable for the process.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_bridge_specs() -> *mut BridgeSpec {
    BRIDGE.get().cast()
}

/// `ResetBridges`: reset the data been eventually changed by the grf loaded.
#[expect(unsafe_code, reason = "assigns each element of the static")]
pub(crate) fn reset_bridges() {
    for (id, spec) in (0..).zip(ORIG_BRIDGE) {
        // SAFETY: An element of the static, which always holds a value and to which no
        // reference is live (the module contract); the assignment drops its sprite tables.
        unsafe { *bridge_spec(id).0 = spec };
    }
}

/// A `BridgeSpec *`: an element of `_bridge`, which lives for the process, so that a handle may
/// be kept across any call. What a member holds is read again at each call.
#[derive(Clone, Copy, Debug)]
pub struct BridgeSpecRef(*mut BridgeSpec);

/// `&_bridge[id]`, which the original takes without a check.
pub(crate) fn bridge_spec(id: u32) -> BridgeSpecRef {
    BridgeSpecRef(BRIDGE.get().cast::<BridgeSpec>().wrapping_add(id as usize))
}

/// `GetBridgeSpec`: get the specification of a bridge type.
#[must_use]
pub fn get_bridge_spec(i: BridgeType) -> BridgeSpecRef {
    native_assert!(i < MAX_BRIDGES);
    bridge_spec(i)
}

impl BridgeSpecRef {
    record_accessors! {
        self => self.0;
        /// `BridgeSpec::avail_year`: the year where it becomes available.
        both avail_year, set_avail_year: CalendarYear;
        /// `BridgeSpec::min_length`: the minimum length (not counting start and end tile).
        both min_length, set_min_length: u8;
        /// `BridgeSpec::max_length`: the maximum length (not counting start and end tile).
        both max_length, set_max_length: u16;
        /// `BridgeSpec::price`: the price multiplier.
        both price, set_price: u16;
        /// `BridgeSpec::speed`: maximum travel speed (1 unit = 1/1.6 mph = 1 km-ish/h).
        @public both speed, set_speed: u16;
        /// `BridgeSpec::material`: the string that contains the bridge description.
        @public get material: StringID;
        /// `BridgeSpec::sprite`: the sprite which is used in the GUI.
        @public get sprite: SpriteID;
        /// `BridgeSpec::pal`: the palette which is used in the GUI.
        @public get pal: PaletteID;
        /// `BridgeSpec::flags`: bit 0 set: disable drawing of far pillars.
        both flags, set_flags: u8;
        /// `BridgeSpec::ctrl_flags`: control flags.
        both ctrl_flags, set_ctrl_flags: ControlFlags;
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec, and the reference to its sprite tables (the module contract)"
)]
impl BridgeSpecRef {
    /// `&BridgeSpec::material`: the string that contains the bridge description.
    pub(crate) fn material_slot(self) -> *mut StringID {
        // SAFETY: The module contract: a place in a live element.
        unsafe { &raw mut (*self.0).material }
    }

    /// `&BridgeSpec::transport_name[index]`: description of the bridge, when built for road or
    /// rail.
    pub(crate) fn transport_name(self, index: usize) -> *mut StringID {
        // SAFETY: As for `material_slot`.
        unsafe { &raw mut (*self.0).transport_name[index] }
    }

    /// `BridgeSpec::transport_name[tt]`, for road or rail.
    #[expect(unsafe_code, reason = "a field-sized load of the live spec")]
    pub(crate) fn description(self, tt: TransportType) -> StringID {
        // SAFETY: The module contract: a place in a live element.
        unsafe { self.transport_name(usize::from(tt.to_underlying())).read() }
    }

    /// `BridgeSpec::pillar_flags[piece][axis]`: bridge pillar flags.
    pub(crate) fn pillar_flags(self, piece: BridgePieces, axis: Axis) -> BridgePillarFlags {
        let piece = usize::from(piece.to_underlying());
        let axis = usize::from(axis.to_underlying());
        read_field!(self.0, pillar_flags[piece][axis])
    }

    /// Store `BridgeSpec::pillar_flags[piece][axis]`: bridge pillar flags.
    pub(crate) fn set_pillar_flags(self, piece: usize, axis: Axis, flags: BridgePillarFlags) {
        let axis = usize::from(axis.to_underlying());
        write_field!(self.0, pillar_flags[piece][axis], flags);
    }

    /// Run `f` on `BridgeSpec::sprite_table`: table of sprites for drawing the bridge.
    fn with_sprite_table<R>(
        self,
        f: impl FnOnce(&mut NativeVec<NativeVec<PalSpriteID>>) -> R,
    ) -> R {
        // SAFETY: The module contract: the one reference to the member, which ends with the call
        // of an accessor below.
        f(unsafe { &mut (*self.0).sprite_table })
    }
}

impl BridgeSpecRef {
    /// `N` sprites from `offset` on in the custom sprite table for a bridge piece, or `None` if the
    /// piece has none.
    pub(crate) fn custom_sprites<const N: usize>(
        self,
        piece: BridgePieces,
        offset: usize,
    ) -> Option<[PalSpriteID; N]> {
        self.with_sprite_table(|table| {
            let sprites = table.get(usize::from(piece.to_underlying()))?;
            (!sprites.is_empty()).then(|| std::array::from_fn(|i| sprites[offset + i]))
        })
    }

    /// `sprite_table.size()`.
    pub(crate) fn sprite_table_size(self) -> usize {
        self.with_sprite_table(|table| table.len())
    }

    /// `sprite_table.resize(size)`.
    pub(crate) fn sprite_table_resize(self, size: usize) {
        self.with_sprite_table(|table| table.resize_with(size, NativeVec::new));
    }

    /// `sprite_table[piece].empty()`.
    pub(crate) fn sprite_table_empty(self, piece: usize) -> bool {
        self.with_sprite_table(|table| table[piece].is_empty())
    }

    /// `sprite_table[piece].resize(size)`.
    pub(crate) fn sprite_table_piece_resize(self, piece: usize, size: usize) {
        self.with_sprite_table(|table| table[piece].resize(size, PalSpriteID::default()));
    }

    /// `&sprite_table[piece][sprite]`, live until the table is resized.
    pub(crate) fn sprite_table_entry(self, piece: usize, sprite: usize) -> *mut PalSpriteID {
        self.with_sprite_table(|table| &raw mut table[piece][sprite])
    }
}

/// `CalcBridgeLenCostFactor`: calculate the price factor for building a long bridge.
/// Basically the cost delta is 1,1, 1, 2,2, 3,3,3, 4,4,4,4, 5,5,5,5,5, 6,6,6,6,6,6,
/// 7,7,7,7,7,7,7, 8,8,8,8,8,8,8,8,
pub(crate) fn calc_bridge_len_cost_factor(mut length: i32) -> i32 {
    if length < 2 {
        return length;
    }

    length = length.wrapping_sub(2);
    let mut sum: i32 = 2;
    let mut delta: i32 = 1;
    loop {
        for _count in 0..delta {
            if length == 0 {
                return sum;
            }
            sum = sum.wrapping_add(delta);
            length = length.wrapping_sub(1);
        }
        delta = delta.wrapping_add(1);
    }
}

/// `GetBridgeFoundation`: get the foundation for a bridge.
pub(crate) fn get_bridge_foundation(tileh: Slope, axis: Axis) -> Foundation {
    if tileh == Slope::SLOPE_FLAT
        || ((tileh == Slope::SLOPE_NE || tileh == Slope::SLOPE_SW) && axis == Axis::AXIS_X)
        || ((tileh == Slope::SLOPE_NW || tileh == Slope::SLOPE_SE) && axis == Axis::AXIS_Y)
    {
        return Foundation::FOUNDATION_NONE;
    }

    if has_slope_highest_corner(tileh) {
        inclined_foundation(axis)
    } else {
        flattening_foundation(tileh)
    }
}

/// `HasBridgeFlatRamp`: determines if the track on a bridge ramp is flat or goes up/down.
pub(crate) fn has_bridge_flat_ramp(mut tileh: Slope, axis: Axis) -> bool {
    apply_foundation_to_slope(get_bridge_foundation(tileh, axis), &mut tileh);
    /* If the foundation slope is flat the bridge has a non-flat ramp and vice versa. */
    tileh != Slope::SLOPE_FLAT
}

#[cfg(test)]
mod tests {
    use super::calc_bridge_len_cost_factor;

    #[test]
    fn bridge_len_cost_factor_matches_original() {
        // Expected values from OpenTTD 15.3 `CalcBridgeLenCostFactor` (`src/tunnelbridge_cmd.cpp:94`).
        let cases = [
            (-1, -1),
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 5),
            (5, 7),
            (25, 107),
            (26, 114),
            (50, 317),
            (51, 327),
            (100, 919),
            (200, 2632),
            (1000, 29732),
        ];
        for (length, expected) in cases {
            assert_eq!(
                calc_bridge_len_cost_factor(length),
                expected,
                "length {length}"
            );
        }
    }
}
