/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared `newgrf_commons.h` vocabulary: tile layout flags, cargo sprite-group keys and the
//! fixed-property helpers.
use crate::bitmath_func::gb;
use crate::cargo_type::CargoType;
use crate::direction_type::Axis;
use crate::gfx_type::PalSpriteID;
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::services_assert::native_assert;
use crate::sprite::DrawTileSeqStruct;
use crate::tile_type::TileIndex;

/// `TileLayoutFlags`: flags to enable register usage in sprite layouts.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileLayoutFlags(u8);
crate::enum_type::impl_underlying!(TileLayoutFlags, u8);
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

impl std::ops::BitAnd for TileLayoutFlags {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl std::ops::BitAndAssign for TileLayoutFlags {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl std::ops::Not for TileLayoutFlags {
    type Output = Self;
    fn not(self) -> Self {
        Self(!self.0)
    }
}

/// `TileLayoutRegisters`: additional modifiers for items in sprite layouts, stored in a
/// `NewGRFSpriteLayout::registers`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileLayoutRegisters {
    /// Flags defining which members are valid and to be used.
    pub flags: TileLayoutFlags,
    /// Register deciding whether the sprite shall be drawn at all. Non-zero means drawing.
    pub dodraw: u8,
    /// Register specifying a signed offset for the sprite.
    pub sprite: u8,
    /// Register specifying a signed offset for the palette.
    pub palette: u8,
    /// Maximum offset to add to the sprite. (limited by size of the spriteset)
    pub max_sprite_offset: u16,
    /// Maximum offset to add to the palette. (limited by size of the spriteset)
    pub max_palette_offset: u16,
    /// The union `delta`: `parent[3]`, the registers for signed offsets for the bounding box
    /// position of parent sprites, or `child[2]`, the registers for signed offsets for the
    /// position of child sprites, which share its first two bytes.
    pub delta: [u8; 3],
    /// Value for variable 10 when resolving the sprite.
    pub sprite_var10: u8,
    /// Value for variable 10 when resolving the palette.
    pub palette_var10: u8,
}

crate::abi::layouts! {
    fn abi_layout;
    "TileLayoutRegisters" ["act2"] => TileLayoutRegisters { flags, dodraw, sprite, palette, max_sprite_offset, max_palette_offset, delta, sprite_var10, palette_var10 };
}

/// Maximum value for var 10.
pub const TLR_MAX_VAR10: u32 = 7;

crate::abi::shared_records! {
    fn abi_record;
    /// `NewGRFSpriteLayout`: `NewGRF` supplied spritelayout. In contrast to `DrawTileSprites`
    /// this struct is for allocated layouts on the heap; it frees them on destruction.
    ///
    /// The original derives it from `DrawTileSprites`, whose `GetSequence` is virtual; the
    /// record has no virtual table, and its C++ readers that draw it as a `DrawTileSprites`
    /// build a `DrawTileSpriteSpan` of `ground` and `seq`. Its value-initialised form, all zero
    /// with both vectors empty, is the original's default.
    #[derive(Clone, Debug, Default)]
    "NewGRFSpriteLayout" ["newgrf_sprite_layout"] => pub struct NewGRFSpriteLayout {
        /// Palette and sprite for the ground.
        pub ground: PalSpriteID => "PalSpriteID",
        /// The building sprites.
        pub seq: NativeVec<DrawTileSeqStruct> => "RustVector<DrawTileSeqStruct>",
        /// The register modifiers, the ground sprite's first; empty when none are used.
        pub registers: NativeVec<TileLayoutRegisters> => "RustVector<TileLayoutRegisters>",
        /// Number of sprites in all referenced spritesets. If these numbers are inconsistent,
        /// then this is 0 and the real values are in `registers`.
        pub consistent_max_offset: u32 => "uint",
    }
}

impl NewGRFSpriteLayout {
    /// `NewGRFSpriteLayout::Allocate`: allocate a spritelayout for `num_sprites` building
    /// sprites (not counting the terminator).
    pub(crate) fn allocate(&mut self, num_sprites: u32) {
        native_assert!(self.seq.is_empty());

        self.seq
            .resize(num_sprites as usize, DrawTileSeqStruct::default());
    }

    /// `NewGRFSpriteLayout::AllocateRegisters`: allocate memory for register modifiers.
    pub(crate) fn allocate_registers(&mut self) {
        native_assert!(self.registers.is_empty());

        // 1 for the ground sprite
        self.registers
            .resize(1 + self.seq.len(), TileLayoutRegisters::default());
    }
}

/// `TileLayoutSpriteGroup::~TileLayoutSpriteGroup`'s destruction of its `dts`: free the
/// layout's two vectors. The group stays a C++ pool item, so its deletion crosses as this call.
///
/// # Safety
/// `layout` is the live layout of a group being destroyed, dropped once and not read after.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that drops the record in place")]
pub unsafe extern "C" fn openttd_rust_sprite_layout_drop(layout: *mut NewGRFSpriteLayout) {
    // SAFETY: The caller's contract.
    unsafe { std::ptr::drop_in_place(layout) };
}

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
    (shared.get_company_info)(owner.base(), l)
}

/// `ConvertBooleanCallback`: converts a callback result into a boolean. For grf version < 8
/// the result is checked for zero or non-zero. For grf version >= 8 the callback result must
/// be 0 or 1. True if `cb_res != 0`.
pub(crate) fn convert_boolean_callback(
    grffile: crate::newgrf::GRFFileRef<'_>,
    cbid: crate::newgrf_callbacks::CallbackID,
    cb_res: u16,
) -> bool {
    // We do not know what to return.
    crate::services_assert::native_assert!(cb_res != crate::newgrf_callbacks::CALLBACK_FAILED);
    if grffile.grf_version() < 8 {
        return cb_res != 0;
    }
    if cb_res > 1 {
        (grffile.shared().error_unknown_callback_result)(grffile.grfid(), cbid, cb_res);
    }
    cb_res != 0
}

/// `Convert8bitBooleanCallback`: converts a callback result into a boolean. For grf version
/// < 8 the first 8 bit of the result are checked for zero or non-zero. For grf version >= 8
/// the callback result must be 0 or 1. True if `cb_res != 0`.
pub(crate) fn convert_8bit_boolean_callback(
    grffile: crate::newgrf::GRFFileRef<'_>,
    cbid: crate::newgrf_callbacks::CallbackID,
    cb_res: u16,
) -> bool {
    // We do not know what to return.
    crate::services_assert::native_assert!(cb_res != crate::newgrf_callbacks::CALLBACK_FAILED);
    if grffile.grf_version() < 8 {
        return gb(u32::from(cb_res), 0, 8) != 0;
    }
    if cb_res > 1 {
        (grffile.shared().error_unknown_callback_result)(grffile.grfid(), cbid, cb_res);
    }
    cb_res != 0
}

/// `FixedGRFFileProps::GetFirstSpriteGroupOf` and `VariableGRFFileProps::GetFirstSpriteGroupOf`:
/// get the first existing `SpriteGroup` from a list of options, or null if none exists. `Tkey`
/// is the props' key type and `get` its `GetSpriteGroup`, called in the order of `indices`.
pub(crate) fn get_first_sprite_group_of<Tkey: Copy, const N: usize>(
    indices: [Tkey; N],
    mut get: impl FnMut(Tkey) -> *const crate::newgrf_spritegroup::SpriteGroup,
) -> *const crate::newgrf_spritegroup::SpriteGroup {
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
pub struct StandardSpriteGroup(i32);
crate::enum_type::impl_underlying!(StandardSpriteGroup, i32; to_underlying);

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
    pub const SG_PURCHASE: CargoType = CargoType::from_base(CargoType::NUM_CARGO.base() + 1);
    /// Used only by stations and roads when no more-specific cargo matches.
    pub const SG_DEFAULT_NA: CargoType = CargoType::from_base(CargoType::NUM_CARGO.base() + 2);
}

/// `LabelObject`: container for a label for rail or road type conversion. The label map
/// chunks address its fields.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelObject<T> {
    /// Label of rail or road type.
    pub label: T,
    /// Subtype of type (road or tram).
    pub subtype: u8,
}

#[cfg(test)]
mod convert_tests {
    use crate::newgrf::{GRFFile, GRFFileRef};
    use crate::newgrf_callbacks::CallbackID;
    use std::cell::RefCell;

    thread_local! {
        /// The `ErrorUnknownCallbackResult` reports: GRF ID, callback and result.
        static REPORTS: RefCell<Vec<(u32, u16, u16)>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn record(grfid: u32, cbid: CallbackID, cb_res: u16) {
        REPORTS.with(|reports| {
            reports
                .borrow_mut()
                .push((grfid, cbid.to_underlying(), cb_res));
        });
    }

    /// `Convert8bitBooleanCallback`: a version-7 file reads only the result's low byte and
    /// reports nothing; a version-8 file takes 0 and 1 silently, and reports a larger result
    /// once, with the file's GRF ID, the callback and the result, before reading it as true.
    /// `ConvertBooleanCallback` reads the whole result of a version-7 file and reports as the
    /// 8-bit form does for version 8.
    #[test]
    #[expect(unsafe_code, reason = "a handle over the test's own file record")]
    fn boolean_callbacks_follow_the_grf_version() {
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                error_unknown_callback_result: record,
                ..crate::test_tables::SHARED
            }));
        let callback = CallbackID::CBID_HOUSE_DESTRUCTION;
        let mut record = GRFFile::new();
        record.grfid = 0x1234_5678;
        record.grf_version = 7;
        // SAFETY: `record` is live for the test, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(shared, &raw const record) };
        let convert = |cb_res| super::convert_8bit_boolean_callback(file, callback, cb_res);
        assert!(!convert(0x0100));
        assert!(convert(0x0101));
        // `ConvertBooleanCallback` reads the whole result below version 8.
        assert!(super::convert_boolean_callback(file, callback, 0x0100));
        assert!(!super::convert_boolean_callback(file, callback, 0));
        assert!(REPORTS.with(|reports| reports.borrow().is_empty()));
        record.grf_version = 8;
        // SAFETY: As above.
        let file = unsafe { GRFFileRef::of(shared, &raw const record) };
        let convert = |cb_res| super::convert_8bit_boolean_callback(file, callback, cb_res);
        assert!(!convert(0));
        assert!(convert(1));
        assert!(REPORTS.with(|reports| reports.borrow().is_empty()));
        assert!(convert(2));
        assert!(!super::convert_boolean_callback(file, callback, 0));
        assert!(super::convert_boolean_callback(file, callback, 1));
        assert!(super::convert_boolean_callback(file, callback, 3));
        assert_eq!(
            REPORTS.with(|reports| reports.borrow().clone()),
            [
                (0x1234_5678, callback.to_underlying(), 2),
                (0x1234_5678, callback.to_underlying(), 3)
            ]
        );
    }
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
                kind: TileType::MP_CLEAR.to_underlying() << 4,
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
        base[1300].kind = TileType::MP_STATION.to_underlying() << 4;
        // A rail waypoint (type 7) with graphics 1, axis Y.
        base[1950].kind = TileType::MP_STATION.to_underlying() << 4;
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
        let types = unsafe { crate::map_func::TileTypeAccess::raw(allocation) };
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
                    *result = get_nearby_tile(
                        &world,
                        parameter,
                        TileIndex::from_base(tile),
                        i >= 4,
                        axis,
                    )
                    .base();
                }
                assert_eq!(results, expected, "{name}, axis {axis:?}");
            }
        }
    }
}
