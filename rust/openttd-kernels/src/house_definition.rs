/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! House definition loading, validation and publication.
//!
//! The specs are Rust records ([`HouseSpec`]): the canonical vector of `house.rs` and the
//! boxes a `GRFFile` holds from property 08 until publication. Entries run under serialized
//! GRF loading, which holds the game-state mutex. A spec's pointer comes from
//! `HouseSpec::get` or the file's vector, and names a live record until the vector it is in
//! grows, is reset or is cleared; each body takes it again after any of those. Fields are
//! read and written in place, and no reference spans a callback. A failed read returns
//! through Action 0's dispatch.
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_registry::{get_cargo_translation, get_cargo_type_by_label};
use crate::cargo_type::{CargoLabel, CargoType, is_valid_cargo_type};
use crate::debug::{Bytes, debug, grf_msg};
use crate::gfx_type::Colours;
use crate::house::{
    BuildingFlag, BuildingFlags, HOUSE_NUM_ACCEPTS, HOUSE_ORIGINAL_NUM_ACCEPTS, HouseExtraFlags,
    HouseSpec, HouseZones, NEW_HOUSE_OFFSET, NUM_HOUSES, NUM_HOUSES_PER_GRF,
};
use crate::house_type::HouseID;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::newgrf::GRFFileRef;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::HouseCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::settings_type::settings_game;
use crate::table::strings::{STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG};
use crate::table::town_land::{ORIGINAL_HOUSE_SPECS, OriginalHouseSpec};
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use crate::town::resolver::ResolverServices;
use crate::{newgrf_loading, override_manager};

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
/// `TownHouseChangeInfo`: define properties for houses.
#[expect(
    unsafe_code,
    reason = "writes the fields of the file's house specs in place under the module's contract"
)]
#[expect(clippy::too_many_lines, reason = "the original's one property switch")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's uint id as HouseID and uint16_t, the uint16_t callback masks, GB() bytes as uint8_t and Clamp() as the uint8_t speed"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "int8_t goods = buf.ReadByte() and ORIGINAL_BASE_YEAR + GB(years, 0, 8)"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "cargo_acceptance[prop - 0x0D], error->param_value[1] = prop and Clamp()'s int as uint8_t"
)]
pub(crate) fn town_house_change_info(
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
        newgrf_loading::disable_grf(STR_NEWGRF_ERROR_INVALID_ID, None);
        return Ok(ChangeInfoResult::CIR_DISABLED);
    }
    // Allocate house specs if they have not been allocated already.
    if grffile.housespec_size() < last as usize {
        grffile.housespec_resize(last as usize);
    }
    let mut result = ChangeInfoResult::CIR_SUCCESS;
    for id in first..last {
        let housespec = grffile.housespec_get(id as usize);
        if prop != 0x08 && housespec.is_null() {
            // If property 08 is not yet set, ignore this property.
            result = result.max(ignore_property(prop, reader)?);
            continue;
        }
        // SAFETY (every block of this loop): `housespec` is the file's live box for `id`,
        // and no other reference to it exists.
        match prop {
            // Substitute building type and definition of a new house.
            0x08 => {
                let subs_id = reader.read_byte()?;
                if subs_id == 0xff {
                    // A substitute ID of 0xFF disables the old house with the current ID
                    // instead of defining a new house.
                    if id < u32::from(NEW_HOUSE_OFFSET) {
                        // SAFETY: An original house, in the canonical vector.
                        unsafe {
                            (*HouseSpec::get(id as HouseID)).enabled = false;
                        }
                    }
                    continue;
                } else if u16::from(subs_id) >= NEW_HOUSE_OFFSET {
                    // The substitute ID must be one of the original houses.
                    grf_msg!(
                        2,
                        "TownHouseChangeInfo: Attempt to use new house {} as substitute house for {}. Ignoring.",
                        subs_id,
                        id
                    );
                    continue;
                }
                // Allocate space for this house.
                if housespec.is_null() {
                    // Only the first property 08 setting copies properties; if you later
                    // change it, properties will stay.
                    // SAFETY: An original house, in the canonical vector, copied before any
                    // other access.
                    let housespec = unsafe {
                        grffile
                            .housespec_make_unique(id as usize, HouseSpec::get(u16::from(subs_id)))
                    };
                    // SAFETY: The new box, which only this body reaches.
                    let housespec = unsafe { &mut *housespec };
                    housespec.enabled = true;
                    housespec.grf_prop.local_id = id as u16;
                    housespec.grf_prop.subst_id = u16::from(subs_id);
                    housespec.grf_prop.set_grf_file(Some(grffile));
                    // Set default colours for randomization, used if not overridden.
                    housespec.random_colour = [
                        Colours::COLOUR_RED,
                        Colours::COLOUR_BLUE,
                        Colours::COLOUR_ORANGE,
                        Colours::COLOUR_GREEN,
                    ];
                    // House flags 40 and 80 are exceptions; these flags are never set
                    // automatically.
                    housespec.building_flags = housespec.building_flags.without(
                        BuildingFlags::from_element(BuildingFlag::IsChurch)
                            .with(BuildingFlags::from_element(BuildingFlag::IsStadium)),
                    );
                    // Make sure that the third cargo type is valid in this
                    // climate. This can cause problems when copying the properties
                    // of a house that accepts food, where the new house is valid
                    // in the temperate climate.
                    let mut cargo_type = housespec.accepts_cargo[2];
                    if !is_valid_cargo_type(cargo_type) {
                        cargo_type = get_cargo_type_by_label(housespec.accepts_cargo_label[2]);
                    }
                    if !is_valid_cargo_type(cargo_type) {
                        housespec.cargo_acceptance[2] = 0;
                    }
                }
            }
            // Building flags.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x09 => unsafe {
                (*housespec).building_flags = BuildingFlags::from_base(reader.read_byte()?);
            },
            // Availability years.
            0x0a => {
                let years = reader.read_word()?;
                let year = |v: u32| {
                    if v > 150 {
                        CalendarTime::MAX_YEAR
                    } else {
                        CalendarYear::from_base(CalendarTime::ORIGINAL_BASE_YEAR.base() + v as i32)
                    }
                };
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe {
                    (*housespec).min_year = year(gb(u32::from(years), 0, 8));
                    (*housespec).max_year = year(gb(u32::from(years), 8, 8));
                }
            }
            // Population.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x0b => unsafe { (*housespec).population = reader.read_byte()? },
            // Mail generation multiplier.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x0c => unsafe { (*housespec).mail_generation = reader.read_byte()? },
            // Passenger acceptance
            // Mail acceptance
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x0d | 0x0e => unsafe {
                (*housespec).cargo_acceptance[(prop - 0x0d) as usize] = reader.read_byte()?;
            },
            // Goods/candy, food/fizzy drinks acceptance.
            0x0f => {
                let mut goods = reader.read_byte()? as i8;
                // If value of goods is negative, it means in fact food or, if in toyland,
                // fizzy_drink acceptance. Else, we have "standard" 3rd cargo type, goods or
                // candy, for toyland once more.
                let toyland =
                    settings_game().game_creation.landscape.get() == LandscapeType::Toyland;
                let cargo_type = get_cargo_type_by_label(if goods >= 0 {
                    if toyland {
                        CargoLabel::CT_CANDY
                    } else {
                        CargoLabel::CT_GOODS
                    }
                } else if toyland {
                    CargoLabel::CT_FIZZY_DRINKS
                } else {
                    CargoLabel::CT_FOOD
                });
                // Make sure the cargo type is valid in this climate.
                if !is_valid_cargo_type(cargo_type) {
                    goods = 0;
                }
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe {
                    (*housespec).accepts_cargo[2] = cargo_type;
                    (*housespec).accepts_cargo_label[2] = CargoLabel::CT_INVALID;
                    // but we do need positive value here
                    (*housespec).cargo_acceptance[2] = goods.unsigned_abs();
                }
            }
            // Local authority rating decrease on removal.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x10 => unsafe { (*housespec).remove_rating_decrease = reader.read_word()? },
            // Removal cost multiplier.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x11 => unsafe { (*housespec).removal_cost = reader.read_byte()? },
            // Building name ID.
            0x12 => crate::newgrf_stringmapping::add_string_for_mapping(
                grffile,
                crate::newgrf_text_type::GRFStringID::from_base(u32::from(reader.read_word()?)),
                // SAFETY: The box keeps its address until publication, after the mapping
                // is finalised.
                unsafe { &raw mut (*housespec).building_name },
            ),
            // Building availability mask.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x13 => unsafe {
                (*housespec).building_availability = HouseZones::from_base(reader.read_word()?);
            },
            // House callback mask.
            0x14 => {
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                let mut mask = unsafe { (*housespec).callback_mask }.base();
                crate::bitmath_func::sb_u16(&mut mask, 0, 8, u16::from(reader.read_byte()?));
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe { (*housespec).callback_mask = HouseCallbackMasks::from_base(mask) };
            }
            // House override byte.
            0x15 => {
                let override_id = reader.read_byte()?;
                // The house being overridden must be an original house.
                if u16::from(override_id) >= NEW_HOUSE_OFFSET {
                    grf_msg!(
                        2,
                        "TownHouseChangeInfo: Attempt to override new house {} with house id {}. Ignoring.",
                        override_id,
                        id
                    );
                    continue;
                }
                // SAFETY: The process-wide manager; no reference to it is live.
                unsafe {
                    (*override_manager::house_mngr()).add(
                        id as HouseID,
                        grffile.grfid(),
                        u32::from(override_id),
                    );
                }
            }
            // Periodic refresh multiplier.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x16 => unsafe { (*housespec).processing_time = reader.read_byte()?.min(63) },
            // Four random colours to use.
            0x17 => {
                for j in 0..4 {
                    let colour =
                        Colours::from_underlying(gb(u32::from(reader.read_byte()?), 0, 4) as u8);
                    // SAFETY: The module's contract: a live spec, read or written one field at a time.
                    unsafe { (*housespec).random_colour[j] = colour };
                }
            }
            // Relative probability of appearing.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x18 => unsafe { (*housespec).probability = reader.read_byte()? },
            // Extra flags.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x19 => unsafe {
                (*housespec).extra_flags = HouseExtraFlags::from_base(reader.read_byte()?);
            },
            // Animation frames.
            0x1a => {
                let info = reader.read_byte()?;
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe {
                    (*housespec).animation.frames = gb(u32::from(info), 0, 7) as u8;
                    (*housespec).animation.status = if has_bit(info, 7) {
                        AnimationStatus::Looping
                    } else {
                        AnimationStatus::NonLooping
                    };
                }
            }
            // Animation speed.
            0x1b => {
                let speed = crate::math::clamp(i32::from(reader.read_byte()?), 2, 16) as u8;
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe { (*housespec).animation.speed = speed };
            }
            // Class of the building type.
            0x1c => {
                let class_id = crate::town::resolver::allocate_house_class_id(
                    reader.read_byte()?,
                    grffile.grfid(),
                );
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe { (*housespec).class_id = class_id };
            }
            // Callback mask part 2.
            0x1d => {
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                let mut mask = unsafe { (*housespec).callback_mask }.base();
                crate::bitmath_func::sb_u16(&mut mask, 8, 8, u16::from(reader.read_byte()?));
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe { (*housespec).callback_mask = HouseCallbackMasks::from_base(mask) };
            }
            // Accepted cargo types.
            0x1e => {
                let cargotypes = reader.read_dword()?;
                // Check if the cargo types should not be changed.
                if cargotypes == u32::MAX {
                    continue;
                }
                for j in 0..HOUSE_ORIGINAL_NUM_ACCEPTS {
                    // Get the cargo number from the 'list'.
                    let cargo_part = gb(cargotypes, 8 * j, 8) as u8;
                    let cargo = get_cargo_translation(cargo_part, grffile, false);
                    let j = usize::from(j);
                    // SAFETY: The module's contract: a live spec, read or written one field at a time.
                    unsafe {
                        if is_valid_cargo_type(cargo) {
                            (*housespec).accepts_cargo[j] = cargo;
                        } else {
                            // Disable acceptance of invalid cargo type.
                            (*housespec).cargo_acceptance[j] = 0;
                        }
                        (*housespec).accepts_cargo_label[j] = CargoLabel::CT_INVALID;
                    }
                }
            }
            // Minimum life span.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x1f => unsafe { (*housespec).minimum_life = reader.read_byte()? },
            // Cargo acceptance watch list.
            0x20 => {
                let count = reader.read_byte()?;
                for _ in 0..count {
                    let cargo = get_cargo_translation(reader.read_byte()?, grffile, false);
                    if is_valid_cargo_type(cargo) {
                        // SAFETY: The module's contract: a live spec, read or written one field at a time.
                        unsafe { (*housespec).watched_cargoes.set_bit(cargo) };
                    }
                }
            }
            // Long introduction year.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x21 => unsafe {
                (*housespec).min_year = CalendarYear::from_base(i32::from(reader.read_word()?));
            },
            // Long maximum year.
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            0x22 => unsafe {
                (*housespec).max_year = CalendarYear::from_base(i32::from(reader.read_word()?));
                if (*housespec).max_year == CalendarYear::from_base(i32::from(u16::MAX)) {
                    (*housespec).max_year = CalendarTime::MAX_YEAR;
                }
            },
            // Variable length cargo types accepted.
            0x23 => {
                let count = reader.read_byte()?;
                if count > HOUSE_NUM_ACCEPTS {
                    let error =
                        newgrf_loading::disable_grf(STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG, None);
                    crate::newgrf_config::set_error_param_value(error, 1, prop as u32);
                    return Ok(ChangeInfoResult::CIR_DISABLED);
                }
                // Always write the full accepts_cargo array, and check each index for being
                // inside the provided data. This ensures all values are properly
                // initialized, and also avoids any risks of array overrun.
                for i in 0..HOUSE_NUM_ACCEPTS {
                    let index = usize::from(i);
                    if i < count {
                        let cargo = get_cargo_translation(reader.read_byte()?, grffile, false);
                        // SAFETY: The module's contract: a live spec, read or written one field at a time.
                        unsafe { (*housespec).accepts_cargo[index] = cargo };
                        let acceptance = reader.read_byte()?;
                        // SAFETY: The module's contract: a live spec, read or written one field at a time.
                        unsafe { (*housespec).cargo_acceptance[index] = acceptance };
                    } else {
                        // SAFETY: The module's contract: a live spec, read or written one field at a time.
                        unsafe {
                            (*housespec).accepts_cargo[index] = CargoType::INVALID_CARGO;
                            (*housespec).cargo_acceptance[index] = 0;
                        }
                    }
                    if i < HOUSE_ORIGINAL_NUM_ACCEPTS {
                        // SAFETY: The module's contract: a live spec, read or written one field at a time.
                        unsafe { (*housespec).accepts_cargo_label[index] = CargoLabel::CT_INVALID };
                    }
                }
            }
            // Badge list.
            0x24 => {
                let ids = crate::newgrf_act0::read_badge_list(
                    grffile,
                    reader,
                    crate::newgrf::GrfSpecFeature::GSF_HOUSES,
                )?;
                // SAFETY: The module's contract: a live spec, read or written one field at a time.
                unsafe { (*housespec).badges = NativeVec::from_vec(ids) };
            }
            _ => result = ChangeInfoResult::CIR_UNKNOWN,
        }
    }
    Ok(result)
}

/// `IsHouseSpecValid`: check whether the house spec `hs` is valid, disabling it when not;
/// `next1` to `next3` are the specs that follow it, or null.
#[expect(
    unsafe_code,
    reason = "reads and disables specs in place under the module's contract"
)]
fn is_house_spec_valid(hs: *mut HouseSpec, next: [*const HouseSpec; 3], filename: &[u8]) -> bool {
    // SAFETY (every block of this function): `hs` and each non-null `next` name live specs,
    // read or written one field at a time.
    let [next1, next2, next3] = next;
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    let flags = unsafe { (*hs).building_flags };
    let missing = |next: *const HouseSpec| {
        next.is_null()
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            || !unsafe { (*next).enabled }
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            || unsafe { (*next).building_flags }.any(BuildingFlags::BUILDING_HAS_1_TILE)
    };
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    let local_id = move || unsafe { (*hs).grf_prop.props.local_id };
    if (flags.any(BuildingFlags::BUILDING_HAS_2_TILES) && missing(next1))
        || (flags.any(BuildingFlags::BUILDING_HAS_4_TILES) && (missing(next2) || missing(next3)))
    {
        // SAFETY: The module's contract: a live spec, read or written one field at a time.
        unsafe { (*hs).enabled = false };
        if !filename.is_empty() {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines house {} as multitile, but no suitable tiles follow. Disabling house.",
                Bytes(filename),
                local_id()
            );
        }
        return false;
    }
    // Some places sum population by only counting north tiles. Other places use all tiles
    // causing desyncs. As the newgrf specs define population to be zero for non-north tiles,
    // we just disable the offending house. If you want to allow non-zero populations
    // somewhen, make sure to sum the population of all tiles in all places.
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    if (flags.any(BuildingFlags::BUILDING_HAS_2_TILES) && unsafe { (*next1).population } != 0)
        || (flags.any(BuildingFlags::BUILDING_HAS_4_TILES)
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            && (unsafe { (*next2).population } != 0 || unsafe { (*next3).population } != 0))
    {
        // SAFETY: The module's contract: a live spec, read or written one field at a time.
        unsafe { (*hs).enabled = false };
        if !filename.is_empty() {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines multitile house {} with non-zero population on additional tiles. Disabling house.",
                Bytes(filename),
                local_id()
            );
        }
        return false;
    }
    // Substitute type is also used for override, and having an override with a different
    // size causes crashes. This check should only be done for NewGRF houses because
    // grf_prop.subst_id is not set for original houses.
    if !filename.is_empty()
        && (flags & BuildingFlags::BUILDING_HAS_1_TILE)
            // SAFETY: The module's contract: a live spec, read or written one field at a time.
            != (unsafe { (*HouseSpec::get((*hs).grf_prop.subst_id)).building_flags }
                & BuildingFlags::BUILDING_HAS_1_TILE)
    {
        // SAFETY: The module's contract: a live spec, read or written one field at a time.
        unsafe { (*hs).enabled = false };
        debug!(
            grf,
            1,
            "FinaliseHouseArray: {} defines house {} with different house size then it's substitute type. Disabling house.",
            Bytes(filename),
            local_id()
        );
        return false;
    }
    // Make sure that additional parts of multitile houses are not available.
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    let availability = unsafe { (*hs).building_availability };
    if !flags.any(BuildingFlags::BUILDING_HAS_1_TILE)
        && availability.any(HouseZones::HZ_ZONE_ALL)
        && availability.any(HouseZones::HZ_CLIMATE_ALL)
    {
        // SAFETY: The module's contract: a live spec, read or written one field at a time.
        unsafe { (*hs).enabled = false };
        if !filename.is_empty() {
            debug!(
                grf,
                1,
                "FinaliseHouseArray: {} defines house {} without a size but marked it as available. Disabling house.",
                Bytes(filename),
                local_id()
            );
        }
        return false;
    }
    true
}

/// `EnsureEarlyHouse`: make sure there is at least one house available in the year 0 for
/// the given climate / housezone combination; `bitmask` has exactly one climate bit and one
/// housezone bit set.
#[expect(
    unsafe_code,
    reason = "reads and writes the canonical specs under the module's contract"
)]
fn ensure_early_house(bitmask: HouseZones) {
    // Neither loop makes a call that can reach the vector, so its data and length hold for
    // both passes.
    let (data, count) = {
        // SAFETY: Serialized storage; the borrow ends at once.
        let specs = unsafe { crate::house::house_specs() };
        (specs.as_mut_ptr(), specs.len())
    };
    let mut min_year = CalendarTime::MAX_YEAR;
    for hs in (0..count).map(|i| data.wrapping_add(i)) {
        // SAFETY: The module's contract: a live element of the vector, one field at a time.
        if !unsafe { (*hs).enabled } {
            continue;
        }
        // SAFETY: As above.
        if !unsafe { (*hs).building_availability }.all(bitmask) {
            continue;
        }
        // SAFETY: As above.
        let year = unsafe { (*hs).min_year };
        if year < min_year {
            min_year = year;
        }
    }
    if min_year == CalendarYear::from_base(0) {
        return;
    }
    for hs in (0..count).map(|i| data.wrapping_add(i)) {
        // SAFETY: As above.
        if !unsafe { (*hs).enabled } {
            continue;
        }
        // SAFETY: As above.
        if !unsafe { (*hs).building_availability }.all(bitmask) {
            continue;
        }
        // SAFETY: As above.
        if unsafe { (*hs).min_year } == min_year {
            // SAFETY: As above.
            unsafe { (*hs).min_year = CalendarTime::MIN_YEAR };
        }
    }
}

/// `ResetHouses`: reset and initialise house specs. `resolver` is the resolver table to install.
#[expect(unsafe_code, reason = "fills the canonical specs")]
pub(crate) fn reset(resolver: *const ResolverServices) {
    // SAFETY: Serialized storage; the borrow ends before the class reset.
    let specs = unsafe { crate::house::house_specs() };
    specs.clear();
    specs.reserve(usize::from(NEW_HOUSE_OFFSET));
    crate::town::resolver::exchange(resolver);
    crate::town::resolver::reset_house_classes();
    // Copy default houses.
    // SAFETY: As above; the class reset does not reach the specs.
    unsafe { crate::house::house_specs() }
        .edit(|specs| specs.extend(ORIGINAL_HOUSE_SPECS.iter().map(OriginalHouseSpec::spec)));
    // Reset any overrides that have been set.
    // SAFETY: The process-wide manager; no reference to it is live.
    unsafe {
        (*override_manager::house_mngr()).reset_override();
    }
}

/// `HouseOverrideManager::SetEntitySpec`: install the spec `hs`, read from the GRF file and
/// ready for inclusion, into the house specs; it finds itself the proper slot on which it
/// will go.
#[expect(unsafe_code, reason = "moves the file's spec into the canonical specs")]
pub fn set_entity_spec(hs: *mut HouseSpec) {
    let manager = override_manager::house_mngr();
    // SAFETY: `hs` is the file's live box; the manager is process-wide, and no reference to
    // either is live.
    let (local_id, grfid, subst_id) = unsafe {
        (
            (*hs).grf_prop.props.local_id,
            (*hs).grf_prop.props.grfid,
            (*hs).grf_prop.subst_id,
        )
    };
    let house_id =
        // SAFETY: The module's contract: a live spec, read or written one field at a time.
        unsafe { override_manager::house_add_entity_id(manager, local_id, grfid, subst_id) };
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    if house_id == unsafe { (*manager).invalid_id() } {
        grf_msg!(
            1,
            "House.SetEntitySpec: Too many houses allocated. Ignoring."
        );
        return;
    }
    // SAFETY: Serialized storage, borrowed for the move alone; `hs` is a box outside it.
    let house_specs = unsafe { crate::house::house_specs() };
    // Now that we know we can use the given id, copy the spec to its final destination.
    if usize::from(house_id) >= house_specs.len() {
        house_specs.resize(usize::from(house_id) + 1, HouseSpec::EMPTY);
    }
    // SAFETY: The module's contract: a live spec, read or written one field at a time.
    house_specs[usize::from(house_id)].move_from(unsafe { &mut *hs });
    let (local_id, grfid) = {
        let spec = &house_specs[usize::from(house_id)];
        (spec.grf_prop.local_id, spec.grf_prop.grfid)
    };
    // Now add the overrides.
    // SAFETY: The process-wide manager; no reference to it is live.
    for i in 0..unsafe { (*manager).max_offset() } {
        let overridden_hs = HouseSpec::get(i);
        // SAFETY: The manager is process-wide, and no reference to it is live.
        unsafe {
            if (*manager).entity_overrides(i) != local_id || (*manager).grfid_overrides(i) != grfid
            {
                continue;
            }
            (*overridden_hs).grf_prop.override_id = house_id;
            (*manager).set_entity_overrides(i, (*manager).invalid_id());
            (*manager).set_grfid_overrides(i, 0);
        }
    }
}

/// `FinaliseHouseArray`: add all new houses to the house array. House properties can be set
/// at any time in the GRF file, so we can only add a house spec to the house array after the
/// file has finished loading. We also need to check the dates, due to the `TTDPatch`
/// behaviour described below that we need to emulate.
#[expect(
    unsafe_code,
    reason = "validates and completes the specs under the module's contract"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "HouseSpec::Get(i) of the size_t i, below NUM_HOUSES"
)]
pub(crate) fn finalise(s: &ResolverServices) {
    // If there are no houses with start dates before 1930, then all houses with start dates
    // of 1930 have them reset to 0. This is in order to be compatible with TTDPatch, where
    // if no houses have start dates before 1930 and the date is before 1930, the game
    // pretends that this is 1930. If there have been any houses defined with start dates
    // before 1930 then the dates are left alone. On the other hand, why 1930? Just 'fix' the
    // houses with the lowest minimum introduction date to 0.
    for index in 0..crate::newgrf::grf_files_size() {
        // SAFETY: A loaded file, live until the loader's next reset.
        let file = unsafe { GRFFileRef::of(s.shared(), crate::newgrf::grf_file_at(index)) };
        if file.housespec_size() == 0 {
            continue;
        }
        let num_houses = file.housespec_size();
        for i in 0..num_houses {
            let hs = file.housespec_get(i);
            if hs.is_null() {
                continue;
            }
            let next = [1, 2, 3].map(|offset| -> *const HouseSpec {
                if i + offset < num_houses {
                    file.housespec_get(i + offset)
                } else {
                    std::ptr::null()
                }
            });
            if !is_house_spec_valid(hs, next, file.filename()) {
                continue;
            }
            set_entity_spec(hs);
        }
        // Won't be used again.
        file.housespec_clear();
        file.housespec_shrink_to_fit();
    }
    let mut i = 0;
    // SAFETY: Serialized storage, read once per pass.
    while i < unsafe { crate::house::house_specs() }.len() {
        let hs = HouseSpec::get(i as HouseID);
        let next = [1, 2, 3].map(|offset| -> *const HouseSpec {
            if i + offset < usize::from(NUM_HOUSES) {
                HouseSpec::get((i + offset) as HouseID)
            } else {
                std::ptr::null()
            }
        });
        // We need to check all houses again to we are sure that multitile houses did get
        // consecutive IDs and none of the parts are missing.
        if !is_house_spec_valid(hs, next, &[]) {
            // GetHouseNorthPart checks 3 houses that are directly before it in the house
            // pool. If any of those houses have multi-tile flags set it assumes it's part of
            // a multitile house. Since we can have invalid houses in the pool marked as
            // disabled, we don't want to have them influencing valid tiles. As such set
            // building_flags to zero here to make sure any house following this one in the
            // pool is properly handled as 1x1 house.
            // SAFETY: A live spec of the canonical vector.
            unsafe { (*hs).building_flags = BuildingFlags::from_base(0) };
        }
        // Apply default cargo translation map for unset cargo slots.
        for j in 0..usize::from(HOUSE_ORIGINAL_NUM_ACCEPTS) {
            // SAFETY: A live spec of the canonical vector, one field at a time.
            unsafe {
                if !is_valid_cargo_type((*hs).accepts_cargo[j]) {
                    (*hs).accepts_cargo[j] = get_cargo_type_by_label((*hs).accepts_cargo_label[j]);
                }
                // Disable acceptance if cargo type is invalid.
                if !is_valid_cargo_type((*hs).accepts_cargo[j]) {
                    (*hs).cargo_acceptance[j] = 0;
                }
            }
        }
        i += 1;
    }
    let climate_mask =
        crate::house::get_climate_mask_for_landscape(settings_game().game_creation.landscape.get());
    for climate in climate_mask.iter() {
        for zone in HouseZones::HZ_ZONE_ALL.iter() {
            ensure_early_house(
                HouseZones::from_element(climate).with(HouseZones::from_element(zone)),
            );
        }
    }
}

/// `AddBadgeToSpecs(file.housespec, GSF_HOUSES, badge)`: add `badge` to each house spec the
/// file defines; whether there is any, for which the original sets `GSF_HOUSES` on the badge.
#[expect(unsafe_code, reason = "pushes onto the file's house specs in place")]
pub(crate) fn add_badge_to_house_specs(file: GRFFileRef<'_>, badge: BadgeID) -> bool {
    let mut any = false;
    for id in 0..file.housespec_size() {
        let spec = file.housespec_get(id);
        if spec.is_null() {
            continue;
        }
        // SAFETY: The file's live box, which no other reference reaches.
        unsafe { (*spec).badges.push(badge) };
        any = true;
    }
    any
}

#[cfg(test)]
mod tests {
    use super::{
        add_badge_to_house_specs, ensure_early_house, finalise, is_house_spec_valid, reset,
        town_house_change_info,
    };
    use crate::cargo_registry::TestCargoRegistry;
    use crate::cargo_type::{CargoLabel, CargoType};
    use crate::cargotype::CargoSpec;
    use crate::gfx_type::Colours;
    use crate::house::{BuildingFlag, BuildingFlags, HouseSpec, HouseZones, NEW_HOUSE_OFFSET};
    use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
    use crate::newgrf_bytereader::ByteReader;
    use crate::newgrf_config::{GRFConfig, GRFStatus, new_config};
    use crate::newgrf_internal::ChangeInfoResult;
    use crate::table::strings::{
        STR_NEWGRF_ERROR_INVALID_ID, STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG,
    };
    use crate::timer_game_calendar::{CalendarTime, CalendarYear};
    use crate::town::resolver::ResolverServices;
    use std::ptr;

    /// Helper: run `town_house_change_info` on `bytes`, returning `Some((res, remaining))` or
    /// `None` on `OTTDByteReaderSignal`.
    #[expect(
        unsafe_code,
        reason = "ByteReader over the live byte slice for this call"
    )]
    fn prop(
        file: GRFFileRef<'_>,
        first: u32,
        last: u32,
        number: i32,
        bytes: &[u8],
    ) -> Option<(ChangeInfoResult, usize)> {
        // SAFETY: `bytes` lives for the entire call.
        let mut reader = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
        let res = town_house_change_info(file, first, last, number, &mut reader).ok()?;
        Some((res, reader.remaining()))
    }

    /// Helper: verify all 4 local validation rejections in `is_house_spec_valid`.
    fn assert_house_spec_validations() {
        let mut s_missing = HouseSpec::EMPTY;
        s_missing.enabled = true;
        s_missing.building_flags = BuildingFlags::from_element(BuildingFlag::Size2x1);
        assert!(!is_house_spec_valid(
            &raw mut s_missing,
            [ptr::null(); 3],
            b"t.grf"
        ));
        assert!(!s_missing.enabled);

        let mut s_pop_north = HouseSpec::EMPTY;
        s_pop_north.enabled = true;
        s_pop_north.building_flags = BuildingFlags::from_element(BuildingFlag::Size2x1);
        let mut s_pop_part = HouseSpec::EMPTY;
        s_pop_part.enabled = true;
        s_pop_part.population = 1;
        assert!(!is_house_spec_valid(
            &raw mut s_pop_north,
            [&raw const s_pop_part, ptr::null(), ptr::null()],
            b"t.grf"
        ));

        let mut s_mismatch = HouseSpec::EMPTY;
        s_mismatch.enabled = true;
        s_mismatch.grf_prop.subst_id = 0; // 1x1 substitute
        s_mismatch.building_flags = BuildingFlags::from_element(BuildingFlag::Size2x1);
        let mut s_ok_part = HouseSpec::EMPTY;
        s_ok_part.enabled = true;
        assert!(!is_house_spec_valid(
            &raw mut s_mismatch,
            [&raw const s_ok_part, ptr::null(), ptr::null()],
            b"t.grf"
        ));

        let mut s_avail_part = HouseSpec::EMPTY;
        s_avail_part.enabled = true;
        s_avail_part.building_availability = HouseZones::from_base(0x101F);
        assert!(!is_house_spec_valid(
            &raw mut s_avail_part,
            [ptr::null(); 3],
            b"t.grf"
        ));
    }

    /// Helper: run one Action 0 house pseudo-sprite through the production loader
    /// (`decode_special_sprite_bytes` -> `feature_change_info` -> `town_house_change_info` ->
    /// `disable_grf`), against its own `GRFConfig` + `GRFFile`.
    #[expect(unsafe_code, reason = "binds test GRFConfig/GRFFile in _cur_gps")]
    fn run_act0_house(
        load_svc: &crate::newgrf_loading::Services,
        cfg: *mut GRFConfig,
        file: *mut GRFFile,
        nfo_line: u32,
        sprite: &[u8],
    ) {
        let gps = crate::newgrf_loading::cur_gps();
        // SAFETY: Serialized test access to _cur_gps; caller restores saved pointers.
        unsafe {
            (*gps).grfconfig = cfg;
            (*gps).grffile = file;
            (*gps).nfo_line = nfo_line;
        }
        crate::newgrf_loading::decode_special_sprite_bytes(
            load_svc,
            sprite,
            crate::newgrf::GrfLoadingStage::GLS_ACTIVATION,
        );
    }

    /// Helper: build a single-property Action 0 house sprite (`0x00, GSF_HOUSES, 1, 1, local, prop, data`).
    fn act0_house(local: u8, number: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x00, 0x07, 1, 1, local, number];
        out.extend_from_slice(data);
        out
    }

    /// Helper: build an isolated `(GRFFile, *mut GRFConfig)` pair with cargo and badge tables.
    fn make_err_pair(
        grfid: u32,
        b_keep: crate::newgrf_badge_type::BadgeID,
        b_partial: crate::newgrf_badge_type::BadgeID,
    ) -> (GRFFile, *mut GRFConfig) {
        let mut f = GRFFile::new();
        f.grfid = grfid;
        f.grf_version = 8;
        f.cargo_list = crate::industrytype::NativeVec::from_vec(vec![
            CargoLabel::CT_PASSENGERS,
            CargoLabel::CT_GOODS,
            CargoLabel::CT_MAIL,
        ]);
        f.badge_list = crate::industrytype::NativeVec::from_vec(vec![b_keep, b_partial]);
        let mut c = GRFConfig::new(crate::industrytype::NativeVec::new());
        c.ident.grfid = grfid;
        (f, new_config(c))
    }

    /// Helper: verify the three read-bounds malformed files (`colours`, `cargo`, `badges`) each on
    /// its own fresh `GRFConfig` through production `decode_special_sprite_bytes`.
    #[expect(unsafe_code, reason = "reads live test GRFConfig and housespec fields")]
    fn assert_house_read_bounds_errors(
        shared: &crate::services::Services,
        load_svc: &crate::newgrf_loading::Services,
        b_keep: crate::newgrf_badge_type::BadgeID,
        b_partial: crate::newgrf_badge_type::BadgeID,
    ) {
        use crate::table::strings::STR_NEWGRF_ERROR_READ_BOUNDS;

        // 1. owner477-colours (B477): partial prop 0x17 disables config with READ_BOUNDS while
        // preserving population=77, the two parsed colours, and untouched colour slots 2..4.
        let (mut f_col, c_col) = make_err_pair(0x3737_3442, b_keep, b_partial);
        run_act0_house(
            load_svc,
            c_col,
            &raw mut f_col,
            1,
            &act0_house(0, 0x08, &[0]),
        );
        run_act0_house(
            load_svc,
            c_col,
            &raw mut f_col,
            2,
            &act0_house(0, 0x13, &0_u16.to_le_bytes()),
        );
        run_act0_house(
            load_svc,
            c_col,
            &raw mut f_col,
            3,
            &act0_house(0, 0x0B, &[77]),
        );
        run_act0_house(
            load_svc,
            c_col,
            &raw mut f_col,
            4,
            &act0_house(0, 0x17, &[1, 2]),
        );
        // SAFETY: Live test config and house spec.
        unsafe {
            assert_eq!((*c_col).status, GRFStatus::GCS_DISABLED);
            assert_eq!((*c_col).errors.as_slice().len(), 1);
            assert_eq!(
                (*c_col).errors.as_slice()[0].message,
                STR_NEWGRF_ERROR_READ_BOUNDS
            );
            let fref = GRFFileRef::of(shared, &raw const f_col);
            let hs = fref.housespec_get(0);
            assert_eq!((*hs).population, 77);
            assert_eq!(
                (*hs).random_colour,
                [
                    Colours::COLOUR_PALE_GREEN,
                    Colours::COLOUR_PINK,
                    Colours::COLOUR_ORANGE,
                    Colours::COLOUR_GREEN,
                ]
            );
            fref.housespec_clear();
        }
        crate::newgrf_config::delete_config(c_col);

        // 2. owner477-cargo (C477): partial prop 0x23 disables config with READ_BOUNDS after
        // writing MAIL to slot 0 while preserving prior acceptance=8 and PASSENGERS label.
        let (mut f_car, c_car) = make_err_pair(0x3737_3443, b_keep, b_partial);
        run_act0_house(
            load_svc,
            c_car,
            &raw mut f_car,
            1,
            &act0_house(0, 0x08, &[0]),
        );
        run_act0_house(
            load_svc,
            c_car,
            &raw mut f_car,
            2,
            &act0_house(0, 0x13, &0_u16.to_le_bytes()),
        );
        run_act0_house(
            load_svc,
            c_car,
            &raw mut f_car,
            3,
            &act0_house(0, 0x23, &[1, 2]),
        );
        // SAFETY: Live test config and house spec.
        unsafe {
            assert_eq!((*c_car).status, GRFStatus::GCS_DISABLED);
            assert_eq!((*c_car).errors.as_slice().len(), 1);
            assert_eq!(
                (*c_car).errors.as_slice()[0].message,
                STR_NEWGRF_ERROR_READ_BOUNDS
            );
            let fref = GRFFileRef::of(shared, &raw const f_car);
            let hs = fref.housespec_get(0);
            assert_eq!((*hs).accepts_cargo[0], CargoType::from_base(2));
            assert_eq!((*hs).cargo_acceptance[0], 8);
            assert_eq!((*hs).accepts_cargo_label[0], CargoLabel::CT_PASSENGERS);
            fref.housespec_clear();
        }
        crate::newgrf_config::delete_config(c_car);
        assert_house_badge_read_bounds_error(shared, load_svc, b_keep, b_partial);
    }

    /// Helper: verify `owner477-badges` (`D477`) partial prop `0x24` keeps prior badge while
    /// marking both badges with `GSF_HOUSES` and disabling the config with `READ_BOUNDS`.
    #[expect(
        unsafe_code,
        reason = "reads live test GRFConfig, housespec, and badges"
    )]
    fn assert_house_badge_read_bounds_error(
        shared: &crate::services::Services,
        load_svc: &crate::newgrf_loading::Services,
        b_keep: crate::newgrf_badge_type::BadgeID,
        b_partial: crate::newgrf_badge_type::BadgeID,
    ) {
        use crate::table::strings::STR_NEWGRF_ERROR_READ_BOUNDS;

        // 3. owner477-badges (D477): partial prop 0x24 keeps prior badge while marking both.
        let (mut f_bdg, c_bdg) = make_err_pair(0x3737_3444, b_keep, b_partial);
        run_act0_house(
            load_svc,
            c_bdg,
            &raw mut f_bdg,
            1,
            &act0_house(0, 0x08, &[0]),
        );
        run_act0_house(
            load_svc,
            c_bdg,
            &raw mut f_bdg,
            2,
            &act0_house(0, 0x24, &[1, 0, 0, 0]),
        );
        run_act0_house(
            load_svc,
            c_bdg,
            &raw mut f_bdg,
            3,
            &act0_house(0, 0x24, &[2, 0, 1, 0]),
        );
        // SAFETY: Live test config, house spec, and badge registry.
        unsafe {
            assert_eq!((*c_bdg).status, GRFStatus::GCS_DISABLED);
            assert_eq!((*c_bdg).errors.as_slice().len(), 1);
            assert_eq!(
                (*c_bdg).errors.as_slice()[0].message,
                STR_NEWGRF_ERROR_READ_BOUNDS
            );
            let fref = GRFFileRef::of(shared, &raw const f_bdg);
            assert_eq!((*fref.housespec_get(0)).badges.as_slice(), &[b_keep]);
            assert!(
                (*crate::newgrf_badge::get_badge(b_keep))
                    .features
                    .test(GrfSpecFeature::GSF_HOUSES)
            );
            assert!(
                (*crate::newgrf_badge::get_badge(b_partial))
                    .features
                    .test(GrfSpecFeature::GSF_HOUSES)
            );
            fref.housespec_clear();
        }
        crate::newgrf_config::delete_config(c_bdg);
    }

    /// Helper: verify `oversized` (`LIST_PROPERTY_TOO_LONG`) and `invalid-id` (`INVALID_ID` +
    /// out-of-range override `0x15`) each on its own fresh `GRFConfig`.
    #[expect(unsafe_code, reason = "reads live test GRFConfig and housespec fields")]
    fn assert_house_limit_and_id_errors(
        shared: &crate::services::Services,
        load_svc: &crate::newgrf_loading::Services,
        b_keep: crate::newgrf_badge_type::BadgeID,
        b_partial: crate::newgrf_badge_type::BadgeID,
    ) {
        // 4. owner477-oversized (L477): prop 0x23 count=17 disables config with LIST_PROPERTY_TOO_LONG.
        let (mut f_ovr, c_ovr) = make_err_pair(0x3737_344C, b_keep, b_partial);
        run_act0_house(
            load_svc,
            c_ovr,
            &raw mut f_ovr,
            1,
            &act0_house(0, 0x08, &[0]),
        );
        run_act0_house(
            load_svc,
            c_ovr,
            &raw mut f_ovr,
            2,
            &act0_house(0, 0x0B, &[53]),
        );
        run_act0_house(
            load_svc,
            c_ovr,
            &raw mut f_ovr,
            3,
            &act0_house(0, 0x23, &[17]),
        );
        // SAFETY: Live test config and house spec.
        unsafe {
            assert_eq!((*c_ovr).status, GRFStatus::GCS_DISABLED);
            assert_eq!((*c_ovr).errors.as_slice().len(), 1);
            assert_eq!(
                (*c_ovr).errors.as_slice()[0].message,
                STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG
            );
            assert_eq!((*c_ovr).errors.as_slice()[0].param_value[1], 0x23);
            let fref = GRFFileRef::of(shared, &raw const f_ovr);
            assert_eq!((*fref.housespec_get(0)).population, 53);
            fref.housespec_clear();
        }
        crate::newgrf_config::delete_config(c_ovr);

        // 5. owner477-invalid-id (I477): extended ID 65535 disables config with INVALID_ID;
        // out-of-range override_id >= NEW_HOUSE_OFFSET is ignored without touching house_mngr.
        let (mut f_inv, c_inv) = make_err_pair(0x3737_3449, b_keep, b_partial);
        run_act0_house(
            load_svc,
            c_inv,
            &raw mut f_inv,
            1,
            &act0_house(0, 0x08, &[0]),
        );
        run_act0_house(
            load_svc,
            c_inv,
            &raw mut f_inv,
            2,
            &act0_house(0, 0x0B, &[54]),
        );
        run_act0_house(
            load_svc,
            c_inv,
            &raw mut f_inv,
            3,
            &act0_house(0, 0x15, &[u8::try_from(NEW_HOUSE_OFFSET).unwrap()]),
        );
        run_act0_house(
            load_svc,
            c_inv,
            &raw mut f_inv,
            4,
            &[0x00, 0x07, 1, 1, 0xFF, 0xFF, 0xFF, 0x08, 0x00],
        );
        // SAFETY: Live test config and house spec.
        unsafe {
            assert_eq!((*c_inv).status, GRFStatus::GCS_DISABLED);
            assert_eq!((*c_inv).errors.as_slice().len(), 1);
            assert_eq!(
                (*c_inv).errors.as_slice()[0].message,
                STR_NEWGRF_ERROR_INVALID_ID
            );
            let fref = GRFFileRef::of(shared, &raw const f_inv);
            assert_eq!((*fref.housespec_get(0)).population, 54);
            fref.housespec_clear();
        }
        crate::newgrf_config::delete_config(c_inv);
    }

    /// Helper: publish `f_main`/`f_conflict` through `finalise`, check first-wins override,
    /// complete H477 local 2 & signed-cargo local 10 published fields, nonconsecutive `HIDS` gap
    /// clearing, `ensure_early_house`, and `reset` mapping retention.
    #[expect(
        unsafe_code,
        reason = "inspects published canonical house specs and house_mngr"
    )]
    fn assert_finalise_and_reset(
        shared: &crate::services::Services,
        res_svc: &ResolverServices,
        f_main: GRFFile,
        f_conflict: GRFFile,
    ) {
        let _files = crate::newgrf::testing::install(vec![f_main, f_conflict], 2);
        crate::newgrf_stringmapping::finalise_string_mapping(shared);
        finalise(res_svc);
        // SAFETY: Inspect published specs, first-wins override, and local 2 / local 10 payloads.
        unsafe {
            let mngr = crate::override_manager::house_mngr();
            let ov = (*HouseSpec::get(7)).grf_prop.override_id;
            assert_eq!((*HouseSpec::get(ov)).grf_prop.props.grfid, 0x3737_3448);

            let id2 = (*mngr).get_id(2, 0x3737_3448);
            let hs2 = HouseSpec::get(id2);
            assert_eq!((*hs2).population, 73);
            assert_eq!((*hs2).mail_generation, 29);
            assert_eq!((*hs2).callback_mask.base(), 0x1234);
            assert_eq!((*hs2).processing_time, 63);
            assert_eq!((*hs2).animation.speed, 2);
            assert_eq!(
                ((*hs2).min_year, (*hs2).max_year),
                (CalendarYear::from_base(2345), CalendarTime::MAX_YEAR)
            );
            assert_eq!((*hs2).watched_cargoes.base(), (1_u64 << 0) | (1_u64 << 2));
            assert_eq!(
                ((*hs2).cargo_acceptance[0], (*hs2).accepts_cargo[0]),
                (7, CargoType::from_base(0))
            );
            assert_eq!(
                ((*hs2).cargo_acceptance[1], (*hs2).accepts_cargo[1]),
                (9, CargoType::from_base(2))
            );
            assert_eq!(
                ((*hs2).cargo_acceptance[2], (*hs2).accepts_cargo[2]),
                (0, CargoType::INVALID_CARGO)
            );
            assert_eq!(
                crate::strings::get_string_ptr((*hs2).building_name),
                b"Definition house"
            );

            let id10 = (*mngr).get_id(10, 0x3737_3448);
            let hs10 = HouseSpec::get(id10);
            assert_eq!(
                ((*hs10).cargo_acceptance[2], (*hs10).accepts_cargo[2]),
                (0, CargoType::INVALID_CARGO)
            );
            assert_eq!(
                ((*hs10).min_year, (*hs10).max_year),
                (CalendarTime::MAX_YEAR, CalendarYear::from_base(2070))
            );

            let specs = crate::house::house_specs();
            let gap_id = specs.len();
            specs.resize(gap_id + 1, HouseSpec::EMPTY);
            specs[gap_id].enabled = true;
            specs[gap_id].building_flags = BuildingFlags::from_element(BuildingFlag::Size2x1);
            finalise(res_svc);
            assert_eq!(crate::house::house_specs()[gap_id].building_flags.base(), 0);
            for hs in crate::house::house_specs().iter_mut() {
                if hs.enabled {
                    hs.min_year = CalendarYear::from_base(2100);
                }
            }
            ensure_early_house(HouseZones::from_base(0x1001));
            assert!(
                crate::house::house_specs()
                    .iter()
                    .any(|hs| hs.enabled && hs.min_year == CalendarTime::MIN_YEAR)
            );
        }
        reset(res_svc);
        // SAFETY: Canonical vector length and manager mapping.
        unsafe {
            assert_eq!(
                crate::house::house_specs().len(),
                usize::from(NEW_HOUSE_OFFSET)
            );
            assert_eq!(
                (*crate::override_manager::house_mngr()).get_substitute_id(NEW_HOUSE_OFFSET),
                7
            );
        }
    }

    /// Helper: verify pre-08 ignored props, repeated-08 preservation, complete H477 local 2 and
    /// signed-cargo local 10 payloads, file badge, and conflict setup.
    #[expect(unsafe_code, reason = "reads test housespec fields")]
    fn assert_main_and_conflict_props(
        main_ref: GRFFileRef<'_>,
        conflict_ref: GRFFileRef<'_>,
        b_file: crate::newgrf_badge_type::BadgeID,
    ) {
        let ok = Some((ChangeInfoResult::CIR_SUCCESS, 0));
        assert_eq!(prop(main_ref, 100, 101, 0x09, &[0xFF]), ok);
        assert_eq!(prop(main_ref, 100, 101, 0x23, &[2, 0, 7, 1, 9]), ok);
        assert!(main_ref.housespec_get(100).is_null());

        crate::newgrf_text::add_grf_string(&crate::newgrf_text::AddGRFString {
            grfid: 0x3737_3448,
            stringid: crate::newgrf_text_type::GRFStringID::from_base(0xD077),
            langid_to_add: 0x7F,
            new_scheme: true,
            allow_newlines: false,
            text_to_add: b"Definition house",
            def_string: crate::strings_type::StringID::from_base(0),
        });

        for (file, first, last, num, bytes) in [
            (main_ref, 0, 1, 0x08, &[7][..]),
            (main_ref, 0, 1, 0x0B, &[0x29]),
            (main_ref, 0, 1, 0x21, &2100_u16.to_le_bytes()),
            (main_ref, 0, 1, 0x22, &u16::MAX.to_le_bytes()),
            (main_ref, 0, 1, 0x08, &[0]),
            (main_ref, 0, 1, 0x15, &[7]),
            (main_ref, 1, 2, 0x08, &[8]),
            // H477 local 2: complete property payload from `owner477-houses.grf`.
            (main_ref, 2, 3, 0x08, &[0]),
            (main_ref, 2, 3, 0x0B, &[0x49]),
            (main_ref, 2, 3, 0x0C, &[0x1D]),
            (main_ref, 2, 3, 0x13, &0_u16.to_le_bytes()),
            (main_ref, 2, 3, 0x14, &[0x34]),
            (main_ref, 2, 3, 0x1D, &[0x12]),
            (main_ref, 2, 3, 0x16, &[0xFF]),
            (main_ref, 2, 3, 0x1B, &[0x00]),
            (main_ref, 2, 3, 0x1C, &[0x08]),
            (main_ref, 2, 3, 0x21, &2345_u16.to_le_bytes()),
            (main_ref, 2, 3, 0x22, &u16::MAX.to_le_bytes()),
            (main_ref, 2, 3, 0x15, &[0x07]),
            (main_ref, 2, 3, 0x12, &0xD077_u16.to_le_bytes()),
            (main_ref, 2, 3, 0x20, &[1, 0]),
            (main_ref, 2, 3, 0x20, &[2, 2, 0xFF]),
            (main_ref, 2, 3, 0x23, &[2, 0, 7, 2, 9]),
            // H477 local 10: signed cargo acceptance + old-year clamping.
            (main_ref, 10, 11, 0x08, &[0]),
            (main_ref, 10, 11, 0x13, &0_u16.to_le_bytes()),
            (main_ref, 10, 11, 0x0F, &[0x80]),
            (main_ref, 10, 11, 0x0A, &0x9697_u16.to_le_bytes()),
            (conflict_ref, 0, 1, 0x08, &[0]),
            (conflict_ref, 0, 1, 0x15, &[7]),
        ] {
            assert_eq!(prop(file, first, last, num, bytes), ok);
        }
        assert!(add_badge_to_house_specs(main_ref, b_file));
        // SAFETY: Verify repeated-08 preserved subst_id=7, population=0x29, MAX_YEAR and file badge.
        unsafe {
            let hs0 = main_ref.housespec_get(0);
            assert_eq!(
                ((*hs0).grf_prop.subst_id, (*hs0).population, (*hs0).max_year),
                (7, 0x29, CalendarTime::MAX_YEAR)
            );
            assert_eq!((*hs0).badges.as_slice(), &[b_file]);
            assert_eq!((*main_ref.housespec_get(2)).badges.as_slice(), &[b_file]);
        }
    }

    /// Exercises `town_house_change_info`, `add_badge_to_house_specs`, `is_house_spec_valid`,
    /// `ensure_early_house`, `reset`, `finalise`, and missing-GRF substitute fallback over every
    /// unsaved `HouseSpec` property and error path.
    #[test]
    #[expect(
        unsafe_code,
        reason = "drives house_definition over test GRF files and canonical specs"
    )]
    fn house_definitions_cover_properties_partial_reads_validation_and_reset() {
        let shared = &crate::test_tables::SHARED;
        let res_svc = ResolverServices {
            shared,
            ..ResolverServices::TEST_TABLE
        };
        let engine_svc = crate::engine_loading::Services {
            shared,
            ..crate::engine_loading::Services::TEST_TABLE
        };
        let load_svc = crate::newgrf_loading::Services {
            engine: &raw const engine_svc,
            houses: &raw const res_svc,
            ..crate::newgrf_loading::Services::TEST_TABLE
        };
        let saved_reg = crate::town::resolver::exchange(&raw const res_svc);
        reset(&raw const res_svc);
        let _cargo = TestCargoRegistry::new()
            .spec(
                0,
                CargoSpec {
                    label: CargoLabel::CT_PASSENGERS,
                    bitnum: 0,
                    ..CargoSpec::DEFAULT
                },
            )
            .spec(
                2,
                CargoSpec {
                    label: CargoLabel::CT_MAIL,
                    bitnum: 2,
                    ..CargoSpec::DEFAULT
                },
            )
            .spec(
                5,
                CargoSpec {
                    label: CargoLabel::CT_GOODS,
                    bitnum: 5,
                    ..CargoSpec::DEFAULT
                },
            )
            .labels(
                &[
                    CargoLabel::CT_PASSENGERS.base(),
                    CargoLabel::CT_MAIL.base(),
                    CargoLabel::CT_GOODS.base(),
                ],
                &[0, 2, 5],
            );

        let mut f_main = GRFFile::new();
        f_main.grfid = 0x3737_3448;
        f_main.grf_version = 8;
        f_main.cargo_list = crate::industrytype::NativeVec::from_vec(vec![
            CargoLabel::CT_PASSENGERS,
            CargoLabel::CT_GOODS,
            CargoLabel::CT_MAIL,
        ]);
        f_main.filename = crate::industrytype::NativeVec::from_vec(b"owner477-houses.grf".to_vec());
        let mut f_conflict = GRFFile::new();
        f_conflict.grfid = 0x3737_344F;
        // SAFETY: Newly created live badges in the badge registry.
        let (b_keep, b_partial, b_file) = unsafe {
            (
                (*crate::newgrf_badge::get_or_create_badge(b"house/keep")).index,
                (*crate::newgrf_badge::get_or_create_badge(b"house/partial")).index,
                (*crate::newgrf_badge::get_or_create_badge(b"newgrf/48343737")).index,
            )
        };

        let gps = crate::newgrf_loading::cur_gps();
        // SAFETY: Save and restore _cur_gps pointers around loader invocations.
        let (saved_cfg, saved_file, saved_line) =
            unsafe { ((*gps).grfconfig, (*gps).grffile, (*gps).nfo_line) };
        assert_house_read_bounds_errors(shared, &load_svc, b_keep, b_partial);
        assert_house_limit_and_id_errors(shared, &load_svc, b_keep, b_partial);

        // SAFETY: Live test file records.
        let main_ref = unsafe { GRFFileRef::of(shared, &raw const f_main) };
        // SAFETY: Live test file record.
        let conflict_ref = unsafe { GRFFileRef::of(shared, &raw const f_conflict) };
        assert_main_and_conflict_props(main_ref, conflict_ref, b_file);

        assert_house_spec_validations();
        assert_finalise_and_reset(shared, &res_svc, f_main, f_conflict);
        // SAFETY: Restore saved _cur_gps pointers.
        unsafe {
            (*gps).grfconfig = saved_cfg;
            (*gps).grffile = saved_file;
            (*gps).nfo_line = saved_line;
        }
        crate::town::resolver::exchange(saved_reg);
    }
}
