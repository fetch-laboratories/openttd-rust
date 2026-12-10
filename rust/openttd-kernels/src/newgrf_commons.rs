/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared `newgrf_commons.h` vocabulary: tile layout flags, cargo sprite-group keys and the
//! fixed-property helpers.
use crate::bitmath_func::gb;
use crate::cargo_type::CargoType;
use crate::direction_type::Axis;
use crate::map_func::World;
use crate::tile_type::TileIndex;
use std::ffi::c_void;

/// `TileLayoutFlags`: flags to enable register usage in sprite layouts.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileLayoutFlags(pub u8);
impl TileLayoutFlags {
    /// `TLF_NOTHING`.
    pub const TLF_NOTHING: Self = Self(0x00);

    /// Only draw sprite if value of register `TileLayoutRegisters::dodraw` is non-zero.
    pub const TLF_DODRAW: Self = Self(0x01);
    /// Add signed offset to sprite from register `TileLayoutRegisters::sprite`.
    pub const TLF_SPRITE: Self = Self(0x02);
    /// Add signed offset to palette from register `TileLayoutRegisters::palette`.
    pub const TLF_PALETTE: Self = Self(0x04);
    /// Palette is from Action 1 (moved to `SPRITE_MODIFIER_CUSTOM_SPRITE` in palette during loading).
    pub const TLF_CUSTOM_PALETTE: Self = Self(0x08);

    /// Add signed offset to bounding box X and Y positions from register `TileLayoutRegisters::delta.parent[0..1]`.
    pub const TLF_BB_XY_OFFSET: Self = Self(0x10);
    /// Add signed offset to bounding box Z positions from register `TileLayoutRegisters::delta.parent[2]`.
    pub const TLF_BB_Z_OFFSET: Self = Self(0x20);

    /// Add signed offset to child sprite X positions from register `TileLayoutRegisters::delta.child[0]`.
    pub const TLF_CHILD_X_OFFSET: Self = Self(0x10);
    /// Add signed offset to child sprite Y positions from register `TileLayoutRegisters::delta.child[1]`.
    pub const TLF_CHILD_Y_OFFSET: Self = Self(0x20);

    /// Resolve sprite with a specific value in variable 10.
    pub const TLF_SPRITE_VAR10: Self = Self(0x40);
    /// Resolve palette with a specific value in variable 10.
    pub const TLF_PALETTE_VAR10: Self = Self(0x80);

    /// Known flags. Any unknown set flag will disable the GRF.
    pub const TLF_KNOWN_FLAGS: Self = Self(0xFF);

    /// Flags which are still required after loading the GRF.
    pub const TLF_DRAWING_FLAGS: Self = Self(Self::TLF_KNOWN_FLAGS.0 & !Self::TLF_CUSTOM_PALETTE.0);

    /// Flags which do not work for the (first) ground sprite.
    pub const TLF_NON_GROUND_FLAGS: Self = Self(
        Self::TLF_BB_XY_OFFSET.0
            | Self::TLF_BB_Z_OFFSET.0
            | Self::TLF_CHILD_X_OFFSET.0
            | Self::TLF_CHILD_Y_OFFSET.0,
    );

    /// Flags which refer to using multiple action-1-2-3 chains.
    pub const TLF_VAR10_FLAGS: Self = Self(Self::TLF_SPRITE_VAR10.0 | Self::TLF_PALETTE_VAR10.0);

    /// Flags which require resolving the action-1-2-3 chain for the sprite, even if it is no action-1 sprite.
    pub const TLF_SPRITE_REG_FLAGS: Self = Self(
        Self::TLF_DODRAW.0
            | Self::TLF_SPRITE.0
            | Self::TLF_BB_XY_OFFSET.0
            | Self::TLF_BB_Z_OFFSET.0
            | Self::TLF_CHILD_X_OFFSET.0
            | Self::TLF_CHILD_Y_OFFSET.0,
    );

    /// Flags which require resolving the action-1-2-3 chain for the palette, even if it is no action-1 palette.
    pub const TLF_PALETTE_REG_FLAGS: Self = Self::TLF_PALETTE;
}

/// Maximum value for var 10.
pub const TLR_MAX_VAR10: u32 = 7;

/// `IndustryTileOverrideManager::CheckValidNewID`.
pub(crate) fn industry_tile_check_valid_new_id(testid: u16) -> bool {
    testid != 0xFF
}

/// `AirportTileOverrideManager::CheckValidNewID`.
pub(crate) fn airport_tile_check_valid_new_id(testid: u16) -> bool {
    testid != 0xFF
}

/// `GetNearbyTile`: get the tile at the given offset. `parameter` is the `NewGRF` "encoded"
/// offset, `tile` the tile to base the offset from, `signed_offsets` whether the offsets are to
/// be interpreted as signed or not, and `axis` the axis of a railways station.
#[allow(
    clippy::cast_possible_truncation,
    reason = "int8_t x = GB(parameter, 0, 4) keeps the original's implicit C++ integer conversion"
)]
pub(crate) fn get_nearby_tile(
    world: &World<'_>,
    parameter: u8,
    tile: TileIndex,
    signed_offsets: bool,
    mut axis: Axis,
) -> TileIndex {
    let mut x = gb(u32::from(parameter), 0, 4) as i8;
    let mut y = gb(u32::from(parameter), 4, 4) as i8;

    if signed_offsets && x >= 8 {
        x -= 16;
    }
    if signed_offsets && y >= 8 {
        y -= 16;
    }

    /* Swap width and height depending on axis for railway stations */
    if axis == Axis::INVALID_AXIS && world.has_station_tile_rail(tile) {
        axis = world.get_rail_station_axis(tile);
    }
    if axis == Axis::AXIS_Y {
        std::mem::swap(&mut x, &mut y);
    }

    /* Make sure we never roam outside of the map, better wrap in that case */
    world.dimensions.wrap_to_map(
        tile + world.dimensions.diff(i32::from(x), i32::from(y)),
        world.size_y(),
    )
}

/// `GetCompanyInfo`: returns company information like in vehicle var 43 or station var 43.
/// `owner` is the owner of the entity, and `l` its livery, or null to use the owner's default
/// livery.
pub(crate) fn get_company_info(
    shared: &crate::services::Services,
    owner: crate::company_type::CompanyID,
    l: *const crate::livery::Livery,
) -> u32 {
    (shared.get_company_info)(owner.0, l)
}

/// `FixedGRFFileProps::GetFirstSpriteGroupOf` and `VariableGRFFileProps::GetFirstSpriteGroupOf`:
/// get the first existing `SpriteGroup` from a list of options, or null if none exists. `Tkey`
/// is the props' key type and `get` its `GetSpriteGroup`, called in the order of `indices`.
pub(crate) fn get_first_sprite_group_of<Tkey: Copy, const N: usize>(
    indices: [Tkey; N],
    mut get: impl FnMut(Tkey) -> *const c_void,
) -> *const c_void {
    for key in indices {
        let result = get(key);
        if !result.is_null() {
            return result;
        }
    }
    std::ptr::null()
}

/// `StandardSpriteGroup`: standard sprite groups.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StandardSpriteGroup(pub i32);

#[allow(non_upper_case_globals)]
impl StandardSpriteGroup {
    /// Default type used when no more-specific group matches.
    pub const Default: Self = Self(0);
    /// Used before an entity exists.
    pub const Purchase: Self = Self(1);
    /// `End`.
    pub const End: Self = Self(2);
}

/// `CargoGRFFileProps`, which here only holds its sprite-group keys.
pub enum CargoGRFFileProps {}
impl CargoGRFFileProps {
    /// Default type used when no more-specific cargo matches.
    pub const SG_DEFAULT: CargoType = CargoType::NUM_CARGO;
    /// Used in purchase lists before an item exists.
    pub const SG_PURCHASE: CargoType = CargoType(CargoType::NUM_CARGO.0 + 1);
    /// Used only by stations and roads when no more-specific cargo matches.
    pub const SG_DEFAULT_NA: CargoType = CargoType(CargoType::NUM_CARGO.0 + 2);
}

// Raw values of the typed constants for files no pass has finished; each goes with its last
// user's pass (#734's residue).

/// `CargoGRFFileProps::SG_PURCHASE`, for `newgrf_act3.rs` and `newgrf_roadstop.rs`.
pub(crate) const SG_PURCHASE: u8 = CargoGRFFileProps::SG_PURCHASE.0;
/// `CargoGRFFileProps::SG_DEFAULT_NA`, for `newgrf_act3.rs` and `newgrf_roadstop.rs`.
pub(crate) const SG_DEFAULT_NA: u8 = CargoGRFFileProps::SG_DEFAULT_NA.0;

/// `TileLayoutFlags::TLF_NOTHING`, for `newgrf_act2.rs`.
pub const TLF_NOTHING: u8 = TileLayoutFlags::TLF_NOTHING.0;
/// `TileLayoutFlags::TLF_DODRAW`, for `newgrf_act2.rs`.
pub const TLF_DODRAW: u8 = TileLayoutFlags::TLF_DODRAW.0;
/// `TileLayoutFlags::TLF_SPRITE`, for `newgrf_act2.rs`.
pub const TLF_SPRITE: u8 = TileLayoutFlags::TLF_SPRITE.0;
/// `TileLayoutFlags::TLF_PALETTE`, for `newgrf_act2.rs`.
pub const TLF_PALETTE: u8 = TileLayoutFlags::TLF_PALETTE.0;
/// `TileLayoutFlags::TLF_CUSTOM_PALETTE`, for `newgrf_act2.rs`.
pub const TLF_CUSTOM_PALETTE: u8 = TileLayoutFlags::TLF_CUSTOM_PALETTE.0;
/// `TileLayoutFlags::TLF_BB_XY_OFFSET`, for `newgrf_act2.rs`.
pub const TLF_BB_XY_OFFSET: u8 = TileLayoutFlags::TLF_BB_XY_OFFSET.0;
/// `TileLayoutFlags::TLF_BB_Z_OFFSET`, for `newgrf_act2.rs`.
pub const TLF_BB_Z_OFFSET: u8 = TileLayoutFlags::TLF_BB_Z_OFFSET.0;
/// `TileLayoutFlags::TLF_CHILD_X_OFFSET`, for `newgrf_act2.rs`.
pub const TLF_CHILD_X_OFFSET: u8 = TileLayoutFlags::TLF_CHILD_X_OFFSET.0;
/// `TileLayoutFlags::TLF_CHILD_Y_OFFSET`, for `newgrf_act2.rs`.
pub const TLF_CHILD_Y_OFFSET: u8 = TileLayoutFlags::TLF_CHILD_Y_OFFSET.0;
/// `TileLayoutFlags::TLF_SPRITE_VAR10`, for `newgrf_act2.rs`.
pub const TLF_SPRITE_VAR10: u8 = TileLayoutFlags::TLF_SPRITE_VAR10.0;
/// `TileLayoutFlags::TLF_PALETTE_VAR10`, for `newgrf_act2.rs`.
pub const TLF_PALETTE_VAR10: u8 = TileLayoutFlags::TLF_PALETTE_VAR10.0;
/// `TileLayoutFlags::TLF_KNOWN_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_KNOWN_FLAGS: u8 = TileLayoutFlags::TLF_KNOWN_FLAGS.0;
/// `TileLayoutFlags::TLF_DRAWING_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_DRAWING_FLAGS: u8 = TileLayoutFlags::TLF_DRAWING_FLAGS.0;
/// `TileLayoutFlags::TLF_NON_GROUND_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_NON_GROUND_FLAGS: u8 = TileLayoutFlags::TLF_NON_GROUND_FLAGS.0;
/// `TileLayoutFlags::TLF_VAR10_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_VAR10_FLAGS: u8 = TileLayoutFlags::TLF_VAR10_FLAGS.0;
/// `TileLayoutFlags::TLF_SPRITE_REG_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_SPRITE_REG_FLAGS: u8 = TileLayoutFlags::TLF_SPRITE_REG_FLAGS.0;
/// `TileLayoutFlags::TLF_PALETTE_REG_FLAGS`, for `newgrf_act2.rs`.
pub const TLF_PALETTE_REG_FLAGS: u8 = TileLayoutFlags::TLF_PALETTE_REG_FLAGS.0;

/// `LabelObject`: container for a label for rail or road type conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelObject<T> {
    /// Label of rail or road type.
    pub label: T,
    /// Subtype of type (road or tram).
    pub subtype: u8,
}

#[cfg(test)]
mod tests {
    use super::get_nearby_tile;
    use crate::direction_type::Axis;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::{TileIndex, TileType};

    extern "C" fn no_random(_: *mut std::ffi::c_void) -> u32 {
        std::process::abort()
    }
    extern "C" fn no_callback(_: u32) -> u8 {
        std::process::abort()
    }

    /// The four tiles of a 64 by 64 map: clear (10, 10), a rail station of axis X at (20, 20),
    /// a rail waypoint of axis Y at (30, 30) and clear (63, 63) at the map's edge.
    const TILES: [(&str, u32); 4] = [
        ("clear", 650),
        ("rail station, axis X", 1300),
        ("rail waypoint, axis Y", 1950),
        ("edge", 4095),
    ];

    /// The parameters, first unsigned and then signed: `0x00`, `0x17` (x 7, y 1), `0x8F`
    /// (x 15 or -1, y 8 or -8) and `0xF8` (x 8 or -8, y 15 or -1).
    const PARAMETERS: [u8; 4] = [0x00, 0x17, 0x8F, 0xF8];

    /// `GetNearbyTile`'s results from the original's twelve lines, worked by hand for each
    /// tile and `axis` (`INVALID_AXIS`, `AXIS_X`, `AXIS_Y`): `tile + TileDiffXY(x, y)` with
    /// x and y swapped for axis Y (or a station tile of axis Y where `INVALID_AXIS` is
    /// passed), masked by `Map::WrapToMap` to 4096 tiles. Each row holds the four parameters
    /// unsigned, then the four signed.
    const EXPECTED: [[[u32; 8]; 3]; 4] = [
        [
            [650, 721, 1177, 1618, 650, 721, 137, 578],
            [650, 721, 1177, 1618, 650, 721, 137, 578],
            [650, 1099, 1618, 1177, 650, 1099, 578, 137],
        ],
        [
            [1300, 1371, 1827, 2268, 1300, 1371, 787, 1228],
            [1300, 1371, 1827, 2268, 1300, 1371, 787, 1228],
            [1300, 1749, 2268, 1827, 1300, 1749, 1228, 787],
        ],
        [
            [1950, 2399, 2918, 2477, 1950, 2399, 1878, 1437],
            [1950, 2021, 2477, 2918, 1950, 2021, 1437, 1878],
            [1950, 2399, 2918, 2477, 1950, 2399, 1878, 1437],
        ],
        [
            [4095, 70, 526, 967, 4095, 70, 3582, 4023],
            [4095, 70, 526, 967, 4095, 70, 3582, 4023],
            [4095, 448, 967, 526, 4095, 448, 4023, 3582],
        ],
    ];

    /// The station tiles swap the offsets by their own axis where no axis is passed, a passed
    /// axis overrides the tile's, the signed form subtracts 16 from a nibble of 8 or more, and
    /// an offset past the map's edge wraps.
    #[test]
    #[allow(unsafe_code)] // The raw reader over this test's arrays only.
    fn get_nearby_tile_matches_the_original() {
        let mut base: Vec<BaseTileLayout> = (0..4096)
            .map(|_| BaseTileLayout {
                kind: TileType::MP_CLEAR.0 << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let mut extended: Vec<ExtendedTileLayout> = (0..4096)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        // A rail station (type 0) with graphics 0, axis X.
        base[1300].kind = TileType::MP_STATION.0 << 4;
        // A rail waypoint (type 7) with graphics 1, axis Y.
        base[1950].kind = TileType::MP_STATION.0 << 4;
        base[1950].m5 = 1;
        extended[1950].m6 = 7 << 3;
        let allocation = TileTypeAllocation {
            base: base.as_ptr(),
            extended: extended.as_ptr(),
            count: 4096,
            assertions: false,
        };
        let shared = crate::services::fixture(std::ptr::null_mut(), no_random);
        // SAFETY: Both arrays hold 4096 initialized tiles that outlive the reader.
        let types = unsafe { crate::map_func::TileTypeAccess::raw(allocation, no_callback) };
        let world = World {
            types,
            shared: &shared,
            dimensions: crate::map_func::Map::from_log_x(6),
        };
        let axes = [Axis::INVALID_AXIS, Axis::AXIS_X, Axis::AXIS_Y];
        for (&(name, tile), expected) in TILES.iter().zip(EXPECTED) {
            for (&axis, expected) in axes.iter().zip(expected) {
                let mut results = [0; 8];
                for (i, result) in results.iter_mut().enumerate() {
                    let parameter = PARAMETERS[i % 4];
                    *result = get_nearby_tile(&world, parameter, TileIndex(tile), i >= 4, axis).0;
                }
                assert_eq!(results, expected, "{name}, axis {axis:?}");
            }
        }
    }
}
