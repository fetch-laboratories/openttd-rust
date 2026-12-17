/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Table headers from `saveload.cpp`: `SlCalcTableHeader`, `SlTableHeader` and
//! `SlCompatTableHeader`.
//!
//! Rust reads and writes the header and decides each entry; the result stays a native
//! `std::vector<SaveLoad>` that native leaves append to, since its entries own a `std::string`
//! and a `std::shared_ptr`. Each append can throw, so each is a native frame, and what was
//! appended or stored before a throw stays, as in the original. A sub-table is built in a
//! native vector scoped to the build, as the original's recursive call builds its local
//! vector, and moved into its handler's `load_description` only once complete, as the
//! original assigns the vector the recursive call returns. The caller's `key` is a native
//! `std::string` the header's field names are read into.

use super::descriptor::{self, CompatTable, Sld, Table};
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadType,
    Status, VarType, VarTypes, action, block_mode, calc_conv_file_len, calc_std_string_len,
    corrupt, file_type, native, need_length, not_reached, save_load_conv, set_length, shared,
    status, std_string, string_bytes, string_len, with_string,
};
use crate::debug::{Bytes, debug};
use crate::services_assert::native_assert;
use std::collections::BTreeMap;
use std::ffi::c_void;

/// `sld.handler->GetDescription()`, in its native frame.
fn description(
    services: &OpenTTDSaveLoadServices,
    sld: Sld,
) -> Result<Table, OpenTTDRustSaveLoadStatus> {
    let mut table = Table {
        data: std::ptr::null(),
        count: 0,
    };
    native((services.handler_description)(sld.0, &raw mut table))?;
    Ok(table)
}

/// `sld.handler->GetCompatDescription()`, in its native frame.
fn compat_description(
    services: &OpenTTDSaveLoadServices,
    sld: Sld,
) -> Result<CompatTable, OpenTTDRustSaveLoadStatus> {
    let mut table = CompatTable {
        data: std::ptr::null(),
        count: 0,
    };
    native((services.handler_compat_description)(sld.0, &raw mut table))?;
    Ok(table)
}

/// The entries of the native `std::vector<SaveLoad>` `saveloads`, which nothing grows while
/// they are walked.
fn items(services: &OpenTTDSaveLoadServices, saveloads: *mut c_void) -> Table {
    let mut table = Table {
        data: std::ptr::null(),
        count: 0,
    };
    (services.header_items)(saveloads, &raw mut table);
    table
}

/// `sld.handler->load_description = <the vector build fills>`: `build` fills a native
/// vector scoped to the call, which is assigned only when `build` returns normally.
#[allow(
    unsafe_code,
    reason = "a native frame calls back into the build closure it is given"
)]
fn store_sub_table<F: FnMut(*mut c_void) -> Status>(
    services: &OpenTTDSaveLoadServices,
    sld: Sld,
    mut build: F,
) -> Status {
    extern "C" fn trampoline<F: FnMut(*mut c_void) -> Status>(
        context: *mut c_void,
        saveloads: *mut c_void,
    ) -> OpenTTDRustSaveLoadStatus {
        // SAFETY: `context` is the `build` closure below, live and unaliased for the call.
        status(unsafe { &mut *context.cast::<F>() }(saveloads))
    }
    let result = (services.header_sub_table)(sld.0, trampoline::<F>, (&raw mut build).cast());
    match result {
        super::SL_STATUS_OK => Ok(()),
        failure => Err(failure),
    }
}

/// Write the type byte of a header entry, as `SlSaveLoadConv(&type, SLE_UINT8)`.
fn save_type(services: &OpenTTDSaveLoadServices, mut file_type: u8) -> Status {
    save_load_conv(
        services,
        (&raw mut file_type).cast(),
        VarType::from(VarTypes::SLE_UINT8),
    )
}

/// `SlCalcTableHeader`: calculate the size of the table header.
fn calc_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: Table,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let mut length: usize = 0;

    for sld in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }

        length = length.wrapping_add(usize::from(calc_conv_file_len(
            services,
            VarType::from(VarTypes::SLE_UINT8),
        )?));
        length = length.wrapping_add(calc_std_string_len(services, sld.name(services)));
    }

    // End-of-list entry.
    length = length.wrapping_add(usize::from(calc_conv_file_len(
        services,
        VarType::from(VarTypes::SLE_UINT8),
    )?));

    for sld in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        if sld.cmd().is_struct() {
            let sub = description(services, sld)?;
            length = length.wrapping_add(calc_table_header(services, sub)?);
        }
    }

    Ok(length)
}

/// `SlTableHeader`: save or load a table header. A table-header can never contain more than
/// 65535 fields. When loading, `saveloads` receives the ordered `SaveLoad` array to use.
pub(super) fn table_header(
    services: &OpenTTDSaveLoadServices,
    slt: Table,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> Status {
    // You can only use SlTableHeader if you are a CH_TABLE.
    native_assert!(block_mode().is_table());

    match action() {
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            load_table_header(services, slt, saveloads, key)
        }
        SaveLoadAction::SLA_SAVE => save_table_header(services, slt, saveloads, key),
        _ => not_reached(services),
    }
}

/// `SlTableHeader` when loading: read the header and fill `saveloads`.
fn load_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: Table,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> Status {
    // Build a key lookup mapping based on the available fields.
    let mut key_lookup = BTreeMap::new();
    for sld in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }

        let name = string_bytes(services, sld.name(services));
        // Check that there is only one active SaveLoad for a given name.
        native_assert!(!key_lookup.contains_key(&name));
        key_lookup.insert(name, sld);
    }

    loop {
        let mut file_type: u8 = 0;
        save_load_conv(
            services,
            (&raw mut file_type).cast(),
            VarType::from(VarTypes::SLE_UINT8),
        )?;
        if VarTypes(u16::from(file_type)) == VarTypes::SLE_FILE_END {
            break;
        }

        std_string(services, key, VarType::from(VarTypes::SLE_STR))?;
        let found = with_string(services, key, |name| key_lookup.get(name).copied());

        let Some(sld) = found else {
            // SLA_LOADCHECK triggers this debug statement a lot and is perfectly
            // normal.
            let level = if action() == SaveLoadAction::SLA_LOAD {
                2
            } else {
                6
            };
            with_string(services, key, |name| {
                debug!(
                    sl,
                    level,
                    "Field '{}' of type 0x{:02x} not found, skipping",
                    Bytes(name),
                    file_type
                );
            });

            let file_type_mask = VarTypes::SLE_FILE_TYPE_MASK.0 as u8;
            let (saveload_type, skip_handler) =
                match VarTypes(u16::from(file_type & file_type_mask)) {
                    // Strings are always marked with SLE_FILE_HAS_LENGTH_FIELD, as
                    // they are a list of chars.
                    VarTypes::SLE_FILE_STRING => (SaveLoadType::SL_STDSTR, false),

                    // Structs are always marked with SLE_FILE_HAS_LENGTH_FIELD as
                    // SL_STRUCT is seen as a list of 0/1 in length.
                    VarTypes::SLE_FILE_STRUCT => (SaveLoadType::SL_STRUCTLIST, true),

                    _ => {
                        let length_field = VarTypes::SLE_FILE_HAS_LENGTH_FIELD.0 as u8;
                        if file_type & length_field != 0 {
                            (SaveLoadType::SL_ARR, false)
                        } else {
                            (SaveLoadType::SL_VAR, false)
                        }
                    }
                };

            // We don't know this field, so read to nothing.
            let conv = (VarType::from(file_type) & VarType::from(VarTypes::SLE_FILE_TYPE_MASK))
                | VarType::from(VarTypes::SLE_VAR_NULL);
            native((services.header_append_unknown)(
                saveloads,
                key,
                saveload_type,
                conv,
                u8::from(skip_handler),
            ))?;
            continue;
        };

        // Validate the type of the field. If it is changed, the savegame should have
        // been bumped so we know how to do the conversion. If this error triggers,
        // that clearly didn't happen and this is a friendly poke to the developer to
        // bump the savegame version and add conversion code.
        let correct_type = descriptor::savegame_file_type(services, sld);
        if correct_type != file_type {
            with_string(services, key, |name| {
                debug!(
                    sl,
                    1,
                    "Field type for '{}' was expected to be 0x{:02x} but 0x{:02x} was found",
                    Bytes(name),
                    correct_type,
                    file_type
                );
            });
            return Err(corrupt("Field type is different than expected"));
        }
        native((services.header_append)(saveloads, sld.0))?;
    }

    for sld in items(services, saveloads).entries(services) {
        if sld.cmd().is_struct() {
            let sub = description(services, sld)?;
            store_sub_table(services, sld, |sub_saveloads| {
                table_header(services, sub, sub_saveloads, key)
            })?;
        }
    }

    Ok(())
}

/// `SlTableHeader` when saving: write the header and its sub-tables.
fn save_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: Table,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_table_header(services, slt)?;
        set_length(services, length);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    for sld in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        let name = sld.name(services);
        // Make sure we are not storing empty keys.
        native_assert!(string_len(services, name) != 0);

        let file_type = descriptor::savegame_file_type(services, sld);
        native_assert!(VarTypes(u16::from(file_type)) != VarTypes::SLE_FILE_END);

        save_type(services, file_type)?;
        std_string(services, name, VarType::from(VarTypes::SLE_STR))?;
    }

    // Add an end-of-header marker.
    save_type(services, VarTypes::SLE_FILE_END.0 as u8)?;

    // After the table, write down any sub-tables we might have.
    for sld in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        if sld.cmd().is_struct() {
            // SlCalcTableHeader already looks in sub-lists, so avoid the length being
            // added twice.
            let old_need_length =
                shared(|s| std::mem::replace(&mut s.need_length, NeedLength::NL_NONE.0));

            let sub = description(services, sld)?;
            table_header(services, sub, saveloads, key)?;

            shared(|s| s.need_length = old_need_length);
        }
    }

    Ok(())
}

/// `SlCompatTableHeader`: load a table header in a savegame compatible way. If the savegame
/// was made before table headers were added, it will fall back to the `SaveLoadCompatTable`
/// for the order of fields while loading.
///
/// You only have to call this function if the chunk existed as a non-table type before
/// converting it to a table. New chunks created as table can call `SlTableHeader()` directly.
pub(super) fn compat_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: Table,
    compat: CompatTable,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> Status {
    native_assert!(
        action() == SaveLoadAction::SLA_LOAD || action() == SaveLoadAction::SLA_LOAD_CHECK
    );
    // CH_TABLE / CH_SPARSE_TABLE always have a header.
    if block_mode().is_table() {
        return table_header(services, slt, saveloads, key);
    }

    // Build a key lookup mapping based on the available fields.
    let mut key_lookup: BTreeMap<Vec<u8>, Vec<Sld>> = BTreeMap::new();
    for sld in slt.entries(services) {
        let name = string_bytes(services, sld.name(services));
        // All entries should have a name; otherwise the entry should just be removed.
        native_assert!(!name.is_empty());

        key_lookup.entry(name).or_default().push(sld);
    }

    for slc in compat.entries(services) {
        let name = slc.name(services);
        let (empty, found) = with_string(services, name, |name| {
            (name.is_empty(), key_lookup.get(name))
        });
        if empty {
            // In old savegames there can be data we no longer care for. We skip this by
            // simply reading the amount of bytes indicated and send those to /dev/null.
            let conv = file_type(VarType::from(slc.null_type())).or(VarTypes::SLE_VAR_NULL);
            native((services.header_append_null)(
                saveloads,
                VarType::from(conv),
                slc.null_length(),
                slc.version_from(),
                slc.version_to(),
            ))?;
        } else {
            // If this branch triggers, it means that an entry in the SaveLoadCompat list is
            // not mentioned in the SaveLoad list. Did you rename a field in one and not in
            // the other?
            let Some(entries) = found else {
                // This isn't an assert, as that leaves no information what field was to
                // blame. This way at least we have breadcrumbs.
                with_string(services, name, |name| {
                    debug!(
                        sl,
                        0,
                        "internal error: saveload compatibility field '{}' not found",
                        Bytes(name)
                    );
                });
                return Err(corrupt("Internal error with savegame compatibility"));
            };
            for &sld in entries {
                native((services.header_append)(saveloads, sld.0))?;
            }
        }
    }

    for sld in items(services, saveloads).entries(services) {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        if sld.cmd().is_struct() {
            let sub = description(services, sld)?;
            let sub_compat = compat_description(services, sld)?;
            store_sub_table(services, sld, |sub_saveloads| {
                compat_table_header(services, sub, sub_compat, sub_saveloads, key)
            })?;
        }
    }

    Ok(())
}
