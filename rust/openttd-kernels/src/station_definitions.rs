/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station and road-stop Action0 definitions and cargo group publication.
//! Native GRF/spec shells and payload containers stay canonical. Each entry borrows
//! a live reader under the game-state mutex. No spec borrow crosses layout parsing:
//! disabling a GRF may destroy it. A failed read returns through Action 0's dispatch.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::missing_safety_doc,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
use crate::bitmath_func::has_bit;
use crate::cargo_type::CargoTypes;
use crate::debug::grf_msg;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_act2::{self, ReadSpriteLayout, ReadSpriteLayoutSprite};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_layout::{DrawTileSeqStruct, NewGRFSpriteLayout, Sequence, SequenceStorage};
use crate::newgrf_loading::Services as LoadingServices;
use crate::newgrf_roadstop::{RoadStopAvailabilityType, RoadStopClassID, RoadStopDrawModes};
use crate::newgrf_station::{StationClassID, StationSpecFlags};
use crate::newgrf_text_type::GRFStringID;
use crate::station_cmd::{RailSpec, RoadSpec};
use std::ptr;
/// `NUM_STATIONS_PER_GRF`: the maximum number of stations a single GRF is
/// allowed to add.
const NUM_STATIONS_PER_GRF: u32 = u16::MAX as u32 - 1;
#[repr(C)]
pub struct Services {
    sequence_construct: unsafe extern "C" fn(*mut SequenceStorage) -> *mut Sequence,
    sequence_destroy: unsafe extern "C" fn(*mut Sequence),
    shared: *const crate::services::Services,
    station_class: unsafe extern "C" fn(*mut RailSpec, u16) -> (),
    station_cargo_triggers: unsafe extern "C" fn(*mut RailSpec, u64) -> (),
    station_callback_mask: unsafe extern "C" fn(*mut RailSpec, u8) -> (),
    station_flags: unsafe extern "C" fn(*mut RailSpec, u8) -> (),
    station_set_group: unsafe extern "C" fn(
        *mut RailSpec,
        u8,
        *const crate::newgrf_spritegroup::SpriteGroup,
    ) -> (),
    road_class: unsafe extern "C" fn(*mut RoadSpec, u16) -> (),
    road_cargo_triggers: unsafe extern "C" fn(*mut RoadSpec, u64) -> (),
    road_callback_mask: unsafe extern "C" fn(*mut RoadSpec, u8) -> (),
    road_flags: unsafe extern "C" fn(*mut RoadSpec, u32) -> (),
    road_set_group: unsafe extern "C" fn(
        *mut RoadSpec,
        u8,
        *const crate::newgrf_spritegroup::SpriteGroup,
    ) -> (),
    station_disallowed_platforms: unsafe extern "C" fn(*mut RailSpec, u8) -> (),
    station_disallowed_lengths: unsafe extern "C" fn(*mut RailSpec, u8) -> (),
    station_cargo_threshold: unsafe extern "C" fn(*mut RailSpec, u16) -> (),
    road_stop_type: unsafe extern "C" fn(*mut RoadSpec, u8) -> (),
    road_draw_mode: unsafe extern "C" fn(*mut RoadSpec, u8) -> (),
    road_build_cost: unsafe extern "C" fn(*mut RoadSpec, u8) -> (),
    road_clear_cost: unsafe extern "C" fn(*mut RoadSpec, u8) -> (),
    station_render_clear: unsafe extern "C" fn(*mut RailSpec) -> (),
    station_render_reserve: unsafe extern "C" fn(*mut RailSpec, u16) -> (),
    station_render_size: unsafe extern "C" fn(*const RailSpec) -> usize,
    station_render_append: unsafe extern "C" fn(*mut RailSpec) -> *mut NewGRFSpriteLayout,
    station_render_pop: unsafe extern "C" fn(*mut RailSpec) -> (),
    station_render_copy_append: unsafe extern "C" fn(*mut RailSpec, *const RailSpec, usize) -> (),
    sequence_append: unsafe extern "C" fn(*mut Sequence) -> *mut DrawTileSeqStruct,
    layout_sequence_move: unsafe extern "C" fn(*mut NewGRFSpriteLayout, *mut Sequence),
    layout_original: unsafe extern "C" fn(*mut NewGRFSpriteLayout, u32) -> (),
    station_custom_assign: unsafe extern "C" fn(*mut RailSpec, u16, *const u8, usize) -> (),
    station_custom_tile: unsafe extern "C" fn(*mut RailSpec, u16, usize, u8) -> (),
    station_custom_copy: unsafe extern "C" fn(*mut RailSpec, *const RailSpec) -> (),
    station_tileflags_size: unsafe extern "C" fn(*const RailSpec) -> usize,
    station_tileflags_resize: unsafe extern "C" fn(*mut RailSpec, usize) -> (),
    station_pylons: unsafe extern "C" fn(*mut RailSpec, u8, bool) -> (),
    station_wires: unsafe extern "C" fn(*mut RailSpec, u8, bool) -> (),
    station_blocked: unsafe extern "C" fn(*mut RailSpec, u8, bool) -> (),
    station_tileflags_assign: unsafe extern "C" fn(*mut RailSpec, *const u8, usize) -> (),
    station_bridge_size: unsafe extern "C" fn(*const RailSpec) -> usize,
    station_bridge_resize: unsafe extern "C" fn(*mut RailSpec, usize) -> (),
    road_bridge_size: unsafe extern "C" fn(*const RoadSpec) -> usize,
    station_bridge_height: unsafe extern "C" fn(*mut RailSpec, usize, u8) -> (),
    station_bridge_pillars: unsafe extern "C" fn(*mut RailSpec, usize, u8) -> (),
    road_bridge_height: unsafe extern "C" fn(*mut RoadSpec, usize, u8) -> (),
    road_bridge_pillars: unsafe extern "C" fn(*mut RoadSpec, usize, u8) -> (),
}
impl Services {
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: `GetStationDefinitionServices` points at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationSequenceStorage" ["station_service"] => SequenceStorage { storage };
    "OpenTTDStationDefinitionServices" ["station_service"] => Services { sequence_construct, sequence_destroy, shared, station_class, station_cargo_triggers, station_callback_mask, station_flags, station_set_group, road_class, road_cargo_triggers, road_callback_mask, road_flags, road_set_group, station_disallowed_platforms, station_disallowed_lengths, station_cargo_threshold, road_stop_type, road_draw_mode, road_build_cost, road_clear_cost, station_render_clear, station_render_reserve, station_render_size, station_render_append, station_render_pop, station_render_copy_append, sequence_append, layout_sequence_move, layout_original, station_custom_assign, station_custom_tile, station_custom_copy, station_tileflags_size, station_tileflags_resize, station_pylons, station_wires, station_blocked, station_tileflags_assign, station_bridge_size, station_bridge_resize, road_bridge_size, station_bridge_height, station_bridge_pillars, road_bridge_height, road_bridge_pillars };
}

/// The `_cur_gps` loading state that `StationChangeInfo` reads, with the
/// native tables it writes through.
pub(crate) struct StationChangeCtx<'a> {
    pub(crate) s: &'a Services,
    pub(crate) loading: &'a LoadingServices,
    /// `_cur_gps.grffile`.
    pub(crate) grffile: GRFFileRef<'a>,
}

/// `std::vector<DrawTileSeqStruct> tmp_layout` of property 0x09, constructed in its storage
/// and destroyed when the guard leaves scope, as the original's local is. The guard borrows
/// the storage for its lifetime, so the vector stays at one address and is never moved.
struct TmpLayout<'a> {
    s: &'a Services,
    sequence: *mut Sequence,
    storage: std::marker::PhantomData<&'a mut SequenceStorage>,
}
impl<'a> TmpLayout<'a> {
    fn new(s: &'a Services, storage: &'a mut SequenceStorage) -> Self {
        // SAFETY: The storage stays borrowed while the guard lives.
        let sequence = unsafe { (s.sequence_construct)(storage) };
        Self {
            s,
            sequence,
            storage: std::marker::PhantomData,
        }
    }
}
impl Drop for TmpLayout<'_> {
    fn drop(&mut self) {
        // SAFETY: The vector `new` constructed, destroyed once.
        unsafe { (self.s.sequence_destroy)(self.sequence) };
    }
}

/// `StationChangeInfo`: define properties for stations.
pub(crate) unsafe fn station_change_info(
    c: &StationChangeCtx<'_>,
    first: u32,
    last: u32,
    prop: i32,
    reader: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let (s, loading, grffile) = (c.s, c.loading, c.grffile);
    let action2 = loading.action2();
    unsafe {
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
        let mut result = ChangeInfoResult::CIR_SUCCESS;
        for id in first..last {
            let mut spec = grffile.stations_get(id as usize);
            // Check that the station we are modifying is defined.
            if spec.is_null() && prop != 0x08 {
                grf_msg!(
                    2,
                    "StationChangeInfo: Attempt to modify undefined station {}, ignoring",
                    id
                );
                return Ok(ChangeInfoResult::CIR_INVALID_ID);
            }
            match prop {
                // Class ID
                0x08 => {
                    // Property 0x08 is special; it is where the station is allocated
                    if spec.is_null() {
                        spec = grffile.stations_make_unique(id as usize);
                    }
                    // Swap classid because we read it in BE meaning WAYP or DFLT
                    let class = crate::newgrf_station::StationClass::allocate(
                        reader.read_dword()?.swap_bytes(),
                        StationClassID::STAT_CLASS_MAX,
                    );
                    (s.station_class)(spec, class.to_underlying());
                }
                // Define sprite layout
                0x09 => {
                    let tiles = reader.read_extended_byte()?;
                    // delete earlier loaded stuff
                    (s.station_render_clear)(spec);
                    (s.station_render_reserve)(spec, tiles);
                    for tile in 0..tiles {
                        let layout = (s.station_render_append)(spec);
                        let fields = (action2.layout_storage)(layout);
                        // Spritesets are unknown, so no limit.
                        fields.consistent_max_offset.write(u32::from(u16::MAX));
                        if reader.has_data(4) && reader.peek_dword()? == 0 {
                            reader.skip(4)?;
                            (s.layout_original)(layout, u32::from(tile) % 8);
                            continue;
                        }
                        newgrf_act2::read_sprite_layout_sprite(
                            loading,
                            reader,
                            ReadSpriteLayoutSprite {
                                read_flags: false,
                                invert_action1_flag: false,
                                use_cur_spritesets: false,
                                feature: GrfSpecFeature::GSF_STATIONS,
                                grf_sprite: fields.ground,
                                max_sprite_offset: None,
                                max_palette_offset: None,
                            },
                        )?;
                        // On error, bail out immediately. Temporary GRF data was already freed
                        if (*crate::newgrf_loading::cur_gps()).skip_sprites < 0 {
                            return Ok(ChangeInfoResult::CIR_DISABLED);
                        }
                        let mut tmp_layout_storage = SequenceStorage::new();
                        let tmp_layout = TmpLayout::new(s, &mut tmp_layout_storage);
                        let sequence = tmp_layout.sequence;
                        loop {
                            let delta_x = reader.read_byte()?;
                            if delta_x == 0x80 {
                                break;
                            }
                            let item = (s.sequence_append)(sequence);
                            let fields = (action2.sequence_storage)(item);
                            // no relative bounding box support
                            fields.origin_x.write(delta_x as i8);
                            fields.origin_y.write(reader.read_byte()? as i8);
                            fields.origin_z.write(reader.read_byte()? as i8);
                            fields.extent_x.write(reader.read_byte()?);
                            fields.extent_y.write(reader.read_byte()?);
                            fields.extent_z.write(reader.read_byte()?);
                            newgrf_act2::read_sprite_layout_sprite(
                                loading,
                                reader,
                                ReadSpriteLayoutSprite {
                                    read_flags: false,
                                    invert_action1_flag: true,
                                    use_cur_spritesets: false,
                                    feature: GrfSpecFeature::GSF_STATIONS,
                                    grf_sprite: fields.image,
                                    max_sprite_offset: None,
                                    max_palette_offset: None,
                                },
                            )?;
                            // On error, bail out immediately. Temporary GRF data was already freed
                            if (*crate::newgrf_loading::cur_gps()).skip_sprites < 0 {
                                return Ok(ChangeInfoResult::CIR_DISABLED);
                            }
                        }
                        (s.layout_sequence_move)(layout, sequence);
                    }
                    // Number of layouts must be even, alternating X and Y
                    if (s.station_render_size)(spec) & 1 != 0 {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} defines an odd number of sprite layouts, dropping the last item",
                            id
                        );
                        (s.station_render_pop)(spec);
                    }
                }
                // Copy sprite layout
                0x0a => {
                    let source_id = reader.read_extended_byte()?;
                    let source = if usize::from(source_id) >= grffile.stations_size() {
                        ptr::null_mut()
                    } else {
                        grffile.stations_get(usize::from(source_id))
                    };
                    if source.is_null() {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} is not defined, cannot copy sprite layout to {}.",
                            source_id,
                            id
                        );
                        continue;
                    }
                    // delete earlier loaded stuff; this clears before observing
                    // the source, including self-copy.
                    (s.station_render_clear)(spec);
                    let count = (s.station_render_size)(source);
                    (s.station_render_reserve)(spec, count as u16);
                    for index in 0..count {
                        (s.station_render_copy_append)(spec, source, index);
                    }
                }
                // Callback mask
                0x0b => (s.station_callback_mask)(spec, reader.read_byte()?),
                // Disallowed number of platforms
                0x0c => (s.station_disallowed_platforms)(spec, reader.read_byte()?),
                // Disallowed platform lengths
                0x0d => (s.station_disallowed_lengths)(spec, reader.read_byte()?),
                // Define custom layout
                0x0e => {
                    while reader.has_data(1) {
                        let length = reader.read_byte()?;
                        let number = reader.read_byte()?;
                        if length == 0 || number == 0 {
                            break;
                        }
                        let count = usize::from(length) * usize::from(number);
                        let data = reader.read_bytes(count)?;
                        // Create entry in layouts and assign the layout to it.
                        let key = crate::newgrf_station::get_station_layout_key(number, length);
                        (s.station_custom_assign)(spec, key, data, count);
                        // Ensure the first bit, axis, is zero. The rest of the value is
                        // validated during rendering, as we don't know the range yet.
                        for index in 0..count {
                            let tile = data.add(index).read();
                            if tile & !1 != tile {
                                grf_msg!(
                                    1,
                                    "StationChangeInfo: Invalid tile {} in layout {}x{}",
                                    tile,
                                    length,
                                    number
                                );
                                (s.station_custom_tile)(spec, key, index, tile & !1);
                            }
                        }
                    }
                }
                // Copy custom layout
                0x0f => {
                    let source_id = reader.read_extended_byte()?;
                    let source = if usize::from(source_id) >= grffile.stations_size() {
                        ptr::null_mut()
                    } else {
                        grffile.stations_get(usize::from(source_id))
                    };
                    if source.is_null() {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} is not defined, cannot copy tile layout to {}.",
                            source_id,
                            id
                        );
                        continue;
                    }
                    (s.station_custom_copy)(spec, source);
                }
                // Little/lots cargo threshold
                0x10 => (s.station_cargo_threshold)(spec, reader.read_word()?),
                // Pylon placement, overhead wire placement and blocked tiles
                0x11 | 0x14 | 0x15 => {
                    let value = reader.read_byte()?;
                    if (s.station_tileflags_size)(spec) < 8 {
                        (s.station_tileflags_resize)(spec, 8);
                    }
                    let set = match prop {
                        0x11 => s.station_pylons,
                        0x14 => s.station_wires,
                        _ => s.station_blocked,
                    };
                    for index in 0..8 {
                        set(spec, index, has_bit(value, index));
                    }
                }
                // Cargo types for random triggers
                0x12 => {
                    let value = reader.read_dword()?;
                    let cargo = if grffile.grf_version() >= 7 {
                        crate::engine_loading::translate_refit_mask(value, grffile)
                    } else {
                        CargoTypes::from_base(u64::from(value))
                    };
                    (s.station_cargo_triggers)(spec, cargo.base());
                }
                // General flags
                0x13 => (s.station_flags)(
                    spec,
                    StationSpecFlags::from_base(reader.read_byte()?).base(),
                ),
                // Animation info
                0x16 => {
                    (s.shared().specs().station().animation().set_frames)(
                        spec,
                        reader.read_byte()?,
                    );
                    (s.shared().specs().station().animation().set_status)(
                        spec,
                        reader.read_byte()?,
                    );
                }
                // Animation speed
                0x17 => {
                    (s.shared().specs().station().animation().set_speed)(spec, reader.read_byte()?);
                }
                // Animation triggers
                0x18 => (s.shared().specs().station().animation().set_triggers)(
                    spec,
                    reader.read_word()?,
                ),
                // 0x19 road routing (not implemented)

                // Advanced sprite layout
                0x1a => {
                    let tiles = reader.read_extended_byte()?;
                    // delete earlier loaded stuff
                    (s.station_render_clear)(spec);
                    (s.station_render_reserve)(spec, tiles);
                    for _ in 0..tiles {
                        let layout = (s.station_render_append)(spec);
                        let count = reader.read_byte()?;
                        // On error, bail out immediately. Temporary GRF data was already freed
                        if newgrf_act2::read_sprite_layout(
                            loading,
                            reader,
                            ReadSpriteLayout {
                                num_building_sprites: u32::from(count),
                                use_cur_spritesets: false,
                                feature: GrfSpecFeature::GSF_STATIONS,
                                allow_var10: true,
                                no_z_position: false,
                                dts: layout,
                            },
                        )? {
                            return Ok(ChangeInfoResult::CIR_DISABLED);
                        }
                    }
                    // Number of layouts must be even, alternating X and Y
                    if (s.station_render_size)(spec) & 1 != 0 {
                        grf_msg!(
                            1,
                            "StationChangeInfo: Station {} defines an odd number of sprite layouts, dropping the last item",
                            id
                        );
                        (s.station_render_pop)(spec);
                    }
                }
                // Minimum bridge height (not implemented)
                0x1b => {
                    for _ in 0..4 {
                        reader.read_word()?;
                    }
                }
                // Station Name
                0x1c => crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(reader.read_word()?)),
                    (s.shared().specs().station().name)(spec).cast(),
                ),
                // Station Class name
                0x1d => crate::newgrf_class::add_class_name_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(reader.read_word()?)),
                    spec.cast_const(),
                ),
                // Extended tile flags (replaces prop 11, 14 and 15)
                0x1e => {
                    let tiles = usize::from(reader.read_extended_byte()?);
                    let data = reader.read_bytes(tiles)?;
                    (s.station_tileflags_assign)(spec, data, tiles);
                }
                // Badge list
                0x1f => crate::newgrf_act0::assign_badge_list(
                    grffile,
                    reader,
                    GrfSpecFeature::GSF_STATIONS,
                    (s.shared().specs().station().badge_list)(spec),
                )?,
                // Minimum bridge height (extended) and disallowed bridge pillars
                0x20 | 0x21 => {
                    let tiles = usize::from(reader.read_extended_byte()?);
                    if (s.station_bridge_size)(spec) < tiles {
                        (s.station_bridge_resize)(spec, tiles);
                    }
                    let write = if prop == 0x20 {
                        s.station_bridge_height
                    } else {
                        s.station_bridge_pillars
                    };
                    for index in 0..tiles {
                        write(spec, index, reader.read_byte()?);
                    }
                }
                _ => result = ChangeInfoResult::CIR_UNKNOWN,
            }
        }
        Ok(result)
    }
}
/// `IgnoreRoadStopProperty`: ignore properties for roadstops.
fn ignore_road_stop_property(
    prop: i32,
    reader: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    match prop {
        0x09 | 0x0c | 0x0f | 0x11 => {
            reader.read_byte()?;
        }
        0x0a | 0x0b | 0x0e | 0x10 | 0x15 => {
            reader.read_word()?;
        }
        0x08 | 0x0d | 0x12 => {
            reader.read_dword()?;
        }
        0x13 | 0x14 => {
            let count = usize::from(reader.read_extended_byte()?);
            reader.skip(count)?;
        }
        // Badge list
        0x16 => crate::newgrf_act0::skip_badge_list(reader)?,
        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }
    Ok(ChangeInfoResult::CIR_SUCCESS)
}
/// `RoadStopChangeInfo`: define properties for road stops.
pub(crate) unsafe fn road_stop_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    reader: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    unsafe {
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
        let mut result = ChangeInfoResult::CIR_SUCCESS;
        for id in first..last {
            let mut spec = grffile.roadstops_get(id as usize);
            if spec.is_null() && prop != 0x08 {
                grf_msg!(
                    1,
                    "RoadStopChangeInfo: Attempt to modify undefined road stop {}, ignoring",
                    id
                );
                result = result.max(ignore_road_stop_property(prop, reader)?);
                continue;
            }
            match prop {
                // Road Stop Class ID
                0x08 => {
                    if spec.is_null() {
                        spec = grffile.roadstops_make_unique(id as usize);
                    }
                    // The class label is read with big-endian meaning: WAYP or DFLT.
                    let label = reader.read_dword()?.swap_bytes();
                    let class = crate::newgrf_roadstop::RoadStopClass::allocate(
                        label,
                        RoadStopClassID::ROADSTOP_CLASS_MAX,
                    );
                    (s.road_class)(spec, class.to_underlying());
                }
                // Road stop type
                0x09 => (s.road_stop_type)(
                    spec,
                    RoadStopAvailabilityType::from_underlying(reader.read_byte()?).to_underlying(),
                ),
                // Road Stop Name
                0x0a => crate::newgrf_stringmapping::add_string_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(reader.read_word()?)),
                    (s.shared().specs().road_stop().name)(spec).cast(),
                ),
                // Road Stop Class name
                0x0b => crate::newgrf_class::add_class_name_for_mapping(
                    grffile,
                    GRFStringID::from_base(u32::from(reader.read_word()?)),
                    spec.cast_const(),
                ),
                // The draw modes
                0x0c => (s.road_draw_mode)(
                    spec,
                    RoadStopDrawModes::from_base(reader.read_byte()?).base(),
                ),
                // Cargo types for random triggers
                0x0d => {
                    let cargo =
                        crate::engine_loading::translate_refit_mask(reader.read_dword()?, grffile);
                    (s.road_cargo_triggers)(spec, cargo.base());
                }
                // Animation info
                0x0e => {
                    (s.shared().specs().road_stop().animation().set_frames)(
                        spec,
                        reader.read_byte()?,
                    );
                    (s.shared().specs().road_stop().animation().set_status)(
                        spec,
                        reader.read_byte()?,
                    );
                }
                // Animation speed
                0x0f => (s.shared().specs().road_stop().animation().set_speed)(
                    spec,
                    reader.read_byte()?,
                ),
                // Animation triggers
                0x10 => (s.shared().specs().road_stop().animation().set_triggers)(
                    spec,
                    reader.read_word()?,
                ),
                // Callback mask
                0x11 => (s.road_callback_mask)(spec, reader.read_byte()?),
                // General flags. Future-proofing, size this as 4 bytes, but we only
                // need two byte's worth of flags at present. Preserve the native
                // narrowing point.
                0x12 => (s.road_flags)(spec, reader.read_dword()?),
                // Minimum bridge height and disallowed pillars for each of the
                // roadstop's tile layouts.
                0x13 | 0x14 => {
                    let tiles = usize::from(reader.read_extended_byte()?);
                    let write = if prop == 0x13 {
                        s.road_bridge_height
                    } else {
                        s.road_bridge_pillars
                    };
                    for index in 0..tiles {
                        if index < (s.road_bridge_size)(spec) {
                            write(spec, index, reader.read_byte()?);
                        } else {
                            reader.read_byte()?;
                        }
                    }
                }
                // Cost multipliers
                0x15 => {
                    (s.road_build_cost)(spec, reader.read_byte()?);
                    (s.road_clear_cost)(spec, reader.read_byte()?);
                }
                // Badge list
                0x16 => crate::newgrf_act0::assign_badge_list(
                    grffile,
                    reader,
                    GrfSpecFeature::GSF_ROADSTOPS,
                    (s.shared().specs().road_stop().badge_list)(spec),
                )?,
                _ => result = ChangeInfoResult::CIR_UNKNOWN,
            }
        }
        Ok(result)
    }
}
/// `CargoTypeMapSpriteGroupHandler<GSF_STATIONS>::MapSpecific`.
pub(crate) unsafe fn station_map_specific(
    s: *const Services,
    grffile: GRFFileRef<'_>,
    id: u16,
    cid: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    let s = unsafe { &*s };
    // CargoTypeMapSpriteGroupHandler uses GSF_STATIONS for both native spec types.
    let cargo = crate::newgrf_act3::translate_cargo(GrfSpecFeature::GSF_STATIONS, cid, grffile);
    if !crate::cargo_type::is_valid_cargo_type(cargo) {
        return;
    }
    let spec = if usize::from(id) < grffile.stations_size() {
        grffile.stations_get(usize::from(id))
    } else {
        ptr::null_mut()
    };
    if spec.is_null() {
        grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", id);
    } else {
        unsafe {
            (s.station_set_group)(spec, cargo.base(), group);
        }
    }
}
/// `CargoTypeMapSpriteGroupHandler<GSF_STATIONS>::MapDefault`.
pub(crate) unsafe fn station_map_default(
    s: *const Services,
    grffile: GRFFileRef<'_>,
    id: u16,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    let s = unsafe { &*s };
    let spec = if usize::from(id) < grffile.stations_size() {
        grffile.stations_get(usize::from(id))
    } else {
        ptr::null_mut()
    };
    if spec.is_null() {
        grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", id);
    } else if (s.shared().specs().station().has_grf_file)(spec) {
        grf_msg!(1, "MapSpriteGroup: {} mapped multiple times, skipping", id);
    } else {
        unsafe {
            (s.station_set_group)(
                spec,
                crate::newgrf_commons::CargoGRFFileProps::SG_DEFAULT.base(),
                group,
            );
            (s.shared().specs().station().set_grf_file)(spec, grffile.as_ptr().cast_mut().cast());
            (s.shared().specs().station().set_local_id)(spec, id);
            crate::newgrf_station::StationClass::assign(spec);
        }
    }
}

/// `CargoTypeMapSpriteGroupHandler<GSF_ROADSTOPS>::MapSpecific`.
pub(crate) unsafe fn roadstop_map_specific(
    s: *const Services,
    grffile: GRFFileRef<'_>,
    id: u16,
    cid: u8,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    let s = unsafe { &*s };
    // CargoTypeMapSpriteGroupHandler uses GSF_STATIONS for both native spec types.
    let cargo = crate::newgrf_act3::translate_cargo(GrfSpecFeature::GSF_STATIONS, cid, grffile);
    if !crate::cargo_type::is_valid_cargo_type(cargo) {
        return;
    }
    let spec = if usize::from(id) < grffile.roadstops_size() {
        grffile.roadstops_get(usize::from(id))
    } else {
        ptr::null_mut()
    };
    if spec.is_null() {
        grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", id);
    } else {
        unsafe {
            (s.road_set_group)(spec, cargo.base(), group);
        }
    }
}
/// `CargoTypeMapSpriteGroupHandler<GSF_ROADSTOPS>::MapDefault`.
pub(crate) unsafe fn roadstop_map_default(
    s: *const Services,
    grffile: GRFFileRef<'_>,
    id: u16,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    let s = unsafe { &*s };
    let spec = if usize::from(id) < grffile.roadstops_size() {
        grffile.roadstops_get(usize::from(id))
    } else {
        ptr::null_mut()
    };
    if spec.is_null() {
        grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", id);
    } else if (s.shared().specs().road_stop().has_grf_file)(spec) {
        grf_msg!(1, "MapSpriteGroup: {} mapped multiple times, skipping", id);
    } else {
        unsafe {
            (s.road_set_group)(
                spec,
                crate::newgrf_commons::CargoGRFFileProps::SG_DEFAULT.base(),
                group,
            );
            (s.shared().specs().road_stop().set_grf_file)(spec, grffile.as_ptr().cast_mut().cast());
            (s.shared().specs().road_stop().set_local_id)(spec, id);
            crate::newgrf_roadstop::RoadStopClass::assign(spec);
        }
    }
}
