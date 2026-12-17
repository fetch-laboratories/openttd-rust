/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for objects (`newgrf/newgrf_act0_objects.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). An
//! `ObjectSpec` is a C++ record the file's `objectspec` owns; a spec's member address the
//! object table returns is used before the next resize of `objectspec`, and every access
//! through it is a field-sized load or store. The specs are the file's own, non-const
//! records, so the object table's member addresses, which it returns as `const`, may be
//! stored through.
use crate::bitmath_func::gb;
use crate::debug::grf_msg;
use crate::landscape_type::LandscapeTypes;
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_act0::{assign_badge_list, skip_badge_list};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::Services;
use crate::newgrf_object::{OBJECT_SIZE_1X1, ObjectClass, ObjectClassID, ObjectFlag, ObjectFlags};
use crate::newgrf_stringmapping::add_string_for_mapping;
use crate::newgrf_text_type::GRFStringID;
use crate::object_type::ObjectAnimationTriggers;
use crate::object_type::ObjectType;
use crate::timer_game_calendar::CalendarDate;

/// The value at a member address the object table returned.
#[allow(unsafe_code, reason = "a field-sized load of a live spec's member")]
fn load<T: Copy>(member: *const T) -> T {
    // SAFETY: The module's contract: the address is of a live spec's member.
    unsafe { member.read() }
}

/// Store `value` at a member address the object table returned.
#[allow(unsafe_code, reason = "a field-sized store to a live spec's member")]
fn store<T>(member: *const T, value: T) {
    // SAFETY: The module's contract: the address is of a live, non-const spec's member.
    unsafe { member.cast_mut().write(value) }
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
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;
    let shared = grffile.shared();
    let objects = s.objects();
    let specs = shared.specs().object();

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
                    store((objects.views)(spec), 1); // Default for NewGRFs that don't set it.
                    store((objects.size)(spec), OBJECT_SIZE_1X1); // Default for NewGRFs that manage to not set it (1x1)
                }

                // Swap classid because we read it in BE.
                let classid = buf.read_dword()?;
                let class_index =
                    ObjectClass::allocate(classid.swap_bytes(), ObjectClassID::OBJECT_CLASS_MAX);
                (shared.object_spec_set_class_index)(spec, class_index.to_underlying());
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
                (specs.name)(spec).cast(),
            ),

            // Climate mask
            0x0B => store(
                (objects.climate)(spec),
                LandscapeTypes::from_base(buf.read_byte()?),
            ),

            // Size
            0x0C => {
                let size = (objects.size)(spec);
                store(size, buf.read_byte()?);
                if gb(u32::from(load(size)), 0, 4) == 0 || gb(u32::from(load(size)), 4, 4) == 0 {
                    grf_msg!(
                        0,
                        "ObjectChangeInfo: Invalid object size requested (0x{:X}) for object id {}. Ignoring.",
                        load(size),
                        id
                    );
                    store(size, OBJECT_SIZE_1X1);
                }
            }

            // Build cost multiplier
            0x0D => {
                store((objects.build_cost_multiplier)(spec), buf.read_byte()?);
                store(
                    (objects.clear_cost_multiplier)(spec),
                    load((objects.build_cost_multiplier)(spec)),
                );
            }

            // Introduction date
            0x0E => store(
                (objects.introduction_date)(spec),
                CalendarDate::from_base(buf.read_dword()? as i32),
            ),

            // End of life
            0x0F => store(
                (objects.end_of_life_date)(spec),
                CalendarDate::from_base(buf.read_dword()? as i32),
            ),

            // Flags
            0x10 => {
                let flags = (objects.flags)(spec);
                store(flags, ObjectFlags::from_base(buf.read_word()?));
                let has_2cc = shared.settings().has_2cc;
                store(
                    has_2cc,
                    load(has_2cc) | load(flags).test(ObjectFlag::Uses2CC),
                );
            }

            // Animation info
            0x11 => {
                (specs.animation().set_frames)(spec, buf.read_byte()?);
                let status = AnimationStatus::from_underlying(buf.read_byte()?);
                (specs.animation().set_status)(spec, status.to_underlying());
            }

            // Animation speed
            0x12 => (specs.animation().set_speed)(spec, buf.read_byte()?),

            // Animation triggers
            0x13 => {
                let triggers = ObjectAnimationTriggers::from_base(buf.read_word()?);
                (specs.animation().set_triggers)(spec, triggers.base());
            }

            // Removal cost multiplier
            0x14 => store((objects.clear_cost_multiplier)(spec), buf.read_byte()?),

            // Callback mask
            0x15 => {
                // `static_cast<ObjectCallbackMasks>`, which truncates to the set's byte.
                let callback_mask = ObjectCallbackMasks::from_base(buf.read_word()? as u8);
                (shared.object_spec_set_callback_mask)(spec, callback_mask.base());
            }

            // Building height
            0x16 => store((objects.height)(spec), buf.read_byte()?),

            // Views
            0x17 => {
                let views = (objects.views)(spec);
                store(views, buf.read_byte()?);
                if load(views) != 1 && load(views) != 2 && load(views) != 4 {
                    grf_msg!(
                        2,
                        "ObjectChangeInfo: Invalid number of views ({}) for object id {}. Ignoring.",
                        load(views),
                        id
                    );
                    store(views, 1);
                }
            }

            // Amount placed on 256^2 map on map creation
            0x18 => store((objects.generate_amount)(spec), buf.read_byte()?),

            // Badge list
            0x19 => assign_badge_list(
                grffile,
                buf,
                GrfSpecFeature::GSF_OBJECTS,
                (specs.badge_list)(spec),
            )?,

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}
