/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Object traversal from `saveload.cpp`: `SlCalcObjLength`, `SlCalcObjMemberLength`,
//! `SlObjectMember` and `SlObject`.
//!
//! A table is native or Rust ([`View`]); both arms read the same scalar members, and differ
//! in where a vector lives and how a struct member's handler runs. A native struct
//! member's `SaveLoadHandler` runs in a named native frame; no codec state is borrowed
//! across it, since the handler reenters the codec through `SlObject`. `SlSkipHandler`,
//! the handler a header gives a struct the code does not know, runs in Rust for both arms.

#![deny(unsafe_code)]
use super::descriptor::{self, Handler, Member, Table, View};
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadType,
    SaveLoadVersion, Status, VarType, VarTypes, action, array, calc_array_len, calc_conv_file_len,
    calc_ref_len, calc_std_string_len, containers, gamma_length, get_struct_list_length, mem_type,
    native, need_length, not_reached, read_value, save_load_conv, save_load_ref, set_length,
    set_struct_list_length, shared, skip_bytes, std_string, version_before, write_byte,
};
use crate::bitmath_func::gb;
use crate::services_assert::native_assert;
use std::ffi::c_void;

/// `SlCalcStdStringLen` of a Rust table's string, whose address names a `Vec<u8>`.
#[expect(
    unsafe_code,
    reason = "a Rust table's string address names a `Vec<u8>` (descriptor storage rule)"
)]
fn rust_string_len(ptr: *const Vec<u8>) -> usize {
    // SAFETY: A Rust table's `SL_STDSTR` address names a live `Vec<u8>` that the codec alone
    // reaches for the call.
    unsafe { super::calc_rust_string_len(ptr) }
}

/// `SlStdString` of a Rust table's string, whose address names a `Vec<u8>`.
#[expect(
    unsafe_code,
    reason = "a Rust table's string address names a `Vec<u8>` (descriptor storage rule)"
)]
fn rust_string(services: &OpenTTDSaveLoadServices, ptr: *mut Vec<u8>, conv: VarType) -> Status {
    // SAFETY: As `rust_string_len`.
    unsafe { super::rust_string(services, ptr, conv) }
}

/// `SlCalcObjLength`: calculate the size of an object.
fn calc_obj_length(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: View<'_>,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let mut length: usize = 0;

    // Need to determine the length and write a length tag.
    for member in slt.entries(services) {
        length = length.wrapping_add(calc_obj_member_length(services, object, member)?);
    }
    Ok(length)
}

/// `SlCalcObjMemberLength`: the saved size of one member of `object`.
fn calc_obj_member_length(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    member: Member<'_>,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let sld = member.sld();
    native_assert!(action() == SaveLoadAction::SLA_SAVE);

    if !descriptor::is_object_valid_in_savegame(sld) {
        return Ok(0);
    }

    Ok(match sld.cmd() {
        SaveLoadType::SL_VAR => usize::from(calc_conv_file_len(services, sld.conv())?),
        SaveLoadType::SL_REF => calc_ref_len(),
        SaveLoadType::SL_ARR => calc_array_len(services, usize::from(sld.length()), sld.conv())?,
        SaveLoadType::SL_REFLIST => containers::calc_ref_list_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
        )?,
        SaveLoadType::SL_REFVECTOR => containers::calc_ref_vector_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
        )?,
        SaveLoadType::SL_VECTOR => containers::calc_vector_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
            matches!(member, Member::Rust(_)),
        )?,
        SaveLoadType::SL_STDSTR => {
            let ptr = descriptor::variable_address(object, sld);
            match member {
                Member::Native(_) => calc_std_string_len(services, ptr),
                Member::Rust(_) => rust_string_len(ptr.cast()),
            }
        }
        SaveLoadType::SL_SAVEBYTE => 1, // a byte is logically of size 1
        // `uint8_t * uint16_t` cannot overflow the `int` it is computed in.
        SaveLoadType::SL_NULL => {
            usize::from(calc_conv_file_len(services, sld.conv())?) * usize::from(sld.length())
        }

        SaveLoadType::SL_STRUCT | SaveLoadType::SL_STRUCTLIST => {
            let (old_need_length, old_obj_len) = shared(|s| (s.need_length, s.obj_len));

            shared(|s| {
                s.need_length = NeedLength::NL_CALCLENGTH.0;
                s.obj_len = 0;
            });

            // Pretend that we are saving to collect the object size. Other means are
            // difficult, as we don't know the length of the list we are about to store.
            handler_save(services, member, object)?;
            let mut length = shared(|s| s.obj_len);

            shared(|s| {
                s.obj_len = old_obj_len;
                s.need_length = old_need_length;
            });

            if sld.cmd() == SaveLoadType::SL_STRUCT {
                length = length.wrapping_add(gamma_length(1) as usize);
            }

            length
        }

        _ => not_reached(services),
    })
}

/// `sld.handler->Save(object)`. `SlSkipHandler::Save` is `NOT_REACHED`.
fn handler_save(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
) -> Status {
    match member {
        Member::Native(sld) => native((services.handler_save)(sld.0, object)),
        Member::Rust(_) => not_reached(services),
    }
}

/// `sld.handler->Load(object)`, and `LoadCheck`, which `SlSkipHandler` makes the same.
fn handler_load(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
    check: bool,
) -> Status {
    match member {
        Member::Native(sld) if !member.is_skip() => native(if check {
            (services.handler_load_check)(sld.0, object)
        } else {
            (services.handler_load)(sld.0, object)
        }),
        _ => skip_load(services, member, object),
    }
}

/// `SlSkipHandler::Load`: skip each element of the struct list with the load description
/// the header built.
fn skip_load(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
) -> Status {
    let mut length = get_struct_list_length(services, u32::MAX as usize)?;
    while length > 0 {
        self::object(services, object, load_description(services, member))?;
        length -= 1;
    }
    Ok(())
}

/// `SaveLoadHandler::GetLoadDescription` of a struct member's handler.
fn load_description<'a>(services: &OpenTTDSaveLoadServices, member: Member<'a>) -> View<'a> {
    match member {
        Member::Native(sld) => {
            let mut table = Table {
                data: std::ptr::null(),
                count: 0,
            };
            (services.handler_load_description)(sld.0, &raw mut table);
            View::Native(table)
        }
        Member::Rust(sld) => {
            let Handler::Skip(handler) = &sld.handler else {
                not_reached(services)
            };
            let description = handler.load_description.get();
            native_assert!(description.is_some());
            View::Rust(description.map_or(&[], Vec::as_slice))
        }
    }
}

/// `SlObjectMember`: save, load or fix one member of `object`.
fn object_member(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    member: Member<'_>,
) -> Status {
    let sld = member.sld();
    if !descriptor::is_object_valid_in_savegame(sld) {
        return Ok(());
    }

    let conv: VarType = gb(sld.conv(), 0, 8);
    match sld.cmd() {
        SaveLoadType::SL_VAR
        | SaveLoadType::SL_REF
        | SaveLoadType::SL_ARR
        | SaveLoadType::SL_REFLIST
        | SaveLoadType::SL_REFVECTOR
        | SaveLoadType::SL_VECTOR
        | SaveLoadType::SL_STDSTR => {
            let ptr = descriptor::variable_address(object, sld);

            match sld.cmd() {
                SaveLoadType::SL_VAR => save_load_conv(services, ptr, conv)?,
                SaveLoadType::SL_REF => save_load_ref(services, ptr, conv)?,
                SaveLoadType::SL_ARR => array(services, ptr, usize::from(sld.length()), conv)?,
                SaveLoadType::SL_REFLIST => containers::ref_list(services, ptr, conv)?,
                SaveLoadType::SL_REFVECTOR => containers::ref_vector(services, ptr, conv)?,
                SaveLoadType::SL_VECTOR => {
                    containers::vector(services, ptr, conv, matches!(member, Member::Rust(_)))?;
                }
                SaveLoadType::SL_STDSTR => match member {
                    Member::Native(_) => std_string(services, ptr, sld.conv())?,
                    Member::Rust(_) => rust_string(services, ptr.cast(), sld.conv())?,
                },
                _ => not_reached(services),
            }
        }

        // SL_SAVEBYTE writes a value to the savegame to identify the type of an object. When
        // loading, the value is read explicitly with SlReadByte() to determine which object
        // description to use.
        SaveLoadType::SL_SAVEBYTE => {
            let ptr = descriptor::variable_address(object, sld);

            match action() {
                SaveLoadAction::SLA_SAVE => {
                    write_byte(
                        read_value(services, ptr, VarType::from(VarTypes::SLE_VAR_U8)) as u8,
                    );
                }
                SaveLoadAction::SLA_LOAD_CHECK
                | SaveLoadAction::SLA_LOAD
                | SaveLoadAction::SLA_PTRS
                | SaveLoadAction::SLA_NULL => {}
                _ => not_reached(services),
            }
        }

        SaveLoadType::SL_NULL => {
            native_assert!(mem_type(sld.conv()) == VarTypes::SLE_VAR_NULL);

            match action() {
                SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
                    let length = usize::from(calc_conv_file_len(services, sld.conv())?)
                        * usize::from(sld.length());
                    skip_bytes(services, length)?;
                }
                SaveLoadAction::SLA_SAVE => {
                    let mut i: i32 = 0;
                    while i < i32::from(calc_conv_file_len(services, sld.conv())?)
                        * i32::from(sld.length())
                    {
                        write_byte(0);
                        i += 1;
                    }
                }
                SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => {}
                _ => not_reached(services),
            }
        }

        SaveLoadType::SL_STRUCT | SaveLoadType::SL_STRUCTLIST => match action() {
            SaveLoadAction::SLA_SAVE => {
                if sld.cmd() == SaveLoadType::SL_STRUCT {
                    // Store in the savegame if this struct was written or not.
                    let length = calc_obj_member_length(services, object, member)?;
                    set_struct_list_length(
                        services,
                        usize::from(length > gamma_length(1) as usize),
                    );
                }
                handler_save(services, member, object)?;
            }

            SaveLoadAction::SLA_LOAD_CHECK => {
                if sld.cmd() == SaveLoadType::SL_STRUCT
                    && !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH)
                {
                    get_struct_list_length(services, 1)?;
                }
                handler_load(services, member, object, true)?;
            }

            SaveLoadAction::SLA_LOAD => {
                if sld.cmd() == SaveLoadType::SL_STRUCT
                    && !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH)
                {
                    get_struct_list_length(services, 1)?;
                }
                handler_load(services, member, object, false)?;
            }

            // `SlSkipHandler` keeps the base's empty `FixPointers`.
            SaveLoadAction::SLA_PTRS => match member {
                Member::Native(sld) => native((services.handler_fix_pointers)(sld.0, object))?,
                Member::Rust(_) => {}
            },

            SaveLoadAction::SLA_NULL => {}
            _ => not_reached(services),
        },

        _ => not_reached(services),
    }
    Ok(())
}

/// `SlObject`: main `SaveLoad` function for `object` and its table `slt`.
pub(super) fn object(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: View<'_>,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_obj_length(services, object, slt)?;
        set_length(services, length);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    for member in slt.entries(services) {
        object_member(services, object, member)?;
    }
    Ok(())
}

/// `SlObject` over a Rust table: `object` is the address the table's members are relative to,
/// null for a table of globals.
pub(super) fn sl_object(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: &[descriptor::SaveLoad],
) -> Status {
    self::object(services, object, View::Rust(slt))
}
