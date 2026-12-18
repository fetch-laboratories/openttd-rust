/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action0 industry and tile property interpretation (`newgrf_act0_industries.cpp`),
//! including incremental failure effects.
use super::Services;
use crate::bitmath_func::{gb, sb};
use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::{CargoLabel, CargoType};
use crate::debug::grf_msg;
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryGfx, IndustryType,
};
use crate::industrytype::{
    self, CheckProc, IndustrySpec, IndustryTileSpec, LayoutTile, NativeVec, get_industry_spec,
    get_industry_tile_spec,
};
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_text_type::GRFStringID;
use crate::table::strings::{
    STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG, STR_NULL,
};
use crate::{newgrf_loading, override_manager};
use std::ptr;
/// `CT_INVALID` as a default cargo label.
const INVALID_LABEL: crate::newgrf::CargoLabelChoice = crate::newgrf::CargoLabelChoice {
    value: CargoLabel::CT_INVALID.base(),
    mixed: false,
};
/// `GRFFile::industryspec[id]`, or null.
fn file_industry(file: *const GRFFile, id: u32) -> *mut IndustrySpec {
    unsafe { industrytype::file_specs(file) }.industries[id as usize]
        .as_deref_mut()
        .map_or(ptr::null_mut(), ptr::from_mut)
}
/// `GRFFile::indtspec[id]`, or null.
fn file_tile(file: *const GRFFile, id: u32) -> *mut IndustryTileSpec {
    unsafe { industrytype::file_specs(file) }.tiles[id as usize]
        .as_deref_mut()
        .map_or(ptr::null_mut(), ptr::from_mut)
}
/// Ignore an industry tile property.
fn ignore_industry_tile_property(
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    match prop {
        0x09 | 0x0D | 0x0E | 0x10..=0x12 => {
            buf.read_byte()?;
        }
        0x0A..=0x0C | 0x0F => {
            buf.read_word()?;
        }
        0x13 => {
            let count = buf.read_byte()?;
            buf.skip(usize::from(count) * 2)?;
        }
        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }
    Ok(ChangeInfoResult::CIR_SUCCESS)
}
/// Ignore an industry property.
fn ignore_industry_property(
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    match prop {
        0x09 | 0x0B | 0x0F | 0x12..=0x14 | 0x17..=0x19 | 0x21 | 0x22 => {
            buf.read_byte()?;
        }
        // 0x10: INDUSTRY_ORIGINAL_NUM_OUTPUTS bytes
        0x0C..=0x0E | 0x10 | 0x1B | 0x1F | 0x24 => {
            buf.read_word()?;
        }
        // 0x11: INDUSTRY_ORIGINAL_NUM_INPUTS bytes + 1
        0x11 | 0x1A | 0x1C..=0x1E | 0x20 | 0x23 => {
            buf.read_dword()?;
        }
        0x0A => {
            let num_table = buf.read_byte()?;
            for _ in 0..num_table {
                let mut k = 0_u32;
                loop {
                    let x = buf.read_byte()?;
                    if x == 0xFE && k == 0 {
                        buf.read_byte()?;
                        buf.read_byte()?;
                        break;
                    }
                    let y = buf.read_byte()?;
                    if x == 0 && y == 0x80 {
                        break;
                    }
                    let gfx = buf.read_byte()?;
                    if gfx == 0xFE {
                        buf.read_word()?;
                    }
                    k = k.wrapping_add(1);
                }
            }
        }
        0x16 => {
            for _ in 0..INDUSTRY_ORIGINAL_NUM_INPUTS {
                buf.read_byte()?;
            }
        }
        0x15 | 0x25..=0x27 => {
            let count = buf.read_byte()?;
            buf.skip(usize::from(count))?;
        }
        0x28 => {
            let num_inputs = buf.read_byte()?;
            let num_outputs = buf.read_byte()?;
            buf.skip(usize::from(num_inputs) * usize::from(num_outputs) * 2)?;
        }
        // Badge list
        0x29 => crate::newgrf_act0::skip_badge_list(buf)?,
        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }
    Ok(ChangeInfoResult::CIR_SUCCESS)
}
/// Validate the industry layout; e.g. to prevent duplicate tiles.
fn validate_industry_layout(layout: &[LayoutTile]) -> bool {
    let size = layout.len();
    if size == 0 {
        return false;
    }
    for i in 0..size - 1 {
        for j in i + 1..size {
            if layout[i].ti.x == layout[j].ti.x && layout[i].ti.y == layout[j].ti.y {
                return false;
            }
        }
    }
    layout.iter().any(|tilelayout| {
        IndustryGfx::from_base(tilelayout.gfx) != IndustryGfx::GFX_WATERTILE_SPECIALCHECK
    })
}
/// Industry property 0x0A: set industry layout(s).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IndustriesChangeInfo's layout property keeps the original's implicit C++ integer conversions"
)]
unsafe fn read_industry_layouts(
    id: u32,
    indsp: *mut IndustrySpec,
    grffile: GRFFileRef<'_>,
    buf: &mut ByteReader,
    s: &Services,
    loading: &newgrf_loading::Services,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let new_num_layouts = buf.read_byte()?;
    let mut definition_size = buf.read_dword()?;
    let mut bytes_read = 0_u32;
    let mut new_layouts = Vec::new();
    let mut layout = Vec::new();
    for _ in 0..new_num_layouts {
        layout.clear();
        let mut k = 0_u32;
        loop {
            if bytes_read >= definition_size {
                grf_msg!(
                    3,
                    "IndustriesChangeInfo: Incorrect size for industry tile layout definition for industry {}.",
                    id
                );
                // Avoid warning twice
                definition_size = u32::MAX;
            }
            let mut it = LayoutTile {
                ti: crate::map_type::TileIndexDiffC {
                    // Offsets from northernmost tile
                    x: i16::from(buf.read_byte()?),
                    y: 0,
                },
                gfx: 0,
            };
            bytes_read = bytes_read.wrapping_add(1);
            if it.ti.x == 0xFE && k == 0 {
                // This means we have to borrow the layout from an old industry
                let kind = IndustryType::from_base(buf.read_byte()?);
                let laynbr = buf.read_byte()?;
                bytes_read = bytes_read.wrapping_add(2);
                // `lengthof(_origin_industry_specs)` is `NEW_INDUSTRYOFFSET`.
                if kind >= IndustryType::NEW_INDUSTRYOFFSET {
                    grf_msg!(
                        1,
                        "IndustriesChangeInfo: Invalid original industry number for layout import, industry {}",
                        id
                    );
                    newgrf_loading::disable_grf(loading, STR_NEWGRF_ERROR_INVALID_ID, None);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                let originals =
                    unsafe { (*s.origin.add(usize::from(kind.base()))).layouts.as_slice() };
                if usize::from(laynbr) >= originals.len() {
                    grf_msg!(
                        1,
                        "IndustriesChangeInfo: Invalid original industry layout index for layout import, industry {}",
                        id
                    );
                    newgrf_loading::disable_grf(loading, STR_NEWGRF_ERROR_INVALID_ID, None);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                // `k == 0`, so the layout is still empty and this replaces it.
                layout.extend_from_slice(originals[usize::from(laynbr)].as_slice());
                break;
            }
            // Or table definition finalisation
            it.ti.y = i16::from(buf.read_byte()?);
            bytes_read = bytes_read.wrapping_add(1);
            if it.ti.x == 0 && it.ti.y == 0x80 {
                // Terminator, remove and finish up
                break;
            }
            it.gfx = u16::from(buf.read_byte()?);
            bytes_read = bytes_read.wrapping_add(1);
            if it.gfx == 0xFE {
                // Use a new tile from this GRF
                let local_tile_id = buf.read_word()?;
                bytes_read = bytes_read.wrapping_add(2);
                // Read the ID from the _industile_mngr.
                let tempid = IndustryGfx::from_base(unsafe {
                    (*override_manager::industile_mngr()).get_id(local_tile_id, grffile.grfid())
                });
                if tempid == IndustryGfx::INVALID_INDUSTRYTILE {
                    grf_msg!(
                        2,
                        "IndustriesChangeInfo: Attempt to use industry tile {} with industry id {}, not yet defined. Ignoring.",
                        local_tile_id,
                        id
                    );
                } else {
                    // Declared as been valid, can be used
                    it.gfx = tempid.base();
                }
            } else if IndustryGfx::from_base(it.gfx) == IndustryGfx::GFX_WATERTILE_SPECIALCHECK {
                it.ti.x = i16::from(gb(it.ti.x as u32, 0, 8) as i8);
                it.ti.y = i16::from(gb(it.ti.y as u32, 0, 8) as i8);
                // When there were only 256x256 maps, TileIndex was a uint16_t and
                // it.ti was just a TileIndexDiff that was added to it.
                // As such negative "x" values were shifted into the "y" position.
                //   x = -1, y = 1 -> x = 255, y = 0
                // Since GRF version 8 the position is interpreted as pair of independent int8.
                // For GRF version < 8 we need to emulate the old shifting behaviour.
                if grffile.grf_version() < 8 && it.ti.x < 0 {
                    it.ti.y = it.ti.y.wrapping_add(1);
                }
            }
            layout.push(it);
            k = k.wrapping_add(1);
        }
        if validate_industry_layout(&layout) {
            new_layouts.push(NativeVec::from_vec(layout.clone()));
        } else {
            // The industry layout was not valid, so skip this one.
            grf_msg!(
                1,
                "IndustriesChangeInfo: Invalid industry layout for industry id {}. Ignoring",
                id
            );
        }
    }
    // Install final layout construction in the industry spec
    unsafe { (*indsp).layouts = NativeVec::from_vec(new_layouts) };
    Ok(ChangeInfoResult::CIR_SUCCESS)
}
/// Define properties for industry tiles, local IDs `first..last`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "IndustrytilesChangeInfo keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "IndustrytilesChangeInfo is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
pub(crate) unsafe fn industrytiles_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    loading: &newgrf_loading::Services,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    if last > u32::from(IndustryGfx::NUM_INDUSTRYTILES_PER_GRF.base()) {
        grf_msg!(
            1,
            "IndustryTilesChangeInfo: Too many industry tiles loaded ({}), max ({}). Ignoring.",
            last,
            IndustryGfx::NUM_INDUSTRYTILES_PER_GRF.base()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }
    // Allocate industry tile specs if they haven't been allocated already.
    let specs = unsafe { industrytype::file_specs(grffile.as_ptr()) };
    if specs.tiles.len() < last as usize {
        specs.tiles.resize_with(last as usize, || None);
    }
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    for id in first..last {
        let mut tsp = file_tile(grffile.as_ptr(), id);
        if prop != 0x08 && tsp.is_null() {
            // `if (cir > ret) ret = cir;`
            ret = ret.max(ignore_industry_tile_property(prop, buf)?);
            continue;
        }
        match prop {
            // Substitute industry tile type
            0x08 => {
                let subs_id = buf.read_byte()?;
                if IndustryGfx::from_base(u16::from(subs_id)) >= IndustryGfx::NEW_INDUSTRYTILEOFFSET
                {
                    // The substitute id must be one of the original industry tile.
                    grf_msg!(
                        2,
                        "IndustryTilesChangeInfo: Attempt to use new industry tile {} as substitute industry tile for {}. Ignoring.",
                        subs_id,
                        id
                    );
                    continue;
                }
                // Allocate space for this industry.
                if tsp.is_null() {
                    // A copy of the current, not the original, substitute tile.
                    let mut tile = unsafe {
                        (*get_industry_tile_spec(IndustryGfx::from_base(u16::from(subs_id))))
                            .clone()
                    };
                    tile.enabled = true;
                    // A copied tile should not have the animation infos copied too.
                    // The anim_state should be left untouched, though
                    // It is up to the author to animate them
                    tile.anim_production = IndustryGfx::INDUSTRYTILE_NOANIM.base() as u8;
                    tile.anim_next = IndustryGfx::INDUSTRYTILE_NOANIM.base() as u8;
                    tile.grf_prop.local_id = id as u16;
                    tile.grf_prop.subst_id = u16::from(subs_id);
                    tile.grf_prop.set_grf_file(Some(grffile));
                    unsafe { industrytype::file_specs(grffile.as_ptr()) }.tiles[id as usize] =
                        Some(Box::new(tile));
                    tsp = file_tile(grffile.as_ptr(), id);
                    // pre-reserve the tile slot
                    unsafe {
                        override_manager::industry_tile_add_entity_id(
                            override_manager::industile_mngr(),
                            id as u16,
                            grffile.grfid(),
                            u16::from(subs_id),
                        );
                    }
                }
            }
            // Industry tile override
            0x09 => {
                let ovrid = buf.read_byte()?;
                // The industry being overridden must be an original industry.
                if IndustryGfx::from_base(u16::from(ovrid)) >= IndustryGfx::NEW_INDUSTRYTILEOFFSET {
                    grf_msg!(
                        2,
                        "IndustryTilesChangeInfo: Attempt to override new industry tile {} with industry tile id {}. Ignoring.",
                        ovrid,
                        id
                    );
                    continue;
                }
                unsafe {
                    (*override_manager::industile_mngr()).add(
                        id as u16,
                        grffile.grfid(),
                        u32::from(ovrid),
                    );
                }
            }
            // Tile acceptance
            0x0A..=0x0C => {
                let acctp = u32::from(buf.read_word()?);
                let slot = (prop - 0x0A) as usize;
                let cargo = get_cargo_translation(gb(acctp, 0, 8) as u8, grffile, false);
                unsafe {
                    (*tsp).accepts_cargo[slot] = cargo.base();
                    (*tsp).acceptance[slot] =
                        crate::math::clamp(gb(acctp, 8, 8) as i32, 0, 16) as i8;
                    (*tsp).accepts_cargo_label[slot] = INVALID_LABEL;
                }
            }
            // Land shape flags
            0x0D => unsafe {
                (*tsp).slopes_refused = buf.read_byte()?;
            },
            // Callback mask
            0x0E => unsafe {
                (*tsp).callback_mask = buf.read_byte()?;
            },
            // Animation information
            0x0F => unsafe {
                (*tsp).animation.frames = buf.read_byte()?;
                (*tsp).animation.status = buf.read_byte()?;
            },
            // Animation speed
            0x10 => unsafe {
                (*tsp).animation.speed = buf.read_byte()?;
            },
            // Triggers for callback 25
            0x11 => unsafe {
                (*tsp).animation.triggers = buf.read_byte()?;
            },
            // Special flags
            0x12 => unsafe {
                (*tsp).special_flags = buf.read_byte()?;
            },
            // variable length cargo acceptance
            0x13 => {
                let num_cargoes = usize::from(buf.read_byte()?);
                if num_cargoes > INDUSTRY_NUM_INPUTS {
                    let error = newgrf_loading::disable_grf(
                        loading,
                        STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
                        None,
                    );
                    (loading.set_param_value)(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                for i in 0..INDUSTRY_NUM_INPUTS {
                    if i < num_cargoes {
                        let cargo = get_cargo_translation(buf.read_byte()?, grffile, false);
                        unsafe { (*tsp).accepts_cargo[i] = cargo.base() };
                        // Tile acceptance can be negative to counteract the
                        // IndustryTileSpecialFlag::AcceptsAllCargo flag
                        let acceptance = buf.read_byte()? as i8;
                        unsafe { (*tsp).acceptance[i] = acceptance };
                    } else {
                        unsafe {
                            (*tsp).accepts_cargo[i] = CargoType::INVALID_CARGO.base();
                            (*tsp).acceptance[i] = 0;
                        }
                    }
                    if i < INDUSTRY_ORIGINAL_NUM_INPUTS {
                        unsafe { (*tsp).accepts_cargo_label[i] = INVALID_LABEL };
                    }
                }
            }
            // Badge list
            0x14 => {
                let ids = crate::newgrf_act0::read_badge_list(
                    grffile,
                    buf,
                    GrfSpecFeature::GSF_INDUSTRYTILES,
                )?;
                unsafe {
                    (*tsp).badges = NativeVec::from_vec(
                        ids.into_iter()
                            .map(crate::newgrf_badge_type::BadgeID::base)
                            .collect(),
                    );
                }
            }
            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }
    Ok(ret)
}
/// Define properties for industries, local IDs `first..last`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IndustriesChangeInfo keeps the original's implicit C++ integer conversions"
)]
#[allow(
    clippy::too_many_lines,
    reason = "IndustriesChangeInfo is ported as the original's single body; its length is tracked in the Clippy debt ledger"
)]
pub(crate) unsafe fn industries_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    loading: &newgrf_loading::Services,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    if last > u32::from(IndustryType::NUM_INDUSTRYTYPES_PER_GRF.base()) {
        grf_msg!(
            1,
            "IndustriesChangeInfo: Too many industries loaded ({}), max ({}). Ignoring.",
            last,
            IndustryType::NUM_INDUSTRYTYPES_PER_GRF.base()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }
    let s = unsafe { &*loading.industry };
    let shared = loading.shared();
    // Allocate industry specs if they haven't been allocated already.
    let specs = unsafe { industrytype::file_specs(grffile.as_ptr()) };
    if specs.industries.len() < last as usize {
        specs.industries.resize_with(last as usize, || None);
    }
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    for id in first..last {
        let mut indsp = file_industry(grffile.as_ptr(), id);
        if prop != 0x08 && indsp.is_null() {
            // `if (cir > ret) ret = cir;`
            ret = ret.max(ignore_industry_property(prop, buf)?);
            continue;
        }
        match prop {
            // Substitute industry type
            0x08 => {
                let subs_id = buf.read_byte()?;
                if subs_id == 0xFF {
                    // Instead of defining a new industry, a substitute industry id
                    // of 0xFF disables the old industry with the current id.
                    unsafe {
                        (*get_industry_spec(IndustryType::from_base(id as u8))).enabled = false;
                    }
                    continue;
                }
                if IndustryType::from_base(subs_id) >= IndustryType::NEW_INDUSTRYOFFSET {
                    // The substitute id must be one of the original industry.
                    grf_msg!(
                        2,
                        "_industry_specs: Attempt to use new industry {} as substitute industry for {}. Ignoring.",
                        subs_id,
                        id
                    );
                    continue;
                }
                // Allocate space for this industry.
                // Only need to do it once. If ever it is called again, it should not
                // do anything
                if indsp.is_null() {
                    let mut industry = unsafe { (*s.origin.add(usize::from(subs_id))).clone() };
                    industry.enabled = true;
                    industry.grf_prop.local_id = id as u16;
                    industry.grf_prop.subst_id = u16::from(subs_id);
                    industry.grf_prop.set_grf_file(Some(grffile));
                    // If the grf industry needs to check its surrounding upon creation, it should
                    // rely on callbacks, not on the original placement functions
                    industry.check_proc = CheckProc::CHECK_NOTHING.to_underlying();
                    unsafe { industrytype::file_specs(grffile.as_ptr()) }.industries[id as usize] =
                        Some(Box::new(industry));
                    indsp = file_industry(grffile.as_ptr(), id);
                }
            }
            // Industry type override
            0x09 => {
                let ovrid = buf.read_byte()?;
                // The industry being overridden must be an original industry.
                if IndustryType::from_base(ovrid) >= IndustryType::NEW_INDUSTRYOFFSET {
                    grf_msg!(
                        2,
                        "IndustriesChangeInfo: Attempt to override new industry {} with industry id {}. Ignoring.",
                        ovrid,
                        id
                    );
                    continue;
                }
                unsafe {
                    (*indsp).grf_prop.override_id = u16::from(ovrid);
                    (*override_manager::industry_mngr()).add(
                        id as u16,
                        grffile.grfid(),
                        u32::from(ovrid),
                    );
                }
            }
            // Set industry layout(s)
            0x0A => {
                let status = unsafe { read_industry_layouts(id, indsp, grffile, buf, s, loading) }?;
                if status == ChangeInfoResult::CIR_DISABLED {
                    return Ok(status);
                }
            }
            // Industry production flags
            0x0B => unsafe {
                (*indsp).life_type = buf.read_byte()?;
            },
            // Industry closure message
            0x0C => unsafe {
                crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    (&raw mut (*indsp).closure_text).cast(),
                );
            },
            // Production increase message
            0x0D => unsafe {
                crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    (&raw mut (*indsp).production_up_text).cast(),
                );
            },
            // Production decrease message
            0x0E => unsafe {
                crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    (&raw mut (*indsp).production_down_text).cast(),
                );
            },
            // Fund cost multiplier
            0x0F => unsafe {
                (*indsp).cost_multiplier = buf.read_byte()?;
            },
            // 0x10: production cargo types; 0x11: acceptance cargo types
            0x10 | 0x11 => {
                let produced = prop == 0x10;
                let count = if produced {
                    INDUSTRY_ORIGINAL_NUM_OUTPUTS
                } else {
                    INDUSTRY_ORIGINAL_NUM_INPUTS
                };
                for j in 0..count {
                    let cargo = get_cargo_translation(buf.read_byte()?, grffile, false);
                    if produced {
                        unsafe {
                            (*indsp).produced_cargo[j] = cargo.base();
                            (*indsp).produced_cargo_label[j] = INVALID_LABEL;
                        }
                    } else {
                        unsafe {
                            (*indsp).accepts_cargo[j] = cargo.base();
                            (*indsp).accepts_cargo_label[j] = INVALID_LABEL;
                        }
                    }
                }
                if !produced {
                    // Unnused, eat it up
                    buf.read_byte()?;
                }
            }
            // Production multipliers
            0x12 | 0x13 => unsafe {
                (*indsp).production_rate[(prop - 0x12) as usize] = buf.read_byte()?;
            },
            // Minimal amount of cargo distributed
            0x14 => unsafe {
                (*indsp).minimal_cargo = buf.read_byte()?;
            },
            // Random sound effects
            0x15 => {
                let num_sounds = buf.read_byte()?;
                let mut sounds = Vec::with_capacity(usize::from(num_sounds));
                for _ in 0..num_sounds {
                    sounds.push(buf.read_byte()?);
                }
                unsafe { (*indsp).random_sounds = NativeVec::from_vec(sounds) };
            }
            // Conflicting industry types
            0x16 => {
                for j in 0..3 {
                    unsafe { (*indsp).conflicting[j] = buf.read_byte()? };
                }
            }
            // Probability in random game
            0x17 => unsafe {
                (*indsp).appear_creation
                    [usize::from(shared.settings().landscape().to_underlying())] =
                    buf.read_byte()?;
            },
            // Probability during gameplay
            0x18 => unsafe {
                (*indsp).appear_ingame
                    [usize::from(shared.settings().landscape().to_underlying())] =
                    buf.read_byte()?;
            },
            // Map colour
            0x19 => unsafe {
                (*indsp).map_colour = buf.read_byte()?;
            },
            // Special industry flags to define special behavior
            0x1A => unsafe {
                (*indsp).behaviour = buf.read_dword()?;
            },
            // New industry text ID
            0x1B => unsafe {
                crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    (&raw mut (*indsp).new_industry_text).cast(),
                );
            },
            // Input cargo multipliers for the three input cargo types
            0x1C..=0x1E => {
                let multiples = buf.read_dword()?;
                let input = (prop - 0x1C) as usize;
                unsafe {
                    (*indsp).input_cargo_multiplier[input][0] = gb(multiples, 0, 16) as u16;
                    (*indsp).input_cargo_multiplier[input][1] = gb(multiples, 16, 16) as u16;
                }
            }
            // Industry name
            0x1F => unsafe {
                crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    (&raw mut (*indsp).name).cast(),
                );
            },
            // Prospecting success chance
            0x20 => unsafe {
                (*indsp).prospecting_chance = buf.read_dword()?;
            },
            // 0x21: callback mask; 0x22: callback additional mask
            0x21 | 0x22 => {
                let mut mask = u32::from(unsafe { (*indsp).callback_mask });
                sb(
                    &mut mask,
                    ((prop - 0x21) * 8) as u8,
                    8,
                    u32::from(buf.read_byte()?),
                );
                unsafe { (*indsp).callback_mask = mask as u16 };
            }
            // removal cost multiplier
            0x23 => unsafe {
                (*indsp).removal_cost_multiplier = buf.read_dword()?;
            },
            // name for nearby station
            0x24 => {
                let str = buf.read_word()?;
                if str == 0 {
                    unsafe { (*indsp).station_name = STR_NULL.base() };
                } else {
                    unsafe {
                        crate::newgrf_stringmapping::add_string_for_mapping(
                            grffile,
                            GRFStringID::from_base(u32::from(str)),
                            (&raw mut (*indsp).station_name).cast(),
                        );
                    }
                }
            }
            // 0x25: variable length produced cargoes; 0x26: variable length accepted cargoes
            0x25 | 0x26 => {
                let produced = prop == 0x25;
                let num_cargoes = usize::from(buf.read_byte()?);
                let size = if produced {
                    INDUSTRY_NUM_OUTPUTS
                } else {
                    INDUSTRY_NUM_INPUTS
                };
                if num_cargoes > size {
                    let error = newgrf_loading::disable_grf(
                        loading,
                        STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
                        None,
                    );
                    (loading.set_param_value)(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                let labels = if produced {
                    INDUSTRY_ORIGINAL_NUM_OUTPUTS
                } else {
                    INDUSTRY_ORIGINAL_NUM_INPUTS
                };
                for i in 0..size {
                    let cargo = if i < num_cargoes {
                        get_cargo_translation(buf.read_byte()?, grffile, false)
                    } else {
                        CargoType::INVALID_CARGO
                    };
                    if produced {
                        unsafe { (*indsp).produced_cargo[i] = cargo.base() };
                    } else {
                        unsafe { (*indsp).accepts_cargo[i] = cargo.base() };
                    }
                    if i < labels {
                        if produced {
                            unsafe { (*indsp).produced_cargo_label[i] = INVALID_LABEL };
                        } else {
                            unsafe { (*indsp).accepts_cargo_label[i] = INVALID_LABEL };
                        }
                    }
                }
            }
            // variable length production rates
            0x27 => {
                let num_cargoes = usize::from(buf.read_byte()?);
                if num_cargoes > INDUSTRY_NUM_OUTPUTS {
                    let error = newgrf_loading::disable_grf(
                        loading,
                        STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
                        None,
                    );
                    (loading.set_param_value)(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                for i in 0..INDUSTRY_NUM_OUTPUTS {
                    let rate = if i < num_cargoes { buf.read_byte()? } else { 0 };
                    unsafe { (*indsp).production_rate[i] = rate };
                }
            }
            // variable size input/output production multiplier table
            0x28 => {
                let num_inputs = usize::from(buf.read_byte()?);
                let num_outputs = usize::from(buf.read_byte()?);
                if num_inputs > INDUSTRY_NUM_INPUTS || num_outputs > INDUSTRY_NUM_OUTPUTS {
                    let error = newgrf_loading::disable_grf(
                        loading,
                        STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
                        None,
                    );
                    (loading.set_param_value)(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                for i in 0..INDUSTRY_NUM_INPUTS {
                    for j in 0..INDUSTRY_NUM_OUTPUTS {
                        let mult = if i < num_inputs && j < num_outputs {
                            buf.read_word()?
                        } else {
                            0
                        };
                        unsafe { (*indsp).input_cargo_multiplier[i][j] = mult };
                    }
                }
            }
            // Badge list
            0x29 => {
                let ids = crate::newgrf_act0::read_badge_list(
                    grffile,
                    buf,
                    GrfSpecFeature::GSF_INDUSTRIES,
                )?;
                unsafe {
                    (*indsp).badges = NativeVec::from_vec(
                        ids.into_iter()
                            .map(crate::newgrf_badge_type::BadgeID::base)
                            .collect(),
                    );
                }
            }
            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }
    Ok(ret)
}
