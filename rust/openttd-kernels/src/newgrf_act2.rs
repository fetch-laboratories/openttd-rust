/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act2.cpp`: `NewGRF` Action 0x02 handler.
//!
//! The sprite groups stay C++ pool items with virtual tables, so Rust builds them through
//! [`Services`]: one leaf per constructor, member or container operation of the original,
//! until their storage moves (#1192). The members the sprite-group table already reads are
//! written through [`newgrf_spritegroup`]'s typed accessors. A group's `NewGRFSpriteLayout` is
//! the Rust record of `newgrf_commons.rs`, which the readers here fill in place.
//!
//! # Contract
//!
//! The loader runs Action 2 under the game-state mutex, with `_cur_gps` naming a live file.
//! A group or layout a leaf returns is live for the rest of the action. The address of a
//! vector element (`emplace_back`, `seq[i]`, `registers[i]`) is used only until that vector's
//! next growth, and every member is written by a field-sized store through its address; a
//! layout is borrowed only for one `Allocate` or `AllocateRegisters`, so no Rust reference
//! outlives a store or aliases C++ storage. `_cached_callback_groups` is borrowed only between
//! leaf calls that do not reach it.
use crate::bitmath_func::{clr_bit, gb, has_bit, has_exactly_one_bit, sb, set_bit};
use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::is_valid_cargo_type;
use crate::debug::grf_msg;
use crate::game_state::GameState;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS,
};
use crate::math::is_inside_mm;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_commons::{NewGRFSpriteLayout, TLR_MAX_VAR10, TileLayoutFlags};
use crate::newgrf_internal::MAX_SPRITEGROUP;
use crate::newgrf_loading::{
    GrfProcessingState, Services as LoadingServices, cur_gps, cur_grffile, disable_grf,
};
use crate::industrytype::NativeVec;
use crate::newgrf_spritegroup::{
    self, CallbackResultSpriteGroup, DeterministicSpriteGroup, DeterministicSpriteGroupAdjust,
    DeterministicSpriteGroupAdjustOperation, DeterministicSpriteGroupAdjustType,
    DeterministicSpriteGroupRange, DeterministicSpriteGroupResult, DeterministicSpriteGroupSize,
    IndustryProductionSpriteGroup, ProductionGroup, RandomizedSpriteGroup,
    RandomizedSpriteGroupCompareMode, RealSpriteGroup, ResultSpriteGroup, SpriteGroup,
    SpriteGroupID, SpriteGroupRecord, TileLayoutSpriteGroup, VarSpriteGroupScope,
};
use crate::services_assert;
use crate::services_assert::native_assert;
use crate::sprites::{
    PAL_NONE, PALETTE_MODIFIER_COLOUR, PALETTE_MODIFIER_TRANSPARENT, SPR_IMG_QUERY,
    SPRITE_MODIFIER_CUSTOM_SPRITE, SPRITE_MODIFIER_OPAQUE, SPRITE_WIDTH,
};
use crate::table::strings::{
    STR_NEWGRF_ERROR_INDPROD_CALLBACK, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT,
};
use std::ptr;

/// `assert(T::CanAllocateItem()); new T(...)`: a new group of kind `T`, whose value `init`
/// builds from its header.
///
/// # Safety
/// The module's contract.
#[allow(unsafe_code, reason = "the sprite-group pool's allocation")]
unsafe fn new_group<T: SpriteGroupRecord>(
    s: &LoadingServices,
    init: impl FnOnce(SpriteGroup) -> T,
) -> *mut T {
    native_assert!(newgrf_spritegroup::can_allocate_item(1));
    // SAFETY: The caller's contract.
    unsafe { newgrf_spritegroup::allocate_group(s.shared(), init) }
}

/// `vector.emplace_back(value)`: the new element's address, used until the vector next grows.
///
/// # Safety
/// `vector` is a live group's member, of which no reference is live.
#[allow(unsafe_code, reason = "a push to a live group's vector")]
unsafe fn emplace_back<T>(vector: *mut NativeVec<T>, value: T) -> *mut T {
    // SAFETY: The caller's contract; the borrow ends with the push.
    unsafe {
        let vector = &mut *vector;
        vector.push(value);
        vector.as_mut_ptr().add(vector.len() - 1)
    }
}

#[cfg(test)]
mod evidence_tests;

/// Explicit "failure" result.
const GROUPID_CALLBACK_FAILED: u16 = 0x7FFF;
/// Return calculated result from `VarAction2`.
const GROUPID_CALCULATED_RESULT: u16 = 0x7FFE;

/// `MapSpriteMappingRecolour`: map the colour modifiers of `TTDPatch` to those that Open is
/// using. `grf_sprite` is the structure being modified.
#[allow(unsafe_code, reason = "stores to the caller's live PalSpriteID")]
pub(crate) fn map_sprite_mapping_recolour(grf_sprite: *mut PalSpriteID) {
    // SAFETY: The module's contract: `grf_sprite` is a live `PalSpriteID`, and each access
    // below is a field-sized load or store.
    unsafe {
        let sprite = ptr::addr_of_mut!((*grf_sprite).sprite);
        let pal = ptr::addr_of_mut!((*grf_sprite).pal);
        if has_bit(pal.read(), 14) {
            let mut value = pal.read();
            clr_bit(&mut value, 14);
            pal.write(value);
            let mut value = sprite.read();
            set_bit(&mut value, SPRITE_MODIFIER_OPAQUE);
            sprite.write(value);
        }

        if has_bit(sprite.read(), 14) {
            let mut value = sprite.read();
            clr_bit(&mut value, 14);
            sprite.write(value);
            let mut value = sprite.read();
            set_bit(&mut value, PALETTE_MODIFIER_TRANSPARENT);
            sprite.write(value);
        }

        if has_bit(sprite.read(), 15) {
            let mut value = sprite.read();
            clr_bit(&mut value, 15);
            sprite.write(value);
            let mut value = sprite.read();
            set_bit(&mut value, PALETTE_MODIFIER_COLOUR);
            sprite.write(value);
        }
    }
}

/// The addresses of a `PalSpriteID`'s `sprite` and `pal`, through which
/// `ReadSpriteLayoutSprite` stores each member by field.
struct PalSpriteFields {
    /// `&grf_sprite->sprite`.
    sprite: *mut SpriteID,
    /// `&grf_sprite->pal`.
    pal: *mut PaletteID,
}

/// `ReadSpriteLayoutSprite`'s parameters after the reader.
pub(crate) struct ReadSpriteLayoutSprite<'a> {
    /// Whether to read `TileLayoutFlags`.
    pub(crate) read_flags: bool,
    /// Set to true, if palette bit 15 means 'not from action 1'.
    pub(crate) invert_action1_flag: bool,
    /// Whether to use currently referenceable action 1 sets.
    pub(crate) use_cur_spritesets: bool,
    /// `GrfSpecFeature` to use spritesets from.
    pub(crate) feature: GrfSpecFeature,
    /// Read sprite and palette.
    pub(crate) grf_sprite: *mut PalSpriteID,
    /// Optionally returns the number of sprites in the spriteset of the sprite. (0 if no
    /// spritset)
    pub(crate) max_sprite_offset: Option<&'a mut u16>,
    /// Optionally returns the number of sprites in the spriteset of the palette. (0 if no
    /// spritset)
    pub(crate) max_palette_offset: Option<&'a mut u16>,
}

/// `ReadSpriteLayoutSprite`: read a sprite and a palette from the GRF and convert them into a
/// format suitable to `OpenTTD`. Returns the read `TileLayoutFlags`.
#[allow(unsafe_code, reason = "stores to the caller's live PalSpriteID")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "(TileLayoutFlags)buf.ReadWord(), and GetNumEnts's uint stored to uint16_t"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, ReadSpriteLayoutSprite (newgrf/newgrf_act2.cpp)"
)]
pub(crate) fn read_sprite_layout_sprite(
    buf: &mut ByteReader,
    args: ReadSpriteLayoutSprite<'_>,
) -> Result<TileLayoutFlags, OTTDByteReaderSignal> {
    let ReadSpriteLayoutSprite {
        read_flags,
        invert_action1_flag,
        use_cur_spritesets,
        feature,
        grf_sprite,
        max_sprite_offset,
        max_palette_offset,
    } = args;
    // SAFETY: The module's contract: `grf_sprite` is a live `PalSpriteID`, and each access
    // below is a field-sized load or store through its members' addresses.
    unsafe {
        let pal_sprite = grf_sprite;
        let grf_sprite = PalSpriteFields {
            sprite: ptr::addr_of_mut!((*pal_sprite).sprite),
            pal: ptr::addr_of_mut!((*pal_sprite).pal),
        };
        grf_sprite.sprite.write(SpriteID::from(buf.read_word()?));
        grf_sprite.pal.write(u32::from(buf.read_word()?));
        let flags = if read_flags {
            TileLayoutFlags::from_underlying(buf.read_word()? as u8)
        } else {
            TileLayoutFlags::TLF_NOTHING
        };

        map_sprite_mapping_recolour(pal_sprite);

        let custom_sprite = has_bit(grf_sprite.pal.read(), 15) != invert_action1_flag;
        let mut pal = grf_sprite.pal.read();
        clr_bit(&mut pal, 15);
        grf_sprite.pal.write(pal);
        if custom_sprite {
            // Use sprite from Action 1
            let index = gb(grf_sprite.sprite.read(), 0, 14);
            if use_cur_spritesets
                && (!GrfProcessingState::is_valid_sprite_set(feature, index)
                    || GrfProcessingState::get_num_ents(feature, index) == 0)
            {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutSprite: Spritelayout uses undefined custom spriteset {}",
                    index
                );
                grf_sprite.sprite.write(SPR_IMG_QUERY);
                grf_sprite.pal.write(PAL_NONE);
            } else {
                let sprite = if use_cur_spritesets {
                    GrfProcessingState::get_sprite(feature, index)
                } else {
                    index
                };
                if let Some(max_sprite_offset) = max_sprite_offset {
                    *max_sprite_offset = if use_cur_spritesets {
                        GrfProcessingState::get_num_ents(feature, index) as u16
                    } else {
                        u16::MAX
                    };
                }
                let mut value = grf_sprite.sprite.read();
                sb(&mut value, 0, SPRITE_WIDTH, sprite);
                grf_sprite.sprite.write(value);
                let mut value = grf_sprite.sprite.read();
                set_bit(&mut value, SPRITE_MODIFIER_CUSTOM_SPRITE);
                grf_sprite.sprite.write(value);
            }
        } else if (flags & TileLayoutFlags::TLF_SPRITE_VAR10) != TileLayoutFlags::TLF_NOTHING
            && (flags & TileLayoutFlags::TLF_SPRITE_REG_FLAGS) == TileLayoutFlags::TLF_NOTHING
        {
            grf_msg!(
                1,
                "ReadSpriteLayoutSprite: Spritelayout specifies var10 value for non-action-1 sprite"
            );
            disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
            return Ok(flags);
        }

        if (flags & TileLayoutFlags::TLF_CUSTOM_PALETTE) != TileLayoutFlags::TLF_NOTHING {
            // Use palette from Action 1
            let index = gb(grf_sprite.pal.read(), 0, 14);
            if use_cur_spritesets
                && (!GrfProcessingState::is_valid_sprite_set(feature, index)
                    || GrfProcessingState::get_num_ents(feature, index) == 0)
            {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutSprite: Spritelayout uses undefined custom spriteset {} for 'palette'",
                    index
                );
                grf_sprite.pal.write(PAL_NONE);
            } else {
                let sprite = if use_cur_spritesets {
                    GrfProcessingState::get_sprite(feature, index)
                } else {
                    index
                };
                if let Some(max_palette_offset) = max_palette_offset {
                    *max_palette_offset = if use_cur_spritesets {
                        GrfProcessingState::get_num_ents(feature, index) as u16
                    } else {
                        u16::MAX
                    };
                }
                let mut value = grf_sprite.pal.read();
                sb(&mut value, 0, SPRITE_WIDTH, sprite);
                grf_sprite.pal.write(value);
                let mut value = grf_sprite.pal.read();
                set_bit(&mut value, SPRITE_MODIFIER_CUSTOM_SPRITE);
                grf_sprite.pal.write(value);
            }
        } else if (flags & TileLayoutFlags::TLF_PALETTE_VAR10) != TileLayoutFlags::TLF_NOTHING
            && (flags & TileLayoutFlags::TLF_PALETTE_REG_FLAGS) == TileLayoutFlags::TLF_NOTHING
        {
            grf_msg!(
                1,
                "ReadSpriteLayoutRegisters: Spritelayout specifies var10 value for non-action-1 palette"
            );
            disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
            return Ok(flags);
        }

        Ok(flags)
    }
}

/// `ReadSpriteLayoutRegisters`: preprocess the `TileLayoutFlags` and read register modifiers
/// from the GRF. `flags` are the `TileLayoutFlags` to process, `is_parent` whether the sprite
/// is a parentsprite with a bounding box, `dts` the sprite layout to insert data into and
/// `index` the sprite index to process; 0 for ground sprite.
#[allow(unsafe_code, reason = "stores to a live layout's register element")]
fn read_sprite_layout_registers(
    buf: &mut ByteReader,
    flags: TileLayoutFlags,
    is_parent: bool,
    dts: *mut NewGRFSpriteLayout,
    index: u32,
) -> Result<(), OTTDByteReaderSignal> {
    if (flags & TileLayoutFlags::TLF_DRAWING_FLAGS) == TileLayoutFlags::TLF_NOTHING {
        return Ok(());
    }

    // SAFETY: The module's contract: `dts` is a live layout, and `regs` is its element until
    // the vector next grows, which nothing below does. Each access is a field-sized store.
    unsafe {
        if (*dts).registers.is_empty() {
            (*dts).allocate_registers();
        }
        let regs = (*dts).registers.as_mut_ptr().add(index as usize);
        (*regs).flags = flags & TileLayoutFlags::TLF_DRAWING_FLAGS;

        if (flags & TileLayoutFlags::TLF_DODRAW) != TileLayoutFlags::TLF_NOTHING {
            (*regs).dodraw = buf.read_byte()?;
        }
        if (flags & TileLayoutFlags::TLF_SPRITE) != TileLayoutFlags::TLF_NOTHING {
            (*regs).sprite = buf.read_byte()?;
        }
        if (flags & TileLayoutFlags::TLF_PALETTE) != TileLayoutFlags::TLF_NOTHING {
            (*regs).palette = buf.read_byte()?;
        }

        if is_parent {
            if (flags & TileLayoutFlags::TLF_BB_XY_OFFSET) != TileLayoutFlags::TLF_NOTHING {
                (*regs).delta[0] = buf.read_byte()?;
                (*regs).delta[1] = buf.read_byte()?;
            }
            if (flags & TileLayoutFlags::TLF_BB_Z_OFFSET) != TileLayoutFlags::TLF_NOTHING {
                (*regs).delta[2] = buf.read_byte()?;
            }
        } else {
            if (flags & TileLayoutFlags::TLF_CHILD_X_OFFSET) != TileLayoutFlags::TLF_NOTHING {
                (*regs).delta[0] = buf.read_byte()?;
            }
            if (flags & TileLayoutFlags::TLF_CHILD_Y_OFFSET) != TileLayoutFlags::TLF_NOTHING {
                (*regs).delta[1] = buf.read_byte()?;
            }
        }

        if (flags & TileLayoutFlags::TLF_SPRITE_VAR10) != TileLayoutFlags::TLF_NOTHING {
            (*regs).sprite_var10 = buf.read_byte()?;
            if u32::from((*regs).sprite_var10) > TLR_MAX_VAR10 {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutRegisters: Spritelayout specifies var10 ({}) exceeding the maximal allowed value {}",
                    (*regs).sprite_var10,
                    TLR_MAX_VAR10
                );
                disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
                return Ok(());
            }
        }

        if (flags & TileLayoutFlags::TLF_PALETTE_VAR10) != TileLayoutFlags::TLF_NOTHING {
            (*regs).palette_var10 = buf.read_byte()?;
            if u32::from((*regs).palette_var10) > TLR_MAX_VAR10 {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutRegisters: Spritelayout specifies var10 ({}) exceeding the maximal allowed value {}",
                    (*regs).palette_var10,
                    TLR_MAX_VAR10
                );
                disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
                return Ok(());
            }
        }
    }
    Ok(())
}

/// `ReadSpriteLayout`'s parameters after the reader.
#[derive(Clone, Copy)]
pub(crate) struct ReadSpriteLayout {
    /// Number of building sprites to read.
    pub(crate) num_building_sprites: u32,
    /// Whether to use currently referenceable action 1 sets.
    pub(crate) use_cur_spritesets: bool,
    /// `GrfSpecFeature` to use spritesets from.
    pub(crate) feature: GrfSpecFeature,
    /// Whether the spritelayout may specify var10 values for resolving multiple action-1-2-3
    /// chains.
    pub(crate) allow_var10: bool,
    /// Whether bounding boxes have no Z offset.
    pub(crate) no_z_position: bool,
    /// Layout container to output into.
    pub(crate) dts: *mut NewGRFSpriteLayout,
}

/// `ReadSpriteLayout`: read a spritelayout from the GRF. Returns true on error (GRF was
/// disabled).
#[allow(
    unsafe_code,
    reason = "stores to a live layout's members and elements, and reads of `_cur_gps`"
)]
#[allow(
    clippy::cast_possible_wrap,
    reason = "seq->origin's int8_t members stored from buf.ReadByte()"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, ReadSpriteLayout (newgrf/newgrf_act2.cpp)"
)]
pub(crate) fn read_sprite_layout(
    buf: &mut ByteReader,
    args: ReadSpriteLayout,
) -> Result<bool, OTTDByteReaderSignal> {
    let ReadSpriteLayout {
        mut num_building_sprites,
        use_cur_spritesets,
        feature,
        allow_var10,
        no_z_position,
        dts,
    } = args;
    let has_flags = has_bit(num_building_sprites, 6);
    clr_bit(&mut num_building_sprites, 6);
    let mut valid_flags = TileLayoutFlags::TLF_KNOWN_FLAGS;
    if !allow_var10 {
        valid_flags &= !TileLayoutFlags::TLF_VAR10_FLAGS;
    }
    // SAFETY: The module's contract: `dts` is a live layout, `ground` and
    // `consistent_max_offset` are its members, and `seq` and `regs` its elements until the
    // vectors next grow, which only `Allocate` and `AllocateRegisters` do. Each access is a
    // field-sized load or store, and `_cur_gps` is read by field.
    unsafe {
        (*dts).allocate(num_building_sprites); // allocate before reading groundsprite flags
        let consistent_max_offset = ptr::addr_of_mut!((*dts).consistent_max_offset);

        let mut max_sprite_offset = vec![0u16; num_building_sprites as usize + 1];
        let mut max_palette_offset = vec![0u16; num_building_sprites as usize + 1];

        // Groundsprite
        let mut flags = read_sprite_layout_sprite(
            buf,
            ReadSpriteLayoutSprite {
                read_flags: has_flags,
                invert_action1_flag: false,
                use_cur_spritesets,
                feature,
                grf_sprite: ptr::addr_of_mut!((*dts).ground),
                max_sprite_offset: Some(&mut max_sprite_offset[0]),
                max_palette_offset: Some(&mut max_palette_offset[0]),
            },
        )?;
        if (*cur_gps()).skip_sprites < 0 {
            return Ok(true);
        }

        let invalid = flags & !(valid_flags & !TileLayoutFlags::TLF_NON_GROUND_FLAGS);
        if invalid != TileLayoutFlags::TLF_NOTHING {
            grf_msg!(
                1,
                "ReadSpriteLayout: Spritelayout uses invalid flag 0x{:X} for ground sprite",
                invalid.to_underlying()
            );
            disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
            return Ok(true);
        }

        read_sprite_layout_registers(buf, flags, false, dts, 0)?;
        if (*cur_gps()).skip_sprites < 0 {
            return Ok(true);
        }

        for i in 0..num_building_sprites {
            let seq = (*dts).seq.as_mut_ptr().add(i as usize);

            flags = read_sprite_layout_sprite(
                buf,
                ReadSpriteLayoutSprite {
                    read_flags: has_flags,
                    invert_action1_flag: false,
                    use_cur_spritesets,
                    feature,
                    grf_sprite: ptr::addr_of_mut!((*seq).image),
                    max_sprite_offset: Some(&mut max_sprite_offset[i as usize + 1]),
                    max_palette_offset: Some(&mut max_palette_offset[i as usize + 1]),
                },
            )?;
            if (*cur_gps()).skip_sprites < 0 {
                return Ok(true);
            }

            if (flags & !valid_flags) != TileLayoutFlags::TLF_NOTHING {
                grf_msg!(
                    1,
                    "ReadSpriteLayout: Spritelayout uses unknown flag 0x{:X}",
                    (flags & !valid_flags).to_underlying()
                );
                disable_grf(STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT, None);
                return Ok(true);
            }

            (*seq).origin.x = buf.read_byte()? as i8;
            (*seq).origin.y = buf.read_byte()? as i8;

            if !no_z_position {
                (*seq).origin.z = buf.read_byte()? as i8;
            }

            if (*seq).is_parent_sprite() {
                (*seq).extent.x = buf.read_byte()?;
                (*seq).extent.y = buf.read_byte()?;
                (*seq).extent.z = buf.read_byte()?;
            }

            read_sprite_layout_registers(buf, flags, (*seq).is_parent_sprite(), dts, i + 1)?;
            if (*cur_gps()).skip_sprites < 0 {
                return Ok(true);
            }
        }

        // Check if the number of sprites per spriteset is consistent
        let mut is_consistent = true;
        *consistent_max_offset = 0;
        for i in 0..=num_building_sprites as usize {
            if max_sprite_offset[i] > 0 {
                if *consistent_max_offset == 0 {
                    *consistent_max_offset = u32::from(max_sprite_offset[i]);
                } else if *consistent_max_offset != u32::from(max_sprite_offset[i]) {
                    is_consistent = false;
                    break;
                }
            }
            if max_palette_offset[i] > 0 {
                if *consistent_max_offset == 0 {
                    *consistent_max_offset = u32::from(max_palette_offset[i]);
                } else if *consistent_max_offset != u32::from(max_palette_offset[i]) {
                    is_consistent = false;
                    break;
                }
            }
        }

        // When the Action1 sets are unknown, everything should be 0 (no spriteset usage) or
        // UINT16_MAX (some spriteset usage)
        native_assert!(
            use_cur_spritesets
                || (is_consistent
                    && (*consistent_max_offset == 0
                        || *consistent_max_offset == u32::from(u16::MAX)))
        );

        if !is_consistent || !(*dts).registers.is_empty() {
            *consistent_max_offset = 0;
            if (*dts).registers.is_empty() {
                (*dts).allocate_registers();
            }

            for i in 0..=num_building_sprites {
                let regs = (*dts).registers.as_mut_ptr().add(i as usize);
                (*regs).max_sprite_offset = max_sprite_offset[i as usize];
                (*regs).max_palette_offset = max_palette_offset[i as usize];
            }
        }
    }

    Ok(false)
}

/// A cached callback result: its value and its group's index.
type CachedCallback = (u16, SpriteGroupID);

/// `_cached_callback_groups`: sorted list of cached callback result spritegroups.
static CACHED_CALLBACK_GROUPS: GameState<Vec<CachedCallback>> = GameState::new(Vec::new());

/// `ResetCallbacks`.
#[allow(
    unsafe_code,
    reason = "borrows the serialized loader's static for one operation"
)]
pub(crate) fn reset_callbacks(r#final: bool) {
    // SAFETY: The module's contract: the game-state mutex serializes the loader; the borrow
    // ends with the operation.
    unsafe { (*CACHED_CALLBACK_GROUPS.get()).clear() };
    if r#final {
        // SAFETY: As above.
        unsafe { (*CACHED_CALLBACK_GROUPS.get()).shrink_to_fit() };
    }
}

/// `GetCallbackResultGroup`.
#[allow(
    unsafe_code,
    reason = "the pool's constructor and lookup leaves, and the serialized loader's static"
)]
fn get_callback_result_group(s: &LoadingServices, mut value: u16) -> *const SpriteGroup {
    // Old style callback results (only valid for version < 8) have the highest byte 0xFF to
    // signify it is a callback result.
    // New style ones only have the highest bit set (allows 15-bit results, instead of just 8)
    if cur_grffile(s).grf_version() < 8 && gb(u32::from(value), 8, 8) == 0xFF {
        value &= !0xFF00;
    } else {
        value &= !0x8000;
    }

    // Find position for value within the cached callback list.
    // SAFETY: The module's contract: the game-state mutex serializes the loader; the borrow
    // ends before the leaf calls below.
    let (it, found) = unsafe {
        let groups = &*CACHED_CALLBACK_GROUPS.get();
        let it = groups.partition_point(|entry| entry.0 < value);
        (it, groups.get(it).copied())
    };
    if let Some((first, second)) = found
        && first == value
    {
        return newgrf_spritegroup::get(second);
    }

    // Result value is not present, so make it and add to cache.
    // SAFETY: The module's contract.
    let group = unsafe {
        new_group(s, |base| CallbackResultSpriteGroup {
            base,
            result: value,
        })
    };
    // SAFETY: The module's contract: the new group is live.
    let index = unsafe { (*group).base.index };
    // SAFETY: As above; no borrow of the static is live across the leaves.
    unsafe { (*CACHED_CALLBACK_GROUPS.get()).insert(it, (value, index)) };
    group.cast()
}

/// `GetGroupFromGroupID`: helper function to either create a callback or link to a
/// previously defined spritegroup.
#[allow(unsafe_code, reason = "reads of `_cur_gps`")]
fn get_group_from_group_id(
    s: &LoadingServices,
    setid: u8,
    r#type: u8,
    groupid: u16,
) -> *const SpriteGroup {
    if has_bit(groupid, 15) {
        return get_callback_result_group(s, groupid);
    }
    if groupid == GROUPID_CALLBACK_FAILED {
        return ptr::null();
    }

    // SAFETY: The module's contract; each read ends with its expression.
    if u32::from(groupid) > MAX_SPRITEGROUP
        || unsafe { (*cur_gps()).spritegroups[usize::from(groupid)] }.is_null()
    {
        grf_msg!(
            1,
            "GetGroupFromGroupID(0x{:02X}:0x{:02X}): Groupid 0x{:04X} does not exist, leaving empty",
            setid,
            r#type,
            groupid
        );
        return ptr::null();
    }

    // SAFETY: As above.
    unsafe { (*cur_gps()).spritegroups[usize::from(groupid)] }
}

/// `CreateGroupFromGroupID`: helper function to either create a callback or a result sprite
/// group. `feature` is the `GrfSpecFeature` to define the spritegroup for, `setid` and `type`
/// the set ID and type of the Action 2 being parsed (only for debug output), and `spriteid`
/// the raw value from the GRF for the new spritegroup, which describes either the return
/// value or the referenced spritegroup. Returns the created spritegroup.
#[allow(unsafe_code, reason = "a read of `_cur_gps` and a pool constructor")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "ResultSpriteGroup(SpriteID, uint8_t num_sprites) takes the uint num_sprites"
)]
fn create_group_from_group_id(
    s: &LoadingServices,
    feature: GrfSpecFeature,
    setid: u8,
    r#type: u8,
    spriteid: u16,
) -> *const SpriteGroup {
    if has_bit(spriteid, 15) {
        return get_callback_result_group(s, spriteid);
    }

    if !GrfProcessingState::is_valid_sprite_set(feature, u32::from(spriteid)) {
        grf_msg!(
            1,
            "CreateGroupFromGroupID(0x{:02X}:0x{:02X}): Sprite set {} invalid",
            setid,
            r#type,
            spriteid
        );
        return ptr::null();
    }

    let spriteset_start = GrfProcessingState::get_sprite(feature, u32::from(spriteid));
    let num_sprites = GrfProcessingState::get_num_ents(feature, u32::from(spriteid));

    // Ensure that the sprites are loeded
    // SAFETY: The module's contract; the read ends with the expression.
    native_assert!(spriteset_start.wrapping_add(num_sprites) <= unsafe { (*cur_gps()).spriteid });

    // SAFETY: The module's contract.
    unsafe {
        new_group(s, |base| ResultSpriteGroup {
            base,
            num_sprites: num_sprites as u8,
            sprite: spriteset_start,
        })
    }
    .cast()
}

/// `NewSpriteGroup`: Action 0x02.
#[allow(
    unsafe_code,
    reason = "stores to live groups' members and elements, and `_cur_gps`"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one original body, NewSpriteGroup (newgrf/newgrf_act2.cpp)"
)]
#[allow(clippy::if_not_else, reason = "the original's branch order")]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the uint8_t stores of GB(type/varadjust/triggers, ...), (int16_t)buf.ReadWord() and the uint8_t INDUSTRY_ORIGINAL_NUM_* counts"
)]
pub(crate) fn new_sprite_group(
    s: &LoadingServices,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <02> <feature> <set-id> <type/num-entries> <feature-specific-data...>
    //
    // B feature       see action 1
    // B set-id        ID of this particular definition
    // B type/num-entries
    //                 if 80 or greater, this is a randomized or variational
    //                 list definition, see below
    //                 otherwise it specifies a number of entries, the exact
    //                 meaning depends on the feature
    // V feature-specific-data (huge mess, don't even look it up --pasky)
    let mut act_group: *const SpriteGroup = ptr::null();

    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
    if feature >= GrfSpecFeature::GSF_END {
        grf_msg!(
            1,
            "NewSpriteGroup: Unsupported feature 0x{:02X}, skipping",
            feature.to_underlying()
        );
        return Ok(());
    }

    let setid = buf.read_byte()?;
    let r#type = buf.read_byte()?;

    // Sprite Groups are created here but they are allocated from a pool, so
    // we do not need to delete anything if there is an exception from the
    // ByteReader.

    // SAFETY: The module's contract: each group is live, each element address is used before
    // its vector next grows, each access is a field-sized load or store, and `_cur_gps` is
    // read and written by field.
    unsafe {
        match r#type {
            // Deterministic Sprite Group
            0x81 // Self scope, byte
            | 0x82 // Parent scope, byte
            | 0x85 // Self scope, word
            | 0x86 // Parent scope, word
            | 0x89 // Self scope, dword
            | 0x8A // Parent scope, dword
            => {
                let group = new_group(s, DeterministicSpriteGroup::new);
                (*group).base.nfo_line = (*cur_gps()).nfo_line;
                act_group = group.cast();
                (*group).var_scope = if has_bit(r#type, 1) {
                    VarSpriteGroupScope::VSG_SCOPE_PARENT
                } else {
                    VarSpriteGroupScope::VSG_SCOPE_SELF
                };

                let varsize: u8 = match gb(u32::from(r#type), 2, 2) {
                    0 => {
                        (*group).size = DeterministicSpriteGroupSize::DSG_SIZE_BYTE;
                        1
                    }
                    1 => {
                        (*group).size = DeterministicSpriteGroupSize::DSG_SIZE_WORD;
                        2
                    }
                    2 => {
                        (*group).size = DeterministicSpriteGroupSize::DSG_SIZE_DWORD;
                        4
                    }
                    _ => services_assert::not_reached(),
                };

                // Loop through the var adjusts. Unfortunately we don't know how many we have
                // from the outset, so we shall have to keep reallocing.
                loop {
                    let adjust = emplace_back(
                        &raw mut (*group).adjusts,
                        DeterministicSpriteGroupAdjust::DEFAULT,
                    );

                    // The first var adjust doesn't have an operation specified, so we set it to add.
                    (*adjust).operation = if (*group).adjusts.len() == 1 {
                        DeterministicSpriteGroupAdjustOperation::DSGA_OP_ADD
                    } else {
                        DeterministicSpriteGroupAdjustOperation::from_underlying(buf.read_byte()?)
                    };
                    (*adjust).variable = buf.read_byte()?;
                    if (*adjust).variable == 0x7E {
                        // Link subroutine group
                        (*adjust).subroutine =
                            get_group_from_group_id(s, setid, r#type, u16::from(buf.read_byte()?));
                    } else {
                        (*adjust).parameter =
                            if is_inside_mm(usize::from((*adjust).variable), 0x60, 0x80) {
                                buf.read_byte()?
                            } else {
                                0
                            };
                    }

                    let varadjust = buf.read_byte()?;
                    (*adjust).shift_num = gb(u32::from(varadjust), 0, 5) as u8;
                    (*adjust).r#type =
                        DeterministicSpriteGroupAdjustType::from_underlying(gb(u32::from(varadjust), 6, 2) as u8);
                    (*adjust).and_mask = buf.read_var_size(varsize)?;

                    if (*adjust).r#type != DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE {
                        (*adjust).add_val = buf.read_var_size(varsize)?;
                        (*adjust).divmod_val = buf.read_var_size(varsize)?;
                        if (*adjust).divmod_val == 0 {
                            (*adjust).divmod_val = 1; // Ensure that divide by zero cannot occur
                        }
                    } else {
                        (*adjust).add_val = 0;
                        (*adjust).divmod_val = 0;
                    }

                    // Continue reading var adjusts while bit 5 is set.
                    if !has_bit(varadjust, 5) {
                        break;
                    }
                }

                let mut ranges = vec![
                    DeterministicSpriteGroupRange {
                        result: DeterministicSpriteGroupResult {
                            calculated_result: false,
                            group: ptr::null(),
                        },
                        low: 0,
                        high: 0,
                    };
                    usize::from(buf.read_byte()?)
                ];
                for range in &mut ranges {
                    let groupid = buf.read_word()?;
                    if groupid == GROUPID_CALCULATED_RESULT {
                        range.result.calculated_result = true;
                    } else {
                        range.result.group = get_group_from_group_id(s, setid, r#type, groupid);
                    }
                    range.low = buf.read_var_size(varsize)?;
                    range.high = buf.read_var_size(varsize)?;
                }

                let default_result = &raw mut (*group).default_result;
                let defgroupid = buf.read_word()?;
                if defgroupid == GROUPID_CALCULATED_RESULT {
                    (*default_result).calculated_result = true;
                } else {
                    (*default_result).group = get_group_from_group_id(s, setid, r#type, defgroupid);
                }
                // 'calculated_result' makes no sense for the 'error' case. Use callback failure
                // (nullptr) instead
                (*group).error_group = if ranges.is_empty() {
                    (*default_result).group
                } else {
                    ranges[0].result.group
                };
                // nvar == 0 is a special case:
                // - set "default_result" to "calculated_result".
                // - the old value specifies the "error_group".
                if ranges.is_empty() {
                    (*default_result).calculated_result = true;
                    (*default_result).group = ptr::null();
                }

                // Sort ranges ascending. When ranges overlap, this may required clamping or
                // splitting them
                let mut bounds: Vec<u32> = Vec::with_capacity(ranges.len());
                for range in &ranges {
                    bounds.push(range.low);
                    if range.high != u32::MAX {
                        bounds.push(range.high + 1);
                    }
                }
                bounds.sort_unstable();
                bounds.dedup();

                let mut target: Vec<DeterministicSpriteGroupResult> =
                    Vec::with_capacity(bounds.len());
                for &bound in &bounds {
                    let mut t = *default_result;
                    for range in &ranges {
                        if range.low <= bound && bound <= range.high {
                            t = range.result;
                            break;
                        }
                    }
                    target.push(t);
                }
                native_assert!(target.len() == bounds.len());

                let mut j = 0;
                while j < bounds.len() {
                    if target[j] != *default_result {
                        let r = emplace_back(
                            &raw mut (*group).ranges,
                            DeterministicSpriteGroupRange::DEFAULT,
                        );
                        (*r).result = target[j];
                        (*r).low = bounds[j];
                        while j < bounds.len() && target[j] == (*r).result {
                            j += 1;
                        }
                        (*r).high = if j < bounds.len() {
                            bounds[j] - 1
                        } else {
                            u32::MAX
                        };
                    } else {
                        j += 1;
                    }
                }
            }

            // Randomized Sprite Group
            0x80 // Self scope
            | 0x83 // Parent scope
            | 0x84 // Relative scope
            => {
                let group = new_group(s, RandomizedSpriteGroup::new);
                (*group).base.nfo_line = (*cur_gps()).nfo_line;
                act_group = group.cast();
                (*group).var_scope = if has_bit(r#type, 1) {
                    VarSpriteGroupScope::VSG_SCOPE_PARENT
                } else {
                    VarSpriteGroupScope::VSG_SCOPE_SELF
                };

                if has_bit(r#type, 2) {
                    if feature <= GrfSpecFeature::GSF_AIRCRAFT {
                        (*group).var_scope = VarSpriteGroupScope::VSG_SCOPE_RELATIVE;
                    }
                    (*group).count = buf.read_byte()?;
                }

                let triggers = buf.read_byte()?;
                (*group).triggers = gb(u32::from(triggers), 0, 7) as u8;
                (*group).cmp_mode = if has_bit(triggers, 7) {
                    RandomizedSpriteGroupCompareMode::RSG_CMP_ALL
                } else {
                    RandomizedSpriteGroupCompareMode::RSG_CMP_ANY
                };
                (*group).lowest_randbit = buf.read_byte()?;

                let num_groups = buf.read_byte()?;
                if !has_exactly_one_bit(num_groups) {
                    grf_msg!(
                        1,
                        "NewSpriteGroup: Random Action 2 nrand should be power of 2"
                    );
                }

                (*group).groups.reserve(usize::from(num_groups));
                for _ in 0..num_groups {
                    let result = get_group_from_group_id(s, setid, r#type, buf.read_word()?);
                    (*group).groups.push(result);
                }
            }

            // Neither a variable or randomized sprite group... must be a real group
            _ => {
                if r#type >= 0x80 {
                    grf_msg!(
                        0,
                        "NewSpriteGroup: Reserved group type 0x{:02X}, skipping",
                        r#type
                    );
                    return Ok(());
                }

                match feature {
                    GrfSpecFeature::GSF_TRAINS
                    | GrfSpecFeature::GSF_ROADVEHICLES
                    | GrfSpecFeature::GSF_SHIPS
                    | GrfSpecFeature::GSF_AIRCRAFT
                    | GrfSpecFeature::GSF_STATIONS
                    | GrfSpecFeature::GSF_CANALS
                    | GrfSpecFeature::GSF_CARGOES
                    | GrfSpecFeature::GSF_AIRPORTS
                    | GrfSpecFeature::GSF_RAILTYPES
                    | GrfSpecFeature::GSF_ROADTYPES
                    | GrfSpecFeature::GSF_TRAMTYPES
                    | GrfSpecFeature::GSF_BADGES => 'real: {
                        let num_loaded = r#type;
                        let num_loading = buf.read_byte()?;

                        if !GrfProcessingState::has_valid_sprite_sets(feature) {
                            grf_msg!(0, "NewSpriteGroup: No sprite set to work on! Skipping");
                            return Ok(());
                        }

                        grf_msg!(
                            6,
                            "NewSpriteGroup: New SpriteGroup 0x{:02X}, {} loaded, {} loading",
                            setid,
                            num_loaded,
                            num_loading
                        );

                        if u32::from(num_loaded) + u32::from(num_loading) == 0 {
                            grf_msg!(
                                1,
                                "NewSpriteGroup: no result, skipping invalid RealSpriteGroup"
                            );
                            break 'real;
                        }

                        if u32::from(num_loaded) + u32::from(num_loading) == 1 {
                            // Avoid creating 'Real' sprite group if only one option.
                            let spriteid = buf.read_word()?;
                            act_group =
                                create_group_from_group_id(s, feature, setid, r#type, spriteid);
                            grf_msg!(
                                8,
                                "NewSpriteGroup: one result, skipping RealSpriteGroup = subset {}",
                                spriteid
                            );
                            break 'real;
                        }

                        let mut loaded: Vec<u16> = Vec::with_capacity(usize::from(num_loaded));
                        for i in 0..usize::from(num_loaded) {
                            loaded.push(buf.read_word()?);
                            grf_msg!(
                                8,
                                "NewSpriteGroup: + rg->loaded[{}]  = subset {}",
                                i,
                                loaded[i]
                            );
                        }

                        let mut loading: Vec<u16> = Vec::with_capacity(usize::from(num_loading));
                        for i in 0..usize::from(num_loading) {
                            loading.push(buf.read_word()?);
                            grf_msg!(
                                8,
                                "NewSpriteGroup: + rg->loading[{}] = subset {}",
                                i,
                                loading[i]
                            );
                        }

                        let loaded_same =
                            !loaded.is_empty() && loaded.windows(2).all(|p| p[0] == p[1]);
                        let loading_same =
                            !loading.is_empty() && loading.windows(2).all(|p| p[0] == p[1]);
                        if loaded_same && loading_same && loaded[0] == loading[0] {
                            // Both lists only contain the same value, so don't create 'Real'
                            // sprite group
                            act_group =
                                create_group_from_group_id(s, feature, setid, r#type, loaded[0]);
                            grf_msg!(
                                8,
                                "NewSpriteGroup: same result, skipping RealSpriteGroup = subset {}",
                                loaded[0]
                            );
                            break 'real;
                        }

                        let group = new_group(s, RealSpriteGroup::new);
                        (*group).base.nfo_line = (*cur_gps()).nfo_line;
                        act_group = group.cast();

                        if loaded_same && loaded.len() > 1 {
                            loaded.truncate(1);
                        }
                        (*group).loaded.reserve(loaded.len());
                        for &spriteid in &loaded {
                            let t = create_group_from_group_id(s, feature, setid, r#type, spriteid);
                            (*group).loaded.push(t);
                        }

                        if loading_same && loading.len() > 1 {
                            loading.truncate(1);
                        }
                        (*group).loading.reserve(loading.len());
                        for &spriteid in &loading {
                            let t = create_group_from_group_id(s, feature, setid, r#type, spriteid);
                            (*group).loading.push(t);
                        }
                    }

                    GrfSpecFeature::GSF_HOUSES
                    | GrfSpecFeature::GSF_AIRPORTTILES
                    | GrfSpecFeature::GSF_OBJECTS
                    | GrfSpecFeature::GSF_INDUSTRYTILES
                    | GrfSpecFeature::GSF_ROADSTOPS => {
                        let num_building_sprites = r#type.max(1);

                        let group = new_group(s, TileLayoutSpriteGroup::new);
                        (*group).base.nfo_line = (*cur_gps()).nfo_line;
                        act_group = group.cast();

                        // On error, bail out immediately. Temporary GRF data was already freed
                        if read_sprite_layout(
                            buf,
                            ReadSpriteLayout {
                                num_building_sprites: u32::from(num_building_sprites),
                                use_cur_spritesets: true,
                                feature,
                                allow_var10: false,
                                no_z_position: r#type == 0,
                                dts: &raw mut (*group).dts,
                            },
                        )? {
                            return Ok(());
                        }
                    }

                    GrfSpecFeature::GSF_INDUSTRIES => 'production: {
                        if r#type > 2 {
                            grf_msg!(
                                1,
                                "NewSpriteGroup: Unsupported industry production version {}, skipping",
                                r#type
                            );
                            break 'production;
                        }

                        let group = new_group(s, IndustryProductionSpriteGroup::new);
                        (*group).base.nfo_line = (*cur_gps()).nfo_line;
                        act_group = group.cast();
                        let production = ProductionGroup::new(group.cast());
                        production.set_version(r#type);
                        // `std::size(group->subtract_input)` and `std::size(group->add_output)`
                        // are the arrays' declared sizes, `INDUSTRY_NUM_INPUTS` and
                        // `INDUSTRY_NUM_OUTPUTS`.
                        if r#type == 0 {
                            production.set_num_input(INDUSTRY_ORIGINAL_NUM_INPUTS as u8);
                            for i in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                                production.set_subtract_input(i, buf.read_word()? as i16); // signed
                            }
                            production.set_num_output(INDUSTRY_ORIGINAL_NUM_OUTPUTS as u8);
                            for i in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
                                production.set_add_output(i, buf.read_word()?); // unsigned
                            }
                            production.set_again(buf.read_byte()?);
                        } else if r#type == 1 {
                            production.set_num_input(INDUSTRY_ORIGINAL_NUM_INPUTS as u8);
                            for i in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                                production.set_subtract_input(i, i16::from(buf.read_byte()?));
                            }
                            production.set_num_output(INDUSTRY_ORIGINAL_NUM_OUTPUTS as u8);
                            for i in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
                                production.set_add_output(i, u16::from(buf.read_byte()?));
                            }
                            production.set_again(buf.read_byte()?);
                        } else if r#type == 2 {
                            production.set_num_input(buf.read_byte()?);
                            if production.num_input() > INDUSTRY_NUM_INPUTS {
                                let error =
                                    disable_grf(STR_NEWGRF_ERROR_INDPROD_CALLBACK, None);
                                let data = b"too many inputs (max 16)";
                                crate::newgrf_config::set_error_data(error, data.as_ref());
                                return Ok(());
                            }
                            for i in 0..production.num_input() {
                                let rawcargo = buf.read_byte()?;
                                let cargo = get_cargo_translation(rawcargo, cur_grffile(s), false);
                                if !is_valid_cargo_type(cargo) {
                                    // The mapped cargo is invalid. This is permitted at this point,
                                    // as long as the result is not used. Mark it invalid so this
                                    // can be tested later.
                                    production.set_version(0xFF);
                                } else if (0..i).any(|j| production.cargo_input(j) == cargo) {
                                    let error =
                                        disable_grf(STR_NEWGRF_ERROR_INDPROD_CALLBACK, None);
                                    let data = b"duplicate input cargo";
                                    crate::newgrf_config::set_error_data(error, data.as_ref());
                                    return Ok(());
                                }
                                production.set_cargo_input(i, cargo);
                                production.set_subtract_input(i, i16::from(buf.read_byte()?));
                            }
                            production.set_num_output(buf.read_byte()?);
                            if production.num_output() > INDUSTRY_NUM_OUTPUTS {
                                let error =
                                    disable_grf(STR_NEWGRF_ERROR_INDPROD_CALLBACK, None);
                                let data = b"too many outputs (max 16)";
                                crate::newgrf_config::set_error_data(error, data.as_ref());
                                return Ok(());
                            }
                            for i in 0..production.num_output() {
                                let rawcargo = buf.read_byte()?;
                                let cargo = get_cargo_translation(rawcargo, cur_grffile(s), false);
                                if !is_valid_cargo_type(cargo) {
                                    // Mark this result as invalid to use
                                    production.set_version(0xFF);
                                } else if (0..i).any(|j| production.cargo_output(j) == cargo) {
                                    let error =
                                        disable_grf(STR_NEWGRF_ERROR_INDPROD_CALLBACK, None);
                                    let data = b"duplicate output cargo";
                                    crate::newgrf_config::set_error_data(error, data.as_ref());
                                    return Ok(());
                                }
                                production.set_cargo_output(i, cargo);
                                production.set_add_output(i, u16::from(buf.read_byte()?));
                            }
                            production.set_again(buf.read_byte()?);
                        } else {
                            services_assert::not_reached();
                        }
                    }

                    // Loading of Tile Layout and Production Callback groups would happen here
                    _ => grf_msg!(
                        1,
                        "NewSpriteGroup: Unsupported feature 0x{:02X}, skipping",
                        feature.to_underlying()
                    ),
                }
            }
        }

        (*cur_gps()).spritegroups[usize::from(setid)] = act_group;
    }
    Ok(())
}
