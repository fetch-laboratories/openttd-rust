/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared `newgrf_commons.h` vocabulary: tile layout flags, sprite layouts and their processor,
//! cargo sprite-group keys and the fixed-property helpers.
use crate::bitmath_func::{SetBitIterator, gb, has_bit, set_bit64};
use crate::cargo_type::CargoType;
use crate::company::is_local_company;
use crate::debug::{Bytes, debug};
use crate::direction_type::Axis;
use crate::gfx_type::PalSpriteID;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::map_func::World;
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_spritegroup::get_register;
use crate::newgrf_text::get_grf_string_id;
use crate::newgrf_text::text_stack::get_grf_string_text_stack_parameters;
use crate::newgrf_text_type::GRFStringID;
use crate::rail_map::RailGroundType;
use crate::services::Cost;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::sprite::DrawTileSeqStruct;
use crate::sprites::{PAL_NONE, SPR_IMG_QUERY, SPRITE_MODIFIER_CUSTOM_SPRITE};
use crate::strings_func::get_encoded_string_with_args;
use crate::strings_type::{StringID, StringParameterData};
use crate::table::strings::{
    STR_ERROR_CAN_ONLY_BE_BUILT_ABOVE_SNOW_LINE, STR_ERROR_CAN_ONLY_BE_BUILT_BELOW_SNOW_LINE,
    STR_ERROR_CAN_ONLY_BE_BUILT_IN_DESERT, STR_ERROR_CAN_ONLY_BE_BUILT_IN_RAINFOREST,
    STR_ERROR_CAN_T_BUILD_ON_CANAL, STR_ERROR_CAN_T_BUILD_ON_RIVER, STR_ERROR_CAN_T_BUILD_ON_SEA,
    STR_NEWGRF_BUGGY, STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT,
};
use crate::tile_type::{TILE_HEIGHT, TileIndex, TileType};
use crate::tree_map::TreeGround;

/// `TileContext`: context for tile accesses.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileContext(u8);
crate::enum_type::impl_underlying!(TileContext, u8; from_underlying);
impl TileContext {
    /// Nothing special.
    pub const TCX_NORMAL: Self = Self(0);
    /// Querying information about the upper part of a tile with halftile foundation.
    pub const TCX_UPPER_HALFTILE: Self = Self(1);
    /// Querying information about stuff on the bridge (via some bridgehead).
    pub const TCX_ON_BRIDGE: Self = Self(2);
}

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

    /// `(flags & mask) != 0`: whether any flag of `mask` is set.
    fn has(self, mask: Self) -> bool {
        self & mask != Self::TLF_NOTHING
    }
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
    "StandardGRFFileProps" ["object_spec"] => StandardProps { local_id, grfid, grffile, spritegroups };
}

/// Maximum value for var 10.
pub const TLR_MAX_VAR10: u32 = 7;

crate::abi::shared_records! {
    fn abi_record;
    /// `NewGRFSpriteLayout`: `NewGRF` supplied spritelayout. In contrast to `DrawTileSprites`
    /// this struct is for allocated layouts on the heap; it frees them on destruction.
    ///
    /// The original derives it from `DrawTileSprites`, whose `GetSequence` is virtual; the
    /// record has no virtual table, and the C++ `SpriteLayoutProcessor` builds a
    /// `DrawTileSpriteSpan` of `ground` and `seq`. Its value-initialised form, all zero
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

/// `GetConstructionStageOffset`: determines which sprite to use from a spriteset for a specific
/// construction stage. `construction_stage` is the construction stage 0 - 3 and `num_sprites` the
/// number of available sprites to select stage from. Returns the sprite to use.
pub(crate) fn get_construction_stage_offset(construction_stage: u32, num_sprites: u32) -> u32 {
    native_assert!(num_sprites > 0);
    let num_sprites = num_sprites.min(4);
    match construction_stage {
        0 => 0,
        1 => u32::from(num_sprites > 2),
        // 0 of up to two sprites.
        2 => num_sprites.saturating_sub(2),
        3 => num_sprites.wrapping_sub(1),
        _ => not_reached(),
    }
}

/// `NeedsPreprocessing`: tests whether this spritelayout needs preprocessing by
/// [`SpriteLayoutProcessor`], or whether it can be used directly.
pub(crate) fn needs_preprocessing(layout: &NewGRFSpriteLayout) -> bool {
    !layout.registers.is_empty()
}

/// The offsets that [`SpriteLayoutProcessor::preprocess`] adds to the sprites of a layout.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SpriteLayoutOffsets {
    /// Offset to apply to non-action-1 sprites.
    pub(crate) orig: u32,
    /// Offset to apply to action-1 ground sprites.
    pub(crate) newgrf_ground: u32,
    /// Offset to apply to action-1 non-ground sprites.
    pub(crate) newgrf: u32,
}

/// `SpriteLayoutProcessor`: add dynamic register values to a sprite layout.
///
/// The raw layout lies in the pool of sprite groups or in a station's definition, and is borrowed
/// over the draw calls and callbacks that follow. Resolving a group and drawing change no layout:
/// only loading `NewGRF`s does, which no draw reaches.
///
/// A layout without registers is drawn as it is and allocates nothing. One with registers allocates
/// one vector for each processor, as the original does.
#[derive(Debug)]
pub(crate) struct SpriteLayoutProcessor<'a> {
    /// The layout as the `NewGRF` defines it.
    raw_layout: &'a NewGRFSpriteLayout,
    /// The ground sprite and the sequence with the registers applied, or empty for a layout that
    /// needs no preprocessing.
    result_seq: Vec<DrawTileSeqStruct>,
    /// Whether the ground sprite is resolved by a separate action-1-2-3 chain by default.
    separate_ground: bool,
}

impl<'a> SpriteLayoutProcessor<'a> {
    /// Constructor for spritelayout, which do not need preprocessing.
    pub(crate) const fn new(raw_layout: &'a NewGRFSpriteLayout) -> Self {
        Self {
            raw_layout,
            result_seq: Vec::new(),
            separate_ground: false,
        }
    }

    /// Prepares a sprite layout before resolving action-1-2-3 chains. Integrates offsets into the
    /// layout.
    ///
    /// `raw_layout` is the sprite layout in need of preprocessing, `constr_stage` the construction
    /// stage (0-3) to apply to all action-1 sprites and `separate_ground` whether the ground sprite
    /// shall be resolved by a separate action-1-2-3 chain by default.
    pub(crate) fn preprocess(
        raw_layout: &'a NewGRFSpriteLayout,
        offsets: SpriteLayoutOffsets,
        constr_stage: u32,
        separate_ground: bool,
    ) -> Self {
        let mut result_seq = Vec::with_capacity(raw_layout.seq.len() + 1);

        /* Create a copy of the spritelayout, so we can modify some values.
         * Also include the groundsprite into the sequence for easier processing. */
        let mut copy = DrawTileSeqStruct {
            image: raw_layout.ground,
            ..DrawTileSeqStruct::default()
        };
        copy.origin.z = i8::MIN;
        result_seq.push(copy);
        result_seq.extend_from_slice(&raw_layout.seq);

        // Apply the default sprite offsets (unless disabled).
        for (i, result) in result_seq.iter_mut().enumerate() {
            let regs = raw_layout.registers.get(i);
            let flags = regs.map_or(TileLayoutFlags::TLF_NOTHING, |regs| regs.flags);
            let newgrf_offset = if i == 0 {
                offsets.newgrf_ground
            } else {
                offsets.newgrf
            };
            let image = &mut result.image;

            // Add default sprite offset, unless there is a custom one
            if !flags.has(TileLayoutFlags::TLF_SPRITE) {
                if has_bit(image.sprite, SPRITE_MODIFIER_CUSTOM_SPRITE) {
                    image.sprite = image.sprite.wrapping_add(newgrf_offset);
                    if constr_stage > 0
                        && let Some(regs) = regs
                    {
                        image.sprite = image.sprite.wrapping_add(get_construction_stage_offset(
                            constr_stage,
                            regs.max_sprite_offset.into(),
                        ));
                    }
                } else {
                    image.sprite = image.sprite.wrapping_add(offsets.orig);
                }
            }

            /* Add default palette offset, unless there is a custom one. The original adds it to the
             * sprite. */
            if !flags.has(TileLayoutFlags::TLF_PALETTE)
                && has_bit(image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE)
            {
                image.sprite = image.sprite.wrapping_add(newgrf_offset);
                if constr_stage > 0
                    && let Some(regs) = regs
                {
                    image.sprite = image.sprite.wrapping_add(get_construction_stage_offset(
                        constr_stage,
                        regs.max_palette_offset.into(),
                    ));
                }
            }
        }

        Self {
            raw_layout,
            result_seq,
            separate_ground,
        }
    }

    /// `SpriteLayoutProcessor::Var10Values`: the values of variable 10 that the action-1-2-3 chains
    /// need to be resolved for, in rising order. Only stations have others than 0.
    pub(crate) fn var10_values(&self) -> SetBitIterator {
        let raw = self.raw_layout;
        let images = std::iter::once(raw.ground).chain(raw.seq.iter().map(|seq| seq.image));
        let mut var10_values = 0_u64;
        for (i, image) in images.enumerate() {
            let regs = raw.registers.get(i).unwrap_or(&TileLayoutRegisters::NONE);
            let default_var10 = u8::from(i == 0 && self.separate_ground);

            // Record var10 value for the sprite
            if has_bit(image.sprite, SPRITE_MODIFIER_CUSTOM_SPRITE)
                || regs.flags.has(TileLayoutFlags::TLF_SPRITE_REG_FLAGS)
            {
                let var10 = if regs.flags.has(TileLayoutFlags::TLF_SPRITE_VAR10) {
                    regs.sprite_var10
                } else {
                    default_var10
                };
                set_bit64(&mut var10_values, var10.into());
            }

            // Record var10 value for the palette
            if has_bit(image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE)
                || regs.flags.has(TileLayoutFlags::TLF_PALETTE_REG_FLAGS)
            {
                let var10 = if regs.flags.has(TileLayoutFlags::TLF_PALETTE_VAR10) {
                    regs.palette_var10
                } else {
                    default_var10
                };
                set_bit64(&mut var10_values, var10.into());
            }
        }
        SetBitIterator::new(var10_values)
    }

    /// `SpriteLayoutProcessor::ProcessRegisters`: evaluates the register modifiers and integrates
    /// them into the preprocessed sprite layout. The registers are those that the last resolve
    /// left.
    ///
    /// `resolved_var10` is the value of var10 the action-1-2-3 chain was evaluated for, and
    /// `resolved_sprite` the result sprite of the action-1-2-3 chain.
    pub(crate) fn process_registers(&mut self, resolved_var10: u8, resolved_sprite: u32) {
        for (i, result) in self.result_seq.iter_mut().enumerate() {
            let regs = self.raw_layout.registers.get(i);
            let regs = regs.unwrap_or(&TileLayoutRegisters::NONE);
            let flags = regs.flags;
            let default_var10 = u8::from(i == 0 && self.separate_ground);

            // Is the sprite or bounding box affected by an action-1-2-3 chain?
            if has_bit(result.image.sprite, SPRITE_MODIFIER_CUSTOM_SPRITE)
                || flags.has(TileLayoutFlags::TLF_SPRITE_REG_FLAGS)
            {
                // Does the var10 value apply to this sprite?
                let var10 = if flags.has(TileLayoutFlags::TLF_SPRITE_VAR10) {
                    regs.sprite_var10
                } else {
                    default_var10
                };
                if var10 == resolved_var10 {
                    regs.apply_to_sprite(result, resolved_sprite);
                }
            }

            // Is the palette affected by an action-1-2-3 chain?
            if result.image.sprite != 0
                && (has_bit(result.image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE)
                    || flags.has(TileLayoutFlags::TLF_PALETTE_REG_FLAGS))
            {
                // Does the var10 value apply to this sprite?
                let var10 = if flags.has(TileLayoutFlags::TLF_PALETTE_VAR10) {
                    regs.palette_var10
                } else {
                    default_var10
                };
                if var10 == resolved_var10 {
                    regs.apply_to_palette(&mut result.image, resolved_sprite);
                }
            }
        }
    }

    /// `SpriteLayoutProcessor::GetLayout`: returns the result spritelayout after preprocessing: the
    /// ground sprite and the sequence.
    pub(crate) fn get_layout(&self) -> (PalSpriteID, &[DrawTileSeqStruct]) {
        match self.result_seq.split_first() {
            // Simple layout without preprocessing.
            None => (self.raw_layout.ground, &self.raw_layout.seq),
            // Dynamic layout with preprocessing.
            Some((ground, seq)) => (ground.image, seq),
        }
    }
}

/// `static_cast<int16_t>(object.GetRegister(i))`: the signed offset of a register, masked to 16 bits
/// to avoid trouble.
#[expect(
    clippy::cast_possible_truncation,
    reason = "static_cast<int16_t>(object.GetRegister(...)) of ProcessRegisters"
)]
fn get_register_offset(i: u8) -> i16 {
    get_register(i.into()) as i16
}

/// `origin += object.GetRegister(i)` of an `int8_t`, which wraps.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original adds a register to an int8_t"
)]
fn add_register(origin: &mut i8, i: u8) {
    *origin = origin.wrapping_add(get_register(i.into()) as i8);
}

impl TileLayoutRegisters {
    /// The registers of a sprite whose layout has none.
    const NONE: Self = Self {
        flags: TileLayoutFlags::TLF_NOTHING,
        dodraw: 0,
        sprite: 0,
        palette: 0,
        max_sprite_offset: 0,
        max_palette_offset: 0,
        delta: [0; 3],
        sprite_var10: 0,
        palette_var10: 0,
    };

    /// Apply registers to a sprite and its bounding box.
    fn apply_to_sprite(&self, result: &mut DrawTileSeqStruct, resolved_sprite: u32) {
        let flags = self.flags;
        if flags.has(TileLayoutFlags::TLF_DODRAW) && get_register(self.dodraw.into()) == 0 {
            result.image.sprite = 0;
            return;
        }

        let sprite = &mut result.image.sprite;
        if has_bit(*sprite, SPRITE_MODIFIER_CUSTOM_SPRITE) {
            *sprite = sprite.wrapping_add(resolved_sprite);
        }
        if flags.has(TileLayoutFlags::TLF_SPRITE) {
            let offset = get_register_offset(self.sprite);
            *sprite = if !has_bit(*sprite, SPRITE_MODIFIER_CUSTOM_SPRITE)
                || (offset >= 0 && i32::from(offset) < i32::from(self.max_sprite_offset))
            {
                sprite.wrapping_add_signed(offset.into())
            } else {
                SPR_IMG_QUERY
            };
        }

        // A parent sprite and a child sprite share the bytes of their registers.
        let [x, y, z] = self.delta;
        if result.is_parent_sprite() {
            if flags.has(TileLayoutFlags::TLF_BB_XY_OFFSET) {
                add_register(&mut result.origin.x, x);
                add_register(&mut result.origin.y, y);
            }
            if flags.has(TileLayoutFlags::TLF_BB_Z_OFFSET) {
                add_register(&mut result.origin.z, z);
            }
        } else {
            if flags.has(TileLayoutFlags::TLF_CHILD_X_OFFSET) {
                add_register(&mut result.origin.x, x);
            }
            if flags.has(TileLayoutFlags::TLF_CHILD_Y_OFFSET) {
                add_register(&mut result.origin.y, y);
            }
        }
    }

    /// Apply registers to a palette.
    fn apply_to_palette(&self, image: &mut PalSpriteID, resolved_sprite: u32) {
        if has_bit(image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE) {
            image.pal = image.pal.wrapping_add(resolved_sprite);
        }
        if self.flags.has(TileLayoutFlags::TLF_PALETTE) {
            let offset = get_register_offset(self.palette);
            if !has_bit(image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE)
                || (offset >= 0 && i32::from(offset) < i32::from(self.max_palette_offset))
            {
                image.pal = image.pal.wrapping_add_signed(offset.into());
            } else {
                *image = PalSpriteID {
                    sprite: SPR_IMG_QUERY,
                    pal: PAL_NONE,
                };
            }
        }
    }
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

/// `GetTerrainType`: function used by houses (and soon industries) to get information on
/// type of "terrain" the tile it is queries sits on. `context` is the context of the tile.
/// The value corresponds to the grf expected format: terrain type 0 normal, 1 desert, 2
/// rainforest, 4 on or above snowline.
pub(crate) fn get_terrain_type(world: &World<'_>, tile: TileIndex, context: TileContext) -> u32 {
    match settings_game().game_creation.landscape.get() {
        // The tropic zone: 0 normal, 1 desert, 2 rainforest.
        LandscapeType::Tropic => u32::from(
            world
                .asserted(move |m| crate::tile_map::get_tropic_zone(m, tile))
                .to_underlying(),
        ),
        LandscapeType::Arctic => {
            let snow_line = || i32::from(crate::snow_line::get_snow_line());
            // The arms that read the snow state go during map generation to the height test of
            // `MP_VOID` and `MP_WATER`, the original's `genworld` label.
            let genworld = || world.tile_z(tile) > snow_line();
            let has_snow = match world.kind(tile) {
                TileType::MP_CLEAR => {
                    // During map generation the snowstate may not be valid yet, as the
                    // tileloop may not have run yet.
                    if crate::genworld::generating() {
                        genworld()
                    } else {
                        let clear = crate::clear_map::ClearTile::new(world, tile);
                        clear.is_snow_tile() && clear.get_clear_density() >= 2
                    }
                }

                TileType::MP_RAILWAY => {
                    // During map generation the snowstate may not be valid yet, as the
                    // tileloop may not have run yet.
                    // We do not care about foundations here.
                    if crate::genworld::generating() {
                        genworld()
                    } else {
                        let ground = world.get_rail_ground_type(tile);
                        ground == RailGroundType::SnowOrDesert
                            || (context == TileContext::TCX_UPPER_HALFTILE
                                && ground == RailGroundType::HalfTileSnow)
                    }
                }

                TileType::MP_ROAD => {
                    // During map generation the snowstate may not be valid yet, as the
                    // tileloop may not have run yet.
                    // We do not care about foundations here.
                    if crate::genworld::generating() {
                        genworld()
                    } else {
                        world.is_on_snow_or_desert(tile)
                    }
                }

                TileType::MP_TREES => {
                    // During map generation the snowstate may not be valid yet, as the
                    // tileloop may not have run yet.
                    if crate::genworld::generating() {
                        genworld()
                    } else {
                        let ground =
                            world.asserted(move |m| crate::tree_map::get_tree_ground(m, tile));
                        (ground == TreeGround::TREE_GROUND_SNOW_DESERT
                            || ground == TreeGround::TREE_GROUND_ROUGH_SNOW)
                            && world.asserted(move |m| crate::tree_map::get_tree_density(m, tile))
                                >= 2
                    }
                }

                TileType::MP_TUNNELBRIDGE => {
                    if context == TileContext::TCX_ON_BRIDGE {
                        world.get_bridge_height(tile) > snow_line()
                    } else if crate::genworld::generating() {
                        // During map generation the snowstate may not be valid yet, as the
                        // tileloop may not have run yet. We do not care about foundations
                        // here.
                        genworld()
                    } else {
                        world.has_tunnel_bridge_snow_or_desert(tile)
                    }
                }

                // These tiles usually have a levelling foundation. So use max Z.
                TileType::MP_STATION
                | TileType::MP_HOUSE
                | TileType::MP_INDUSTRY
                | TileType::MP_OBJECT => world.tile_max_z(tile) > snow_line(),

                TileType::MP_VOID | TileType::MP_WATER => genworld(),

                _ => crate::services_assert::not_reached(),
            };
            if has_snow { 4 } else { 0 }
        }
        // Every other landscape has no terrain type.
        _ => 0,
    }
}

/// `GetNearbyTileInformation`: common part of station var 0x67, house var 0x62, indtile var
/// 0x60, industry var 0x62. `grf_version8` is whether we are dealing with a new `NewGRF`
/// which uses GRF version >= 8. The result is `0czzbbss`: c = `TileType`; zz = `TileZ`; bb:
/// 7-3 zero, 4-2 `TerrainType`, 1 water/shore, 0 zero; ss = `TileSlope`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the uint8_t terrain_type keeps the low byte of the original's int expression"
)]
pub(crate) fn get_nearby_tile_information(
    world: &World<'_>,
    tile: TileIndex,
    grf_version8: bool,
) -> u32 {
    let mut tile_type = world.kind(tile);

    // Fake tile type for trees on shore.
    if world.is_tile_type(tile, TileType::MP_TREES)
        && world.asserted(move |m| crate::tree_map::get_tree_ground(m, tile))
            == TreeGround::TREE_GROUND_SHORE
    {
        tile_type = TileType::MP_WATER;
    }

    // Fake tile type for road waypoints.
    if world.is_road_waypoint_tile(tile) {
        tile_type = TileType::MP_ROAD;
    }

    let (tileh, mut z) = world.tile_pixel_slope(tile);
    // Return 0 if the tile is a land tile.
    let water_class = if world.has_tile_water_class(tile) {
        (u32::from(world.get_water_class(tile).to_underlying()) + 1) & 3
    } else {
        0
    };
    let terrain_type = (water_class << 5
        | get_terrain_type(world, tile, TileContext::TCX_NORMAL) << 2
        | u32::from(tile_type == TileType::MP_WATER) << 1) as u8;
    if grf_version8 {
        // The original divides by the unsigned TILE_HEIGHT; a tile's pixel height is never
        // negative.
        z /= TILE_HEIGHT.cast_signed();
    }
    u32::from(tile_type.to_underlying()) << 24
        | u32::from(crate::math::clamp_to_u8(i64::from(z))) << 16
        | u32::from(terrain_type) << 8
        | u32::from(tileh.to_underlying())
}

/// `GetErrorMessageFromLocationCallbackResult`: get the error message from a shape/location/slope
/// check callback result, written to `res`: success or the error message.
/// @param `cb_res` Callback result to translate. If bit 10 is set this is a standard error
/// message, otherwise a `NewGRF` provided string.
/// @param textstack Text parameter stack.
/// @param grffile `NewGRF` to use to resolve a custom error message.
/// @param `default_error` Error message to use for the generic error.
pub(crate) fn get_error_message_from_location_callback_result(
    res: Cost<'_>,
    cb_res: u16,
    textstack: &[i32],
    grffile: GRFFileRef<'_>,
    default_error: StringID,
) {
    let get_newgrf_text = |text_id: GRFStringID, textstack: &[i32]| {
        let stringid = get_grf_string_id(grffile.grfid(), text_id);
        res.error(stringid);

        /* If this error isn't for the local player then it won't be seen, so don't bother encoding anything. */
        if is_local_company(grffile.shared()) {
            let params = get_grf_string_text_stack_parameters(grffile, stringid, textstack);
            res.set_encoded_message(&get_encoded_string_with_args(stringid, &params));
        }
    };

    if cb_res < 0x400 {
        get_newgrf_text(
            GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(cb_res),
            textstack,
        );
        return;
    }
    match cb_res {
        0x400 => res.zero(), // No error.

        0x402 => res.error(STR_ERROR_CAN_ONLY_BE_BUILT_IN_RAINFOREST),
        0x403 => res.error(STR_ERROR_CAN_ONLY_BE_BUILT_IN_DESERT),
        0x404 => res.error(STR_ERROR_CAN_ONLY_BE_BUILT_ABOVE_SNOW_LINE),
        0x405 => res.error(STR_ERROR_CAN_ONLY_BE_BUILT_BELOW_SNOW_LINE),
        0x406 => res.error(STR_ERROR_CAN_T_BUILD_ON_SEA),
        0x407 => res.error(STR_ERROR_CAN_T_BUILD_ON_CANAL),
        0x408 => res.error(STR_ERROR_CAN_T_BUILD_ON_RIVER),
        0x40F => get_newgrf_text(
            GRFStringID::from_base(textstack[0].cast_unsigned()),
            &textstack[1..],
        ),

        // 0x401, or unknown reason -> default error
        _ => res.error(default_error),
    }
}

/// `ErrorUnknownCallbackResult`: record that a `NewGRF` returned an unknown/invalid callback
/// result, and show an error to the user.
///
/// `grfid` is the ID of the `NewGRF` causing the problem, `cbid` the callback causing the problem
/// and `cb_res` the invalid result returned by the callback.
///
/// The error box shows only when the config already has `GRFBug::UnknownCbResult`, as the
/// original tests the bug, not its absence; the two debug lines always print.
#[expect(
    unsafe_code,
    reason = "the current config, which the original dereferences untested"
)]
pub fn error_unknown_callback_result(grfid: u32, cbid: CallbackID, cb_res: u16) {
    use crate::newgrf_config::GRFBug;
    use StringParameterData::{Empty, Integer, String};
    let grfconfig = crate::newgrf_config::get_grf_config(grfid, u32::MAX);
    // `GetName(*grfconfig)`: a view of the config's name, live while the config is.
    // SAFETY: The config is live (the original dereferences it untested), and the view ends
    // with each call that reads it.
    let name = move || unsafe { (*grfconfig).get_name().bytes() };

    // SAFETY: As above; a field-sized load and store of the live config.
    if unsafe { (*grfconfig).grf_bugs }.test(GRFBug::UnknownCbResult) {
        // SAFETY: As above.
        unsafe { (*grfconfig).grf_bugs = (*grfconfig).grf_bugs.set(GRFBug::UnknownCbResult) };
        crate::error::show_error_message(
            &crate::strings_func::get_encoded_string(STR_NEWGRF_BUGGY, &[String(name())]),
            &crate::strings_func::get_encoded_string(
                STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT,
                &[
                    Empty,
                    Integer(u64::from(cbid.to_underlying())),
                    Integer(u64::from(cb_res)),
                ],
            ),
            crate::error::WarningLevel::WL_CRITICAL,
            0,
            0,
            &crate::strings_type::EncodedString::default(),
            crate::company_type::CompanyID::Invalid,
        );
    }

    // debug output
    debug!(
        grf,
        0,
        "{}",
        Bytes(&crate::string_validation::str_make_valid(
            &crate::strings_func::get_string(STR_NEWGRF_BUGGY, [String(name())])
        ))
    );

    debug!(
        grf,
        0,
        "{}",
        Bytes(&crate::string_validation::str_make_valid(
            &crate::strings_func::get_string(
                STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT,
                [
                    Empty,
                    Integer(u64::from(cbid.to_underlying())),
                    Integer(u64::from(cb_res))
                ]
            )
        ))
    );
}

/// `ErrorUnknownCallbackResult`, for the C++ facade the windows, `town_cmd.cpp` and
/// `newgrf_airport.cpp` call.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_error_unknown_callback_result(grfid: u32, cbid: u16, cb_res: u16) {
    error_unknown_callback_result(grfid, CallbackID::from_underlying(cbid), cb_res);
}

/// `GetTerrainType`, for the C++ facade the rail type, road type and canal resolvers call.
///
/// # Safety
/// `shared` is the shared table, and the caller holds the game-state mutex with the map in
/// place.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_terrain_type(
    shared: *const crate::services::Services,
    tile: u32,
    context: u8,
) -> u32 {
    // SAFETY: The facade passes the shared table, and a game-state entry holds the map.
    let world = World::new(unsafe { &*shared });
    get_terrain_type(
        &world,
        TileIndex::from_base(tile),
        TileContext::from_underlying(context),
    )
}

/// `ConvertBooleanCallback`, for the C++ facade the drawing builders call.
///
/// # Safety
/// `shared` is the shared table and `grffile` a live file.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_convert_boolean_callback(
    shared: *const crate::services::Services,
    grffile: *const crate::newgrf::GRFFile,
    cbid: u16,
    cb_res: u16,
) -> u8 {
    // SAFETY: The facade passes the shared table and the callback's live file, which the
    // original dereferences untested.
    let grffile = unsafe { crate::newgrf::GRFFileRef::of(&*shared, grffile) };
    u8::from(convert_boolean_callback(
        grffile,
        CallbackID::from_underlying(cbid),
        cb_res,
    ))
}

/// `Convert8bitBooleanCallback`, for the C++ facade the station and road stop windows call.
///
/// # Safety
/// As `openttd_rust_convert_boolean_callback`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_convert_8bit_boolean_callback(
    shared: *const crate::services::Services,
    grffile: *const crate::newgrf::GRFFile,
    cbid: u16,
    cb_res: u16,
) -> u8 {
    // SAFETY: As `openttd_rust_convert_boolean_callback`.
    let grffile = unsafe { crate::newgrf::GRFFileRef::of(&*shared, grffile) };
    u8::from(convert_8bit_boolean_callback(
        grffile,
        CallbackID::from_underlying(cbid),
        cb_res,
    ))
}

/// `GetCompanyInfo`: returns company information like in vehicle var 43 or station var 43.
/// `owner` is the owner of the entity, and `l` its livery, or null to use the owner's default
/// livery.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the given or the company's livery"
)]
pub(crate) fn get_company_info(
    shared: &crate::services::Services,
    owner: crate::company_type::CompanyID,
    mut l: *const crate::livery::Livery,
) -> u32 {
    let pool = crate::company_base::CompanyPoolSource::company_pool(shared);
    if l.is_null() && crate::company_base::is_valid_id(&pool, owner) {
        l = crate::company::CompanyRef::get(&pool, owner)
            .livery(crate::livery::LiveryScheme::LS_DEFAULT)
            .cast_const();
    }
    u32::from(owner.base())
        | if crate::company_base::is_valid_ai_id(&pool, owner) {
            0x10000
        } else {
            0
        }
        | if l.is_null() {
            0
        } else {
            (u32::from(crate::raw_field::read_field!(l, colour1).to_underlying()) << 24)
                | (u32::from(crate::raw_field::read_field!(l, colour2).to_underlying()) << 28)
        }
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
        error_unknown_callback_result(grffile.grfid(), cbid, cb_res);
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
        error_unknown_callback_result(grffile.grfid(), cbid, cb_res);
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

/// An entry of `VariableGRFFileProps<Tkey>::spritegroups`, whose lookups and insert have one
/// definition for every key type: one vector of key and group, sorted by key and found by
/// lower bound.
pub(crate) trait VariableGRFFilePropsEntry: Copy {
    /// `Tkey`, the props' key type.
    type Key: Copy + Ord;
    /// The key.
    fn key(self) -> Self::Key;
    /// The sprite group.
    fn group(self) -> *const crate::newgrf_spritegroup::SpriteGroup;
    /// An entry of `key` and `group`.
    fn new(key: Self::Key, group: *const crate::newgrf_spritegroup::SpriteGroup) -> Self;
}

/// `VariableGRFFileProps::GetSpriteGroup`: the sprite group at the specified index, or null if
/// not present.
pub(crate) fn variable_props_get_sprite_group<E: VariableGRFFilePropsEntry>(
    spritegroups: &[E],
    index: E::Key,
) -> *const crate::newgrf_spritegroup::SpriteGroup {
    let it = spritegroups.partition_point(|entry| entry.key() < index);
    match spritegroups.get(it) {
        Some(entry) if entry.key() == index => entry.group(),
        _ => std::ptr::null(),
    }
}

/// `VariableGRFFileProps::SetSpriteGroup`: set the sprite group at the specified index.
pub(crate) fn variable_props_set_sprite_group<E: VariableGRFFilePropsEntry>(
    spritegroups: &mut Vec<E>,
    index: E::Key,
    spritegroup: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    let it = spritegroups.partition_point(|entry| entry.key() < index);
    if it == spritegroups.len() || spritegroups[it].key() != index {
        spritegroups.insert(it, E::new(index, spritegroup));
    } else {
        spritegroups[it] = E::new(index, spritegroup);
    }
}

/// `GRFFilePropsBase::SetGRFFile`: set the `NewGRF` file, and its grfid, associated with grf
/// props, through the props' `grffile` and `grfid` members, one field-sized store each.
///
/// # Safety
/// Both members are of live props nothing else borrows, and a non-null `grffile` is live.
#[expect(unsafe_code, reason = "field-sized stores to the caller's live props")]
pub(crate) unsafe fn set_grf_file(
    grffile_member: *mut *const crate::newgrf::GRFFile,
    grfid_member: *mut u32,
    grffile: *const crate::newgrf::GRFFile,
) {
    // SAFETY: The caller's contract.
    unsafe {
        grffile_member.write(grffile);
        grfid_member.write(if grffile.is_null() {
            0
        } else {
            std::ptr::addr_of!((*grffile).grfid).read()
        });
    }
}

/// `StandardSpriteGroup`: standard sprite groups.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StandardSpriteGroup(i32);
crate::enum_type::impl_underlying!(StandardSpriteGroup, i32; to_underlying);

impl StandardSpriteGroup {
    /// Default type used when no more-specific group matches.
    pub const Default: Self = Self(0);
    /// Used before an entity exists.
    pub const Purchase: Self = Self(1);
    /// `End`.
    pub const End: Self = Self(2);
}

/// `StandardGRFFileProps`, viewed in place: the GRF identity of an entity and its default
/// and purchase sprite groups.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct StandardProps {
    /// id defined by the grf file for this entity
    pub local_id: u16,
    /// grfid that introduced this entity.
    pub grfid: u32,
    /// grf file that introduced this entity
    pub grffile: *const std::ffi::c_void,
    /// The sprite groups, by `StandardSpriteGroup`.
    pub spritegroups: [*const crate::newgrf_spritegroup::SpriteGroup;
        StandardSpriteGroup::End.to_underlying().cast_unsigned() as usize],
}
impl StandardProps {
    /// `StandardGRFFileProps{}`.
    pub const DEFAULT: Self = Self {
        local_id: 0,
        grfid: 0,
        grffile: std::ptr::null(),
        spritegroups: [std::ptr::null();
            StandardSpriteGroup::End.to_underlying().cast_unsigned() as usize],
    };
    /// `GRFFilePropsBase::HasGrfFile`: test if this entity was introduced by `NewGRF`.
    #[must_use]
    pub fn has_grf_file(&self) -> bool {
        !self.grffile.is_null()
    }
    /// `GRFFilePropsBase::SetGRFFile`: set the `NewGRF` file, and its grfid, associated with
    /// grf props.
    #[expect(unsafe_code, reason = "the props' own members and the live file")]
    pub(crate) fn set_grf_file(&mut self, grffile: Option<crate::newgrf::GRFFileRef<'_>>) {
        // SAFETY: The members are this record's, and a file handle names a live file.
        unsafe {
            set_grf_file(
                (&raw mut self.grffile).cast(),
                &raw mut self.grfid,
                grffile.map_or(std::ptr::null(), crate::newgrf::GRFFileRef::as_ptr),
            );
        }
    }
    /// `StandardGRFFileProps::SetSpriteGroup`: set the sprite group of `index`.
    #[expect(
        clippy::cast_sign_loss,
        reason = "spritegroups[static_cast<size_t>(index)] of the enum class's int"
    )]
    pub(crate) fn set_sprite_group(
        &mut self,
        index: StandardSpriteGroup,
        spritegroup: *const crate::newgrf_spritegroup::SpriteGroup,
    ) {
        self.spritegroups[index.to_underlying() as usize] = spritegroup;
    }
    /// `StandardGRFFileProps::HasSpriteGroups`: check whether the entity has sprite groups.
    #[must_use]
    pub fn has_sprite_groups(&self) -> bool {
        !self.spritegroups[StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize]
            .is_null()
    }
    /// `StandardGRFFileProps::GetSpriteGroup(entity_exists)`: get the standard sprite group,
    /// the purchase group before the entity exists when there is one, otherwise the default.
    #[must_use]
    pub fn sprite_group(
        &self,
        entity_exists: bool,
    ) -> *const crate::newgrf_spritegroup::SpriteGroup {
        let purchase = if entity_exists {
            std::ptr::null()
        } else {
            self.spritegroups[StandardSpriteGroup::Purchase
                .to_underlying()
                .cast_unsigned() as usize]
        };
        if purchase.is_null() {
            self.spritegroups[StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize]
        } else {
            purchase
        }
    }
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
pub(crate) mod callback_tests {
    use crate::industrytype::NativeVec;
    use crate::language::testing::formatted;
    use crate::newgrf::{GRFFile, GRFFileRef};
    use crate::newgrf_callbacks::CallbackID;
    use crate::newgrf_config::{GRFBug, GRFBugs, GRFConfig};
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::strings_type::StringID;
    use crate::table::strings::{
        STR_NEWGRF_BROKEN, STR_NEWGRF_BROKEN_CAPACITY, STR_NEWGRF_BROKEN_POWERED_WAGON,
        STR_NEWGRF_BROKEN_VEHICLE_LENGTH, STR_NEWGRF_BUGGY,
        STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT,
    };

    /// Run `f` with the current config list holding one config of `grfid`, named by its
    /// file `grf-<grfid in hex>`, with `bugs`; the config's bugs after `f`.
    #[expect(unsafe_code, reason = "the test's own live config")]
    pub(crate) fn with_config(grfid: u32, bugs: GRFBugs, f: impl FnOnce()) -> GRFBugs {
        let list = crate::newgrf_config::grfconfig();
        crate::newgrf_config::clear_grf_config_list(list);
        let mut config = GRFConfig::new(NativeVec::from_vec(format!("grf-{grfid:x}").into_bytes()));
        config.ident.grfid = grfid;
        config.grf_bugs = bugs;
        let config = crate::newgrf_config::new_config(config);
        crate::newgrf_config::append_to_grf_config_list(list, config);
        install_report_strings();
        take();
        crate::debug::tests::take();
        f();
        // SAFETY: The config is live until the list is cleared below.
        let bugs = unsafe { (*config).grf_bugs };
        crate::newgrf_config::clear_grf_config_list(list);
        bugs
    }

    /// Give the strings of the reports of `ErrorUnknownCallbackResult` and
    /// `ShowNewGrfVehicleError` texts that print their parameters.
    pub(crate) fn install_report_strings() {
        use crate::control_codes::{SCC_ARG_INDEX, SCC_NUM, SCC_RAW_STRING_POINTER};
        use crate::language::testing::{code, install_strings};
        let result = [
            formatted(STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT.base(), &[]),
            code(SCC_ARG_INDEX),
            vec![1],
            code(SCC_NUM),
            b",".to_vec(),
            code(SCC_NUM),
        ];
        let named = |id: StringID| [formatted(id.base(), &[]), code(SCC_RAW_STRING_POINTER)];
        let engine = |id: StringID| {
            let text = [formatted(id.base(), &[]), code(SCC_ARG_INDEX), vec![1]];
            (id, [text.concat(), code(SCC_NUM)].concat())
        };
        install_strings(&[
            (STR_NEWGRF_BUGGY, named(STR_NEWGRF_BUGGY).concat()),
            (STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT, result.concat()),
            (STR_NEWGRF_BROKEN, named(STR_NEWGRF_BROKEN).concat()),
            engine(STR_NEWGRF_BROKEN_CAPACITY),
            engine(STR_NEWGRF_BROKEN_POWERED_WAGON),
            engine(STR_NEWGRF_BROKEN_VEHICLE_LENGTH),
        ]);
    }

    /// The callback and result that the second debug line of an `ErrorUnknownCallbackResult`
    /// report names; `None` for another message.
    pub(crate) fn report(message: &[u8]) -> Option<(u64, u64)> {
        let string = STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT.base();
        let prefix = crate::language::testing::formatted(string, &[]);
        let numbers = std::str::from_utf8(message.strip_prefix(prefix.as_slice())?).unwrap();
        let (cbid, res) = numbers.split_once(',').unwrap();
        Some((cbid.parse().unwrap(), res.parse().unwrap()))
    }

    /// The callback and result of each `ErrorUnknownCallbackResult` report, read from its
    /// second debug line.
    pub(crate) fn reports() -> Vec<(u64, u64)> {
        reports_and_vehicle_errors(STR_NEWGRF_BROKEN_CAPACITY).0
    }

    /// [`reports`], and the engine of each `ShowNewGrfVehicleError` report whose second part is
    /// this string, read from its second debug line.
    pub(crate) fn reports_and_vehicle_errors(part2: StringID) -> (Vec<(u64, u64)>, Vec<u64>) {
        take();
        let lines = crate::debug::tests::take();
        let engine = |message: &[u8]| {
            let engine = message.strip_prefix(formatted(part2.base(), &[]).as_slice())?;
            Some(std::str::from_utf8(engine).unwrap().parse().unwrap())
        };
        (
            lines.iter().filter_map(|line| report(&line.2)).collect(),
            lines.iter().filter_map(|line| engine(&line.2)).collect(),
        )
    }

    /// `GetErrorMessageFromLocationCallbackResult`: each standard result has its error; `0x401`
    /// and an unknown one take the caller's. A result below `0x400` names a text of the file, and
    /// `0x40F` takes the text's number from the first register and its parameters from the next.
    /// Only the local company's error is encoded.
    #[test]
    #[expect(unsafe_code, reason = "a handle over the test's own file record")]
    fn location_callback_results_choose_the_original_error() {
        use crate::newgrf_text::{AddGRFString, add_grf_string};
        use crate::newgrf_text_type::GRFStringID;
        use crate::services::{ByteSpan, CommandCost, CommandCostServices, Cost};
        use crate::strings_func::get_encoded_string_with_args;
        use crate::strings_type::StringID;
        use crate::strings_type::StringParameterData::Integer;
        use crate::table::strings as text;
        use std::cell::RefCell;

        thread_local! {
            static ENCODED: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
        }
        extern "C" fn set_encoded_message(_cost: *mut CommandCost, message: ByteSpan) {
            // SAFETY: The caller's message lives for the call.
            ENCODED.set(Some(unsafe { message.bytes() }.to_vec()));
        }
        extern "C" fn other_company() -> u8 {
            1
        }

        const GRFID: u32 = 0x603;
        let costs = CommandCostServices {
            set_encoded_message,
            ..crate::test_kit::FAKE_COMMAND_COSTS
        };
        // Each text prints one signed 32-bit number of the stack.
        let add = |stringid| {
            add_grf_string(&AddGRFString {
                grfid: GRFID,
                stringid,
                langid_to_add: 1,
                new_scheme: true,
                allow_newlines: false,
                text_to_add: b"\x7B",
                def_string: text::STR_UNDEFINED,
            })
        };
        let misc = add(GRFStringID::GRFSTR_MISC_GRF_TEXT + 5);
        let named = add(GRFStringID::from_base(0xD123));
        let default = text::STR_ERROR_SITE_UNSUITABLE;
        crate::company_func::set_current_company(crate::company_type::CompanyID::from_base(0));

        for local in [true, false] {
            let shared = crate::services::Services {
                local_company: if local {
                    crate::test_tables::const_default0
                } else {
                    other_company
                },
                ..crate::test_tables::SHARED
            };
            let mut record = GRFFile::new();
            record.grfid = GRFID;
            record.grf_version = 8;
            // SAFETY: `record` is live for the loop's body, and only the handle reaches it.
            let file = unsafe { GRFFileRef::of(&shared, &raw const record) };
            let check = |cb_res: u16, error: Option<StringID>, numbers: Option<&[i32]>| {
                ENCODED.set(None);
                let cost = crate::test_kit::FakeCost::new();
                super::get_error_message_from_location_callback_result(
                    Cost(cost.as_ptr(), &costs),
                    cb_res,
                    &[0xD123, -7, 9],
                    file,
                    default,
                );
                let state = cost.state();
                assert_eq!(state.failed.then_some(state.error), error, "{cb_res:#x}");
                let message = numbers.filter(|_| local).map(|numbers| {
                    let params: Vec<_> = numbers
                        .iter()
                        .map(|&n| Integer(i64::from(n).cast_unsigned()).into())
                        .collect();
                    get_encoded_string_with_args(error.unwrap(), &params)
                        .as_bytes()
                        .to_vec()
                });
                assert_eq!(ENCODED.take(), message, "{cb_res:#x}, local {local}");
            };
            check(0x005, Some(misc), Some(&[0xD123]));
            check(0x3FF, Some(text::STR_UNDEFINED), Some(&[]));
            check(0x400, None, None);
            for (cb_res, error) in [
                (0x401, default),
                (0x402, text::STR_ERROR_CAN_ONLY_BE_BUILT_IN_RAINFOREST),
                (0x403, text::STR_ERROR_CAN_ONLY_BE_BUILT_IN_DESERT),
                (0x404, text::STR_ERROR_CAN_ONLY_BE_BUILT_ABOVE_SNOW_LINE),
                (0x405, text::STR_ERROR_CAN_ONLY_BE_BUILT_BELOW_SNOW_LINE),
                (0x406, text::STR_ERROR_CAN_T_BUILD_ON_SEA),
                (0x407, text::STR_ERROR_CAN_T_BUILD_ON_CANAL),
                (0x408, text::STR_ERROR_CAN_T_BUILD_ON_RIVER),
                (0x409, default),
                (0x40E, default),
                (0x410, default),
                (0xFFFF, default),
            ] {
                check(cb_res, Some(error), None);
            }
            check(0x40F, Some(named), Some(&[-7]));
        }
    }

    /// `Convert8bitBooleanCallback`: a version-7 file reads only the result's low byte and
    /// reports nothing; a version-8 file takes 0 and 1 silently, and reports a larger result
    /// once, with the callback and the result, before reading it as true.
    /// `ConvertBooleanCallback` reads the whole result of a version-7 file and reports as the
    /// 8-bit form does for version 8.
    #[test]
    #[expect(unsafe_code, reason = "a handle over the test's own file record")]
    fn boolean_callbacks_follow_the_grf_version() {
        let shared = &crate::test_tables::SHARED;
        let callback = CallbackID::CBID_HOUSE_DESTRUCTION;
        let cbid = u64::from(callback.to_underlying());
        with_config(0x1234_5678, GRFBugs::EMPTY, || {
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
            assert_eq!(reports(), []);
            record.grf_version = 8;
            // SAFETY: As above.
            let file = unsafe { GRFFileRef::of(shared, &raw const record) };
            let convert = |cb_res| super::convert_8bit_boolean_callback(file, callback, cb_res);
            assert!(!convert(0));
            assert!(convert(1));
            assert_eq!(reports(), []);
            assert!(convert(2));
            assert!(!super::convert_boolean_callback(file, callback, 0));
            assert!(super::convert_boolean_callback(file, callback, 1));
            assert!(super::convert_boolean_callback(file, callback, 3));
            assert_eq!(reports(), [(cbid, 2), (cbid, 3)]);
        });
    }

    /// `ErrorUnknownCallbackResult` finds the config by its GRF ID and prints two debug lines,
    /// the config's name and the callback with its result, whatever the config's bugs. The
    /// error box shows only when `GRFBug::UnknownCbResult` is already set, as the original
    /// tests the bug rather than its absence; it shows the same two strings, encoded, as a
    /// critical message, and the bug stays set. With the bug clear no box shows and the bug
    /// stays clear.
    #[test]
    fn error_unknown_callback_result_shows_the_box_only_for_a_set_bug() {
        let callback = CallbackID::CBID_INDUSTRY_PROD_CHANGE_BUILD;
        let cbid = callback.to_underlying();
        let name = b"grf-a1b2c3d4".to_vec();
        let debug_lines = || {
            let lines: Vec<Vec<u8>> = crate::debug::tests::take()
                .into_iter()
                .map(|(category, level, message)| {
                    assert_eq!((category.as_str(), level), ("grf", 0));
                    message
                })
                .collect();
            lines
        };
        let expected_lines = [
            format!("S{}:grf-a1b2c3d4", STR_NEWGRF_BUGGY.base()).into_bytes(),
            format!(
                "S{}:{cbid},{}",
                STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT.base(),
                0x1FF
            )
            .into_bytes(),
        ];

        let mut clear = (Vec::new(), Vec::new());
        let bugs = with_config(0xA1B2_C3D4, GRFBugs::EMPTY, || {
            super::error_unknown_callback_result(0xA1B2_C3D4, callback, 0x1FF);
            clear = (take(), debug_lines());
        });
        assert!(!bugs.test(GRFBug::UnknownCbResult));
        assert!(
            !clear
                .0
                .iter()
                .any(|e| matches!(e, Effect::ShowErrorMessage { .. }))
        );
        assert_eq!(clear.1, expected_lines);

        let mut set = (Vec::new(), Vec::new());
        let bugs = with_config(
            0xA1B2_C3D4,
            GRFBugs::EMPTY.set(GRFBug::UnknownCbResult),
            || {
                super::error_unknown_callback_result(0xA1B2_C3D4, callback, 0x1FF);
                set = (take(), debug_lines());
            },
        );
        assert!(bugs.test(GRFBug::UnknownCbResult));
        let boxes: Vec<&Effect> = set
            .0
            .iter()
            .filter(|e| matches!(e, Effect::ShowErrorMessage { .. }))
            .collect();
        assert_eq!(
            boxes,
            [&Effect::ShowErrorMessage {
                summary_msg: encoded(STR_NEWGRF_BUGGY.base(), &[Param::S(&name)]),
                detailed_msg: encoded(
                    STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT.base(),
                    &[Param::E, Param::N(u64::from(cbid)), Param::N(0x1FF)]
                ),
                wl: crate::error::WarningLevel::WL_CRITICAL.to_underlying(),
                x: 0,
                y: 0,
                extra_msg: Vec::new(),
                company: crate::company_type::CompanyID::Invalid.base(),
            }]
        );
        assert_eq!(set.1, expected_lines);
    }
}

#[cfg(test)]
mod terrain_tests {
    use super::{TileContext, get_terrain_type};
    use crate::landscape_type::LandscapeType;
    use crate::map_func::fixture::TestMap;
    use crate::settings_type::settings_game;
    use crate::tile_type::{TileIndex, TileType};

    /// The tiles of the test, at (1 + i, 1) of an 8 by 8 map.
    const CLEAR_SNOW: u32 = 9;
    const CLEAR_THIN_SNOW: u32 = 10;
    const RAIL_SNOW: u32 = 11;
    const RAIL_HALF_SNOW: u32 = 12;
    const ROAD_SNOW: u32 = 13;
    const TREES_SNOW: u32 = 14;
    const TREES_THIN_SNOW: u32 = 17;
    const TREES_ROUGH_SNOW: u32 = 18;
    const TREES_SHORE: u32 = 19;
    const BRIDGE_SNOW: u32 = 20;
    const BRIDGE_BARE: u32 = 21;
    const HOUSE: u32 = 22;
    const WATER: u32 = 25;
    const RAIL_BARE: u32 = 26;

    /// The map: every tile at `height`, the test's tiles as their names say, `MP_VOID` at
    /// (0, 0) and every other tile bare `MP_CLEAR`.
    fn map(height: u8, landscape: LandscapeType, snow_line: u8) -> TestMap {
        let game_creation = &settings_game().game_creation;
        game_creation.landscape.set(landscape);
        game_creation.snow_line_height.set(snow_line);
        let mut map = TestMap::new(3, 3);
        for index in 0..64 {
            map.set_height(TileIndex::from_base(index), height);
        }
        let t = TileIndex::from_base;
        map.set_tile_type(t(0), TileType::MP_VOID);
        // A clear tile with snow (m3 bit 4) of density 2, and one of density 1.
        map.set_m3(t(CLEAR_SNOW), 16);
        map.set_m5(t(CLEAR_SNOW), 2);
        map.set_m3(t(CLEAR_THIN_SNOW), 16);
        map.set_m5(t(CLEAR_THIN_SNOW), 1);
        // Rail with snow (ground 12), with snow on its upper half tile only (14), and bare.
        for (tile, ground) in [(RAIL_SNOW, 12), (RAIL_HALF_SNOW, 14), (RAIL_BARE, 0)] {
            map.set_tile_type(t(tile), TileType::MP_RAILWAY);
            map.set_m4(t(tile), ground);
        }
        // A road on snow (m7 bit 5).
        map.set_tile_type(t(ROAD_SNOW), TileType::MP_ROAD);
        map.set_m7(t(ROAD_SNOW), 1 << 5);
        // Trees: ground in m2 bits 6 to 8, density in bits 4 and 5.
        for (tile, ground, density) in [
            (TREES_SNOW, 2, 2),
            (TREES_THIN_SNOW, 2, 1),
            (TREES_ROUGH_SNOW, 4, 3),
            (TREES_SHORE, 3, 3),
        ] {
            map.set_tile_type(t(tile), TileType::MP_TREES);
            map.set_m2(t(tile), ground << 6 | density << 4);
        }
        // Two flat bridge heads along X, one on snow (m7 bit 5).
        for tile in [BRIDGE_SNOW, BRIDGE_BARE] {
            map.set_tile_type(t(tile), TileType::MP_TUNNELBRIDGE);
            map.set_m5(t(tile), 0x80);
        }
        map.set_m7(t(BRIDGE_SNOW), 1 << 5);
        map.set_tile_type(t(HOUSE), TileType::MP_HOUSE);
        map.set_tile_type(t(WATER), TileType::MP_WATER);
        map
    }

    /// `GetTerrainType` of each test tile, in a context.
    fn terrain(map: &TestMap, context: TileContext) -> Vec<(u32, u32)> {
        map.with_world(|world| {
            [
                0,
                CLEAR_SNOW,
                CLEAR_THIN_SNOW,
                RAIL_SNOW,
                RAIL_HALF_SNOW,
                RAIL_BARE,
                ROAD_SNOW,
                TREES_SNOW,
                TREES_THIN_SNOW,
                TREES_ROUGH_SNOW,
                TREES_SHORE,
                BRIDGE_SNOW,
                BRIDGE_BARE,
                HOUSE,
                WATER,
                1,
            ]
            .into_iter()
            .map(|tile| {
                (
                    tile,
                    get_terrain_type(world, TileIndex::from_base(tile), context),
                )
            })
            .collect()
        })
    }

    /// The landscapes and the snow line of the tests.
    const SNOW_LINE: u8 = 2;

    /// `GetTerrainType` in arctic, at and below the snow line: outside world generation each
    /// tile type reads its own snow state (the clear and tree arms only from a density of 2,
    /// the rail arm's half tile snow only with `TCX_UPPER_HALFTILE`), while houses, void and
    /// water compare their height with the snow line, strictly above it; during world
    /// generation the clear, rail, road, tree and tunnel or bridge arms compare the height
    /// instead, except a bridge asked about `TCX_ON_BRIDGE`, which always compares the
    /// bridge's height, one above its flat head.
    #[test]
    fn get_terrain_type_reads_the_snow_state_at_the_snow_line() {
        let generating = crate::genworld::generating();

        // At the snow line: no height test answers snow, but a bridge one above it does.
        let at_line = map(2, LandscapeType::Arctic, SNOW_LINE);
        crate::genworld::set_generating(false);
        let snow = |tiles: &[u32]| -> Vec<(u32, u32)> {
            terrain(&at_line, TileContext::TCX_NORMAL)
                .into_iter()
                .map(|(tile, _)| (tile, if tiles.contains(&tile) { 4 } else { 0 }))
                .collect()
        };
        assert_eq!(
            terrain(&at_line, TileContext::TCX_NORMAL),
            snow(&[
                CLEAR_SNOW,
                RAIL_SNOW,
                ROAD_SNOW,
                TREES_SNOW,
                TREES_ROUGH_SNOW,
                BRIDGE_SNOW
            ])
        );
        assert_eq!(
            terrain(&at_line, TileContext::TCX_UPPER_HALFTILE),
            snow(&[
                CLEAR_SNOW,
                RAIL_SNOW,
                RAIL_HALF_SNOW,
                ROAD_SNOW,
                TREES_SNOW,
                TREES_ROUGH_SNOW,
                BRIDGE_SNOW
            ])
        );
        assert_eq!(
            terrain(&at_line, TileContext::TCX_ON_BRIDGE),
            snow(&[
                CLEAR_SNOW,
                RAIL_SNOW,
                ROAD_SNOW,
                TREES_SNOW,
                TREES_ROUGH_SNOW,
                BRIDGE_SNOW,
                BRIDGE_BARE
            ])
        );
        crate::genworld::set_generating(true);
        assert_eq!(terrain(&at_line, TileContext::TCX_NORMAL), snow(&[]));
        assert_eq!(
            terrain(&at_line, TileContext::TCX_ON_BRIDGE),
            snow(&[BRIDGE_SNOW, BRIDGE_BARE])
        );

        // Below the snow line, a bridge is not above it either.
        let below = map(1, LandscapeType::Arctic, SNOW_LINE);
        let all = terrain(&below, TileContext::TCX_ON_BRIDGE);
        assert!(all.iter().all(|&(_, terrain)| terrain == 0), "{all:?}");
        crate::genworld::set_generating(false);

        crate::genworld::set_generating(generating);
    }

    /// `GetTerrainType` in arctic above the snow line: the height tests answer snow, and the
    /// snow state is read only outside world generation.
    #[test]
    fn get_terrain_type_compares_heights_above_the_snow_line() {
        let generating = crate::genworld::generating();
        // Above the snow line: the height tests answer snow, and the snow state is read only
        // outside world generation.
        let above = map(3, LandscapeType::Arctic, SNOW_LINE);
        let snow_above = |tiles: &[u32]| -> Vec<(u32, u32)> {
            terrain(&above, TileContext::TCX_NORMAL)
                .into_iter()
                .map(|(tile, _)| (tile, if tiles.contains(&tile) { 4 } else { 0 }))
                .collect()
        };
        assert_eq!(
            terrain(&above, TileContext::TCX_NORMAL),
            snow_above(&[
                0,
                CLEAR_SNOW,
                RAIL_SNOW,
                ROAD_SNOW,
                TREES_SNOW,
                TREES_ROUGH_SNOW,
                BRIDGE_SNOW,
                HOUSE,
                WATER
            ])
        );
        crate::genworld::set_generating(true);
        assert!(
            terrain(&above, TileContext::TCX_NORMAL)
                .iter()
                .all(|&(_, terrain)| terrain == 4)
        );
        crate::genworld::set_generating(false);

        crate::genworld::set_generating(generating);
    }

    /// `GetTerrainType` in tropic answers the tile's tropic zone, and in temperate 0.
    #[test]
    fn get_terrain_type_answers_the_tropic_zone_or_nothing() {
        let generating = crate::genworld::generating();
        crate::genworld::set_generating(false);
        // Tropic answers the tropic zone of the tile's type byte; temperate answers 0.
        let mut tropic = map(3, LandscapeType::Tropic, SNOW_LINE);
        let tile_one = TileIndex::from_base(1);
        let tile_house = TileIndex::from_base(HOUSE);
        let kind_one = tropic.with_world(|w| w.types.r#type(tile_one).expect("tile 1"));
        let kind_house = tropic.with_world(|w| w.types.r#type(tile_house).expect("house tile"));
        tropic.set_kind(tile_one, kind_one | 1);
        tropic.set_kind(tile_house, kind_house | 2);
        let zones: Vec<(u32, u32)> = terrain(&tropic, TileContext::TCX_NORMAL)
            .into_iter()
            .filter(|&(_, terrain)| terrain != 0)
            .collect();
        assert_eq!(zones, [(HOUSE, 2), (1, 1)]);
        let temperate = map(3, LandscapeType::Temperate, SNOW_LINE);
        assert!(
            terrain(&temperate, TileContext::TCX_NORMAL)
                .iter()
                .all(|&(_, terrain)| terrain == 0)
        );
        crate::genworld::set_generating(generating);
        crate::genworld::set_generating(generating);
    }
}

#[cfg(test)]
mod tests {
    use super::get_nearby_tile;
    use crate::direction_type::Axis;
    use crate::map_func::World;
    use crate::tile_type::{TileIndex, TileType};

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
    fn get_nearby_tile_matches_the_original() {
        crate::map_func::fixture::install(6, 4096, 4096, false, |base, extended| {
            // A rail station (type 0) with graphics 0, axis X.
            base[1300].r#type = TileType::MP_STATION.to_underlying() << 4;
            // A rail waypoint (type 7) with graphics 1, axis Y.
            base[1950].r#type = TileType::MP_STATION.to_underlying() << 4;
            base[1950].m5 = 1;
            extended[1950].m6 = 7 << 3;
        });
        let shared = crate::services::fixture();
        let world = World::new(&shared);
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
