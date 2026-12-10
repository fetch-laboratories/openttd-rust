/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Whole Action2 construction. Native nodes and final payload vectors stay pooled; only
//! temporary algorithms and the process-wide callback interner are Rust-owned. The game-state
//! mutex serializes calls. Scalar storage aliases are used without creating references across
//! callbacks, and vector element addresses expire at the next mutation of that vector.
//! Checked reads return errors after dropping local vectors; no exception crosses Rust.
//! Native allocation/diagnostic leaves are noexcept; allocation failure and Rust panic abort.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::missing_safety_doc,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::if_not_else, // Preserve the original branch order.
)]
use crate::bitmath_func::{clr_bit, gb, has_bit, has_exactly_one_bit, sb, set_bit};
use crate::debug::grf_msg;
use crate::game_state::GameState;
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS,
};
use crate::math::is_inside_mm;
use crate::newgrf::{
    GSF_AIRCRAFT, GSF_AIRPORTS, GSF_AIRPORTTILES, GSF_BADGES, GSF_CANALS, GSF_CARGOES, GSF_END,
    GSF_HOUSES, GSF_INDUSTRIES, GSF_INDUSTRYTILES, GSF_OBJECTS, GSF_RAILTYPES, GSF_ROADSTOPS,
    GSF_ROADTYPES, GSF_ROADVEHICLES, GSF_SHIPS, GSF_STATIONS, GSF_TRAINS, GSF_TRAMTYPES,
    GrfSpecFeature,
};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal, Read};
use crate::newgrf_commons::{
    TLF_BB_XY_OFFSET, TLF_BB_Z_OFFSET, TLF_CHILD_X_OFFSET, TLF_CHILD_Y_OFFSET, TLF_CUSTOM_PALETTE,
    TLF_DODRAW, TLF_DRAWING_FLAGS, TLF_KNOWN_FLAGS, TLF_NON_GROUND_FLAGS, TLF_NOTHING, TLF_PALETTE,
    TLF_PALETTE_REG_FLAGS, TLF_PALETTE_VAR10, TLF_SPRITE, TLF_SPRITE_REG_FLAGS, TLF_SPRITE_VAR10,
    TLF_VAR10_FLAGS, TLR_MAX_VAR10,
};
use crate::newgrf_layout::{DrawTileSeqStruct, NewGRFSpriteLayout, PalSpriteID};
use crate::newgrf_loading::{self as loading, GrfProcessingState, Services as LoadingServices};
use crate::newgrf_spritegroup::{
    DSG_SIZE_BYTE, DSG_SIZE_DWORD, DSG_SIZE_WORD, DSGA_OP_ADD, DSGA_TYPE_NONE,
    DeterministicSpriteGroupRange, DeterministicSpriteGroupResult, RSG_CMP_ALL, RSG_CMP_ANY,
    VSG_SCOPE_PARENT, VSG_SCOPE_RELATIVE, VSG_SCOPE_SELF,
};
/// A sprite group, opaque to the loader.
type Handle = *const c_void;
use crate::cargo_type::CargoType;
use crate::sprites::{
    PAL_NONE, PALETTE_MODIFIER_COLOUR, PALETTE_MODIFIER_TRANSPARENT, SPR_IMG_QUERY,
    SPRITE_MODIFIER_CUSTOM_SPRITE, SPRITE_MODIFIER_OPAQUE, SPRITE_WIDTH,
};
use crate::table::strings::{
    STR_NEWGRF_ERROR_INDPROD_CALLBACK, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT,
};
use std::{ffi::c_void, ptr};
#[repr(C)]
pub struct PalSpriteStorage {
    sprite: *mut u32,
    pal: *mut u32,
}
#[repr(C)]
pub struct LayoutRegisters {
    pub flags: u8,
    pub dodraw: u8,
    pub sprite: u8,
    pub palette: u8,
    pub max_sprite_offset: u16,
    pub max_palette_offset: u16,
    pub delta: [u8; 3],
    pub sprite_var10: u8,
    pub palette_var10: u8,
}
#[repr(C)]
pub struct AdjustStorage {
    operation: *mut u8,
    kind: *mut u8,
    variable: *mut u8,
    parameter: *mut u8,
    shift_num: *mut u8,
    and_mask: *mut u32,
    add_val: *mut u32,
    divmod_val: *mut u32,
    subroutine: *mut Handle,
}
#[repr(C)]
pub struct RandomStorage {
    scope: *mut u8,
    compare: *mut u8,
    triggers: *mut u8,
    count: *mut u8,
    lowest_bit: *mut u8,
}
#[repr(C)]
pub struct ProductionStorage {
    version: *mut u8,
    num_input: *mut u8,
    subtract_input: *mut i16,
    cargo_input: *mut u8,
    num_output: *mut u8,
    add_output: *mut u16,
    cargo_output: *mut u8,
    again: *mut u8,
}
#[repr(C)]
pub struct LayoutStorage {
    pub(crate) ground: *mut PalSpriteID,
    pub(crate) consistent_max_offset: *mut u32,
}
#[repr(C)]
pub struct SequenceStorage {
    pub(crate) image: *mut PalSpriteID,
    pub(crate) x: *mut i8,
    pub(crate) y: *mut i8,
    pub(crate) z: *mut i8,
    pub(crate) extent_x: *mut u8,
    pub(crate) extent_y: *mut u8,
    pub(crate) extent_z: *mut u8,
}
#[repr(C)]
pub struct Services {
    pal_sprite_storage: unsafe extern "C" fn(*mut PalSpriteID) -> PalSpriteStorage,
    callback_new: unsafe extern "C" fn(u16) -> Handle,
    group_index: unsafe extern "C" fn(Handle) -> u32,
    group_get: unsafe extern "C" fn(u32) -> Handle,
    result_new: unsafe extern "C" fn(u32, u8) -> Handle,
    assert_loaded: unsafe extern "C" fn(u32, u32),
    deterministic_new: unsafe extern "C" fn(u32, u8, u8) -> Handle,
    random_new: unsafe extern "C" fn(u32) -> Handle,
    real_new: unsafe extern "C" fn(u32) -> Handle,
    layout_new: unsafe extern "C" fn(u32) -> Handle,
    production_new: unsafe extern "C" fn(u32) -> Handle,
    adjust_begin: unsafe extern "C" fn(Handle) -> AdjustStorage,
    deterministic_default: unsafe extern "C" fn(Handle, DeterministicSpriteGroupResult),
    deterministic_error: unsafe extern "C" fn(Handle, Handle),
    range_append: unsafe extern "C" fn(Handle, DeterministicSpriteGroupRange),
    random_storage: unsafe extern "C" fn(Handle) -> RandomStorage,
    random_reserve: unsafe extern "C" fn(Handle, usize),
    random_append: unsafe extern "C" fn(Handle, Handle),
    loaded_reserve: unsafe extern "C" fn(Handle, usize),
    loaded_append: unsafe extern "C" fn(Handle, Handle),
    loading_reserve: unsafe extern "C" fn(Handle, usize),
    loading_append: unsafe extern "C" fn(Handle, Handle),
    production_storage: unsafe extern "C" fn(Handle) -> ProductionStorage,
    group_layout: unsafe extern "C" fn(Handle) -> *mut NewGRFSpriteLayout,
    layout_allocate: unsafe extern "C" fn(*mut NewGRFSpriteLayout, u32),
    pub(crate) layout_storage: unsafe extern "C" fn(*mut NewGRFSpriteLayout) -> LayoutStorage,
    layout_sequence: unsafe extern "C" fn(*mut NewGRFSpriteLayout, u32) -> *mut DrawTileSeqStruct,
    pub(crate) sequence_storage: unsafe extern "C" fn(*mut DrawTileSeqStruct) -> SequenceStorage,
    is_parent: unsafe extern "C" fn(*const DrawTileSeqStruct) -> bool,
    has_registers: unsafe extern "C" fn(*const NewGRFSpriteLayout) -> bool,
    allocate_registers: unsafe extern "C" fn(*mut NewGRFSpriteLayout),
    registers: unsafe extern "C" fn(*mut NewGRFSpriteLayout, u32) -> *mut LayoutRegisters,
    assert_offsets: unsafe extern "C" fn(bool, bool, u32),
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAdjustStorage" ["act2"] => AdjustStorage { operation, kind, variable, parameter, shift_num, and_mask, add_val, divmod_val, subroutine };
    "OpenTTDRandomStorage" ["act2"] => RandomStorage { scope, compare, triggers, count, lowest_bit };
    "OpenTTDProductionStorage" ["act2"] => ProductionStorage { version, num_input, subtract_input, cargo_input, num_output, add_output, cargo_output, again };
    "OpenTTDLayoutStorage" ["act2"] => LayoutStorage { ground, consistent_max_offset };
    "OpenTTDSequenceStorage" ["act2"] => SequenceStorage { image, x, y, z, extent_x, extent_y, extent_z };
    "OpenTTDPalSpriteStorage" ["act2"] => PalSpriteStorage { sprite, pal };
    "OpenTTDLayoutRegisters" ["act2"] => LayoutRegisters { flags, dodraw, sprite, palette, max_sprite_offset, max_palette_offset, delta, sprite_var10, palette_var10 };
    "OpenTTDAction2Services" ["act2"] => Services { pal_sprite_storage, callback_new, group_index, group_get, result_new, assert_loaded, deterministic_new, random_new, real_new, layout_new, production_new, adjust_begin, deterministic_default, deterministic_error, range_append, random_storage, random_reserve, random_append, loaded_reserve, loaded_append, loading_reserve, loading_append, production_storage, group_layout, layout_allocate, layout_storage, layout_sequence, sequence_storage, is_parent, has_registers, allocate_registers, registers, assert_offsets };
}

const GROUPID_CALLBACK_FAILED: u16 = 0x7FFF;
#[cfg(test)]
mod evidence_tests;

const GROUPID_CALCULATED_RESULT: u16 = 0x7FFE;
static CALLBACKS: GameState<Vec<(u16, u32)>> = GameState::new(Vec::new());

/// `ResetCallbacks`.
pub(crate) fn reset_callbacks(r#final: bool) {
    // SAFETY: The game-state mutex serializes the loader; the borrow ends with the body.
    let cache = unsafe { &mut *CALLBACKS.get() };
    cache.clear();
    if r#final {
        cache.shrink_to_fit();
    }
}
unsafe fn callback(s: &Services, l: &LoadingServices, mut value: u16) -> Handle {
    unsafe {
        let file = (*loading::cur_gps()).grffile;
        if ((*(*l.global).shared).grf_file_version)(file.cast()) < 8
            && gb(u32::from(value), 8, 8) == 0xFF
        {
            value &= !0xFF00;
        } else {
            value &= !0x8000;
        }
        let position = (*CALLBACKS.get()).partition_point(|entry| entry.0 < value);
        let cached = (&*CALLBACKS.get()).get(position).copied();
        if let Some((key, index)) = cached
            && key == value
        {
            return (s.group_get)(index);
        }
        let group = (s.callback_new)(value);
        let index = (s.group_index)(group);
        (*CALLBACKS.get()).insert(position, (value, index));
        group
    }
}
unsafe fn group_ref(s: &Services, l: &LoadingServices, setid: u8, kind: u8, id: u16) -> Handle {
    unsafe {
        if has_bit(id, 15) {
            return callback(s, l, id);
        }
        if id == GROUPID_CALLBACK_FAILED {
            return ptr::null();
        }
        let group = if u32::from(id) <= crate::newgrf_internal::MAX_SPRITEGROUP {
            (*loading::cur_gps()).spritegroups[usize::from(id)].cast::<c_void>()
        } else {
            ptr::null()
        };
        if group.is_null() {
            grf_msg!(
                1,
                "GetGroupFromGroupID(0x{:02X}:0x{:02X}): Groupid 0x{:04X} does not exist, leaving empty",
                setid,
                kind,
                id
            );
        }
        group
    }
}
unsafe fn create_group(
    s: &Services,
    l: &LoadingServices,
    feature: u8,
    setid: u8,
    kind: u8,
    id: u16,
) -> Handle {
    unsafe {
        if has_bit(id, 15) {
            return callback(s, l, id);
        }
        if !GrfProcessingState::is_valid_sprite_set(GrfSpecFeature(feature), u32::from(id)) {
            grf_msg!(
                1,
                "CreateGroupFromGroupID(0x{:02X}:0x{:02X}): Sprite set {} invalid",
                setid,
                kind,
                id
            );
            return ptr::null();
        }
        let start = GrfProcessingState::get_sprite(GrfSpecFeature(feature), u32::from(id));
        let count = GrfProcessingState::get_num_ents(GrfSpecFeature(feature), u32::from(id));
        (s.assert_loaded)(start.wrapping_add(count), (*loading::cur_gps()).spriteid);
        (s.result_new)(start, count as u8)
    }
}
fn result(group: Handle) -> DeterministicSpriteGroupResult {
    DeterministicSpriteGroupResult {
        calculated_result: false,
        group: group.cast(),
    }
}
unsafe fn read_result(
    s: &Services,
    l: &LoadingServices,
    setid: u8,
    kind: u8,
    id: u16,
) -> DeterministicSpriteGroupResult {
    if id == GROUPID_CALCULATED_RESULT {
        DeterministicSpriteGroupResult {
            calculated_result: true,
            group: ptr::null(),
        }
    } else {
        result(unsafe { group_ref(s, l, setid, kind, id) })
    }
}
unsafe fn deterministic<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    setid: u8,
    kind: u8,
    line: u32,
) -> Result<Handle, OTTDByteReaderSignal> {
    unsafe {
        let scope = if has_bit(kind, 1) {
            VSG_SCOPE_PARENT
        } else {
            VSG_SCOPE_SELF
        };
        let (size, varsize) = match gb(u32::from(kind), 2, 2) {
            0 => (DSG_SIZE_BYTE, 1),
            1 => (DSG_SIZE_WORD, 2),
            _ => (DSG_SIZE_DWORD, 4),
        };
        let group = (s.deterministic_new)(line, scope, size);
        let mut first = true;
        loop {
            let a = (s.adjust_begin)(group);
            *a.operation = if first { DSGA_OP_ADD } else { b.read_byte()? };
            first = false;
            let variable = b.read_byte()?;
            *a.variable = variable;
            if variable == 0x7E {
                *a.subroutine = group_ref(s, l, setid, kind, u16::from(b.read_byte()?));
            } else {
                *a.parameter = if is_inside_mm(usize::from(variable), 0x60, 0x80) {
                    b.read_byte()?
                } else {
                    0
                };
            }
            let varadjust = b.read_byte()?;
            *a.shift_num = gb(u32::from(varadjust), 0, 5) as u8;
            let adjust_type = gb(u32::from(varadjust), 6, 2) as u8;
            *a.kind = adjust_type;
            *a.and_mask = b.read_var_size(varsize)?;
            if adjust_type != DSGA_TYPE_NONE {
                *a.add_val = b.read_var_size(varsize)?;
                let divisor = b.read_var_size(varsize)?;
                *a.divmod_val = if divisor == 0 { 1 } else { divisor };
            } else {
                *a.add_val = 0;
                *a.divmod_val = 0;
            }
            if !has_bit(varadjust, 5) {
                break;
            }
        }
        let count = b.read_byte()?;
        let mut ranges = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let r = read_result(s, l, setid, kind, b.read_word()?);
            let low = b.read_var_size(varsize)?;
            let high = b.read_var_size(varsize)?;
            ranges.push(DeterministicSpriteGroupRange {
                result: r,
                low,
                high,
            });
        }
        let mut default = read_result(s, l, setid, kind, b.read_word()?);
        (s.deterministic_default)(group, default);
        (s.deterministic_error)(
            group,
            ranges
                .first()
                .map_or(default.group, |r| r.result.group)
                .cast(),
        );
        if ranges.is_empty() {
            default = DeterministicSpriteGroupResult {
                calculated_result: true,
                group: ptr::null(),
            };
            (s.deterministic_default)(group, default);
        }
        let mut bounds = Vec::with_capacity(ranges.len());
        for r in &ranges {
            bounds.push(r.low);
            if r.high != u32::MAX {
                bounds.push(r.high + 1);
            }
        }
        bounds.sort_unstable();
        bounds.dedup();
        let mut target = Vec::with_capacity(bounds.len());
        for &bound in &bounds {
            target.push(
                ranges
                    .iter()
                    .find(|r| r.low <= bound && bound <= r.high)
                    .map_or(default, |r| r.result),
            );
        }
        let mut j = 0;
        while j < bounds.len() {
            if target[j] != default {
                let value = target[j];
                let low = bounds[j];
                while j < bounds.len() && target[j] == value {
                    j += 1;
                }
                let high = if j < bounds.len() {
                    bounds[j] - 1
                } else {
                    u32::MAX
                };
                (s.range_append)(
                    group,
                    DeterministicSpriteGroupRange {
                        result: value,
                        low,
                        high,
                    },
                );
            } else {
                j += 1;
            }
        }
        Ok(group)
    }
}
unsafe fn randomized<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    feature: u8,
    setid: u8,
    kind: u8,
    line: u32,
) -> Result<Handle, OTTDByteReaderSignal> {
    unsafe {
        let group = (s.random_new)(line);
        let fields = (s.random_storage)(group);
        *fields.scope = if has_bit(kind, 1) {
            VSG_SCOPE_PARENT
        } else {
            VSG_SCOPE_SELF
        };
        if has_bit(kind, 2) {
            if feature <= GSF_AIRCRAFT {
                *fields.scope = VSG_SCOPE_RELATIVE;
            }
            *fields.count = b.read_byte()?;
        }
        let triggers = b.read_byte()?;
        *fields.triggers = gb(u32::from(triggers), 0, 7) as u8;
        *fields.compare = if has_bit(triggers, 7) {
            RSG_CMP_ALL
        } else {
            RSG_CMP_ANY
        };
        *fields.lowest_bit = b.read_byte()?;
        let count = b.read_byte()?;
        if !has_exactly_one_bit(count) {
            grf_msg!(
                1,
                "NewSpriteGroup: Random Action 2 nrand should be power of 2"
            );
        }
        (s.random_reserve)(group, usize::from(count));
        for _ in 0..count {
            let value = group_ref(s, l, setid, kind, b.read_word()?);
            (s.random_append)(group, value);
        }
        Ok(group)
    }
}
unsafe fn real<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    feature: u8,
    setid: u8,
    kind: u8,
    line: u32,
) -> Result<Option<Handle>, OTTDByteReaderSignal> {
    unsafe {
        let num_loading = b.read_byte()?;
        if !GrfProcessingState::has_valid_sprite_sets(GrfSpecFeature(feature)) {
            grf_msg!(0, "NewSpriteGroup: No sprite set to work on! Skipping");
            return Ok(None);
        }
        grf_msg!(
            6,
            "NewSpriteGroup: New SpriteGroup 0x{:02X}, {} loaded, {} loading",
            setid,
            kind,
            num_loading
        );
        match u16::from(kind) + u16::from(num_loading) {
            0 => {
                grf_msg!(
                    1,
                    "NewSpriteGroup: no result, skipping invalid RealSpriteGroup"
                );
                return Ok(Some(ptr::null()));
            }
            1 => {
                let id = b.read_word()?;
                let group = create_group(s, l, feature, setid, kind, id);
                grf_msg!(
                    8,
                    "NewSpriteGroup: one result, skipping RealSpriteGroup = subset {}",
                    id
                );
                return Ok(Some(group));
            }
            _ => (),
        }
        let mut loaded = Vec::with_capacity(usize::from(kind));
        for i in 0..kind {
            let id = b.read_word()?;
            loaded.push(id);
            grf_msg!(
                8,
                "NewSpriteGroup: + rg->loaded[{}]  = subset {}",
                u32::from(i),
                id
            );
        }
        let mut loading = Vec::with_capacity(usize::from(num_loading));
        for i in 0..num_loading {
            let id = b.read_word()?;
            loading.push(id);
            grf_msg!(
                8,
                "NewSpriteGroup: + rg->loading[{}] = subset {}",
                u32::from(i),
                id
            );
        }
        let loaded_same = !loaded.is_empty() && loaded.windows(2).all(|p| p[0] == p[1]);
        let loading_same = !loading.is_empty() && loading.windows(2).all(|p| p[0] == p[1]);
        if loaded_same && loading_same && loaded[0] == loading[0] {
            let group = create_group(s, l, feature, setid, kind, loaded[0]);
            grf_msg!(
                8,
                "NewSpriteGroup: same result, skipping RealSpriteGroup = subset {}",
                loaded[0]
            );
            return Ok(Some(group));
        }
        let group = (s.real_new)(line);
        if loaded_same && loaded.len() > 1 {
            loaded.truncate(1);
        }
        (s.loaded_reserve)(group, loaded.len());
        for id in loaded {
            let value = create_group(s, l, feature, setid, kind, id);
            (s.loaded_append)(group, value);
        }
        if loading_same && loading.len() > 1 {
            loading.truncate(1);
        }
        (s.loading_reserve)(group, loading.len());
        for id in loading {
            let value = create_group(s, l, feature, setid, kind, id);
            (s.loading_append)(group, value);
        }
        Ok(Some(group))
    }
}
unsafe fn disable(_: &Services, l: &LoadingServices, message: u32, data: &[u8]) {
    let error = loading::disable_grf(l, crate::strings_type::StringID(message), None);
    if !data.is_empty() {
        (l.set_data)(error, data.as_ptr(), data.len());
    }
}
unsafe fn production<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    kind: u8,
    line: u32,
) -> Result<Option<Handle>, OTTDByteReaderSignal> {
    unsafe {
        if kind > 2 {
            grf_msg!(
                1,
                "NewSpriteGroup: Unsupported industry production version {}, skipping",
                kind
            );
            return Ok(Some(ptr::null()));
        }
        let group = (s.production_new)(line);
        let f = (s.production_storage)(group);
        *f.version = kind;
        if kind < 2 {
            *f.num_input = INDUSTRY_ORIGINAL_NUM_INPUTS as u8;
            for i in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                *f.subtract_input.add(i) = if kind == 0 {
                    b.read_word()? as i16
                } else {
                    i16::from(b.read_byte()?)
                };
            }
            *f.num_output = INDUSTRY_ORIGINAL_NUM_OUTPUTS as u8;
            for i in 0..INDUSTRY_ORIGINAL_NUM_OUTPUTS {
                *f.add_output.add(i) = if kind == 0 {
                    b.read_word()?
                } else {
                    u16::from(b.read_byte()?)
                };
            }
        } else {
            let count = b.read_byte()?;
            *f.num_input = count;
            if usize::from(count) > INDUSTRY_NUM_INPUTS {
                disable(
                    s,
                    l,
                    STR_NEWGRF_ERROR_INDPROD_CALLBACK.0,
                    b"too many inputs (max 16)",
                );
                return Ok(None);
            }
            for i in 0..usize::from(count) {
                let cargo = crate::cargo_registry::openttd_rust_cargo_translate(
                    b.read_byte()?,
                    (*loading::cur_gps()).grffile.cast(),
                    false,
                );
                if !crate::cargo_type::is_valid_cargo_type(CargoType(cargo)) {
                    *f.version = 0xFF;
                } else if (0..i).any(|j| *f.cargo_input.add(j) == cargo) {
                    disable(
                        s,
                        l,
                        STR_NEWGRF_ERROR_INDPROD_CALLBACK.0,
                        b"duplicate input cargo",
                    );
                    return Ok(None);
                }
                *f.cargo_input.add(i) = cargo;
                *f.subtract_input.add(i) = i16::from(b.read_byte()?);
            }
            let count = b.read_byte()?;
            *f.num_output = count;
            if usize::from(count) > INDUSTRY_NUM_OUTPUTS {
                disable(
                    s,
                    l,
                    STR_NEWGRF_ERROR_INDPROD_CALLBACK.0,
                    b"too many outputs (max 16)",
                );
                return Ok(None);
            }
            for i in 0..usize::from(count) {
                let cargo = crate::cargo_registry::openttd_rust_cargo_translate(
                    b.read_byte()?,
                    (*loading::cur_gps()).grffile.cast(),
                    false,
                );
                if !crate::cargo_type::is_valid_cargo_type(CargoType(cargo)) {
                    *f.version = 0xFF;
                } else if (0..i).any(|j| *f.cargo_output.add(j) == cargo) {
                    disable(
                        s,
                        l,
                        STR_NEWGRF_ERROR_INDPROD_CALLBACK.0,
                        b"duplicate output cargo",
                    );
                    return Ok(None);
                }
                *f.cargo_output.add(i) = cargo;
                *f.add_output.add(i) = u16::from(b.read_byte()?);
            }
        }
        *f.again = b.read_byte()?;
        Ok(Some(group))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_action2_recolour(s: &Services, image: *mut PalSpriteID) {
    unsafe {
        recolour(&(s.pal_sprite_storage)(image));
    }
}
unsafe fn recolour(image: &PalSpriteStorage) {
    unsafe {
        if has_bit(*image.pal, 14) {
            clr_bit(&mut *image.pal, 14);
            set_bit(&mut *image.sprite, SPRITE_MODIFIER_OPAQUE);
        }
        if has_bit(*image.sprite, 14) {
            clr_bit(&mut *image.sprite, 14);
            set_bit(&mut *image.sprite, PALETTE_MODIFIER_TRANSPARENT);
        }
        if has_bit(*image.sprite, 15) {
            clr_bit(&mut *image.sprite, 15);
            set_bit(&mut *image.sprite, PALETTE_MODIFIER_COLOUR);
        }
    }
}
pub(crate) unsafe fn layout_sprite<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    read_flags: bool,
    invert: bool,
    use_sets: bool,
    feature: u8,
    image: *mut PalSpriteID,
    max_sprite: *mut u16,
    max_palette: *mut u16,
) -> Result<u8, OTTDByteReaderSignal> {
    unsafe {
        let image = (s.pal_sprite_storage)(image);
        *image.sprite = u32::from(b.read_word()?);
        *image.pal = u32::from(b.read_word()?);
        let flags = if read_flags {
            b.read_word()? as u8
        } else {
            TLF_NOTHING
        };
        recolour(&image);
        let custom = has_bit(*image.pal, 15) != invert;
        clr_bit(&mut *image.pal, 15);
        if custom {
            let index = gb(*image.sprite, 0, 14);
            if use_sets
                && (!GrfProcessingState::is_valid_sprite_set(GrfSpecFeature(feature), index)
                    || GrfProcessingState::get_num_ents(GrfSpecFeature(feature), index) == 0)
            {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutSprite: Spritelayout uses undefined custom spriteset {}",
                    index
                );
                *image.sprite = SPR_IMG_QUERY;
                *image.pal = PAL_NONE;
            } else {
                let sprite = if use_sets {
                    GrfProcessingState::get_sprite(GrfSpecFeature(feature), index)
                } else {
                    index
                };
                if !max_sprite.is_null() {
                    *max_sprite = if use_sets {
                        GrfProcessingState::get_num_ents(GrfSpecFeature(feature), index) as u16
                    } else {
                        u16::MAX
                    };
                }
                sb(&mut *image.sprite, 0, SPRITE_WIDTH, sprite);
                set_bit(&mut *image.sprite, SPRITE_MODIFIER_CUSTOM_SPRITE);
            }
        } else if flags & TLF_SPRITE_VAR10 != 0 && flags & TLF_SPRITE_REG_FLAGS == 0 {
            grf_msg!(
                1,
                "ReadSpriteLayoutSprite: Spritelayout specifies var10 value for non-action-1 sprite"
            );
            disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
            return Ok(flags);
        }
        if flags & TLF_CUSTOM_PALETTE != 0 {
            let index = gb(*image.pal, 0, 14);
            if use_sets
                && (!GrfProcessingState::is_valid_sprite_set(GrfSpecFeature(feature), index)
                    || GrfProcessingState::get_num_ents(GrfSpecFeature(feature), index) == 0)
            {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutSprite: Spritelayout uses undefined custom spriteset {} for 'palette'",
                    index
                );
                *image.pal = PAL_NONE;
            } else {
                let sprite = if use_sets {
                    GrfProcessingState::get_sprite(GrfSpecFeature(feature), index)
                } else {
                    index
                };
                if !max_palette.is_null() {
                    *max_palette = if use_sets {
                        GrfProcessingState::get_num_ents(GrfSpecFeature(feature), index) as u16
                    } else {
                        u16::MAX
                    };
                }
                sb(&mut *image.pal, 0, SPRITE_WIDTH, sprite);
                set_bit(&mut *image.pal, SPRITE_MODIFIER_CUSTOM_SPRITE);
            }
        } else if flags & TLF_PALETTE_VAR10 != 0 && flags & TLF_PALETTE_REG_FLAGS == 0 {
            grf_msg!(
                1,
                "ReadSpriteLayoutRegisters: Spritelayout specifies var10 value for non-action-1 palette"
            );
            disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
        }
        Ok(flags)
    }
}
unsafe fn layout_registers<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    flags: u8,
    parent: bool,
    layout: *mut NewGRFSpriteLayout,
    index: u32,
) -> Result<(), OTTDByteReaderSignal> {
    unsafe {
        if flags & TLF_DRAWING_FLAGS == 0 {
            return Ok(());
        }
        if !(s.has_registers)(layout) {
            (s.allocate_registers)(layout);
        }
        let regs = (s.registers)(layout, index);
        (*regs).flags = flags & TLF_DRAWING_FLAGS;
        if flags & TLF_DODRAW != 0 {
            (*regs).dodraw = b.read_byte()?;
        }
        if flags & TLF_SPRITE != 0 {
            (*regs).sprite = b.read_byte()?;
        }
        if flags & TLF_PALETTE != 0 {
            (*regs).palette = b.read_byte()?;
        }
        if parent {
            if flags & TLF_BB_XY_OFFSET != 0 {
                (*regs).delta[0] = b.read_byte()?;
                (*regs).delta[1] = b.read_byte()?;
            }
            if flags & TLF_BB_Z_OFFSET != 0 {
                (*regs).delta[2] = b.read_byte()?;
            }
        } else {
            if flags & TLF_CHILD_X_OFFSET != 0 {
                (*regs).delta[0] = b.read_byte()?;
            }
            if flags & TLF_CHILD_Y_OFFSET != 0 {
                (*regs).delta[1] = b.read_byte()?;
            }
        }
        if flags & TLF_SPRITE_VAR10 != 0 {
            let value = b.read_byte()?;
            (*regs).sprite_var10 = value;
            if u32::from(value) > TLR_MAX_VAR10 {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutRegisters: Spritelayout specifies var10 ({}) exceeding the maximal allowed value {}",
                    value,
                    TLR_MAX_VAR10
                );
                disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
                return Ok(());
            }
        }
        if flags & TLF_PALETTE_VAR10 != 0 {
            let value = b.read_byte()?;
            (*regs).palette_var10 = value;
            if u32::from(value) > TLR_MAX_VAR10 {
                grf_msg!(
                    1,
                    "ReadSpriteLayoutRegisters: Spritelayout specifies var10 ({}) exceeding the maximal allowed value {}",
                    value,
                    TLR_MAX_VAR10
                );
                disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
            }
        }
        Ok(())
    }
}
unsafe fn disabled() -> bool {
    unsafe { (*loading::cur_gps()).skip_sprites < 0 }
}
pub(crate) unsafe fn read_layout<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
    mut count: u32,
    use_sets: bool,
    feature: u8,
    allow_var10: bool,
    no_z: bool,
    layout: *mut NewGRFSpriteLayout,
) -> Result<bool, OTTDByteReaderSignal> {
    unsafe {
        let has_flags = has_bit(count, 6);
        clr_bit(&mut count, 6);
        let valid = if allow_var10 {
            TLF_KNOWN_FLAGS
        } else {
            TLF_KNOWN_FLAGS & !TLF_VAR10_FLAGS
        };
        (s.layout_allocate)(layout, count);
        let fields = (s.layout_storage)(layout);
        let mut max_sprite = vec![0u16; count as usize + 1];
        let mut max_palette = vec![0u16; count as usize + 1];
        let flags = layout_sprite(
            s,
            l,
            b,
            has_flags,
            false,
            use_sets,
            feature,
            fields.ground,
            max_sprite.as_mut_ptr(),
            max_palette.as_mut_ptr(),
        )?;
        if disabled() {
            return Ok(true);
        }
        let invalid = flags & !(valid & !TLF_NON_GROUND_FLAGS);
        if invalid != 0 {
            grf_msg!(
                1,
                "ReadSpriteLayout: Spritelayout uses invalid flag 0x{:X} for ground sprite",
                invalid
            );
            disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
            return Ok(true);
        }
        layout_registers(s, l, b, flags, false, layout, 0)?;
        if disabled() {
            return Ok(true);
        }
        for i in 0..count {
            let seq = (s.layout_sequence)(layout, i);
            let f = (s.sequence_storage)(seq);
            let flags = layout_sprite(
                s,
                l,
                b,
                has_flags,
                false,
                use_sets,
                feature,
                f.image,
                max_sprite.as_mut_ptr().add(i as usize + 1),
                max_palette.as_mut_ptr().add(i as usize + 1),
            )?;
            if disabled() {
                return Ok(true);
            }
            if flags & !valid != 0 {
                grf_msg!(
                    1,
                    "ReadSpriteLayout: Spritelayout uses unknown flag 0x{:X}",
                    flags & !valid
                );
                disable(s, l, STR_NEWGRF_ERROR_INVALID_SPRITE_LAYOUT.0, b"");
                return Ok(true);
            }
            *f.x = b.read_byte()? as i8;
            *f.y = b.read_byte()? as i8;
            if !no_z {
                *f.z = b.read_byte()? as i8;
            }
            if (s.is_parent)(seq) {
                *f.extent_x = b.read_byte()?;
                *f.extent_y = b.read_byte()?;
                *f.extent_z = b.read_byte()?;
            }
            layout_registers(s, l, b, flags, (s.is_parent)(seq), layout, i + 1)?;
            if disabled() {
                return Ok(true);
            }
        }
        let mut consistent = true;
        *fields.consistent_max_offset = 0;
        for i in 0..=count as usize {
            if max_sprite[i] > 0 {
                if *fields.consistent_max_offset == 0 {
                    *fields.consistent_max_offset = u32::from(max_sprite[i]);
                } else if *fields.consistent_max_offset != u32::from(max_sprite[i]) {
                    consistent = false;
                    break;
                }
            }
            if max_palette[i] > 0 {
                if *fields.consistent_max_offset == 0 {
                    *fields.consistent_max_offset = u32::from(max_palette[i]);
                } else if *fields.consistent_max_offset != u32::from(max_palette[i]) {
                    consistent = false;
                    break;
                }
            }
        }
        (s.assert_offsets)(use_sets, consistent, *fields.consistent_max_offset);
        if !consistent || (s.has_registers)(layout) {
            *fields.consistent_max_offset = 0;
            if !(s.has_registers)(layout) {
                (s.allocate_registers)(layout);
            }
            for i in 0..=count {
                let regs = (s.registers)(layout, i);
                (*regs).max_sprite_offset = max_sprite[i as usize];
                (*regs).max_palette_offset = max_palette[i as usize];
            }
        }
        Ok(false)
    }
}
unsafe fn parse<R: Read>(
    s: &Services,
    l: &LoadingServices,
    b: &mut R,
) -> Result<(), OTTDByteReaderSignal> {
    unsafe {
        let feature = b.read_byte()?;
        if feature >= GSF_END {
            grf_msg!(
                1,
                "NewSpriteGroup: Unsupported feature 0x{:02X}, skipping",
                feature
            );
            return Ok(());
        }
        let setid = b.read_byte()?;
        let kind = b.read_byte()?;
        let line = (*loading::cur_gps()).nfo_line;
        let group = match kind {
            0x81 | 0x82 | 0x85 | 0x86 | 0x89 | 0x8A => deterministic(s, l, b, setid, kind, line)?,
            0x80 | 0x83 | 0x84 => randomized(s, l, b, feature, setid, kind, line)?,
            _ => {
                if kind >= 0x80 {
                    grf_msg!(
                        0,
                        "NewSpriteGroup: Reserved group type 0x{:02X}, skipping",
                        kind
                    );
                    return Ok(());
                }
                match feature {
                    GSF_TRAINS | GSF_ROADVEHICLES | GSF_SHIPS | GSF_AIRCRAFT | GSF_STATIONS
                    | GSF_CANALS | GSF_CARGOES | GSF_AIRPORTS | GSF_RAILTYPES | GSF_ROADTYPES
                    | GSF_TRAMTYPES | GSF_BADGES => {
                        let Some(group) = real(s, l, b, feature, setid, kind, line)? else {
                            return Ok(());
                        };
                        group
                    }
                    GSF_HOUSES | GSF_AIRPORTTILES | GSF_OBJECTS | GSF_INDUSTRYTILES
                    | GSF_ROADSTOPS => {
                        let group = (s.layout_new)(line);
                        let layout = (s.group_layout)(group);
                        if read_layout(
                            s,
                            l,
                            b,
                            u32::from(kind.max(1)),
                            true,
                            feature,
                            false,
                            kind == 0,
                            layout,
                        )? {
                            return Ok(());
                        }
                        group
                    }
                    GSF_INDUSTRIES => {
                        let Some(group) = production(s, l, b, kind, line)? else {
                            return Ok(());
                        };
                        group
                    }
                    _ => {
                        grf_msg!(
                            1,
                            "NewSpriteGroup: Unsupported feature 0x{:02X}, skipping",
                            feature
                        );
                        ptr::null()
                    }
                }
            }
        };
        (*loading::cur_gps()).spritegroups[usize::from(setid)] = group.cast();
        Ok(())
    }
}
pub(crate) unsafe fn parse_action(
    s: &Services,
    l: &LoadingServices,
    reader: &mut ByteReader,
) -> bool {
    unsafe { parse(s, l, reader).is_ok() }
}
