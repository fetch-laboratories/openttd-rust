/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Table headers from `saveload.cpp`: `SlCalcTableHeader`, `SlTableHeader` and
//! `SlCompatTableHeader`.
//!
//! Rust reads and writes the header and decides each entry, over a native table or a Rust
//! one ([`View`]); the result has the table's form ([`Out`]). A native table's result stays
//! a native `std::vector<SaveLoad>` that native leaves append to, since its entries own a
//! `std::string` and a `std::shared_ptr`. Each append can throw, so each is a native frame,
//! and what was appended or stored before a throw stays, as in the original. A native
//! sub-table is built in a native vector scoped to the build, as the original's recursive
//! call builds its local vector, and moved into its handler's `load_description` only once
//! complete, as the original assigns the vector the recursive call returns. The caller's
//! `key` is a native `std::string` the header's field names are read into. A Rust table's
//! result is a `Vec` of Rust entries and its key a `Vec<u8>`; its native calls are the
//! capacity check of `std::string::resize`, the frames of the codec's reader and the debug
//! output for an unknown field.

#![deny(unsafe_code)]
use super::descriptor::{
    self, CompatMember, CompatTable, CompatView, Handler, Member, SaveLoad, Sld, Table, View,
};
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadType,
    SaveLoadVersion, Status, VarType, VarTypes, action, block_mode, calc_conv_file_len,
    calc_std_string_len, copy_bytes, corrupt, file_type, find_string, gamma_length, make_valid_in,
    native, need_length, not_reached, read_bytes, read_simple_gamma, save_load_conv, set_length,
    shared, status, std_string, string_bytes, write_simple_gamma,
};
use crate::debug::{Bytes, debug};
use crate::services_assert::native_assert;
use std::collections::BTreeMap;
use std::ffi::c_void;

/// The result of a header and the key its field names are read into: native for a native
/// table, Rust for a Rust one.
pub(super) enum Out<'o> {
    /// A native `std::vector<SaveLoad>` and `std::string`.
    Native {
        saveloads: *mut c_void,
        key: *mut c_void,
    },
    /// A Rust load description and key.
    Rust {
        saveloads: &'o mut Vec<SaveLoad>,
        key: &'o mut Vec<u8>,
    },
}

impl Out<'_> {
    /// `SlStdString(&key, SLE_STR)` when loading: read the next field name into the key.
    fn read_key(&mut self, services: &OpenTTDSaveLoadServices) -> Status {
        match self {
            Self::Native { key, .. } => {
                std_string(services, *key, VarType::from(VarTypes::SLE_STR))
            }
            Self::Rust { key, .. } => load_key(services, key),
        }
    }

    /// A copy of the key's bytes.
    fn key_bytes(&self, services: &OpenTTDSaveLoadServices) -> Vec<u8> {
        match self {
            Self::Native { key, .. } => string_bytes(services, *key),
            Self::Rust { key, .. } => (*key).clone(),
        }
    }

    /// `key_lookup.find(key)`.
    fn find<'m, V>(
        &self,
        services: &OpenTTDSaveLoadServices,
        map: &'m BTreeMap<Vec<u8>, V>,
    ) -> Option<&'m V> {
        match self {
            Self::Native { key, .. } => find_string(services, map, *key),
            Self::Rust { key, .. } => map.get(key.as_slice()),
        }
    }

    /// `saveloads.push_back(sld)`.
    fn append(&mut self, services: &OpenTTDSaveLoadServices, member: Member<'_>) -> Status {
        match (self, member) {
            (Self::Native { saveloads, .. }, Member::Native(sld)) => {
                native((services.header_append)(*saveloads, sld.0))
            }
            (Self::Rust { saveloads, .. }, Member::Rust(sld)) => {
                saveloads.push(sld.copy());
                Ok(())
            }
            _ => not_reached(services),
        }
    }

    /// `saveloads.emplace_back("", SL_NULL, conv, length, version_from, version_to, nullptr,
    /// 0, nullptr)`.
    fn append_null(
        &mut self,
        services: &OpenTTDSaveLoadServices,
        conv: VarType,
        length: u16,
        version_from: SaveLoadVersion,
        version_to: SaveLoadVersion,
    ) -> Status {
        match self {
            Self::Native { saveloads, .. } => native((services.header_append_null)(
                *saveloads,
                conv,
                length,
                version_from,
                version_to,
            )),
            Self::Rust { saveloads, .. } => {
                saveloads.push(SaveLoad::null(conv, length, version_from, version_to));
                Ok(())
            }
        }
    }

    /// `saveloads.emplace_back(std::move(key), cmd, conv, 1, SL_MIN_VERSION, SL_MAX_VERSION,
    /// nullptr, 0, handler)`, with a new `SlSkipHandler` as the handler when `skip_handler`.
    fn append_unknown(
        &mut self,
        services: &OpenTTDSaveLoadServices,
        cmd: SaveLoadType,
        conv: VarType,
        skip_handler: bool,
    ) -> Status {
        match self {
            Self::Native { saveloads, key } => native((services.header_append_unknown)(
                *saveloads,
                *key,
                cmd,
                conv,
                u8::from(skip_handler),
            )),
            Self::Rust { saveloads, key } => {
                saveloads.push(SaveLoad::unknown(
                    std::mem::take(*key),
                    cmd,
                    conv,
                    skip_handler,
                ));
                Ok(())
            }
        }
    }

    /// `for (auto &sld : saveloads) if (sld.cmd is a struct) sld.handler->load_description =
    /// build(sub, sld)`, over the entries `include` accepts, where `build` returns the
    /// sub-table's header and compat header in the form of this result.
    fn store_sub_tables(
        &mut self,
        services: &OpenTTDSaveLoadServices,
        include: impl Fn(Sld) -> bool,
        build: impl Fn(Member<'_>, &mut Out<'_>) -> Status,
    ) -> Status {
        match self {
            Self::Native { saveloads, key } => {
                for sld in View::Native(items(services, *saveloads)).entries(services) {
                    let Member::Native(raw) = sld else {
                        not_reached(services)
                    };
                    if !include(raw) || !raw.cmd().is_struct() {
                        continue;
                    }
                    store_sub_table(services, raw, |sub_saveloads| {
                        build(
                            sld,
                            &mut Out::Native {
                                saveloads: sub_saveloads,
                                key: *key,
                            },
                        )
                    })?;
                }
                Ok(())
            }
            Self::Rust { saveloads, key } => {
                for sld in saveloads.iter() {
                    let raw = Member::Rust(sld).sld();
                    if !include(raw) || !raw.cmd().is_struct() {
                        continue;
                    }
                    let mut sub_saveloads = Vec::new();
                    build(
                        Member::Rust(sld),
                        &mut Out::Rust {
                            saveloads: &mut sub_saveloads,
                            key,
                        },
                    )?;
                    match &sld.handler {
                        // The handler is new and its description unset.
                        Handler::Skip(handler) => {
                            let _ = handler.load_description.set(sub_saveloads);
                        }
                        // The shared handler takes this header's description in place of
                        // the last one.
                        Handler::Rust(handler) => handler.load_description().set(sub_saveloads),
                        Handler::None => not_reached(services),
                    }
                }
                Ok(())
            }
        }
    }
}

/// `SlStdString(&key, SLE_STR)` when loading, into a Rust key: read the length and the
/// bytes and make them valid in place.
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
    let written = make_valid_in(
        services,
        key.as_mut_ptr(),
        len,
        VarType::from(VarTypes::SLE_STR),
    );
    key.truncate(written);
    Ok(())
}

/// `SlStdString(&name, SLE_STR)` when saving: the length and the bytes of a field name.
fn save_name(services: &OpenTTDSaveLoadServices, member: Member<'_>) -> Status {
    match member {
        Member::Native(sld) => std_string(
            services,
            sld.name(services),
            VarType::from(VarTypes::SLE_STR),
        ),
        Member::Rust(sld) => {
            write_simple_gamma(sld.name.len());
            copy_bytes(services, sld.name.as_ptr().cast_mut(), sld.name.len())
        }
    }
}

/// `SlCalcStdStringLen(&name)`: calculate the gross length of the string that it will
/// occupy in the savegame. This includes the real length, returned by `SlCalcNetStringLen`
/// and the length that the index will occupy.
fn calc_name_len(services: &OpenTTDSaveLoadServices, member: Member<'_>) -> usize {
    match member {
        Member::Native(sld) => calc_std_string_len(services, sld.name(services)),
        Member::Rust(sld) => sld.name.len() + gamma_length(sld.name.len()) as usize,
    }
}

/// `sld.handler->GetDescription()`. `SlSkipHandler` describes no field; a Rust handler
/// returns its static table; any other native handler runs in its native frame.
fn description<'a>(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
) -> Result<View<'a>, OpenTTDRustSaveLoadStatus> {
    if member.is_skip() {
        return Ok(View::Rust(&[]));
    }
    let sld = match member {
        Member::Native(sld) => sld,
        Member::Rust(SaveLoad {
            handler: Handler::Rust(handler),
            ..
        }) => return Ok(View::Rust(handler.description())),
        Member::Rust(_) => not_reached(services),
    };
    let mut table = Table {
        data: std::ptr::null(),
        count: 0,
    };
    native((services.handler_description)(sld.0, &raw mut table))?;
    Ok(View::Native(table))
}

/// `sld.handler->GetCompatDescription()`: a Rust handler's static table, or the native
/// handler's in its native frame.
fn compat_description<'a>(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
) -> Result<CompatView<'a>, OpenTTDRustSaveLoadStatus> {
    let sld = match member {
        Member::Native(sld) => sld,
        Member::Rust(SaveLoad {
            handler: Handler::Rust(handler),
            ..
        }) => return Ok(CompatView::Rust(handler.compat_description())),
        Member::Rust(_) => not_reached(services),
    };
    let mut table = CompatTable {
        data: std::ptr::null(),
        count: 0,
    };
    native((services.handler_compat_description)(sld.0, &raw mut table))?;
    Ok(CompatView::Native(table))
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
fn store_sub_table<F: FnMut(*mut c_void) -> Status>(
    services: &OpenTTDSaveLoadServices,
    sld: Sld,
    mut build: F,
) -> Status {
    #[allow(unsafe_code, reason = "turns the context back into the build closure")]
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
    slt: View<'_>,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let mut length: usize = 0;

    for member in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(member.sld()) {
            continue;
        }

        length = length.wrapping_add(usize::from(calc_conv_file_len(
            services,
            VarType::from(VarTypes::SLE_UINT8),
        )?));
        length = length.wrapping_add(calc_name_len(services, member));
    }

    // End-of-list entry.
    length = length.wrapping_add(usize::from(calc_conv_file_len(
        services,
        VarType::from(VarTypes::SLE_UINT8),
    )?));

    for member in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(member.sld()) {
            continue;
        }
        if member.sld().cmd().is_struct() {
            let sub = description(services, member)?;
            length = length.wrapping_add(calc_table_header(services, sub)?);
        }
    }

    Ok(length)
}

/// `SlTableHeader`: save or load a table header. A table-header can never contain more than
/// 65535 fields. When loading, `out` receives the ordered `SaveLoad` array to use.
pub(super) fn table_header(
    services: &OpenTTDSaveLoadServices,
    slt: View<'_>,
    out: &mut Out<'_>,
) -> Status {
    // You can only use SlTableHeader if you are a CH_TABLE.
    native_assert!(block_mode().is_table());

    match action() {
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            load_table_header(services, slt, out)
        }
        SaveLoadAction::SLA_SAVE => save_table_header(services, slt, out),
        _ => not_reached(services),
    }
}

/// `SlTableHeader` when loading: read the header and fill `out`.
fn load_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: View<'_>,
    out: &mut Out<'_>,
) -> Status {
    // Build a key lookup mapping based on the available fields.
    let mut key_lookup = BTreeMap::new();
    for member in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(member.sld()) {
            continue;
        }

        let name = member.name_bytes(services);
        // Check that there is only one active SaveLoad for a given name.
        native_assert!(!key_lookup.contains_key(&name));
        key_lookup.insert(name, member);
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

        out.read_key(services)?;
        let found = out.find(services, &key_lookup).copied();

        let Some(member) = found else {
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
                Bytes(&out.key_bytes(services)),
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
            out.append_unknown(services, saveload_type, conv, skip_handler)?;
            continue;
        };

        // Validate the type of the field. If it is changed, the savegame should have
        // been bumped so we know how to do the conversion. If this error triggers,
        // that clearly didn't happen and this is a friendly poke to the developer to
        // bump the savegame version and add conversion code.
        let correct_type = descriptor::savegame_file_type(services, member.sld());
        if correct_type != file_type {
            debug!(
                sl,
                1,
                "Field type for '{}' was expected to be 0x{:02x} but 0x{:02x} was found",
                Bytes(&out.key_bytes(services)),
                correct_type,
                file_type
            );
            return Err(corrupt("Field type is different than expected"));
        }
        out.append(services, member)?;
    }

    out.store_sub_tables(
        services,
        |_| true,
        |member, sub_out| {
            let sub = description(services, member)?;
            table_header(services, sub, sub_out)
        },
    )
}

/// `SlTableHeader` when saving: write the header and its sub-tables.
fn save_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: View<'_>,
    out: &mut Out<'_>,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_table_header(services, slt)?;
        set_length(services, length);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    for member in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(member.sld()) {
            continue;
        }
        // Make sure we are not storing empty keys.
        native_assert!(member.name_len(services) != 0);

        let file_type = descriptor::savegame_file_type(services, member.sld());
        native_assert!(VarTypes(u16::from(file_type)) != VarTypes::SLE_FILE_END);

        save_type(services, file_type)?;
        save_name(services, member)?;
    }

    // Add an end-of-header marker.
    save_type(services, VarTypes::SLE_FILE_END.0 as u8)?;

    // After the table, write down any sub-tables we might have.
    for member in slt.entries(services) {
        if !descriptor::is_object_valid_in_savegame(member.sld()) {
            continue;
        }
        if member.sld().cmd().is_struct() {
            // SlCalcTableHeader already looks in sub-lists, so avoid the length being
            // added twice.
            let old_need_length =
                shared(|s| std::mem::replace(&mut s.need_length, NeedLength::NL_NONE.0));

            let sub = description(services, member)?;
            table_header(services, sub, out)?;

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
    slt: View<'_>,
    compat: CompatView<'_>,
    out: &mut Out<'_>,
) -> Status {
    native_assert!(
        action() == SaveLoadAction::SLA_LOAD || action() == SaveLoadAction::SLA_LOAD_CHECK
    );
    // CH_TABLE / CH_SPARSE_TABLE always have a header.
    if block_mode().is_table() {
        return table_header(services, slt, out);
    }

    // Build a key lookup mapping based on the available fields.
    let mut key_lookup: BTreeMap<Vec<u8>, Vec<Member<'_>>> = BTreeMap::new();
    for member in slt.entries(services) {
        let name = member.name_bytes(services);
        // All entries should have a name; otherwise the entry should just be removed.
        native_assert!(!name.is_empty());

        key_lookup.entry(name).or_default().push(member);
    }

    for slc in compat.entries(services) {
        if slc.name_len(services) == 0 {
            // In old savegames there can be data we no longer care for. We skip this by
            // simply reading the amount of bytes indicated and send those to /dev/null.
            let raw = slc.slc();
            let conv = file_type(VarType::from(raw.null_type())).or(VarTypes::SLE_VAR_NULL);
            out.append_null(
                services,
                VarType::from(conv),
                raw.null_length(),
                raw.version_from(),
                raw.version_to(),
            )?;
        } else {
            // If this branch triggers, it means that an entry in the SaveLoadCompat list is
            // not mentioned in the SaveLoad list. Did you rename a field in one and not in
            // the other?
            let entries = match slc {
                CompatMember::Native(native_slc) => {
                    find_string(services, &key_lookup, native_slc.name(services))
                }
                CompatMember::Rust(rust_slc) => key_lookup.get(rust_slc.name),
            };
            let Some(entries) = entries else {
                // This isn't an assert, as that leaves no information what field was to
                // blame. This way at least we have breadcrumbs.
                let name = slc.name_bytes(services);
                debug!(
                    sl,
                    0,
                    "internal error: saveload compatibility field '{}' not found",
                    Bytes(&name)
                );
                return Err(corrupt("Internal error with savegame compatibility"));
            };
            for &member in entries {
                out.append(services, member)?;
            }
        }
    }

    out.store_sub_tables(
        services,
        descriptor::is_object_valid_in_savegame,
        |member, sub_out| {
            let sub = description(services, member)?;
            let sub_compat = compat_description(services, member)?;
            compat_table_header(services, sub, sub_compat, sub_out)
        },
    )
}

/// `SlTableHeader({})` with its result discarded, as `ChunkHandler::LoadCheck` and the
/// read-only chunks with no fields call it: read the header and the headers of any structs
/// it declares.
pub(super) fn skip_table_header(services: &OpenTTDSaveLoadServices) -> Status {
    sl_table_header(services, &[]).map(drop)
}

/// `SlTableHeader` over a Rust table: when loading, the load description to use; otherwise
/// an empty one.
pub(super) fn sl_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    let mut saveloads = Vec::new();
    let mut key = Vec::new();
    table_header(
        services,
        View::Rust(slt),
        &mut Out::Rust {
            saveloads: &mut saveloads,
            key: &mut key,
        },
    )?;
    Ok(saveloads)
}

/// `SlCompatTableHeader` over a Rust table and its compat table: the load description to
/// use.
pub(super) fn sl_compat_table_header(
    services: &OpenTTDSaveLoadServices,
    slt: &[SaveLoad],
    compat: &[descriptor::SaveLoadCompat],
) -> Result<Vec<SaveLoad>, OpenTTDRustSaveLoadStatus> {
    let mut saveloads = Vec::new();
    let mut key = Vec::new();
    compat_table_header(
        services,
        View::Rust(slt),
        CompatView::Rust(compat),
        &mut Out::Rust {
            saveloads: &mut saveloads,
            key: &mut key,
        },
    )?;
    Ok(saveloads)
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
