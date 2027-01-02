/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handlers for railtypes (`newgrf/newgrf_act0_railtypes.cpp`) and
//! roadtypes (`newgrf/newgrf_act0_roadtypes.cpp`).
//!
//! Each body reads the loader's current file (`_cur_gps.grffile`) through its handle and writes
//! the element of `_railtypes` or `_roadtypes` it resolves (`type_registry.rs`). A property is
//! stored as soon as it is read, so a read error part way through a property keeps every
//! store before it, and the error returns through Action 0's dispatch.
use crate::debug::grf_msg;
use crate::engine_type::VehicleAccelerationModel;
use crate::gfx_type::PixelColour;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_act0::read_badge_list;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_text_type::GRFStringID;
use crate::rail::RailTypeFlags;
use crate::rail_type::{RailType, RailTypeLabel};
use crate::road::{RoadTypeFlags, get_road_tram_type};
use crate::road_type::{RoadTramType, RoadType, RoadTypeLabel};
use crate::timer_game_calendar::CalendarDate;
use crate::type_registry::{
    allocate_rail_type, allocate_road_type, get_rail_type_by_label, get_road_type_by_label,
    railtypes, roadtypes,
};

/// `GRFStringID{buf.ReadWord()}`.
fn grf_string_id(buf: &mut ByteReader) -> Result<GRFStringID, OTTDByteReaderSignal> {
    Ok(GRFStringID::from_base(u32::from(buf.read_word()?)))
}

/// `RailTypeChangeInfo`: define properties for railtypes.
#[expect(unsafe_code, reason = "elements of the file's live type map")]
#[allow(
    clippy::cast_possible_wrap,
    reason = "`TimerGameCalendar::Date(buf.ReadDWord())` converts the `uint32_t` to the `int32_t` date"
)]
pub(crate) fn rail_type_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let add_string_for_mapping = |source, target| {
        crate::newgrf_stringmapping::add_string_for_mapping(grffile, source, target);
    };
    let type_map = grffile.railtype_map();

    if last as usize > type_map.size() {
        grf_msg!(
            1,
            "RailTypeChangeInfo: Rail type {} is invalid, max {}, ignoring",
            last,
            type_map.size()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        // SAFETY: `id < last <= std::size(type_map)`.
        let rt = unsafe { type_map.at(id as usize) };
        if rt == RailType::INVALID_RAILTYPE {
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        let rti = railtypes(rt);

        match prop {
            // Label of rail type
            0x08 => {
                /* Skipped here as this is loaded during reservation stage. */
                buf.read_dword()?;
            }

            // Toolbar caption of railtype (sets name as well for backwards compatibility for grf ver < 8)
            0x09 => {
                let str = grf_string_id(buf)?;
                add_string_for_mapping(str, rti.strings_toolbar_caption());
                if grffile.grf_version() < 8 {
                    add_string_for_mapping(str, rti.strings_name());
                }
            }

            // Menu text of railtype
            0x0A => add_string_for_mapping(grf_string_id(buf)?, rti.strings_menu_text()),

            // Build window caption
            0x0B => add_string_for_mapping(grf_string_id(buf)?, rti.strings_build_caption()),

            // Autoreplace text
            0x0C => add_string_for_mapping(grf_string_id(buf)?, rti.strings_replace_text()),

            // New locomotive text
            0x0D => add_string_for_mapping(grf_string_id(buf)?, rti.strings_new_loco()),

            // 0x0E: Compatible railtype list
            // 0x0F: Powered railtype list
            // 0x18: Railtype list required for date introduction
            // 0x19: Introduced railtype list
            0x0E | 0x0F | 0x18 | 0x19 => {
                /* Rail type compatibility bits are added to the existing bits
                 * to allow multiple GRFs to modify compatibility with the
                 * default rail types. */
                let n = buf.read_byte()?;
                for _ in 0..n {
                    let label = buf.read_dword()?;
                    let resolved_rt =
                        get_rail_type_by_label(RailTypeLabel::from_base(label.swap_bytes()), false);
                    if resolved_rt != RailType::INVALID_RAILTYPE {
                        match prop {
                            0x0F => {
                                rti.set_powered_railtypes(
                                    rti.powered_railtypes().set(resolved_rt, true),
                                );
                                // Powered implies compatible.
                                rti.set_compatible_railtypes(
                                    rti.compatible_railtypes().set(resolved_rt, true),
                                );
                            }
                            0x0E => rti.set_compatible_railtypes(
                                rti.compatible_railtypes().set(resolved_rt, true),
                            ),
                            0x18 => rti.set_introduction_required_railtypes(
                                rti.introduction_required_railtypes().set(resolved_rt, true),
                            ),
                            0x19 => rti.set_introduces_railtypes(
                                rti.introduces_railtypes().set(resolved_rt, true),
                            ),
                            _ => {}
                        }
                    }
                }
            }

            // Rail Type flags
            0x10 => rti.set_flags(RailTypeFlags::from_base(buf.read_byte()?)),

            // Curve speed advantage
            0x11 => rti.set_curve_speed(buf.read_byte()?),

            // Station graphic
            0x12 => rti.set_fallback_railtype(buf.read_byte()?.min(2)),

            // Construction cost factor
            0x13 => rti.set_cost_multiplier(buf.read_word()?),

            // Speed limit
            0x14 => rti.set_max_speed(buf.read_word()?),

            // Acceleration model
            0x15 => {
                rti.set_acceleration_type(VehicleAccelerationModel::from_underlying(
                    buf.read_byte()?.min(2),
                ));
            }

            // Map colour
            0x16 => rti.set_map_colour(PixelColour {
                p: buf.read_byte()?,
            }),

            // Introduction date
            0x17 => {
                rti.set_introduction_date(CalendarDate::from_base(buf.read_dword()? as i32));
            }

            // Sort order
            0x1A => rti.set_sorting_order(buf.read_byte()?),

            // Name of railtype (overridden by prop 09 for grf ver < 8)
            0x1B => add_string_for_mapping(grf_string_id(buf)?, rti.strings_name()),

            // Maintenance cost factor
            0x1C => rti.set_maintenance_multiplier(buf.read_word()?),

            // Alternate rail type label list
            0x1D => {
                /* Skipped here as this is loaded during reservation stage. */
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // Badge list
            0x1E => rti.set_badges(read_badge_list(
                grffile,
                buf,
                GrfSpecFeature::GSF_RAILTYPES,
            )?),

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `RailTypeReserveInfo`: reserve railtypes by label, and skip every other property.
#[expect(unsafe_code, reason = "elements of the file's live type map")]
pub(crate) fn rail_type_reserve_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let type_map = grffile.railtype_map();

    if last as usize > type_map.size() {
        grf_msg!(
            1,
            "RailTypeReserveInfo: Rail type {} is invalid, max {}, ignoring",
            last,
            type_map.size()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        match prop {
            // Label of rail type
            0x08 => {
                let rtl = buf.read_dword()?;
                let rtl = RailTypeLabel::from_base(rtl.swap_bytes());

                let mut rt = get_rail_type_by_label(rtl, false);
                if rt == RailType::INVALID_RAILTYPE {
                    /* Set up new rail type */
                    rt = allocate_rail_type(rtl);
                }

                // SAFETY: `id < last <= std::size(type_map)`.
                unsafe { type_map.set(id as usize, rt) };
            }

            // 0x09: Toolbar caption of railtype
            // 0x0A: Menu text
            // 0x0B: Build window caption
            // 0x0C: Autoreplace text
            // 0x0D: New loco
            // 0x13: Construction cost
            // 0x14: Speed limit
            // 0x1B: Name of railtype
            // 0x1C: Maintenance cost factor
            0x09..=0x0D | 0x13 | 0x14 | 0x1B | 0x1C => {
                buf.read_word()?;
            }

            // Alternate rail type label list
            0x1D => {
                // SAFETY: `id < last <= std::size(type_map)`.
                let rt = unsafe { type_map.at(id as usize) };
                if rt == RailType::INVALID_RAILTYPE {
                    grf_msg!(
                        1,
                        "RailTypeReserveInfo: Ignoring property 1D for rail type {} because no label was set",
                        id
                    );
                    // Falls through to the label lists' skip.
                    for _ in 0..buf.read_byte()? {
                        buf.read_dword()?;
                    }
                } else {
                    let n = buf.read_byte()?;
                    let rti = railtypes(rt);
                    for _ in 0..n {
                        rti.alternate_labels_insert(RailTypeLabel::from_base(
                            buf.read_dword()?.swap_bytes(),
                        ));
                    }
                }
            }

            // 0x0E: Compatible railtype list
            // 0x0F: Powered railtype list
            // 0x18: Railtype list required for date introduction
            // 0x19: Introduced railtype list
            0x0E | 0x0F | 0x18 | 0x19 => {
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // 0x10: Rail Type flags
            // 0x11: Curve speed advantage
            // 0x12: Station graphic
            // 0x15: Acceleration model
            // 0x16: Map colour
            // 0x1A: Sort order
            0x10..=0x12 | 0x15 | 0x16 | 0x1A => {
                buf.read_byte()?;
            }

            // Introduction date
            0x17 => {
                buf.read_dword()?;
            }

            // Badge list
            0x1E => crate::newgrf_act0::skip_badge_list(buf)?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `RoadTypeChangeInfo`: define properties for roadtypes.
#[expect(unsafe_code, reason = "elements of the file's live type map")]
#[allow(
    clippy::cast_possible_wrap,
    reason = "`TimerGameCalendar::Date(buf.ReadDWord())` converts the `uint32_t` to the `int32_t` date"
)]
pub(crate) fn road_type_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    rtt: RoadTramType,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let add_string_for_mapping = |source, target| {
        crate::newgrf_stringmapping::add_string_for_mapping(grffile, source, target);
    };
    let type_map = if rtt == RoadTramType::RTT_TRAM {
        grffile.tramtype_map()
    } else {
        grffile.roadtype_map()
    };

    if last as usize > type_map.size() {
        grf_msg!(
            1,
            "RoadTypeChangeInfo: Road type {} is invalid, max {}, ignoring",
            last,
            type_map.size()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        // SAFETY: `id < last <= std::size(type_map)`.
        let rt = unsafe { type_map.at(id as usize) };
        if rt == RoadType::INVALID_ROADTYPE {
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        let rti = roadtypes(rt);

        match prop {
            // Label of road type
            0x08 => {
                /* Skipped here as this is loaded during reservation stage. */
                buf.read_dword()?;
            }

            // Toolbar caption of roadtype
            0x09 => {
                add_string_for_mapping(grf_string_id(buf)?, rti.strings_toolbar_caption());
            }

            // Menu text of roadtype
            0x0A => add_string_for_mapping(grf_string_id(buf)?, rti.strings_menu_text()),

            // Build window caption
            0x0B => add_string_for_mapping(grf_string_id(buf)?, rti.strings_build_caption()),

            // Autoreplace text
            0x0C => add_string_for_mapping(grf_string_id(buf)?, rti.strings_replace_text()),

            // New engine text
            0x0D => add_string_for_mapping(grf_string_id(buf)?, rti.strings_new_engine()),

            // 0x0F: Powered roadtype list
            // 0x18: Roadtype list required for date introduction
            // 0x19: Introduced roadtype list
            0x0F | 0x18 | 0x19 => {
                /* Road type compatibility bits are added to the existing bits
                 * to allow multiple GRFs to modify compatibility with the
                 * default road types. */
                let n = buf.read_byte()?;
                for _ in 0..n {
                    let label = buf.read_dword()?;
                    let resolved_rt =
                        get_road_type_by_label(RoadTypeLabel::from_base(label.swap_bytes()), false);
                    if resolved_rt != RoadType::INVALID_ROADTYPE {
                        match prop {
                            0x0F => {
                                if get_road_tram_type(resolved_rt) == rtt {
                                    rti.set_powered_roadtypes(
                                        rti.powered_roadtypes().set(resolved_rt, true),
                                    );
                                } else {
                                    grf_msg!(
                                        1,
                                        "RoadTypeChangeInfo: Powered road type list: Road type {} road/tram type does not match road type {}, ignoring",
                                        resolved_rt.to_underlying(),
                                        rt.to_underlying()
                                    );
                                }
                            }
                            0x18 => rti.set_introduction_required_roadtypes(
                                rti.introduction_required_roadtypes().set(resolved_rt, true),
                            ),
                            0x19 => rti.set_introduces_roadtypes(
                                rti.introduces_roadtypes().set(resolved_rt, true),
                            ),
                            _ => {}
                        }
                    }
                }
            }

            // Road Type flags
            0x10 => rti.set_flags(RoadTypeFlags::from_base(buf.read_byte()?)),

            // Construction cost factor
            0x13 => rti.set_cost_multiplier(buf.read_word()?),

            // Speed limit
            0x14 => rti.set_max_speed(buf.read_word()?),

            // Map colour
            0x16 => rti.set_map_colour(PixelColour {
                p: buf.read_byte()?,
            }),

            // Introduction date
            0x17 => {
                rti.set_introduction_date(CalendarDate::from_base(buf.read_dword()? as i32));
            }

            // Sort order
            0x1A => rti.set_sorting_order(buf.read_byte()?),

            // Name of roadtype
            0x1B => add_string_for_mapping(grf_string_id(buf)?, rti.strings_name()),

            // Maintenance cost factor
            0x1C => rti.set_maintenance_multiplier(buf.read_word()?),

            // Alternate road type label list
            0x1D => {
                /* Skipped here as this is loaded during reservation stage. */
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // Badge list
            0x1E => rti.set_badges(read_badge_list(
                grffile,
                buf,
                GrfSpecFeature::GSF_ROADTYPES,
            )?),

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `RoadTypeReserveInfo`: reserve roadtypes by label, and skip every other property.
#[expect(unsafe_code, reason = "elements of the file's live type map")]
pub(crate) fn road_type_reserve_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    rtt: RoadTramType,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let type_map = if rtt == RoadTramType::RTT_TRAM {
        grffile.tramtype_map()
    } else {
        grffile.roadtype_map()
    };

    if last as usize > type_map.size() {
        grf_msg!(
            1,
            "RoadTypeReserveInfo: Road type {} is invalid, max {}, ignoring",
            last,
            type_map.size()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        match prop {
            // Label of road type
            0x08 => {
                let rtl = buf.read_dword()?;
                let rtl = RoadTypeLabel::from_base(rtl.swap_bytes());

                let mut rt = get_road_type_by_label(rtl, false);
                if rt == RoadType::INVALID_ROADTYPE {
                    /* Set up new road type */
                    rt = allocate_road_type(rtl, rtt);
                } else if get_road_tram_type(rt) != rtt {
                    grf_msg!(
                        1,
                        "RoadTypeReserveInfo: Road type {} is invalid type (road/tram), ignoring",
                        id
                    );
                    return Ok(ChangeInfoResult::CIR_INVALID_ID);
                }

                // SAFETY: `id < last <= std::size(type_map)`.
                unsafe { type_map.set(id as usize, rt) };
            }
            // 0x09: Toolbar caption of roadtype
            // 0x0A: Menu text
            // 0x0B: Build window caption
            // 0x0C: Autoreplace text
            // 0x0D: New loco
            // 0x13: Construction cost
            // 0x14: Speed limit
            // 0x1B: Name of roadtype
            // 0x1C: Maintenance cost factor
            0x09..=0x0D | 0x13 | 0x14 | 0x1B | 0x1C => {
                buf.read_word()?;
            }

            // Alternate road type label list
            0x1D => {
                // SAFETY: `id < last <= std::size(type_map)`.
                let rt = unsafe { type_map.at(id as usize) };
                if rt == RoadType::INVALID_ROADTYPE {
                    grf_msg!(
                        1,
                        "RoadTypeReserveInfo: Ignoring property 1D for road type {} because no label was set",
                        id
                    );
                    /* FALL THROUGH */
                    for _ in 0..buf.read_byte()? {
                        buf.read_dword()?;
                    }
                } else {
                    let n = buf.read_byte()?;
                    let rti = roadtypes(rt);
                    for _ in 0..n {
                        rti.alternate_labels_insert(RoadTypeLabel::from_base(
                            buf.read_dword()?.swap_bytes(),
                        ));
                    }
                }
            }

            // 0x0F: Powered roadtype list
            // 0x18: Roadtype list required for date introduction
            // 0x19: Introduced roadtype list
            0x0F | 0x18 | 0x19 => {
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // 0x10: Road Type flags
            // 0x16: Map colour
            // 0x1A: Sort order
            0x10 | 0x16 | 0x1A => {
                buf.read_byte()?;
            }

            // Introduction date
            0x17 => {
                buf.read_dword()?;
            }

            // Badge list
            0x1E => crate::newgrf_act0::skip_badge_list(buf)?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newgrf::GRFFile;
    use crate::newgrf_badge_type::BadgeID;
    use crate::rail::{RailTypeFlag, RailTypeInfo};
    use crate::road::RoadTypeInfo;
    use crate::strings_type::StringID;
    use crate::type_registry::reset_types;

    /// The type that the file's local type 0 maps to, and the one labelled `ABCD`.
    const TYPE: u8 = 1;
    const LABELLED: u8 = 5;
    const LABEL: u32 = u32::from_be_bytes(*b"ABCD");
    const WORD: [u8; 2] = [0x34, 0x12];

    /// What one property's bytes did: the result, or `None` where a read failed, the bytes left,
    /// the string mappings it added and the file.
    struct Run {
        result: Option<ChangeInfoResult>,
        left: usize,
        mappings: Vec<(GRFStringID, *mut StringID)>,
        file: GRFFile,
    }

    /// Run `body` over `bytes` for a file at `version`, on the default types with type
    /// [`LABELLED`] of both kinds labelled and a badge on type [`TYPE`].
    #[expect(unsafe_code, reason = "the test's reader and file")]
    fn run(
        version: u8,
        bytes: &[u8],
        body: impl FnOnce(
            GRFFileRef<'_>,
            &mut ByteReader,
        ) -> Result<ChangeInfoResult, OTTDByteReaderSignal>,
    ) -> Run {
        reset_types();
        let (rail, road) = (
            RailType::from_underlying(LABELLED),
            RoadType::from_underlying(LABELLED),
        );
        railtypes(rail).set_label(RailTypeLabel::from_base(LABEL));
        roadtypes(road).set_label(RoadTypeLabel::from_base(LABEL));
        crate::type_registry::exchange_roadtypes_road(crate::road_type::RoadTypes::from_element(
            road,
        ));
        rail_type().set_badges(vec![BadgeID::from_base(0)]);
        road_type().set_badges(vec![BadgeID::from_base(0)]);
        crate::newgrf_badge::testing::fill(2);
        // SAFETY: `bytes` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        let mut file = GRFFile::new();
        file.grf_version = version;
        file.railtype_map.fill(RailType::from_underlying(TYPE));
        file.roadtype_map.fill(RoadType::from_underlying(TYPE));
        // Its badge 0 is the registry's badge 1.
        file.badge_list.push(BadgeID::from_base(1));
        // SAFETY: `file` is live for the run, and only the handle reaches it.
        let handle = unsafe { GRFFileRef::of(&crate::test_tables::SHARED, &raw const file) };
        let result = body(handle, &mut reader).ok();
        Run {
            result,
            left: reader.remaining(),
            mappings: crate::newgrf_stringmapping::tests::take_targets(),
            file,
        }
    }
    fn rail_type() -> crate::rail::RailTypeInfoRef {
        railtypes(RailType::from_underlying(TYPE))
    }
    fn road_type() -> crate::road::RoadTypeInfoRef {
        roadtypes(RoadType::from_underlying(TYPE))
    }
    /// The value type [`TYPE`] has before each run.
    fn rail_before() -> RailTypeInfo {
        run(8, &[], |_, _| Ok(ChangeInfoResult::CIR_SUCCESS));
        rail_type().load()
    }
    fn road_before() -> RoadTypeInfo {
        run(8, &[], |_, _| Ok(ChangeInfoResult::CIR_SUCCESS));
        road_type().load()
    }
    /// Both types before a run, but for `targets`.
    #[expect(unsafe_code, reason = "stores to members of the test's own types")]
    fn with_undefined(targets: &[*mut StringID]) -> (RailTypeInfo, RoadTypeInfo) {
        run(8, &[], |_, _| Ok(ChangeInfoResult::CIR_SUCCESS));
        for &target in targets {
            // SAFETY: A member of a live element, to which no reference is live.
            unsafe { target.write(crate::table::strings::STR_UNDEFINED) };
        }
        (rail_type().load(), road_type().load())
    }
    fn badges(ids: &[u32]) -> crate::industrytype::NativeVec<BadgeID> {
        let ids = ids.iter().map(|&id| BadgeID::from_base(id)).collect();
        crate::industrytype::NativeVec::from_vec(ids)
    }

    /// Each string property maps its word into its own `StringID`, and 0x09 of a rail type also
    /// into `name` below version 8. Each member mapped holds `STR_UNDEFINED` until the mappings are
    /// finalised, and nothing else of either type changes.
    #[test]
    fn a_string_property_maps_its_word_into_its_own_member() {
        let (rail, road) = (rail_type(), road_type());
        let rail_rows: [(u8, i32, &[*mut StringID]); 8] = [
            (
                7,
                0x09,
                &[rail.strings_toolbar_caption(), rail.strings_name()],
            ),
            (8, 0x09, &[rail.strings_toolbar_caption()]),
            (8, 0x0A, &[rail.strings_menu_text()]),
            (8, 0x0B, &[rail.strings_build_caption()]),
            (8, 0x0C, &[rail.strings_replace_text()]),
            (8, 0x0D, &[rail.strings_new_loco()]),
            (7, 0x1B, &[rail.strings_name()]),
            (8, 0x1B, &[rail.strings_name()]),
        ];
        let road_rows: [(u8, i32, &[*mut StringID]); 7] = [
            (7, 0x09, &[road.strings_toolbar_caption()]),
            (8, 0x09, &[road.strings_toolbar_caption()]),
            (8, 0x0A, &[road.strings_menu_text()]),
            (8, 0x0B, &[road.strings_build_caption()]),
            (8, 0x0C, &[road.strings_replace_text()]),
            (8, 0x0D, &[road.strings_new_engine()]),
            (8, 0x1B, &[road.strings_name()]),
        ];
        let check = |run: Run, targets: &[*mut StringID], at: String| {
            assert_eq!(run.result, Some(ChangeInfoResult::CIR_SUCCESS), "{at}");
            assert_eq!(run.left, 0, "{at}");
            let word = GRFStringID::from_base(0x1234);
            let expected: Vec<_> = targets.iter().map(|&target| (word, target)).collect();
            assert_eq!(run.mappings, expected, "{at}");
            let after = (rail.load(), road.load());
            assert_eq!(after, with_undefined(targets), "{at}");
        };
        for (version, prop, targets) in rail_rows {
            let run = run(version, &WORD, |file, buf| {
                rail_type_change_info(file, 0, 1, prop, buf)
            });
            check(run, targets, format!("rail {prop:#x} at version {version}"));
        }
        for (version, prop, targets) in road_rows {
            let run = run(version, &WORD, |file, buf| {
                road_type_change_info(file, 0, 1, prop, buf, RoadTramType::RTT_ROAD)
            });
            check(run, targets, format!("road {prop:#x} at version {version}"));
        }
    }

    /// The rail properties the scenario's files do not set, or set to one value: 0x0E adds only
    /// the compatible bit of the type its label names, 0x12 and 0x15 clamp to 2, and 0x1E
    /// replaces the badges. Nothing else of the type changes.
    #[test]
    fn rail_type_change_info_stores_each_unvaried_property_in_its_member() {
        type Change = fn(&mut RailTypeInfo);
        let rows: [(i32, &[u8], Change); 4] = [
            (0x0E, b"\x01ABCD", |rti| {
                let labelled = RailType::from_underlying(LABELLED);
                rti.compatible_railtypes = rti.compatible_railtypes.set(labelled, true);
            }),
            (0x12, &[3], |rti| rti.fallback_railtype = 2),
            (0x15, &[3], |rti| {
                rti.acceleration_type = VehicleAccelerationModel::Maglev;
            }),
            (0x1E, &[1, 0, 0, 0], |rti| rti.badges = badges(&[1])),
        ];
        let before = rail_before();
        for (prop, bytes, change) in rows {
            let run = run(8, bytes, |file, buf| {
                rail_type_change_info(file, 0, 1, prop, buf)
            });
            assert_eq!(run.result, Some(ChangeInfoResult::CIR_SUCCESS), "{prop:#x}");
            assert_eq!((run.left, run.mappings), (0, vec![]), "{prop:#x}");
            let mut expected = before.clone();
            change(&mut expected);
            assert_eq!(rail_type().load(), expected, "{prop:#x}");
        }
    }

    /// A rail or road type property whose bytes end inside its second item keeps what the
    /// first one stored, and leaves the bytes of the second: a label reserved for the first of
    /// two types, an alternate label, a compatible or powered type. A badge list cut short
    /// marks the badge it read as seen by the feature but leaves the type its old list.
    #[test]
    fn a_property_cut_short_keeps_what_it_read() {
        type Change = fn(&mut RailTypeInfo, &mut RoadTypeInfo);
        type Handler = fn(
            GRFFileRef<'_>,
            u32,
            u32,
            i32,
            &mut ByteReader,
        ) -> Result<ChangeInfoResult, OTTDByteReaderSignal>;
        let road_change: Handler = |file, a, b, prop, buf| {
            road_type_change_info(file, a, b, prop, buf, RoadTramType::RTT_ROAD)
        };
        let road_reserve: Handler = |file, a, b, prop, buf| {
            road_type_reserve_info(file, a, b, prop, buf, RoadTramType::RTT_ROAD)
        };
        let rail_labelled = RailType::from_underlying(LABELLED);
        let road_labelled = RoadType::from_underlying(LABELLED);
        let rows: [(&str, Handler, i32, &[u8], Change); 7] = [
            (
                "rail",
                rail_type_reserve_info,
                0x1D,
                b"\x02ABCD\0",
                |rail, _| {
                    rail.alternate_labels.push(RailTypeLabel::from_base(LABEL));
                },
            ),
            (
                "rail",
                rail_type_change_info,
                0x0E,
                b"\x02ABCD\0",
                |rail, _| {
                    let labelled = RailType::from_underlying(LABELLED);
                    rail.compatible_railtypes = rail.compatible_railtypes.set(labelled, true);
                },
            ),
            (
                "rail",
                rail_type_change_info,
                0x0F,
                b"\x02ABCD\0",
                |rail, _| {
                    let labelled = RailType::from_underlying(LABELLED);
                    rail.powered_railtypes = rail.powered_railtypes.set(labelled, true);
                    rail.compatible_railtypes = rail.compatible_railtypes.set(labelled, true);
                },
            ),
            (
                "rail",
                rail_type_change_info,
                0x1E,
                &[2, 0, 0, 0, 0],
                |_, _| {},
            ),
            ("road", road_reserve, 0x1D, b"\x02ABCD\0", |_, road| {
                road.alternate_labels.push(RoadTypeLabel::from_base(LABEL));
            }),
            ("road", road_change, 0x0F, b"\x02ABCD\0", |_, road| {
                let labelled = RoadType::from_underlying(LABELLED);
                road.powered_roadtypes = road.powered_roadtypes.set(labelled, true);
            }),
            ("road", road_change, 0x1E, &[2, 0, 0, 0, 0], |_, _| {}),
        ];
        let before = (rail_before(), road_before());
        for (kind, body, prop, bytes, change) in rows {
            let mut seen = Vec::new();
            let run = run(8, bytes, |file, buf| {
                let result = body(file, 0, 1, prop, buf);
                seen = crate::newgrf_badge::testing::seen();
                result
            });
            assert_eq!((run.result, run.left), (None, 1), "{kind} {prop:#x}");
            let (mut rail, mut road) = before.clone();
            change(&mut rail, &mut road);
            let after = (rail_type().load(), road_type().load());
            assert_eq!(after, (rail, road), "{kind} {prop:#x}");
            let mut features = crate::newgrf::GrfSpecFeatures::EMPTY;
            features.set(if kind == "rail" {
                GrfSpecFeature::GSF_RAILTYPES
            } else {
                GrfSpecFeature::GSF_ROADTYPES
            });
            let expected = if prop == 0x1E {
                vec![(1, features)]
            } else {
                vec![]
            };
            assert_eq!(seen, expected, "{kind} {prop:#x}");
        }

        let reserve = |body: Handler| {
            let run = run(8, b"ABCD\0", |file, buf| body(file, 60, 62, 8, buf));
            assert_eq!((run.result, run.left), (None, 1));
            run.file
        };
        let file = reserve(rail_type_reserve_info);
        let first = RailType::from_underlying(TYPE);
        assert_eq!(file.railtype_map[60..62], [rail_labelled, first]);
        let file = reserve(road_reserve);
        let first = RoadType::from_underlying(TYPE);
        assert_eq!(file.roadtype_map[60..62], [road_labelled, first]);
    }

    /// `RailTypeChangeInfo` populates powered/introduction lists, unchanged `curve_speed`,
    /// clamped `fallback_railtype`/`acceleration_type`, multipliers, `max_speed`,
    /// `introduction_date`, and hidden flags (`newgrf_act0_railtypes.cpp`).
    #[test]
    #[expect(unsafe_code, reason = "the test's own stack file and byte readers")]
    fn rail_type_change_info_populates_lists_properties_and_clamps() {
        use crate::type_registry::{allocate_rail_type, get_rail_type_by_label};

        reset_types();
        let r4aa = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4AA")));
        let r4bb = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4BB")));
        let r4cc = allocate_rail_type(RailTypeLabel::from_base(u32::from_be_bytes(*b"R4CC")));
        assert_eq!(
            get_rail_type_by_label(
                RailTypeLabel::from_base(u32::from_be_bytes(*b"R4AA")),
                false
            ),
            r4aa
        );

        let mut file = GRFFile::new();
        file.grf_version = 8;
        file.railtype_map[0] = r4aa;
        file.railtype_map[1] = r4bb;
        // SAFETY: `file` is live for the test; `&test_tables::SHARED` is inert (zero callbacks).
        let handle = unsafe { GRFFileRef::of(&crate::test_tables::SHARED, &raw const file) };
        let apply_rail = |first: u32, prop: i32, bytes: &[u8]| {
            // SAFETY: `bytes` outlives `buf`.
            let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
            let res = rail_type_change_info(handle, first, first + 1, prop, &mut buf);
            assert_eq!(
                (res.ok(), buf.remaining()),
                (Some(ChangeInfoResult::CIR_SUCCESS), 0)
            );
        };

        apply_rail(0, 0x0F, b"\x02R4BBR4CC");
        apply_rail(1, 0x0F, b"\x01R4AA");
        apply_rail(0, 0x18, b"\x01R4BB");
        apply_rail(1, 0x19, b"\x01R4AA");
        apply_rail(0, 0x11, &[9]);
        apply_rail(0, 0x12, &[0xFF]);
        apply_rail(0, 0x15, &[0xFF]);
        apply_rail(0, 0x13, &13_u16.to_le_bytes());
        apply_rail(0, 0x14, &177_u16.to_le_bytes());
        apply_rail(0, 0x1C, &19_u16.to_le_bytes());
        apply_rail(0, 0x17, &1_u32.to_le_bytes());
        apply_rail(1, 0x10, &[0x04]);

        let ra = railtypes(r4aa);
        let rb = railtypes(r4bb);
        assert!(ra.powered_railtypes().test(r4bb) && ra.powered_railtypes().test(r4cc));
        assert!(rb.powered_railtypes().test(r4aa));
        assert!(ra.introduction_required_railtypes().test(r4bb));
        assert!(rb.introduces_railtypes().test(r4aa));
        assert_eq!(ra.curve_speed(), 9);
        assert_eq!(ra.fallback_railtype(), 2);
        assert_eq!(ra.acceleration_type(), VehicleAccelerationModel::Maglev);
        assert_eq!(
            (
                ra.cost_multiplier(),
                ra.max_speed(),
                ra.maintenance_multiplier(),
                ra.introduction_date().base()
            ),
            (13, 177, 19, 1)
        );
        assert!(rb.flags().test(RailTypeFlag::Hidden));
    }

    /// `RoadTypeChangeInfo` enforces road-vs-tram powered-list exclusion, allows cross-subtype
    /// introduction lists, and populates multipliers, `max_speed`, and `introduction_date`
    /// (`newgrf_act0_roadtypes.cpp`).
    #[test]
    #[expect(unsafe_code, reason = "the test's own stack file and byte readers")]
    fn road_type_change_info_populates_lists_and_properties() {
        use crate::type_registry::{allocate_road_type, get_road_type_by_label};

        reset_types();
        let d4aa = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"D4AA")),
            RoadTramType::RTT_ROAD,
        );
        let d4bb = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"D4BB")),
            RoadTramType::RTT_ROAD,
        );
        let t4aa = allocate_road_type(
            RoadTypeLabel::from_base(u32::from_be_bytes(*b"T4AA")),
            RoadTramType::RTT_TRAM,
        );
        assert_eq!(
            get_road_type_by_label(
                RoadTypeLabel::from_base(u32::from_be_bytes(*b"T4AA")),
                false
            ),
            t4aa
        );

        let mut file = GRFFile::new();
        file.grf_version = 8;
        file.roadtype_map[0] = d4aa;
        file.tramtype_map[0] = t4aa;
        // SAFETY: `file` is live for the test; `&test_tables::SHARED` is inert (zero callbacks).
        let handle = unsafe { GRFFileRef::of(&crate::test_tables::SHARED, &raw const file) };
        let apply_road = |rtt: RoadTramType, first: u32, prop: i32, bytes: &[u8]| {
            // SAFETY: `bytes` outlives `buf`.
            let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
            let res = road_type_change_info(handle, first, first + 1, prop, &mut buf, rtt);
            assert_eq!(
                (res.ok(), buf.remaining()),
                (Some(ChangeInfoResult::CIR_SUCCESS), 0)
            );
        };

        apply_road(RoadTramType::RTT_ROAD, 0, 0x0F, b"\x02D4BBT4AA");
        apply_road(RoadTramType::RTT_ROAD, 0, 0x18, b"\x01T4AA");
        apply_road(RoadTramType::RTT_TRAM, 0, 0x19, b"\x01D4AA");
        for (rtt, rt) in [
            (RoadTramType::RTT_ROAD, d4aa),
            (RoadTramType::RTT_TRAM, t4aa),
        ] {
            apply_road(rtt, 0, 0x13, &13_u16.to_le_bytes());
            apply_road(rtt, 0, 0x14, &177_u16.to_le_bytes());
            apply_road(rtt, 0, 0x1C, &19_u16.to_le_bytes());
            apply_road(rtt, 0, 0x17, &1_u32.to_le_bytes());
            let info = roadtypes(rt);
            assert_eq!(
                (
                    info.cost_multiplier(),
                    info.max_speed(),
                    info.maintenance_multiplier(),
                    info.introduction_date().base()
                ),
                (13, 177, 19, 1)
            );
        }
        let da = roadtypes(d4aa);
        let ta = roadtypes(t4aa);
        assert!(da.powered_roadtypes().test(d4bb));
        assert!(!da.powered_roadtypes().test(t4aa));
        assert!(da.introduction_required_roadtypes().test(t4aa));
        assert!(ta.introduces_roadtypes().test(d4aa));
    }
}
