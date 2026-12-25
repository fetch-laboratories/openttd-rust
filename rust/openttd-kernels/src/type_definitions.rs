/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handlers for railtypes (`newgrf/newgrf_act0_railtypes.cpp`) and
//! roadtypes (`newgrf/newgrf_act0_roadtypes.cpp`).
//!
//! Each body reads the loader's current file (`_cur_gps.grffile`) through its handle and writes
//! the type it resolves through the type registry's table (`type_registry.rs`). A property is
//! stored as soon as it is read, so a read error part way through a property keeps every
//! store before it, and the error returns through Action 0's dispatch.
use crate::debug::grf_msg;
use crate::engine_type::VehicleAccelerationModel;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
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
    services,
};

/// `GRFStringID{buf.ReadWord()}`.
fn grf_string_id(buf: &mut ByteReader) -> Result<GRFStringID, OTTDByteReaderSignal> {
    Ok(GRFStringID::from_base(u32::from(buf.read_word()?)))
}

/// `RailTypeChangeInfo`: define properties for railtypes.
#[allow(
    unsafe_code,
    reason = "elements of the file's live type map, and the type's live badge list"
)]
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

    let s = services();
    let rail = s.rail();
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

        let rti = (rail.spec)(rt);

        match prop {
            // Label of rail type
            0x08 => {
                /* Skipped here as this is loaded during reservation stage. */
                buf.read_dword()?;
            }

            // Toolbar caption of railtype (sets name as well for backwards compatibility for grf ver < 8)
            0x09 => {
                let str = grf_string_id(buf)?;
                add_string_for_mapping(str, (rail.strings_toolbar_caption)(rti));
                if grffile.grf_version() < 8 {
                    add_string_for_mapping(str, (rail.strings_name)(rti));
                }
            }

            // Menu text of railtype
            0x0A => add_string_for_mapping(grf_string_id(buf)?, (rail.strings_menu_text)(rti)),

            // Build window caption
            0x0B => add_string_for_mapping(grf_string_id(buf)?, (rail.strings_build_caption)(rti)),

            // Autoreplace text
            0x0C => add_string_for_mapping(grf_string_id(buf)?, (rail.strings_replace_text)(rti)),

            // New locomotive text
            0x0D => add_string_for_mapping(grf_string_id(buf)?, (rail.strings_new_loco)(rti)),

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
                                (rail.powered_railtypes_set)(rti, resolved_rt);
                                // Powered implies compatible.
                                (rail.compatible_railtypes_set)(rti, resolved_rt);
                            }
                            0x0E => (rail.compatible_railtypes_set)(rti, resolved_rt),
                            0x18 => (rail.introduction_required_railtypes_set)(rti, resolved_rt),
                            0x19 => (rail.introduces_railtypes_set)(rti, resolved_rt),
                            _ => {}
                        }
                    }
                }
            }

            // Rail Type flags
            0x10 => (rail.set_flags)(rti, RailTypeFlags::from_base(buf.read_byte()?)),

            // Curve speed advantage
            0x11 => (rail.set_curve_speed)(rti, buf.read_byte()?),

            // Station graphic
            0x12 => (rail.set_fallback_railtype)(rti, buf.read_byte()?.min(2)),

            // Construction cost factor
            0x13 => (rail.set_cost_multiplier)(rti, buf.read_word()?),

            // Speed limit
            0x14 => (rail.set_max_speed)(rti, buf.read_word()?),

            // Acceleration model
            0x15 => {
                (rail.set_acceleration_type)(
                    rti,
                    VehicleAccelerationModel::from_underlying(buf.read_byte()?.min(2)),
                );
            }

            // Map colour
            0x16 => (rail.set_map_colour)(rti, buf.read_byte()?),

            // Introduction date
            0x17 => {
                (rail.set_introduction_date)(
                    rti,
                    CalendarDate::from_base(buf.read_dword()? as i32),
                );
            }

            // Sort order
            0x1A => (rail.set_sorting_order)(rti, buf.read_byte()?),

            // Name of railtype (overridden by prop 09 for grf ver < 8)
            0x1B => add_string_for_mapping(grf_string_id(buf)?, (rail.strings_name)(rti)),

            // Maintenance cost factor
            0x1C => (rail.set_maintenance_multiplier)(rti, buf.read_word()?),

            // Alternate rail type label list
            0x1D => {
                /* Skipped here as this is loaded during reservation stage. */
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // Badge list
            0x1E => crate::newgrf_act0::assign_badge_list(
                grffile,
                buf,
                GrfSpecFeature::GSF_RAILTYPES,
                (rail.badges)(rti),
            )?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `RailTypeReserveInfo`: reserve railtypes by label, and skip every other property.
#[allow(unsafe_code, reason = "elements of the file's live type map")]
pub(crate) fn rail_type_reserve_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let rail = services().rail();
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
                    let rti = (rail.spec)(rt);
                    for _ in 0..n {
                        (rail.alternate_labels_insert)(
                            rti,
                            RailTypeLabel::from_base(buf.read_dword()?.swap_bytes()),
                        );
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
#[allow(
    unsafe_code,
    reason = "elements of the file's live type map, and the type's live badge list"
)]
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

    let s = services();
    let road = s.road();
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

        let rti = (road.spec)(rt);

        match prop {
            // Label of road type
            0x08 => {
                /* Skipped here as this is loaded during reservation stage. */
                buf.read_dword()?;
            }

            // Toolbar caption of roadtype
            0x09 => {
                add_string_for_mapping(grf_string_id(buf)?, (road.strings_toolbar_caption)(rti));
            }

            // Menu text of roadtype
            0x0A => add_string_for_mapping(grf_string_id(buf)?, (road.strings_menu_text)(rti)),

            // Build window caption
            0x0B => add_string_for_mapping(grf_string_id(buf)?, (road.strings_build_caption)(rti)),

            // Autoreplace text
            0x0C => add_string_for_mapping(grf_string_id(buf)?, (road.strings_replace_text)(rti)),

            // New engine text
            0x0D => add_string_for_mapping(grf_string_id(buf)?, (road.strings_new_engine)(rti)),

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
                                    (road.powered_roadtypes_set)(rti, resolved_rt);
                                } else {
                                    grf_msg!(
                                        1,
                                        "RoadTypeChangeInfo: Powered road type list: Road type {} road/tram type does not match road type {}, ignoring",
                                        resolved_rt.to_underlying(),
                                        rt.to_underlying()
                                    );
                                }
                            }
                            0x18 => (road.introduction_required_roadtypes_set)(rti, resolved_rt),
                            0x19 => (road.introduces_roadtypes_set)(rti, resolved_rt),
                            _ => {}
                        }
                    }
                }
            }

            // Road Type flags
            0x10 => (road.set_flags)(rti, RoadTypeFlags::from_base(buf.read_byte()?)),

            // Construction cost factor
            0x13 => (road.set_cost_multiplier)(rti, buf.read_word()?),

            // Speed limit
            0x14 => (road.set_max_speed)(rti, buf.read_word()?),

            // Map colour
            0x16 => (road.set_map_colour)(rti, buf.read_byte()?),

            // Introduction date
            0x17 => {
                (road.set_introduction_date)(
                    rti,
                    CalendarDate::from_base(buf.read_dword()? as i32),
                );
            }

            // Sort order
            0x1A => (road.set_sorting_order)(rti, buf.read_byte()?),

            // Name of roadtype
            0x1B => add_string_for_mapping(grf_string_id(buf)?, (road.strings_name)(rti)),

            // Maintenance cost factor
            0x1C => (road.set_maintenance_multiplier)(rti, buf.read_word()?),

            // Alternate road type label list
            0x1D => {
                /* Skipped here as this is loaded during reservation stage. */
                for _ in 0..buf.read_byte()? {
                    buf.read_dword()?;
                }
            }

            // Badge list
            0x1E => crate::newgrf_act0::assign_badge_list(
                grffile,
                buf,
                GrfSpecFeature::GSF_ROADTYPES,
                (road.badges)(rti),
            )?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `RoadTypeReserveInfo`: reserve roadtypes by label, and skip every other property.
#[allow(unsafe_code, reason = "elements of the file's live type map")]
pub(crate) fn road_type_reserve_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
    rtt: RoadTramType,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let road = services().road();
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
                    let rti = (road.spec)(rt);
                    for _ in 0..n {
                        (road.alternate_labels_insert)(
                            rti,
                            RoadTypeLabel::from_base(buf.read_dword()?.swap_bytes()),
                        );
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
    use crate::rail::RailTypeInfo;
    use crate::road::RoadTypeInfo;
    use crate::services::Services as Shared;
    use crate::strings_type::StringID;
    use crate::type_registry::{
        RailServices, RoadServices, Services, TEST_RAIL, TEST_ROAD, exchange_services,
    };
    use std::cell::RefCell;
    use std::ptr;

    /// A member of an element, recorded as the store or string mapping that reached it.
    type Store = (&'static str, u64);

    thread_local! {
        static STORES: RefCell<Vec<Store>> = const { RefCell::new(Vec::new()) };
    }

    /// The `StringID` members, by the code their fake address carries.
    const STRINGS: [&str; 7] = [
        "",
        "strings.toolbar_caption",
        "strings.menu_text",
        "strings.build_caption",
        "strings.replace_text",
        "strings.name",
        "strings.new_loco/new_engine",
    ];

    fn record(member: &'static str, value: u64) {
        STORES.with(|s| s.borrow_mut().push((member, value)));
    }
    /// The stand-in `StringID` members, `STRINGS[code]` at index `code`.
    static MEMBERS: crate::game_state::GameState<[StringID; 7]> =
        crate::game_state::GameState::new([StringID::from_base(0); 7]);

    /// The address of the stand-in `StringID` member `STRINGS[code]`.
    fn string(code: usize) -> *mut StringID {
        MEMBERS.get().cast::<StringID>().wrapping_add(code)
    }

    /// Record each string mapping the body added, by its member, and empty the list.
    fn record_mappings() {
        for (source, target) in crate::newgrf_stringmapping::tests::take_targets() {
            let code = (target.addr() - string(0).addr()) / std::mem::size_of::<StringID>();
            record(STRINGS[code], u64::from(source.base()));
        }
    }
    /// The label of type 5 is `ABCD`; every other type is unlabelled.
    extern "C" fn rail_type_label(rti: *const RailTypeInfo) -> u32 {
        if rti.addr() == 5 {
            u32::from_be_bytes(*b"ABCD")
        } else {
            0
        }
    }

    extern "C" fn rail_spec(rt: RailType) -> *mut RailTypeInfo {
        ptr::without_provenance_mut(usize::from(rt.to_underlying()))
    }
    extern "C" fn rail_toolbar(_: *mut RailTypeInfo) -> *mut StringID {
        string(1)
    }
    extern "C" fn rail_menu(_: *mut RailTypeInfo) -> *mut StringID {
        string(2)
    }
    extern "C" fn rail_build(_: *mut RailTypeInfo) -> *mut StringID {
        string(3)
    }
    extern "C" fn rail_replace(_: *mut RailTypeInfo) -> *mut StringID {
        string(4)
    }
    extern "C" fn rail_name(_: *mut RailTypeInfo) -> *mut StringID {
        string(5)
    }
    extern "C" fn rail_new_loco(_: *mut RailTypeInfo) -> *mut StringID {
        string(6)
    }
    extern "C" fn rail_compatible(_: *mut RailTypeInfo, rt: RailType) {
        record("compatible_railtypes.Set", u64::from(rt.to_underlying()));
    }
    extern "C" fn rail_powered(_: *mut RailTypeInfo, rt: RailType) {
        record("powered_railtypes.Set", u64::from(rt.to_underlying()));
    }
    extern "C" fn rail_alternate(rti: *mut RailTypeInfo, label: RailTypeLabel) {
        assert_eq!(rti.addr(), 1);
        record("alternate_labels.insert", u64::from(label.base()));
    }
    /// The list that `badge_list_assign`, which no test binds, would fill.
    extern "C" fn rail_badges(_: *mut RailTypeInfo) -> *mut crate::newgrf_specs::BadgeList {
        ptr::null_mut()
    }
    extern "C" fn road_powered(_: *mut RoadTypeInfo, rt: RoadType) {
        record("powered_roadtypes.Set", u64::from(rt.to_underlying()));
    }
    extern "C" fn road_alternate(rti: *mut RoadTypeInfo, label: RoadTypeLabel) {
        assert_eq!(rti.addr(), 1);
        record("alternate_labels.insert", u64::from(label.base()));
    }
    extern "C" fn road_badges(_: *mut RoadTypeInfo) -> *mut crate::newgrf_specs::BadgeList {
        ptr::null_mut()
    }
    extern "C" fn road_type_label(rti: *const RoadTypeInfo) -> RoadTypeLabel {
        RoadTypeLabel::from_base(rail_type_label(rti.cast()))
    }
    extern "C" fn type_availability() -> *const crate::type_availability::Services {
        const TABLE: crate::type_availability::Services = crate::type_availability::Services {
            road_label: road_type_label,
            ..crate::test_tables::TYPE_AVAILABILITY
        };
        &TABLE
    }
    extern "C" fn rail_fallback(_: *mut RailTypeInfo, value: u8) {
        record("fallback_railtype", u64::from(value));
    }
    extern "C" fn rail_acceleration(_: *mut RailTypeInfo, value: VehicleAccelerationModel) {
        record("acceleration_type", u64::from(value.to_underlying()));
    }

    extern "C" fn road_spec(rt: RoadType) -> *mut RoadTypeInfo {
        ptr::without_provenance_mut(usize::from(rt.to_underlying()))
    }
    extern "C" fn road_toolbar(_: *mut RoadTypeInfo) -> *mut StringID {
        string(1)
    }
    extern "C" fn road_menu(_: *mut RoadTypeInfo) -> *mut StringID {
        string(2)
    }
    extern "C" fn road_build(_: *mut RoadTypeInfo) -> *mut StringID {
        string(3)
    }
    extern "C" fn road_replace(_: *mut RoadTypeInfo) -> *mut StringID {
        string(4)
    }
    extern "C" fn road_name(_: *mut RoadTypeInfo) -> *mut StringID {
        string(5)
    }
    extern "C" fn road_new_engine(_: *mut RoadTypeInfo) -> *mut StringID {
        string(6)
    }

    /// Install the recording registry, then run `body` over `bytes` for one property of type
    /// 1 at file ID 0, returning the result, the stores and whether every byte was read.
    fn run(
        version: u8,
        bytes: &[u8],
        body: impl FnOnce(
            GRFFileRef<'_>,
            &mut ByteReader,
        ) -> Result<ChangeInfoResult, OTTDByteReaderSignal>,
    ) -> (ChangeInfoResult, Vec<Store>, bool) {
        let (result, stores, left, _) = run_file(version, bytes, body);
        let result = result.expect("every row reads its whole property");
        (result, stores, left == 0)
    }

    /// As `run`, for a property that may be cut short: the result, or `None` where a read
    /// failed, the stores, the bytes left and the file.
    #[expect(unsafe_code, reason = "the test's reader and file")]
    fn run_file(
        version: u8,
        bytes: &[u8],
        body: impl FnOnce(
            GRFFileRef<'_>,
            &mut ByteReader,
        ) -> Result<ChangeInfoResult, OTTDByteReaderSignal>,
    ) -> (Option<ChangeInfoResult>, Vec<Store>, usize, GRFFile) {
        let _guard = crate::newgrf_badge::testing::lock();
        let _masks = crate::test_kit::RoadTypeMasks::install();
        crate::type_registry::exchange_roadtypes_road(crate::road_type::RoadTypes::from_element(
            RoadType::from_underlying(5),
        ));
        crate::newgrf_badge::testing::fill(2);
        let shared: &'static Shared = Box::leak(Box::new(Shared {
            type_availability,
            rail_type_label,
            ..crate::test_tables::SHARED
        }));
        let rail: &'static RailServices = Box::leak(Box::new(RailServices {
            spec: rail_spec,
            strings_toolbar_caption: rail_toolbar,
            strings_menu_text: rail_menu,
            strings_build_caption: rail_build,
            strings_replace_text: rail_replace,
            strings_name: rail_name,
            strings_new_loco: rail_new_loco,
            compatible_railtypes_set: rail_compatible,
            powered_railtypes_set: rail_powered,
            alternate_labels_insert: rail_alternate,
            badges: rail_badges,
            set_fallback_railtype: rail_fallback,
            set_acceleration_type: rail_acceleration,
            ..TEST_RAIL
        }));
        let road: &'static RoadServices = Box::leak(Box::new(RoadServices {
            spec: road_spec,
            strings_toolbar_caption: road_toolbar,
            strings_menu_text: road_menu,
            strings_build_caption: road_build,
            strings_replace_text: road_replace,
            strings_name: road_name,
            strings_new_engine: road_new_engine,
            powered_roadtypes_set: road_powered,
            alternate_labels_insert: road_alternate,
            badges: road_badges,
            ..TEST_ROAD
        }));
        let s: *const Services = Box::leak(Box::new(crate::type_registry::test_services(
            rail, road, shared,
        )));
        STORES.with(|s| s.borrow_mut().clear());
        let saved = exchange_services(s);
        // SAFETY: `bytes` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        // File ID 0 at `version`, whose rail and road type maps hold type 1 throughout.
        let mut record = GRFFile::new();
        record.grf_version = version;
        record.railtype_map.fill(RailType::from_underlying(1));
        record.roadtype_map.fill(RoadType::from_underlying(1));
        // Its badge 0 is the registry's badge 1.
        record
            .badge_list
            .push(crate::newgrf_badge_type::BadgeID::from_base(1));
        // SAFETY: `record` is live for the run, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(shared, &raw const record) };
        let result = body(file, &mut reader).ok();
        record_mappings();
        exchange_services(saved);
        (
            result,
            STORES.with(RefCell::take),
            reader.remaining(),
            record,
        )
    }

    /// The rail properties the scenario's files do not set, or set to one value: each string
    /// property maps its word into its own `StringID`, property 0x09 also into `name` below
    /// version 8, 0x0E sets only the compatible bit of the type its label names, and 0x12 and
    /// 0x15 clamp to 2.
    #[test]
    fn rail_type_change_info_stores_each_unvaried_property_in_its_member() {
        let word = [0x34, 0x12];
        let rows: [(u8, i32, &[u8], &[Store]); 10] = [
            (
                7,
                0x09,
                &word,
                &[
                    ("strings.toolbar_caption", 0x1234),
                    ("strings.name", 0x1234),
                ],
            ),
            (8, 0x09, &word, &[("strings.toolbar_caption", 0x1234)]),
            (8, 0x0A, &word, &[("strings.menu_text", 0x1234)]),
            (8, 0x0B, &word, &[("strings.build_caption", 0x1234)]),
            (8, 0x0C, &word, &[("strings.replace_text", 0x1234)]),
            (8, 0x0D, &word, &[("strings.new_loco/new_engine", 0x1234)]),
            (8, 0x1B, &word, &[("strings.name", 0x1234)]),
            (8, 0x0E, b"\x01ABCD", &[("compatible_railtypes.Set", 5)]),
            (8, 0x12, &[3], &[("fallback_railtype", 2)]),
            (8, 0x15, &[3], &[("acceleration_type", 2)]),
        ];
        for (version, prop, bytes, expected) in rows {
            let (result, stores, consumed) = run(version, bytes, |file, reader| {
                rail_type_change_info(file, 0, 1, prop, reader)
            });
            assert_eq!(result, ChangeInfoResult::CIR_SUCCESS, "property {prop:#x}");
            assert_eq!(stores, expected, "property {prop:#x} at version {version}");
            assert!(consumed, "property {prop:#x}");
        }
    }

    /// The road string properties, which the scenario's files do not set: each maps its word
    /// into its own `StringID`, and 0x09 into `toolbar_caption` only, at any version.
    #[test]
    fn road_type_change_info_stores_each_string_property_in_its_member() {
        let word = [0x34, 0x12];
        let rows: [(u8, i32, &[Store]); 7] = [
            (7, 0x09, &[("strings.toolbar_caption", 0x1234)]),
            (8, 0x09, &[("strings.toolbar_caption", 0x1234)]),
            (8, 0x0A, &[("strings.menu_text", 0x1234)]),
            (8, 0x0B, &[("strings.build_caption", 0x1234)]),
            (8, 0x0C, &[("strings.replace_text", 0x1234)]),
            (8, 0x0D, &[("strings.new_loco/new_engine", 0x1234)]),
            (8, 0x1B, &[("strings.name", 0x1234)]),
        ];
        for (version, prop, expected) in rows {
            let (result, stores, consumed) = run(version, &word, |file, reader| {
                road_type_change_info(file, 0, 1, prop, reader, RoadTramType::RTT_ROAD)
            });
            assert_eq!(result, ChangeInfoResult::CIR_SUCCESS, "property {prop:#x}");
            assert_eq!(stores, expected, "property {prop:#x} at version {version}");
            assert!(consumed, "property {prop:#x}");
        }
    }

    /// A rail or road type property whose bytes end inside its second item keeps what the
    /// first one stored, and leaves the bytes of the second: a label reserved for the first of
    /// two types, an alternate label, a compatible or powered type. A badge list cut short
    /// marks the badge it read as seen by the feature but assigns no list.
    #[test]
    fn a_property_cut_short_keeps_what_it_read() {
        type Change = fn(
            GRFFileRef<'_>,
            u32,
            u32,
            i32,
            &mut ByteReader,
        ) -> Result<ChangeInfoResult, OTTDByteReaderSignal>;
        let road_change: Change = |file, a, b, prop, buf| {
            road_type_change_info(file, a, b, prop, buf, RoadTramType::RTT_ROAD)
        };
        let road_reserve: Change = |file, a, b, prop, buf| {
            road_type_reserve_info(file, a, b, prop, buf, RoadTramType::RTT_ROAD)
        };
        let label = u64::from(u32::from_be_bytes(*b"ABCD"));
        let rows: [(&str, Change, i32, &[Store]); 5] = [
            (
                "rail",
                rail_type_reserve_info,
                0x1D,
                &[("alternate_labels.insert", label)],
            ),
            (
                "rail",
                rail_type_change_info,
                0x0E,
                &[("compatible_railtypes.Set", 5)],
            ),
            (
                "rail",
                rail_type_change_info,
                0x0F,
                &[
                    ("powered_railtypes.Set", 5),
                    ("compatible_railtypes.Set", 5),
                ],
            ),
            (
                "road",
                road_reserve,
                0x1D,
                &[("alternate_labels.insert", label)],
            ),
            ("road", road_change, 0x0F, &[("powered_roadtypes.Set", 5)]),
        ];
        for (kind, body, prop, expected) in rows {
            let (result, stores, left, _) =
                run_file(8, b"\x02ABCD\0", |file, buf| body(file, 0, 1, prop, buf));
            assert_eq!((result, left), (None, 1), "{kind} {prop:#x}");
            assert_eq!(stores, expected, "{kind} {prop:#x}");
        }

        let reserve = |body: Change| run_file(8, b"ABCD\0", |file, buf| body(file, 60, 62, 8, buf));
        let (result, stores, left, file) = reserve(rail_type_reserve_info);
        assert_eq!((result, stores, left), (None, vec![], 1));
        let types = [60, 61].map(|id| file.railtype_map[id].to_underlying());
        assert_eq!(types, [5, 1]);
        let (result, stores, left, file) = reserve(road_reserve);
        assert_eq!((result, stores, left), (None, vec![], 1));
        let types = [60, 61].map(|id| file.roadtype_map[id].to_underlying());
        assert_eq!(types, [5, 1]);

        for (body, feature) in [
            (
                rail_type_change_info as Change,
                GrfSpecFeature::GSF_RAILTYPES,
            ),
            (road_change, GrfSpecFeature::GSF_ROADTYPES),
        ] {
            let mut seen = Vec::new();
            let (result, _, left, _) = run_file(8, &[2, 0, 0, 0, 0], |file, buf| {
                let result = body(file, 0, 1, 0x1E, buf);
                seen = crate::newgrf_badge::testing::seen();
                result
            });
            assert_eq!((result, left), (None, 1));
            let mut features = crate::newgrf::GrfSpecFeatures::EMPTY;
            features.set(feature);
            assert_eq!(seen, [(1, features)]);
        }
    }
}
