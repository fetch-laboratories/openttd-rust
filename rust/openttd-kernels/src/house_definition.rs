/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! House definition loading, validation and publication. Native shells and defaults
//! remain canonical. Entries run under serialized GRF loading; no reference into
//! native storage spans a callback. A failed read returns through Action 0's dispatch.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::missing_safety_doc,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]
use crate::bitmath_func::{gb, has_bit, set_bit64};
use crate::cargo_registry::{get_cargo_translation, get_cargo_type_by_label};
use crate::cargo_type::{CargoLabel, CargoType, is_valid_cargo_type};
use crate::debug::{Bytes, debug, grf_msg};
use crate::gfx_type::Colours;
use crate::house::{
    BuildingFlag, BuildingFlags, HOUSE_NUM_ACCEPTS, HOUSE_ORIGINAL_NUM_ACCEPTS, HouseExtraFlags,
    HouseSpec, HouseZones, INVALID_HOUSE_ID, NEW_HOUSE_OFFSET, NUM_HOUSES, NUM_HOUSES_PER_GRF,
};
use crate::house_type::HouseID;
use crate::landscape_type::LandscapeType;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::HouseCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::table::strings::{STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG};
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use crate::{newgrf_loading, override_manager};
use std::ffi::c_void;
type Spec = *const c_void;
#[repr(C)]
pub struct Validity {
    availability: u16,
    substitute: u16,
    flags: u8,
}
#[repr(C)]
pub struct Part {
    flags: u8,
    population: u8,
    enabled: bool,
}
#[repr(C)]
pub struct Early {
    year: i32,
    availability: u16,
    enabled: bool,
}
#[repr(C)]
pub struct Cargo {
    label: u32,
    cargo: u8,
}
#[repr(C)]
pub struct Services {
    resolver: *const crate::town::resolver::ResolverServices,
    count: extern "C" fn() -> usize,
    clear_specs: extern "C" fn(),
    reserve_specs: extern "C" fn(usize),
    append_default: extern "C" fn(u16),
    file_count: extern "C" fn() -> usize,
    file_at: extern "C" fn(usize) -> *mut crate::newgrf::GRFFile,
    validity: extern "C" fn(Spec) -> Validity,
    part: extern "C" fn(Spec) -> Part,
    flags: extern "C" fn(Spec) -> u8,
    early: extern "C" fn(Spec) -> Early,
    cargo: extern "C" fn(Spec, u8) -> Cargo,
    set_cargo: extern "C" fn(Spec, u8, u8),
    set_label: extern "C" fn(Spec, u8, u32),
    set_acceptance: extern "C" fn(Spec, u8, u8),
    set_colour: extern "C" fn(Spec, u8, u8),
    watched: extern "C" fn(Spec) -> u64,
    set_animation: extern "C" fn(Spec, u8, u8),
    resize_specs: extern "C" fn(usize),
    move_spec: extern "C" fn(Spec, u16),
    set_flags: extern "C" fn(Spec, u8),
    set_min_year: extern "C" fn(Spec, i32),
    set_max_year: extern "C" fn(Spec, i32),
    set_population: extern "C" fn(Spec, u8),
    set_mail: extern "C" fn(Spec, u8),
    set_rating: extern "C" fn(Spec, u16),
    set_removal: extern "C" fn(Spec, u8),
    set_availability: extern "C" fn(Spec, u16),
    set_callbacks: extern "C" fn(Spec, u16),
    set_processing: extern "C" fn(Spec, u8),
    set_probability: extern "C" fn(Spec, u8),
    set_extra: extern "C" fn(Spec, u8),
    set_animation_speed: extern "C" fn(Spec, u8),
    set_class_id: extern "C" fn(Spec, u16),
    set_minimum_life: extern "C" fn(Spec, u8),
    set_watched: extern "C" fn(Spec, u64),
}
impl Services {
    /// The shared table.
    fn shared(&self) -> &crate::services::Services {
        // SAFETY: The resolver table and its shared table are process-lifetime.
        unsafe { (*self.resolver).shared() }
    }
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDHouseDefinitionValidity" ["house_definition"] => Validity { availability, substitute, flags };
    "OpenTTDHouseDefinitionPart" ["house_definition"] => Part { flags, population, enabled };
    "OpenTTDHouseDefinitionEarly" ["house_definition"] => Early { year, availability, enabled };
    "OpenTTDHouseDefinitionCargo" ["house_definition"] => Cargo { label, cargo };
    "OpenTTDHouseDefinitionServices" ["house_definition"] => Services { resolver, count, clear_specs, reserve_specs, append_default, file_count, file_at, validity, part, flags, early, cargo, set_cargo, set_label, set_acceptance, set_colour, watched, set_animation, resize_specs, move_spec, set_flags, set_min_year, set_max_year, set_population, set_mail, set_rating, set_removal, set_availability, set_callbacks, set_processing, set_probability, set_extra, set_animation_speed, set_class_id, set_minimum_life, set_watched };
}

/// Ignore a house property, retaining its original byte consumption.
fn ignore_property(
    prop: i32,
    reader: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    match prop {
        0x09 | 0x0b..=0x0f | 0x11 | 0x14..=0x16 | 0x18..=0x1d | 0x1f => {
            reader.read_byte()?;
        }
        0x0a | 0x10 | 0x12 | 0x13 | 0x21 | 0x22 => {
            reader.read_word()?;
        }
        0x1e => {
            reader.read_dword()?;
        }
        0x17 => {
            for _ in 0..4 {
                reader.read_byte()?;
            }
        }
        0x20 => {
            let count = reader.read_byte()?;
            for _ in 0..count {
                reader.read_byte()?;
            }
        }
        0x23 => {
            let count = reader.read_byte()?;
            reader.skip(usize::from(count) * 2)?;
        }
        _ => return Ok(ChangeInfoResult::CIR_UNKNOWN),
    }
    Ok(ChangeInfoResult::CIR_SUCCESS)
}
/// `HouseSpec::enabled = value`, the spec table's one binding of `enabled`.
fn set_enabled(s: &Services, spec: Spec, value: bool) {
    (s.shared().specs().house().substitute().set_enabled)(spec.cast_mut().cast(), value);
}
/// `TownHouseChangeInfo`: define properties for houses.
pub(crate) fn town_house_change_info(
    s: &Services,
    loading: &newgrf_loading::Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    reader: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    if last > u32::from(NUM_HOUSES_PER_GRF) {
        grf_msg!(
            1,
            "TownHouseChangeInfo: Too many houses loaded ({}), max ({}). Ignoring.",
            last,
            NUM_HOUSES_PER_GRF
        );
        newgrf_loading::disable_grf(loading, STR_NEWGRF_ERROR_INVALID_ID, None);
        return Ok(ChangeInfoResult::CIR_DISABLED);
    }
    // Allocate house specs if they have not been allocated already.
    if grffile.housespec_size() < last as usize {
        grffile.housespec_resize(last as usize);
    }
    let mut result = ChangeInfoResult::CIR_SUCCESS;
    for id in first..last {
        let spec: Spec = grffile.housespec_get(id as usize).cast_const().cast();
        if prop != 0x08 && spec.is_null() {
            // If property 08 is not yet set, ignore this property.
            result = result.max(ignore_property(prop, reader)?);
            continue;
        }
        match prop {
            // Substitute building type and definition of a new house.
            0x08 => {
                let substitute = reader.read_byte()?;
                if substitute == 0xff {
                    // A substitute ID of 0xFF disables the old house with the current ID
                    // instead of defining a new house.
                    if id < u32::from(NEW_HOUSE_OFFSET) {
                        set_enabled(s, HouseSpec::get(s.shared(), id as HouseID).cast(), false);
                    }
                    continue;
                } else if u16::from(substitute) >= NEW_HOUSE_OFFSET {
                    // The substitute ID must be one of the original houses.
                    grf_msg!(
                        2,
                        "TownHouseChangeInfo: Attempt to use new house {} as substitute house for {}. Ignoring.",
                        substitute,
                        id
                    );
                    continue;
                }
                // Allocate space for this house.
                if spec.is_null() {
                    // Only the first property 08 setting copies properties; later changes
                    // leave the properties in place.
                    let source: Spec = HouseSpec::get(s.shared(), u16::from(substitute)).cast();
                    let housespec = grffile.housespec_make_unique(id as usize, source.cast());
                    let spec: Spec = housespec.cast_const().cast();
                    set_enabled(s, spec, true);
                    let specs = s.shared().specs().house();
                    (specs.set_local_id)(housespec, id as HouseID);
                    (specs.substitute().set_subst_id)(housespec, HouseID::from(substitute));
                    (specs.set_grf_file)(housespec, grffile.as_ptr());
                    // Default randomization colours, used if not overridden.
                    for (index, colour) in [
                        Colours::COLOUR_RED.to_underlying(),
                        Colours::COLOUR_BLUE.to_underlying(),
                        Colours::COLOUR_ORANGE.to_underlying(),
                        Colours::COLOUR_GREEN.to_underlying(),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        (s.set_colour)(spec, index as u8, colour);
                    }
                    // House flags 40 and 80 are exceptions: never set them automatically.
                    let flags = BuildingFlags::from_base((s.flags)(spec));
                    (s.set_flags)(
                        spec,
                        flags
                            .without(
                                BuildingFlags::from_element(BuildingFlag::IsChurch)
                                    .with(BuildingFlags::from_element(BuildingFlag::IsStadium)),
                            )
                            .base(),
                    );
                    // Make sure that the third cargo type is valid in this
                    // climate. This can cause problems when copying the properties
                    // of a house that accepts food, where the new house is valid
                    // in the temperate climate.
                    let cargo = (s.cargo)(spec, 2);
                    let cargo = if is_valid_cargo_type(CargoType::from_base(cargo.cargo)) {
                        cargo.cargo
                    } else {
                        get_cargo_type_by_label(CargoLabel::from_base(cargo.label)).base()
                    };
                    if !is_valid_cargo_type(CargoType::from_base(cargo)) {
                        (s.set_acceptance)(spec, 2, 0);
                    }
                }
            }
            // Building flags.
            0x09 => (s.set_flags)(spec, BuildingFlags::from_base(reader.read_byte()?).base()),
            // Availability years.
            0x0a => {
                let years = reader.read_word()?;
                let year = |v: u32| {
                    if v > 150 {
                        CalendarTime::MAX_YEAR
                    } else {
                        CalendarTime::ORIGINAL_BASE_YEAR + v as i32
                    }
                    .base()
                };
                (s.set_min_year)(spec, year(gb(u32::from(years), 0, 8)));
                (s.set_max_year)(spec, year(gb(u32::from(years), 8, 8)));
            }
            // Population.
            0x0b => (s.set_population)(spec, reader.read_byte()?),
            // Mail generation multiplier.
            0x0c => (s.set_mail)(spec, reader.read_byte()?),
            // Passenger acceptance
            // Mail acceptance
            0x0d | 0x0e => (s.set_acceptance)(spec, (prop - 0x0d) as u8, reader.read_byte()?),
            // Goods/candy, food/fizzy drinks acceptance.
            0x0f => {
                let mut goods = i16::from(reader.read_byte()? as i8);
                // Negative goods acceptance means food, or fizzy drinks in toyland.
                // Nonnegative values mean goods, or candy in toyland.
                let toyland = unsafe { (*s.resolver).shared().settings().landscape() }
                    == LandscapeType::Toyland;
                let label = if goods >= 0 {
                    if toyland {
                        CargoLabel::CT_CANDY.base()
                    } else {
                        CargoLabel::CT_GOODS.base()
                    }
                } else if toyland {
                    CargoLabel::CT_FIZZY_DRINKS.base()
                } else {
                    CargoLabel::CT_FOOD.base()
                };
                let cargo = get_cargo_type_by_label(CargoLabel::from_base(label)).base();
                // Make sure the cargo type is valid in this climate.
                if !is_valid_cargo_type(CargoType::from_base(cargo)) {
                    goods = 0;
                }
                (s.set_cargo)(spec, 2, cargo);
                (s.set_label)(spec, 2, CargoLabel::CT_INVALID.base());
                // Acceptance needs the positive value.
                (s.set_acceptance)(spec, 2, goods.unsigned_abs() as u8);
            }
            // Local authority rating decrease on removal.
            0x10 => (s.set_rating)(spec, reader.read_word()?),
            // Removal cost multiplier.
            0x11 => (s.set_removal)(spec, reader.read_byte()?),
            // Building name ID.
            0x12 => crate::newgrf_stringmapping::add_string_for_mapping(
                grffile,
                crate::newgrf_text_type::GRFStringID::from_base(u32::from(reader.read_word()?)),
                (s.shared().house_spec_building_name)(spec.cast_mut().cast()),
            ),
            // Building availability mask.
            0x13 => (s.set_availability)(spec, HouseZones::from_base(reader.read_word()?).base()),
            // House callback mask.
            0x14 => {
                let mut mask = u32::from(
                    HouseCallbackMasks::from_base((s
                        .shared()
                        .specs()
                        .house()
                        .animated()
                        .callback_mask)(
                        spec.cast()
                    ))
                    .base(),
                );
                crate::bitmath_func::sb(&mut mask, 0, 8, u32::from(reader.read_byte()?));
                (s.set_callbacks)(spec, HouseCallbackMasks::from_base(mask as u16).base());
            }
            // House override byte.
            0x15 => {
                let target = reader.read_byte()?;
                // The house being overridden must be an original house.
                if u16::from(target) >= NEW_HOUSE_OFFSET {
                    grf_msg!(
                        2,
                        "TownHouseChangeInfo: Attempt to override new house {} with house id {}. Ignoring.",
                        target,
                        id
                    );
                    continue;
                }
                unsafe {
                    (*override_manager::house_mngr()).add(
                        id as HouseID,
                        grffile.grfid(),
                        u32::from(target),
                    );
                }
            }
            // Periodic refresh multiplier.
            0x16 => (s.set_processing)(spec, reader.read_byte()?.min(63)),
            // Four random colours to use.
            0x17 => {
                for index in 0..4 {
                    (s.set_colour)(spec, index, gb(u32::from(reader.read_byte()?), 0, 4) as u8);
                }
            }
            // Relative probability of appearing.
            0x18 => (s.set_probability)(spec, reader.read_byte()?),
            // Extra flags.
            0x19 => (s.set_extra)(spec, HouseExtraFlags::from_base(reader.read_byte()?).base()),
            // Animation frames.
            0x1a => {
                let info = reader.read_byte()?;
                (s.set_animation)(
                    spec,
                    gb(u32::from(info), 0, 7) as u8,
                    if has_bit(info, 7) {
                        AnimationStatus::Looping.to_underlying()
                    } else {
                        AnimationStatus::NonLooping.to_underlying()
                    },
                );
            }
            // Animation speed.
            0x1b => (s.set_animation_speed)(
                spec,
                crate::math::clamp(i32::from(reader.read_byte()?), 2, 16) as u8,
            ),
            // Class of the building type.
            0x1c => {
                let class = crate::town::resolver::allocate_house_class_id(
                    reader.read_byte()?,
                    grffile.grfid(),
                );
                (s.set_class_id)(spec, class);
            }
            // Callback mask part 2.
            0x1d => {
                let mut mask = u32::from(
                    HouseCallbackMasks::from_base((s
                        .shared()
                        .specs()
                        .house()
                        .animated()
                        .callback_mask)(
                        spec.cast()
                    ))
                    .base(),
                );
                crate::bitmath_func::sb(&mut mask, 8, 8, u32::from(reader.read_byte()?));
                (s.set_callbacks)(spec, HouseCallbackMasks::from_base(mask as u16).base());
            }
            // Accepted cargo types.
            0x1e => {
                let cargos = reader.read_dword()?;
                // Check whether the cargo types should stay unchanged.
                if cargos == u32::MAX {
                    continue;
                }
                for index in 0..HOUSE_ORIGINAL_NUM_ACCEPTS {
                    // Get the cargo number from the list.
                    let cargo =
                        get_cargo_translation(gb(cargos, 8 * index, 8) as u8, grffile, false)
                            .base();
                    if is_valid_cargo_type(CargoType::from_base(cargo)) {
                        (s.set_cargo)(spec, index, cargo);
                    } else {
                        // Disable acceptance of an invalid cargo type.
                        (s.set_acceptance)(spec, index, 0);
                    }
                    (s.set_label)(spec, index, CargoLabel::CT_INVALID.base());
                }
            }
            // Minimum life span.
            0x1f => (s.set_minimum_life)(spec, reader.read_byte()?),
            // Cargo acceptance watch list.
            0x20 => {
                let count = reader.read_byte()?;
                for _ in 0..count {
                    let cargo = get_cargo_translation(reader.read_byte()?, grffile, false).base();
                    if is_valid_cargo_type(CargoType::from_base(cargo)) {
                        let mut watched = (s.watched)(spec);
                        set_bit64(&mut watched, cargo);
                        (s.set_watched)(spec, watched);
                    }
                }
            }
            // Long introduction year.
            0x21 => (s.set_min_year)(spec, i32::from(reader.read_word()?)),
            // Long maximum year.
            0x22 => {
                let year = reader.read_word()?;
                (s.set_max_year)(
                    spec,
                    if year == u16::MAX {
                        CalendarTime::MAX_YEAR.base()
                    } else {
                        i32::from(year)
                    },
                );
            }
            // Variable length cargo types accepted.
            0x23 => {
                let count = reader.read_byte()?;
                if count > HOUSE_NUM_ACCEPTS {
                    let error = newgrf_loading::disable_grf(
                        loading,
                        STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
                        None,
                    );
                    (loading.set_param_value)(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                // Always write the full accepts_cargo array, checking each index against
                // the provided data to initialize all values and avoid array overruns.
                for index in 0..HOUSE_NUM_ACCEPTS {
                    if index < count {
                        (s.set_cargo)(
                            spec,
                            index,
                            get_cargo_translation(reader.read_byte()?, grffile, false).base(),
                        );
                        (s.set_acceptance)(spec, index, reader.read_byte()?);
                    } else {
                        (s.set_cargo)(spec, index, CargoType::INVALID_CARGO.base());
                        (s.set_acceptance)(spec, index, 0);
                    }
                    if index < HOUSE_ORIGINAL_NUM_ACCEPTS {
                        (s.set_label)(spec, index, CargoLabel::CT_INVALID.base());
                    }
                }
            }
            // Badge list.
            0x24 => crate::newgrf_act0::assign_badge_list(
                grffile,
                reader,
                crate::newgrf::GrfSpecFeature::GSF_HOUSES,
                (s.shared().specs().house().badge_list)(spec.cast_mut().cast()),
            )?,
            _ => result = ChangeInfoResult::CIR_UNKNOWN,
        }
    }
    Ok(result)
}
/// Check a house spec and disable it when invalid; following specs validate multitile houses.
fn valid(s: &Services, spec: Spec, next: [Spec; 3], grffile: Option<GRFFileRef<'_>>) -> bool {
    let info = (s.validity)(spec);
    let flags = BuildingFlags::from_base(info.flags);
    let two = flags.any(BuildingFlags::BUILDING_HAS_2_TILES);
    let four = flags.any(BuildingFlags::BUILDING_HAS_4_TILES);
    let part = |spec: Spec| {
        if spec.is_null() {
            None
        } else {
            Some((s.part)(spec))
        }
    };
    let next1 = if two { part(next[0]) } else { None };
    let next2 = if four { part(next[1]) } else { None };
    let next3 = if four { part(next[2]) } else { None };
    let missing = |part: &Option<Part>| {
        part.as_ref().is_none_or(|info| {
            !info.enabled
                || BuildingFlags::from_base(info.flags).any(BuildingFlags::BUILDING_HAS_1_TILE)
        })
    };
    // The original passes an empty name for files without one, and reports only nonempty names.
    let filename = grffile.as_ref().map_or(&[][..], GRFFileRef::filename);
    let report = !filename.is_empty();
    if (two && missing(&next1)) || (four && (missing(&next2) || missing(&next3))) {
        set_enabled(s, spec, false);
        if report {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines house {} as multitile, but no suitable tiles follow. Disabling house.",
                Bytes(filename),
                (s.shared().specs().house().local_id)(spec.cast())
            );
        }
        return false;
    }
    // Some places count population only on north tiles, others on all tiles, causing
    // desyncs. NewGRF requires zero population on non-north tiles, so disable offenders.
    // Allowing nonzero population would require summing all tiles everywhere.
    if (two && next1.as_ref().is_some_and(|info| info.population != 0))
        || (four
            && (next2.as_ref().is_some_and(|info| info.population != 0)
                || next3.as_ref().is_some_and(|info| info.population != 0)))
    {
        set_enabled(s, spec, false);
        if report {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines multitile house {} with non-zero population on additional tiles. Disabling house.",
                Bytes(filename),
                (s.shared().specs().house().local_id)(spec.cast())
            );
        }
        return false;
    }
    // The substitute type is also used for overrides; a different size causes crashes.
    // Check only NewGRF houses, because original houses have no substitute ID set.
    if report
        && (flags & BuildingFlags::BUILDING_HAS_1_TILE)
            != (BuildingFlags::from_base((s.flags)(
                HouseSpec::get(s.shared(), info.substitute).cast(),
            )) & BuildingFlags::BUILDING_HAS_1_TILE)
    {
        set_enabled(s, spec, false);
        debug!(
            grf,
            1,
            "FinaliseHouseArray: {} defines house {} with different house size then it's substitute type. Disabling house.",
            Bytes(filename),
            (s.shared().specs().house().local_id)(spec.cast())
        );
        return false;
    }
    // Additional parts of multitile houses must not be available.
    if !flags.any(BuildingFlags::BUILDING_HAS_1_TILE)
        && HouseZones::from_base(info.availability).any(HouseZones::HZ_ZONE_ALL)
        && HouseZones::from_base(info.availability).any(HouseZones::HZ_CLIMATE_ALL)
    {
        set_enabled(s, spec, false);
        if report {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines house {} without a size but marked it as available. Disabling house.",
                Bytes(filename),
                (s.shared().specs().house().local_id)(spec.cast())
            );
        }
        return false;
    }
    true
}
/// Ensure a house is available in year 0 for exactly one climate and one town zone.
fn early_house(s: &Services, mask: HouseZones) {
    let mut min_year = CalendarTime::MAX_YEAR;
    for id in 0..(s.count)() {
        let info = (s.early)(HouseSpec::get(s.shared(), id as HouseID).cast());
        if !info.enabled || !HouseZones::from_base(info.availability).all(mask) {
            continue;
        }
        min_year = std::cmp::min(min_year, CalendarYear::from_base(info.year));
    }
    if min_year == CalendarYear::from_base(0) {
        return;
    }
    for id in 0..(s.count)() {
        let spec = HouseSpec::get(s.shared(), id as HouseID).cast();
        let info = (s.early)(spec);
        if !info.enabled || !HouseZones::from_base(info.availability).all(mask) {
            continue;
        }
        if CalendarYear::from_base(info.year) == min_year {
            (s.set_min_year)(spec, CalendarTime::MIN_YEAR.base());
        }
    }
}
/// Reset and initialize house specs.
pub fn reset(s: &Services) {
    (s.clear_specs)();
    (s.reserve_specs)(usize::from(NEW_HOUSE_OFFSET));
    crate::town::resolver::exchange(s.resolver);
    crate::town::resolver::reset_house_classes();
    // Copy default houses.
    for id in 0..NEW_HOUSE_OFFSET {
        (s.append_default)(id);
    }
    // Reset any overrides that have been set.
    unsafe {
        (*override_manager::house_mngr()).reset_override();
    }
}
pub fn publish(s: &Services, spec: Spec) {
    let manager = override_manager::house_mngr();
    let house = s.shared().specs().house();
    let (local_id, grfid) = ((house.local_id)(spec.cast()), (house.grfid)(spec.cast()));
    let id = unsafe {
        override_manager::house_add_entity_id(
            manager,
            local_id,
            grfid,
            (house.substitute().subst_id)(spec.cast()),
        )
    };
    if id == INVALID_HOUSE_ID {
        grf_msg!(
            1,
            "House.SetEntitySpec: Too many houses allocated. Ignoring."
        );
        return;
    }
    if usize::from(id) >= (s.count)() {
        (s.resize_specs)(usize::from(id) + 1);
    }
    (s.move_spec)(spec, id);
    for original in 0..NEW_HOUSE_OFFSET {
        let overridden: Spec = HouseSpec::get(s.shared(), original).cast();
        if unsafe { (*manager).entity_overrides(original) } != local_id
            || unsafe { (*manager).grfid_overrides(original) } != grfid
        {
            continue;
        }
        (house.substitute().set_override_id)(overridden.cast_mut().cast(), id);
        unsafe {
            (*manager).set_entity_overrides(original, (*manager).invalid_id());
            (*manager).set_grfid_overrides(original, 0);
        }
    }
}
/// Add new houses only after all properties in their GRF file have been loaded,
/// and check dates to emulate `TTDPatch`'s early-year behavior.
pub fn finalise(s: &Services) {
    // TTDPatch pretends a pre-1930 date is 1930 when no houses start before then.
    // Rather than hard-code 1930, reset houses with the lowest introduction date
    // to year 0; leave later dates alone when earlier houses have been defined.
    for index in 0..(s.file_count)() {
        // SAFETY: A loaded file, live until the loader's next reset.
        let file = unsafe { GRFFileRef::of(s.shared(), (s.file_at)(index)) };
        if file.housespec_size() == 0 {
            continue;
        }
        let num_houses = file.housespec_size();
        for id in 0..num_houses {
            let spec: Spec = file.housespec_get(id).cast_const().cast();
            if spec.is_null() {
                continue;
            }
            let next = [1, 2, 3].map(|offset| -> Spec {
                if id + offset < num_houses {
                    file.housespec_get(id + offset).cast_const().cast()
                } else {
                    std::ptr::null()
                }
            });
            if !valid(s, spec, next, Some(file)) {
                continue;
            }
            publish(s, spec);
        }
        // These local specs will not be used again.
        file.housespec_clear();
        file.housespec_shrink_to_fit();
    }
    let mut id = 0;
    while id < (s.count)() {
        let spec = HouseSpec::get(s.shared(), id as HouseID).cast();
        let next = [1, 2, 3].map(|offset| {
            if id + offset < usize::from(NUM_HOUSES) {
                HouseSpec::get(s.shared(), (id + offset) as HouseID).cast()
            } else {
                std::ptr::null()
            }
        });
        // Recheck all houses to ensure multitile parts have consecutive IDs and none
        // are missing.
        if !valid(s, spec, next, None) {
            // GetHouseNorthPart checks the three preceding houses for multitile flags.
            // Disabled invalid houses must not influence valid following tiles: clear
            // their flags so the following house is handled correctly as a 1x1 house.
            (s.set_flags)(spec, BuildingFlags::from_base(0).base());
        }
        // Apply the default cargo translation map for unset cargo slots.
        for index in 0..HOUSE_ORIGINAL_NUM_ACCEPTS {
            let info = (s.cargo)(spec, index);
            let cargo = if is_valid_cargo_type(CargoType::from_base(info.cargo)) {
                info.cargo
            } else {
                let cargo = get_cargo_type_by_label(CargoLabel::from_base(info.label)).base();
                (s.set_cargo)(spec, index, cargo);
                cargo
            };
            // Disable acceptance if the cargo type is invalid.
            if !is_valid_cargo_type(CargoType::from_base(cargo)) {
                (s.set_acceptance)(spec, index, 0);
            }
        }
        id += 1;
    }
    let climate_mask = crate::house::get_climate_mask_for_landscape(unsafe {
        (*s.resolver).shared().settings().landscape()
    });
    for climate in climate_mask.iter() {
        for zone in HouseZones::HZ_ZONE_ALL.iter() {
            early_house(
                s,
                HouseZones::from_element(climate).with(HouseZones::from_element(zone)),
            );
        }
    }
}
