/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for objects (`newgrf/newgrf_act0_objects.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). An
//! `ObjectSpec` is a Rust record the file's `objectspec` owns as a box; a spec's address is
//! used before the file's specs are freed, and no other reference to it is live while the
//! body writes it.
use crate::bitmath_func::gb;
use crate::debug::grf_msg;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeTypes;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_act0::{read_badge_list, skip_badge_list};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_object::{
    OBJECT_SIZE_1X1, ObjectClass, ObjectClassID, ObjectFlag, ObjectFlags, ObjectSpec,
};
use crate::newgrf_stringmapping::add_string_for_mapping;
use crate::newgrf_text_type::GRFStringID;
use crate::object_type::ObjectAnimationTriggers;
use crate::object_type::ObjectType;
use crate::timer_game_calendar::CalendarDate;

/// The file's spec at `spec`, which the body reads and writes in place.
#[expect(unsafe_code, reason = "a live spec the file owns")]
fn spec_mut<'a>(spec: *mut ObjectSpec) -> &'a mut ObjectSpec {
    // SAFETY: The module's contract: the spec is live and no other reference reaches it.
    unsafe { &mut *spec }
}

/// `IgnoreObjectProperty`: ignore an object property.
/// @param prop The property to ignore.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
fn ignore_object_property(
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    match prop {
        0x0B | 0x0C | 0x0D | 0x12 | 0x14 | 0x16 | 0x17 | 0x18 => {
            buf.read_byte()?;
        }

        0x09 | 0x0A | 0x10 | 0x11 | 0x13 | 0x15 => {
            buf.read_word()?;
        }

        0x08 | 0x0E | 0x0F => {
            buf.read_dword()?;
        }

        // Badge list
        0x19 => skip_badge_list(buf)?,

        _ => ret = ChangeInfoResult::CIR_UNKNOWN,
    }

    Ok(ret)
}

/// `ObjectChangeInfo`: define properties for objects.
/// @param first Local ID of the first object.
/// @param last Local ID of the last object.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::too_many_lines,
    reason = "one original body, ObjectChangeInfo (newgrf/newgrf_act0_objects.cpp)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "static_cast<ObjectCallbackMasks>(buf.ReadWord()), the uint8_t set from the uint16_t"
)]
#[allow(
    clippy::cast_possible_wrap,
    reason = "TimerGameCalendar::Date(buf.ReadDWord()), the int32_t from the uint32_t"
)]
pub(crate) fn object_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > u32::from(ObjectType::NUM_OBJECTS_PER_GRF.base()) {
        grf_msg!(
            1,
            "ObjectChangeInfo: Too many objects loaded ({}), max ({}). Ignoring.",
            last,
            ObjectType::NUM_OBJECTS_PER_GRF.base()
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    // Allocate object specs if they haven't been allocated already.
    if grffile.objectspec_size() < last as usize {
        grffile.objectspec_resize(last as usize);
    }

    for id in first..last {
        let mut spec = grffile.objectspec_get(id as usize);

        if prop != 0x08 && spec.is_null() {
            // If the object property 08 is not yet set, ignore this property
            let cir = ignore_object_property(prop, buf)?;
            if cir > ret {
                ret = cir;
            }
            continue;
        }

        match prop {
            // Class ID
            0x08 => {
                // Allocate space for this object.
                if spec.is_null() {
                    spec = grffile.objectspec_make_unique(id as usize);
                    spec_mut(spec).views = 1; // Default for NewGRFs that don't set it.
                    spec_mut(spec).size = OBJECT_SIZE_1X1; // Default for NewGRFs that manage to not set it (1x1)
                }

                // Swap classid because we read it in BE.
                let classid = buf.read_dword()?;
                let class_index =
                    ObjectClass::allocate(classid.swap_bytes(), ObjectClassID::OBJECT_CLASS_MAX);
                spec_mut(spec).class_index = class_index;
            }

            // Class name
            0x09 => crate::newgrf_class::add_class_name_for_mapping(
                grffile,
                GRFStringID::from_base(u32::from(buf.read_word()?)),
                spec.cast_const(),
            ),

            // Object name
            0x0A => add_string_for_mapping(
                grffile,
                GRFStringID::from_base(u32::from(buf.read_word()?)),
                (&raw mut spec_mut(spec).name).cast(),
            ),

            // Climate mask
            0x0B => spec_mut(spec).climate = LandscapeTypes::from_base(buf.read_byte()?),

            // Size
            0x0C => {
                spec_mut(spec).size = buf.read_byte()?;
                let size = spec_mut(spec).size;
                if gb(u32::from(size), 0, 4) == 0 || gb(u32::from(size), 4, 4) == 0 {
                    grf_msg!(
                        0,
                        "ObjectChangeInfo: Invalid object size requested (0x{:X}) for object id {}. Ignoring.",
                        size,
                        id
                    );
                    spec_mut(spec).size = OBJECT_SIZE_1X1;
                }
            }

            // Build cost multiplier
            0x0D => {
                spec_mut(spec).build_cost_multiplier = buf.read_byte()?;
                spec_mut(spec).clear_cost_multiplier = spec_mut(spec).build_cost_multiplier;
            }

            // Introduction date
            0x0E => {
                spec_mut(spec).introduction_date =
                    CalendarDate::from_base(buf.read_dword()? as i32);
            }

            // End of life
            0x0F => {
                spec_mut(spec).end_of_life_date = CalendarDate::from_base(buf.read_dword()? as i32);
            }

            // Flags
            0x10 => {
                spec_mut(spec).flags = ObjectFlags::from_base(buf.read_word()?);
                crate::newgrf::set_has_2cc(
                    crate::newgrf::has_2cc() | spec_mut(spec).flags.test(ObjectFlag::Uses2CC),
                );
            }

            // Animation info
            0x11 => {
                spec_mut(spec).animation.frames = buf.read_byte()?;
                spec_mut(spec).animation.status =
                    AnimationStatus::from_underlying(buf.read_byte()?);
            }

            // Animation speed
            0x12 => spec_mut(spec).animation.speed = buf.read_byte()?,

            // Animation triggers
            0x13 => {
                spec_mut(spec).animation.triggers =
                    ObjectAnimationTriggers::from_base(buf.read_word()?);
            }

            // Removal cost multiplier
            0x14 => spec_mut(spec).clear_cost_multiplier = buf.read_byte()?,

            // Callback mask
            0x15 => {
                // `static_cast<ObjectCallbackMasks>`, which truncates to the set's byte.
                spec_mut(spec).callback_mask =
                    ObjectCallbackMasks::from_base(buf.read_word()? as u8);
            }

            // Building height
            0x16 => spec_mut(spec).height = buf.read_byte()?,

            // Views
            0x17 => {
                spec_mut(spec).views = buf.read_byte()?;
                let views = spec_mut(spec).views;
                if views != 1 && views != 2 && views != 4 {
                    grf_msg!(
                        2,
                        "ObjectChangeInfo: Invalid number of views ({}) for object id {}. Ignoring.",
                        views,
                        id
                    );
                    spec_mut(spec).views = 1;
                }
            }

            // Amount placed on 256^2 map on map creation
            0x18 => spec_mut(spec).generate_amount = buf.read_byte()?,

            // Badge list
            0x19 => {
                let ids = read_badge_list(grffile, buf, GrfSpecFeature::GSF_OBJECTS)?;
                spec_mut(spec).badges = NativeVec::from_vec(ids);
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
