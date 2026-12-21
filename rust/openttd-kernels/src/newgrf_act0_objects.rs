/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for objects (`newgrf/newgrf_act0_objects.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). An
//! `ObjectSpec` is a Rust record the file's `objectspec` owns as a box; a spec's address is
//! used before the file's specs are freed. Each property is a field-sized load or store
//! through the raw spec pointer, which creates no reference to the spec; the address the
//! deferred name mapping keeps is derived from that pointer too.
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
use crate::raw_field::{read_field, write_field};
use crate::timer_game_calendar::CalendarDate;

/// `&spec->name`, which the deferred string mapping writes after the file's actions. It is
/// derived from the raw spec pointer and creates no reference to the spec.
#[expect(unsafe_code, reason = "the address of a live spec's member")]
fn spec_name(spec: *mut ObjectSpec) -> *mut crate::strings_type::StringID {
    // SAFETY: The module's contract: the spec is live; no reference is created.
    unsafe { &raw mut (*spec).name }
}

/// `spec->badges = badges`, which drops the spec's old list.
#[expect(unsafe_code, reason = "a store to a live spec's badge vector alone")]
fn set_badges(spec: *mut ObjectSpec, badges: NativeVec<crate::newgrf_badge_type::BadgeID>) {
    // SAFETY: The module's contract: the spec is live; the place assignment borrows the vector
    // field alone, for the drop of its old value.
    unsafe { (*spec).badges = badges };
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
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of a live spec (the module contract)"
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
                    write_field!(spec, views, 1); // Default for NewGRFs that don't set it.
                    write_field!(spec, size, OBJECT_SIZE_1X1); // Default for NewGRFs that manage to not set it (1x1)
                }

                // Swap classid because we read it in BE.
                let classid = buf.read_dword()?;
                let class_index =
                    ObjectClass::allocate(classid.swap_bytes(), ObjectClassID::OBJECT_CLASS_MAX);
                write_field!(spec, class_index, class_index);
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
                spec_name(spec).cast(),
            ),

            // Climate mask
            0x0B => write_field!(spec, climate, LandscapeTypes::from_base(buf.read_byte()?)),

            // Size
            0x0C => {
                write_field!(spec, size, buf.read_byte()?);
                let size = read_field!(spec, size);
                if gb(u32::from(size), 0, 4) == 0 || gb(u32::from(size), 4, 4) == 0 {
                    grf_msg!(
                        0,
                        "ObjectChangeInfo: Invalid object size requested (0x{:X}) for object id {}. Ignoring.",
                        size,
                        id
                    );
                    write_field!(spec, size, OBJECT_SIZE_1X1);
                }
            }

            // Build cost multiplier
            0x0D => {
                write_field!(spec, build_cost_multiplier, buf.read_byte()?);
                write_field!(
                    spec,
                    clear_cost_multiplier,
                    read_field!(spec, build_cost_multiplier)
                );
            }

            // Introduction date
            0x0E => {
                write_field!(
                    spec,
                    introduction_date,
                    CalendarDate::from_base(buf.read_dword()? as i32)
                );
            }

            // End of life
            0x0F => {
                write_field!(
                    spec,
                    end_of_life_date,
                    CalendarDate::from_base(buf.read_dword()? as i32)
                );
            }

            // Flags
            0x10 => {
                write_field!(spec, flags, ObjectFlags::from_base(buf.read_word()?));
                crate::newgrf::set_has_2cc(
                    crate::newgrf::has_2cc() | read_field!(spec, flags).test(ObjectFlag::Uses2CC),
                );
            }

            // Animation info
            0x11 => {
                write_field!(spec, animation.frames, buf.read_byte()?);
                write_field!(
                    spec,
                    animation.status,
                    AnimationStatus::from_underlying(buf.read_byte()?)
                );
            }

            // Animation speed
            0x12 => write_field!(spec, animation.speed, buf.read_byte()?),

            // Animation triggers
            0x13 => {
                write_field!(
                    spec,
                    animation.triggers,
                    ObjectAnimationTriggers::from_base(buf.read_word()?)
                );
            }

            // Removal cost multiplier
            0x14 => write_field!(spec, clear_cost_multiplier, buf.read_byte()?),

            // Callback mask
            0x15 => {
                // `static_cast<ObjectCallbackMasks>`, which truncates to the set's byte.
                write_field!(
                    spec,
                    callback_mask,
                    ObjectCallbackMasks::from_base(buf.read_word()? as u8)
                );
            }

            // Building height
            0x16 => write_field!(spec, height, buf.read_byte()?),

            // Views
            0x17 => {
                write_field!(spec, views, buf.read_byte()?);
                let views = read_field!(spec, views);
                if views != 1 && views != 2 && views != 4 {
                    grf_msg!(
                        2,
                        "ObjectChangeInfo: Invalid number of views ({}) for object id {}. Ignoring.",
                        views,
                        id
                    );
                    write_field!(spec, views, 1);
                }
            }

            // Amount placed on 256^2 map on map creation
            0x18 => write_field!(spec, generate_amount, buf.read_byte()?),

            // Badge list
            0x19 => {
                let ids = read_badge_list(grffile, buf, GrfSpecFeature::GSF_OBJECTS)?;
                set_badges(spec, NativeVec::from_vec(ids));
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
