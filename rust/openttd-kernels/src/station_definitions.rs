/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station and road-stop Action 0 definitions (`newgrf/newgrf_act0_stations.cpp`,
//! `newgrf/newgrf_act0_roadstops.cpp`).
//!
//! # Contract
//!
//! The loader runs Action 0 under the game-state mutex, with `_cur_gps` naming a live file. The
//! specs are Rust boxes the file's vectors own ([`StationSpec`], [`RoadStopSpec`]), and each
//! box's address is stable until the file's vectors are reset. A body takes a spec's pointer
//! once per entry and reads and writes its fields in place; it borrows a field only for one
//! operation, holds no reference into a spec across a reader call, and takes a vector
//! element's address again after any growth of that vector. A failed read returns through
//! Action 0's dispatch.
use crate::bitmath_func::has_bit;
use crate::bridge_type::{BridgePillarFlags, BridgeableTileInfo};
use crate::cargo_type::CargoTypes;
use crate::debug::grf_msg;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_act2::{self, ReadSpriteLayout, ReadSpriteLayoutSprite};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::{RoadStopCallbackMasks, StationCallbackMasks};
use crate::newgrf_commons::NewGRFSpriteLayout;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_roadstop::{
    RoadStopAvailabilityType, RoadStopClass, RoadStopClassID, RoadStopDrawModes, RoadStopSpecFlags,
};
use crate::newgrf_station::{
    StationClass, StationClassID, StationSpec, StationSpecFlags, TileFlag, TileFlags,
};
use crate::newgrf_text_type::GRFStringID;
use crate::sprite::{DrawTileSeqStruct, DrawTileSpriteSpan};
use crate::station_type::StationAnimationTriggers;
use std::ptr;

/// `NUM_STATIONS_PER_GRF`: the maximum number of stations a single GRF is allowed to add.
const NUM_STATIONS_PER_GRF: u32 = u16::MAX as u32 - 1;

/// The native input of the station definitions (`station_definition_table.h`): the original
/// station layouts, which C++ keeps for its drawing.
#[repr(C)]
pub struct Services {
    /// `_station_display_datas_rail` (`table/station_land.h`), eight entries.
    origin: *const DrawTileSpriteSpan,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationDefinitionServices" ["station_definition"] => Services { origin };
}

/// The `_cur_gps` loading state that `StationChangeInfo` reads.
pub(crate) struct StationChangeCtx<'a> {
    /// The definition table.
    pub(crate) s: &'a Services,
    /// `_cur_gps.grffile`.
    pub(crate) grffile: GRFFileRef<'a>,
}

/// `_cur_gps.skip_sprites < 0`: the reader disabled the file. Temporary GRF data was already
/// freed.
#[expect(unsafe_code, reason = "reads the loader's processing state by field")]
fn skip_sprites_negative() -> bool {
    // SAFETY: The module's contract: `_cur_gps` is the loader's live state.
    unsafe { (*crate::newgrf_loading::cur_gps()).skip_sprites < 0 }
}

/// `std::vector::emplace_back()` of a spec's `renderdata`: append a value-initialised layout and
/// return its address, valid until the vector next grows.
///
/// # Safety
/// `spec` is a live spec, borrowed for this call alone.
#[expect(unsafe_code, reason = "appends to the live spec's layouts in place")]
unsafe fn renderdata_emplace_back(spec: *mut StationSpec) -> *mut NewGRFSpriteLayout {
    // SAFETY: The caller's contract.
    unsafe {
        let renderdata = &mut (*spec).renderdata;
        renderdata.push(NewGRFSpriteLayout::default());
        renderdata.as_mut_ptr().add(renderdata.len() - 1)
    }
}

/// Number of layouts must be even, alternating X and Y: drop the last of an odd count.
///
/// # Safety
/// `spec` is a live spec, borrowed for this call alone.
#[expect(unsafe_code, reason = "pops the live spec's last layout in place")]
unsafe fn drop_odd_layout(spec: *mut StationSpec, id: u32) {
    // SAFETY: The caller's contract; the borrow ends at the read.
    let count = unsafe { (*spec).renderdata.len() };
    if count & 1 != 0 {
        grf_msg!(
            1,
            "StationChangeInfo: Station {} defines an odd number of sprite layouts, dropping the last item",
            id
        );
        // SAFETY: As above; the logging has returned, and the borrow ends at the pop.
        unsafe { (*spec).renderdata.pop() };
    }
}

/// `_cur_gps.grffile->stations[id].get()` of an ID the file may not have: null where it has
/// none.
fn station_or_null(grffile: GRFFileRef<'_>, id: u16) -> *mut StationSpec {
    if usize::from(id) >= grffile.stations_size() {
        ptr::null_mut()
    } else {
        grffile.stations_get(usize::from(id))
    }
}

/// `StationChangeInfo`: define properties for stations.
///
/// # Safety
/// The module's contract.
#[expect(
    unsafe_code,
    reason = "reads and writes the file's live specs in place"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one original body, StationChangeInfo (newgrf/newgrf_act0_stations.cpp)"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "dtss.origin's int8_t members stored from buf.ReadByte()"
)]
pub(crate) unsafe fn station_change_info(
    c: &StationChangeCtx<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let (s, grffile) = (c.s, c.grffile);
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > NUM_STATIONS_PER_GRF {
        grf_msg!(
            1,
            "StationChangeInfo: Station {} is invalid, max {}, ignoring",
            last,
            NUM_STATIONS_PER_GRF
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    // Allocate station specs if necessary
    if grffile.stations_size() < last as usize {
        grffile.stations_resize(last as usize);
    }

    for id in first..last {
        let mut statspec = grffile.stations_get(id as usize);

        // Check that the station we are modifying is defined.
        if statspec.is_null() && prop != 0x08 {
            grf_msg!(
                2,
                "StationChangeInfo: Attempt to modify undefined station {}, ignoring",
                id
            );
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        // SAFETY: The module's contract: `statspec` is the file's live box, and every access
        // below is a field access of it that ends before the next reader call.
        unsafe {
            match prop {
                // Class ID
                0x08 => {
                    // Property 0x08 is special; it is where the station is allocated
                    if statspec.is_null() {
                        statspec = grffile.stations_make_unique(id as usize);
                    }

                    // Swap classid because we read it in BE meaning WAYP or DFLT
                    let classid = buf.read_dword()?;
                    (*statspec).class_index = StationClass::allocate(
                        classid.swap_bytes(),
                        StationClassID::STAT_CLASS_MAX,
                    );
                }

                // Define sprite layout
                0x09 => {
                    let tiles = buf.read_extended_byte()?;
                    (*statspec).renderdata.clear(); // delete earlier loaded stuff
                    (*statspec).renderdata.reserve(usize::from(tiles));

                    for t in 0..u32::from(tiles) {
                        let dts = renderdata_emplace_back(statspec);
                        (*dts).consistent_max_offset = u32::from(u16::MAX); // Spritesets are unknown, so no limit.

                        if buf.has_data(4) && buf.peek_dword()? == 0 {
                            buf.skip(4)?;
                            let dtss = &*s.origin.add((t % 8) as usize);
                            (*dts).ground = dtss.ground;
                            (*dts)
                                .seq
                                .edit(|seq| seq.extend_from_slice(dtss.get_sequence()));
                            continue;
                        }

                        newgrf_act2::read_sprite_layout_sprite(
                            buf,
                            ReadSpriteLayoutSprite {
                                read_flags: false,
                                invert_action1_flag: false,
                                use_cur_spritesets: false,
                                feature: GrfSpecFeature::GSF_STATIONS,
                                grf_sprite: ptr::addr_of_mut!((*dts).ground),
                                max_sprite_offset: None,
                                max_palette_offset: None,
                            },
                        )?;
                        // On error, bail out immediately. Temporary GRF data was already freed
                        if skip_sprites_negative() {
                            return Ok(ChangeInfoResult::CIR_DISABLED);
                        }

                        let mut tmp_layout: Vec<DrawTileSeqStruct> = Vec::new();
                        loop {
                            let delta_x = buf.read_byte()?;
                            if delta_x == 0x80 {
                                break;
                            }

                            // no relative bounding box support
                            tmp_layout.push(DrawTileSeqStruct::default());
                            let dtss = tmp_layout.as_mut_ptr().add(tmp_layout.len() - 1);
                            (*dtss).origin.x = delta_x as i8;
                            (*dtss).origin.y = buf.read_byte()? as i8;
                            (*dtss).origin.z = buf.read_byte()? as i8;
                            (*dtss).extent.x = buf.read_byte()?;
                            (*dtss).extent.y = buf.read_byte()?;
                            (*dtss).extent.z = buf.read_byte()?;

                            newgrf_act2::read_sprite_layout_sprite(
                                buf,
                                ReadSpriteLayoutSprite {
                                    read_flags: false,
                                    invert_action1_flag: true,
                                    use_cur_spritesets: false,
                                    feature: GrfSpecFeature::GSF_STATIONS,
                                    grf_sprite: ptr::addr_of_mut!((*dtss).image),
                                    max_sprite_offset: None,
                                    max_palette_offset: None,
                                },
                            )?;
                            // On error, bail out immediately. Temporary GRF data was already freed
                            if skip_sprites_negative() {
                                return Ok(ChangeInfoResult::CIR_DISABLED);
                            }
                        }
                        (*dts).seq = crate::industrytype::NativeVec::from_vec(tmp_layout);
                    }

                    // Number of layouts must be even, alternating X and Y
                    drop_odd_layout(statspec, id);
                }

                // Copy sprite layout
                0x0A => {
                    let srcid = buf.read_extended_byte()?;
                    let srcstatspec = station_or_null(grffile, srcid);

                    if srcstatspec.is_null() {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} is not defined, cannot copy sprite layout to {}.",
                            srcid,
                            id
                        );
                        continue;
                    }

                    // delete earlier loaded stuff; a copy from itself ends empty, as the
                    // original's does.
                    (*statspec).renderdata.clear();
                    let count = (*srcstatspec).renderdata.len();
                    (*statspec).renderdata.reserve(count);

                    for index in 0..count {
                        let layout = (&(*srcstatspec).renderdata)[index].clone();
                        (*statspec).renderdata.push(layout);
                    }
                }

                // Callback mask
                0x0B => {
                    (*statspec).callback_mask =
                        StationCallbackMasks::from_base(u16::from(buf.read_byte()?));
                }

                // Disallowed number of platforms
                0x0C => (*statspec).disallowed_platforms = buf.read_byte()?,

                // Disallowed platform lengths
                0x0D => (*statspec).disallowed_lengths = buf.read_byte()?,

                // Define custom layout
                0x0E => {
                    while buf.has_data(1) {
                        let length = buf.read_byte()?;
                        let number = buf.read_byte()?;

                        if length == 0 || number == 0 {
                            break;
                        }

                        let count = usize::from(length) * usize::from(number);
                        let buf_layout = std::slice::from_raw_parts(buf.read_bytes(count)?, count);

                        // Create entry in layouts and assign the layout to it.
                        let key = crate::newgrf_station::get_station_layout_key(number, length);
                        let layout = (*statspec).layout_entry(key);
                        layout.edit(|layout| {
                            layout.clear();
                            layout.extend_from_slice(buf_layout);
                        });
                        // The layout's bytes, which stay in place until the spec changes
                        // again; no borrow of the spec is live across the log below.
                        let tiles = layout.as_mut_ptr();

                        // Ensure the first bit, axis, is zero. The rest of the value is
                        // validated during rendering, as we don't know the range yet.
                        for index in 0..count {
                            let tile = tiles.add(index).read();
                            if tile & !1 != tile {
                                grf_msg!(
                                    1,
                                    "StationChangeInfo: Invalid tile {} in layout {}x{}",
                                    tile,
                                    length,
                                    number
                                );
                                tiles.add(index).write(tile & !1);
                            }
                        }
                    }
                }

                // Copy custom layout
                0x0F => {
                    let srcid = buf.read_extended_byte()?;
                    let srcstatspec = station_or_null(grffile, srcid);

                    if srcstatspec.is_null() {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} is not defined, cannot copy tile layout to {}.",
                            srcid,
                            id
                        );
                        continue;
                    }

                    let layouts = (*srcstatspec).layouts.clone();
                    (*statspec).layouts = layouts;
                }

                // Little/lots cargo threshold
                0x10 => (*statspec).cargo_threshold = buf.read_word()?,

                // Pylon placement, overhead wire placement and blocked tiles
                0x11 | 0x14 | 0x15 => {
                    let value = buf.read_byte()?;
                    let flag = match prop {
                        0x11 => TileFlag::Pylons,
                        0x14 => TileFlag::NoWires,
                        _ => TileFlag::Blocked,
                    };
                    let tileflags = &mut (*statspec).tileflags;
                    if tileflags.len() < 8 {
                        tileflags.resize(8, TileFlags::EMPTY);
                    }
                    for j in 0..8 {
                        tileflags[usize::from(j)].set(flag, has_bit(value, j));
                    }
                }

                // Cargo types for random triggers
                0x12 => {
                    (*statspec).cargo_triggers = if grffile.grf_version() >= 7 {
                        crate::engine_loading::translate_refit_mask(buf.read_dword()?, grffile)
                    } else {
                        CargoTypes::from_base(u64::from(buf.read_dword()?))
                    };
                }

                // General flags
                0x13 => (*statspec).flags = StationSpecFlags::from_base(buf.read_byte()?),

                // Animation info
                0x16 => {
                    (*statspec).animation.frames = buf.read_byte()?;
                    (*statspec).animation.status =
                        AnimationStatus::from_underlying(buf.read_byte()?);
                }

                // Animation speed
                0x17 => (*statspec).animation.speed = buf.read_byte()?,

                // Animation triggers
                0x18 => {
                    (*statspec).animation.triggers =
                        StationAnimationTriggers::from_base(buf.read_word()?);
                }

                // 0x19 road routing (not implemented)

                // Advanced sprite layout
                0x1A => {
                    let tiles = buf.read_extended_byte()?;
                    (*statspec).renderdata.clear(); // delete earlier loaded stuff
                    (*statspec).renderdata.reserve(usize::from(tiles));

                    for _ in 0..tiles {
                        let dts = renderdata_emplace_back(statspec);
                        let num_building_sprites = buf.read_byte()?;
                        // On error, bail out immediately. Temporary GRF data was already freed
                        if newgrf_act2::read_sprite_layout(
                            buf,
                            ReadSpriteLayout {
                                num_building_sprites: u32::from(num_building_sprites),
                                use_cur_spritesets: false,
                                feature: GrfSpecFeature::GSF_STATIONS,
                                allow_var10: true,
                                no_z_position: false,
                                dts,
                            },
                        )? {
                            return Ok(ChangeInfoResult::CIR_DISABLED);
                        }
                    }

                    // Number of layouts must be even, alternating X and Y
                    drop_odd_layout(statspec, id);
                }

                // Minimum bridge height (not implemented)
                0x1B => {
                    buf.read_word()?;
                    buf.read_word()?;
                    buf.read_word()?;
                    buf.read_word()?;
                }

                // Station Name
                0x1C => crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    ptr::addr_of_mut!((*statspec).name),
                ),

                // Station Class name
                0x1D => crate::newgrf_class::add_class_name_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    statspec.cast_const(),
                ),

                // Extended tile flags (replaces prop 11, 14 and 15)
                0x1E => {
                    let tiles = usize::from(buf.read_extended_byte()?);
                    let flags = std::slice::from_raw_parts(buf.read_bytes(tiles)?, tiles);
                    (*statspec).tileflags.edit(|tileflags| {
                        tileflags.clear();
                        tileflags.extend(flags.iter().copied().map(TileFlags::from_base));
                    });
                }

                // Badge list
                0x1F => {
                    let badges = crate::newgrf_act0::read_badge_list(
                        grffile,
                        buf,
                        GrfSpecFeature::GSF_STATIONS,
                    )?;
                    (*statspec).badges = crate::industrytype::NativeVec::from_vec(badges);
                }

                // Minimum bridge height (extended) and disallowed bridge pillars
                0x20 | 0x21 => {
                    let tiles = usize::from(buf.read_extended_byte()?);
                    if (*statspec).bridgeable_info.len() < tiles {
                        (*statspec)
                            .bridgeable_info
                            .resize(tiles, BridgeableTileInfo::DEFAULT);
                    }
                    for j in 0..tiles {
                        let value = buf.read_byte()?;
                        let info = &mut (&mut (*statspec).bridgeable_info)[j];
                        if prop == 0x20 {
                            info.height = value;
                        } else {
                            info.disallowed_pillars = BridgePillarFlags::from_base(value);
                        }
                    }
                }

                _ => ret = ChangeInfoResult::CIR_UNKNOWN,
            }
        }
    }

    Ok(ret)
}

/// `IgnoreRoadStopProperty`: ignore properties for roadstops.
fn ignore_road_stop_property(
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let ret = ChangeInfoResult::CIR_SUCCESS;

    match prop {
        0x09 | 0x0C | 0x0F | 0x11 => {
            buf.read_byte()?;
        }

        0x0A | 0x0B | 0x0E | 0x10 | 0x15 => {
            buf.read_word()?;
        }

        0x08 | 0x0D | 0x12 => {
            buf.read_dword()?;
        }

        0x13 | 0x14 => {
            let count = usize::from(buf.read_extended_byte()?);
            buf.skip(count)?;
        }

        // Badge list
        0x16 => crate::newgrf_act0::skip_badge_list(buf)?,

        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }

    Ok(ret)
}

/// `RoadStopChangeInfo`: define properties for road stops.
///
/// # Safety
/// The module's contract.
#[expect(
    unsafe_code,
    reason = "reads and writes the file's live specs in place"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "static_cast<RoadStopSpecFlags>(buf.ReadDWord()), whose storage is uint8_t"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one original body, RoadStopChangeInfo (newgrf/newgrf_act0_roadstops.cpp)"
)]
pub(crate) unsafe fn road_stop_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > crate::newgrf_roadstop::NUM_ROADSTOPS_PER_GRF {
        grf_msg!(
            1,
            "RoadStopChangeInfo: RoadStop {} is invalid, max {}, ignoring",
            last,
            crate::newgrf_roadstop::NUM_ROADSTOPS_PER_GRF
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    if grffile.roadstops_size() < last as usize {
        grffile.roadstops_resize(last as usize);
    }

    for id in first..last {
        let mut rs = grffile.roadstops_get(id as usize);

        if rs.is_null() && prop != 0x08 {
            grf_msg!(
                1,
                "RoadStopChangeInfo: Attempt to modify undefined road stop {}, ignoring",
                id
            );
            let cir = ignore_road_stop_property(prop, buf)?;
            if cir > ret {
                ret = cir;
            }
            continue;
        }

        // SAFETY: The module's contract: `rs` is the file's live box, and every access below is
        // a field access of it that ends before the next reader call.
        unsafe {
            match prop {
                // Road Stop Class ID
                0x08 => {
                    if rs.is_null() {
                        rs = grffile.roadstops_make_unique(id as usize);
                    }

                    let classid = buf.read_dword()?;
                    (*rs).class_index = RoadStopClass::allocate(
                        classid.swap_bytes(),
                        RoadStopClassID::ROADSTOP_CLASS_MAX,
                    );
                }

                // Road stop type
                0x09 => {
                    (*rs).stop_type = RoadStopAvailabilityType::from_underlying(buf.read_byte()?);
                }

                // Road Stop Name
                0x0A => crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    ptr::addr_of_mut!((*rs).name),
                ),

                // Road Stop Class name
                0x0B => crate::newgrf_class::add_class_name_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(buf.read_word()?)),
                    rs.cast_const(),
                ),

                // The draw modes
                0x0C => (*rs).draw_mode = RoadStopDrawModes::from_base(buf.read_byte()?),

                // Cargo types for random triggers
                0x0D => {
                    (*rs).cargo_triggers =
                        crate::engine_loading::translate_refit_mask(buf.read_dword()?, grffile);
                }

                // Animation info
                0x0E => {
                    (*rs).animation.frames = buf.read_byte()?;
                    (*rs).animation.status = AnimationStatus::from_underlying(buf.read_byte()?);
                }

                // Animation speed
                0x0F => (*rs).animation.speed = buf.read_byte()?,

                // Animation triggers
                0x10 => {
                    (*rs).animation.triggers =
                        StationAnimationTriggers::from_base(buf.read_word()?);
                }

                // Callback mask
                0x11 => (*rs).callback_mask = RoadStopCallbackMasks::from_base(buf.read_byte()?),

                // General flags. Future-proofing, size this as 4 bytes, but we only need two
                // byte's worth of flags at present
                0x12 => (*rs).flags = RoadStopSpecFlags::from_base(buf.read_dword()? as u8),

                // Minimum bridge height and disallowed pillars for each of the roadstop's tile
                // layouts.
                0x13 | 0x14 => {
                    let tiles = usize::from(buf.read_extended_byte()?);
                    for j in 0..tiles {
                        if j < (*rs).bridgeable_info.len() {
                            let value = buf.read_byte()?;
                            if prop == 0x13 {
                                (*rs).bridgeable_info[j].height = value;
                            } else {
                                (*rs).bridgeable_info[j].disallowed_pillars =
                                    BridgePillarFlags::from_base(value);
                            }
                        } else {
                            buf.read_byte()?;
                        }
                    }
                }

                // Cost multipliers
                0x15 => {
                    (*rs).build_cost_multiplier = buf.read_byte()?;
                    (*rs).clear_cost_multiplier = buf.read_byte()?;
                }

                // Badge list
                0x16 => {
                    let badges = crate::newgrf_act0::read_badge_list(
                        grffile,
                        buf,
                        GrfSpecFeature::GSF_ROADSTOPS,
                    )?;
                    (*rs).badges = crate::industrytype::NativeVec::from_vec(badges);
                }

                _ => ret = ChangeInfoResult::CIR_UNKNOWN,
            }
        }
    }

    Ok(ret)
}

/// `AddBadgeToSpecs(file.stations, GSF_STATIONS, badge)` and
/// `AddBadgeToSpecs(file.roadstops, GSF_ROADSTOPS, badge)` of `FinaliseBadges`: add `badge` to
/// each spec of one kind that the file defines; whether there is any, for which the original
/// sets the feature on the badge.
///
/// # Safety
/// `file` is a loaded file; serialized by the game-state mutex.
#[expect(unsafe_code, reason = "pushes onto the file's specs in place")]
unsafe fn add_badge_to_specs(file: *const GRFFile, road_stops: bool, badge: BadgeID) -> bool {
    let mut any = false;
    // SAFETY: The caller's contract; each spec is the file's live box, which no other reference
    // reaches, borrowed for one push.
    unsafe {
        if road_stops {
            for &spec in &(*file).roadstops {
                if !spec.is_null() {
                    (*spec).badges.push(badge);
                    any = true;
                }
            }
        } else {
            for &spec in &(*file).stations {
                if !spec.is_null() {
                    (*spec).badges.push(badge);
                    any = true;
                }
            }
        }
    }
    any
}

/// `AddBadgeToSpecs(file.stations, GSF_STATIONS, badge)` of `FinaliseBadges`, which sets
/// `GSF_STATIONS` on the badge where this answers 1.
///
/// # Safety
/// `file` is a loaded file; serialized by the game-state mutex.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_file_badge(file: *const GRFFile, badge: u32) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(unsafe { add_badge_to_specs(file, false, BadgeID::from_base(badge)) })
}

/// `AddBadgeToSpecs(file.roadstops, GSF_ROADSTOPS, badge)` of `FinaliseBadges`, which sets
/// `GSF_ROADSTOPS` on the badge where this answers 1.
///
/// # Safety
/// `file` is a loaded file; serialized by the game-state mutex.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_road_stop_file_badge(file: *const GRFFile, badge: u32) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(unsafe { add_badge_to_specs(file, true, BadgeID::from_base(badge)) })
}
