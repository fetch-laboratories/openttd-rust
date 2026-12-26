/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Table headers from `saveload.cpp`: `SlCalcTableHeader`, `SlTableHeader` and
//! `SlCompatTableHeader`.
//!
//! A header read returns the load description in the file's field order. The description of
//! each struct field goes into the `load_description` of its handler once it is complete, as
//! the original assigns the vector its recursive call returns. The native calls are the
//! capacity check of `std::string::resize`, the frames of the codec's reader and the debug
//! output for an unknown field.

#![deny(unsafe_code)]
use super::descriptor::{self, Handler, SaveLoad, SaveLoadCompat};
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadType,
    Status, VarType, VarTypes, action, block_mode, calc_conv_file_len, copy_bytes, corrupt,
    file_type, gamma_length, make_valid, native, need_length, not_reached, read_bytes,
    read_simple_gamma, save_load_conv, set_length, shared, write_simple_gamma,
};
use crate::debug::{Bytes, debug};
use crate::services_assert::native_assert;
use std::collections::BTreeMap;

/// `SlStdString(&key, SLE_STR)` when loading: read the length and the bytes and make them
/// valid in place.
fn load_key(services: &OpenTTDSaveLoadServices, key: &mut Vec<u8>) -> Status {
    let len = read_simple_gamma(services)? as usize;
    // The capacity check of the original's `std::string::resize`. Where the `Vec` cannot hold
    // a length the native check allows, the resize fails through the same native throw, as the
    // original's allocation throws.
    native((services.string_length_check)(len))?;
    key.clear();
    if key.try_reserve(len).is_err() {
        native((services.string_length_check)(usize::MAX))?;
    }
    key.resize(len, 0);
    read_bytes(services, key.as_mut_ptr(), len)?;
    let written = make_valid(
        services,
        key.as_mut_ptr(),
        len,
        VarType::from(VarTypes::SLE_STR),
    );
    key.truncate(written);
    Ok(())
}

/// `SlStdString(&name, SLE_STR)` when saving: the length and the bytes of a field name.
fn save_name(services: &OpenTTDSaveLoadServices, sld: &SaveLoad) -> Status {
    write_simple_gamma(sld.name.len());
    copy_bytes(services, sld.name.as_ptr().cast_mut(), sld.name.len())
}

/// `SlCalcStdStringLen(&name)`: calculate the gross length of the string that it will
/// occupy in the savegame. This includes the real length, returned by `SlCalcNetStringLen`
/// and the length that the index will occupy.
fn calc_name_len(sld: &SaveLoad) -> usize {
    sld.name.len() + gamma_length(sld.name.len()) as usize
}

/// `sld.handler->GetDescription()`. `SlSkipHandler` describes no field.
fn description(services: &OpenTTDSaveLoadServices, sld: &SaveLoad) -> &'static [SaveLoad] {
    match &sld.handler {
        Handler::Skip(_) => &[],
        Handler::Rust(handler) => handler.description(),
        Handler::None => not_reached(services),
    }
}

/// `sld.handler->GetCompatDescription()`. `SlSkipHandler::GetCompatDescription` is
/// `NOT_REACHED`.
fn compat_description(
    services: &OpenTTDSaveLoadServices,
    sld: &SaveLoad,
) -> &'static [SaveLoadCompat] {
    match &sld.handler {
        Handler::Rust(handler) => handler.compat_description(),
        Handler::Skip(_) | Handler::None => not_reached(services),
    }
}

/// `sld.handler->load_description = saveloads`.
fn store_load_description(
    services: &OpenTTDSaveLoadServices,
    sld: &SaveLoad,
    saveloads: Vec<SaveLoad>,
) {
    match &sld.handler {
        // The handler is new and its description unset.
        Handler::Skip(handler) => {
            let _ = handler.load_description.set(saveloads);
        }
        // The shared handler takes this header's description in place of the last one.
        Handler::Rust(handler) => handler.load_description().set(saveloads),
        Handler::None => not_reached(services),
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
    slt: &[SaveLoad],
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let mut length: usize = 0;

    for sld in slt {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }

        length = length.wrapping_add(usize::from(calc_conv_file_len(
            services,
            VarType::from(VarTypes::SLE_UINT8),
        )?));
        length = length.wrapping_add(calc_name_len(sld));
    }

    // End-of-list entry.
    length = length.wrapping_add(usize::from(calc_conv_file_len(
        services,
        VarType::from(VarTypes::SLE_UINT8),
    )?));

    for sld in slt {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        if sld.cmd.is_struct() {
            let sub = description(services, sld);
            length = length.wrapping_add(calc_table_header(services, sub)?);
        }
    }

    Ok(length)
}

/// `SlTableHeader`: save or load a table header. A table-header can never contain more than
/// 65535 fields. Returns the ordered `SaveLoad` array to use when loading; otherwise an empty
/// one. The names of the fields are read into `key`.
fn table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    key: &mut Vec<u8>,
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    // You can only use SlTableHeader if you are a CH_TABLE.
    native_assert!(block_mode().is_table());

    match action() {
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            load_table_header(services, slt, key)
        }
        SaveLoadAction::SLA_SAVE => save_table_header(services, slt).map(|()| Vec::new()),
        _ => not_reached(services),
    }
}

/// `SlTableHeader` when loading: read the header and its sub-tables.
fn load_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    key: &mut Vec<u8>,
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    let mut saveloads = Vec::new();

    // Build a key lookup mapping based on the available fields.
    let mut key_lookup: BTreeMap<&[u8], &SaveLoad> = BTreeMap::new();
    for sld in slt {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }

        // Check that there is only one active SaveLoad for a given name.
        native_assert!(!key_lookup.contains_key(sld.name()));
        key_lookup.insert(sld.name(), sld);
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

        load_key(services, key)?;

        let Some(&sld) = key_lookup.get(key.as_slice()) else {
            // SLA_LOADCHECK triggers this debug statement a lot and is perfectly
            // normal.
            let level = if action() == SaveLoadAction::SLA_LOAD {
                2
            } else {
                6
            };
            debug!(
                sl,
                level,
                "Field '{}' of type 0x{:02x} not found, skipping",
                Bytes(key.as_slice()),
                file_type
            );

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
            saveloads.push(SaveLoad::unknown(
                std::mem::take(key),
                saveload_type,
                conv,
                skip_handler,
            ));
            continue;
        };

        // Validate the type of the field. If it is changed, the savegame should have
        // been bumped so we know how to do the conversion. If this error triggers,
        // that clearly didn't happen and this is a friendly poke to the developer to
        // bump the savegame version and add conversion code.
        let correct_type = descriptor::savegame_file_type(services, sld);
        if correct_type != file_type {
            debug!(
                sl,
                1,
                "Field type for '{}' was expected to be 0x{:02x} but 0x{:02x} was found",
                Bytes(key.as_slice()),
                correct_type,
                file_type
            );
            return Err(corrupt("Field type is different than expected"));
        }
        saveloads.push(sld.clone());
    }

    for sld in &saveloads {
        if sld.cmd.is_struct() {
            let sub = table_header(services, description(services, sld), key)?;
            store_load_description(services, sld, sub);
        }
    }
    Ok(saveloads)
}

/// `SlTableHeader` when saving: write the header and its sub-tables.
fn save_table_header(services: &OpenTTDSaveLoadServices, slt: &[SaveLoad]) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_table_header(services, slt)?;
        set_length(services, length);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    for sld in slt {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        // Make sure we are not storing empty keys.
        native_assert!(!sld.name.is_empty());

        let file_type = descriptor::savegame_file_type(services, sld);
        native_assert!(VarTypes(u16::from(file_type)) != VarTypes::SLE_FILE_END);

        save_type(services, file_type)?;
        save_name(services, sld)?;
    }

    // Add an end-of-header marker.
    save_type(services, VarTypes::SLE_FILE_END.0 as u8)?;

    // After the table, write down any sub-tables we might have.
    for sld in slt {
        if !descriptor::is_object_valid_in_savegame(sld) {
            continue;
        }
        if sld.cmd.is_struct() {
            // SlCalcTableHeader already looks in sub-lists, so avoid the length being
            // added twice.
            let old_need_length =
                shared(|s| std::mem::replace(&mut s.need_length, NeedLength::NL_NONE.0));

            save_table_header(services, description(services, sld))?;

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
fn compat_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    compat: &[SaveLoadCompat],
    key: &mut Vec<u8>,
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    native_assert!(
        action() == SaveLoadAction::SLA_LOAD || action() == SaveLoadAction::SLA_LOAD_CHECK
    );
    // CH_TABLE / CH_SPARSE_TABLE always have a header.
    if block_mode().is_table() {
        return table_header(services, slt, key);
    }

    let mut saveloads = Vec::new();

    // Build a key lookup mapping based on the available fields.
    let mut key_lookup: BTreeMap<&[u8], Vec<&SaveLoad>> = BTreeMap::new();
    for sld in slt {
        // All entries should have a name; otherwise the entry should just be removed.
        native_assert!(!sld.name.is_empty());

        key_lookup.entry(sld.name()).or_default().push(sld);
    }

    for slc in compat {
        if slc.name.is_empty() {
            // In old savegames there can be data we no longer care for. We skip this by
            // simply reading the amount of bytes indicated and send those to /dev/null.
            let conv = file_type(VarType::from(slc.null_type)).or(VarTypes::SLE_VAR_NULL);
            saveloads.push(SaveLoad::null(
                VarType::from(conv),
                slc.null_length,
                slc.version_from,
                slc.version_to,
            ));
        } else {
            // If this branch triggers, it means that an entry in the SaveLoadCompat list is
            // not mentioned in the SaveLoad list. Did you rename a field in one and not in
            // the other?
            let Some(entries) = key_lookup.get(slc.name) else {
                // This isn't an assert, as that leaves no information what field was to
                // blame. This way at least we have breadcrumbs.
                debug!(
                    sl,
                    0,
                    "internal error: saveload compatibility field '{}' not found",
                    Bytes(slc.name)
                );
                return Err(corrupt("Internal error with savegame compatibility"));
            };
            saveloads.extend(entries.iter().map(|&sld| sld.clone()));
        }
    }

    for sld in &saveloads {
        if descriptor::is_object_valid_in_savegame(sld) && sld.cmd.is_struct() {
            let sub = compat_table_header(
                services,
                description(services, sld),
                compat_description(services, sld),
                key,
            )?;
            store_load_description(services, sld, sub);
        }
    }
    Ok(saveloads)
}

/// `SlTableHeader({})` with its result discarded, as `ChunkHandler::LoadCheck` and the
/// read-only chunks with no fields call it: read the header and the headers of any structs
/// it declares.
pub(super) fn skip_table_header(services: &OpenTTDSaveLoadServices) -> Status {
    sl_table_header(services, &[]).map(drop)
}

/// `SlTableHeader` of a chunk's table: when loading, the load description to use; otherwise
/// an empty one.
pub(super) fn sl_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    table_header(services, slt, &mut Vec::new())
}

/// `SlCompatTableHeader` of a chunk's table and its compat table: the load description to
/// use.
pub(super) fn sl_compat_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    compat: &[SaveLoadCompat],
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    compat_table_header(services, slt, compat, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use super::super::chunks::RustChunkHandler;
    use super::super::descriptor::{SaveLoad, sle_var};
    use super::super::object::sl_object;
    use super::super::test_codec::{
        CH_TABLE, FILE_STRING, FILE_STRUCT, FILE_U8, FILE_U16, FILE_U32, TestCodec, array, field,
        gamma,
    };
    use super::super::{
        ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, iterate_array,
    };
    use super::sl_table_header;
    use std::sync::Mutex;

    /// One known field, at offset 0 of a `u32`.
    static KNOWN: [SaveLoad; 1] = [sle_var(b"known", 0, VarTypes::SLE_UINT32)];

    /// The known field of each row the probe loaded.
    static ROWS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    /// A table chunk over [`KNOWN`].
    struct Probe;
    static PROBE: Probe = Probe;
    impl RustChunkHandler for Probe {
        fn id(&self) -> u32 {
            u32::from_be_bytes(*b"TEST")
        }
        fn r#type(&self) -> ChunkType {
            ChunkType::CH_TABLE
        }
        fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
            let slt = sl_table_header(services, &KNOWN)?;
            while iterate_array(services)? != -1 {
                let mut known = 0u32;
                sl_object(services, (&raw mut known).cast(), &slt)?;
                ROWS.lock().unwrap().push(known);
            }
            Ok(())
        }
    }

    /// A field name's length the native `std::string::resize` check refuses fails the header
    /// with the native status, before the name is read.
    #[test]
    fn rust_table_key_length_goes_through_the_native_capacity_check() {
        extern "C" fn too_long(length: usize) -> bool {
            assert_eq!(length, 6);
            false
        }
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = super::super::OpenTTDSaveLoadServices {
            string_length_check: too_long,
            ..codec.services()
        };
        let header = [field(FILE_U32, b"scalar"), vec![0]].concat();
        let loaded = TestCodec::load_with(&services, &PROBE, &array(CH_TABLE, Some(&header), &[]));
        assert_eq!(loaded.status, Err(super::super::SL_STATUS_NATIVE));
        // The name, the end of the header and the array terminator are left.
        assert_eq!(loaded.unread, 6 + 1 + 1);
    }

    /// On a 32-bit target a field name length the native check allows but a `Vec<u8>` cannot
    /// hold (`0x8000_0000` bytes, past `isize::MAX`) fails through the native check's throw,
    /// as the original's allocation throws, before the name is read.
    #[cfg(target_pointer_width = "32")]
    #[test]
    fn rust_table_key_past_its_capacity_fails_through_the_native_throw() {
        static CHECKED: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
        extern "C" fn allows_all_but_max(length: usize) -> bool {
            CHECKED.lock().unwrap().push(length);
            length != usize::MAX
        }
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = super::super::OpenTTDSaveLoadServices {
            string_length_check: allows_all_but_max,
            ..codec.services()
        };
        let header = [vec![FILE_U32], gamma(0x8000_0000), vec![0]].concat();
        CHECKED.lock().unwrap().clear();
        let loaded = TestCodec::load_with(&services, &PROBE, &array(CH_TABLE, Some(&header), &[]));
        assert_eq!(loaded.status, Err(super::super::SL_STATUS_NATIVE));
        assert_eq!(*CHECKED.lock().unwrap(), [0x8000_0000, usize::MAX]);
    }

    /// A header over a Rust table skips the fields the file declares and the table does not
    /// know: a scalar, a string, and a struct with a field and a nested struct, whose headers
    /// follow the table's. Each row's known field after them holds the file's value, and
    /// the reader stops at the chunk's last byte.
    #[test]
    fn rust_table_header_skips_unknown_fields_and_structs() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [
            field(FILE_U16, b"scalar"),
            field(FILE_STRING, b"string"),
            field(FILE_STRUCT, b"outer"),
            field(FILE_U32, b"known"),
            vec![0],
            // The header of `outer`.
            field(FILE_U8, b"nested_field"),
            field(FILE_STRUCT, b"nested_struct"),
            vec![0],
            // The header of `nested_struct`.
            field(FILE_U32, b"deep"),
            vec![0],
        ]
        .concat();
        let row = |text: &[u8], known: u32| -> Vec<u8> {
            [
                vec![0x12, 0x34],
                gamma(text.len()),
                text.to_vec(),
                // Two `outer` elements: one with a nested element, one with none.
                gamma(2),
                vec![7],
                gamma(1),
                0xDEAD_BEEF_u32.to_be_bytes().to_vec(),
                vec![8],
                gamma(0),
                known.to_be_bytes().to_vec(),
            ]
            .concat()
        };
        let mut bytes = array(CH_TABLE, Some(&header), &[&row(b"abc", 41), &row(b"", 42)]);
        bytes.push(0xFF);
        ROWS.lock().unwrap().clear();
        let loaded = codec.load(&PROBE, &bytes);
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(*ROWS.lock().unwrap(), [41, 42]);
        assert_eq!(loaded.unread, 1);
    }
}
