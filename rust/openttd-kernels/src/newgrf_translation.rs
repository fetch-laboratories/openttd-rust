/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LoadTranslationTable` (`newgrf/newgrf_act0_globalvar.cpp`) for the cargo, rail
//! type, road type and tram type tables. Each table is a `std::vector` member of a
//! C++ `GRFFile`, which the table's leaves reach through its address; no call that
//! could move a vector lies between a lookup and its last use. A failed read returns
//! through the property handler with the labels read before it already in the table.

use crate::debug::{Bytes, grf_msg};
use crate::newgrf::{GRFFile, GRFFileRef};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;

/// A `std::vector<T>` translation table of a `GRFFile`.
#[repr(C)]
pub struct TranslationTable {
    _opaque: [u8; 0],
}

/// The leaves of one translation table, which C++ fills for each table type.
#[repr(C)]
pub struct Services {
    /// `gettable(grf)`: the table of a file.
    gettable: extern "C" fn(*mut GRFFile) -> *mut TranslationTable,
    /// `translation_table.clear()`.
    clear: extern "C" fn(*mut TranslationTable),
    /// `translation_table.reserve(last)`.
    reserve: extern "C" fn(*mut TranslationTable, u32),
    /// `translation_table.push_back(T(label))`.
    push_back: extern "C" fn(*mut TranslationTable, u32),
    /// `override_table = translation_table`: the native copy assignment from one file's
    /// table to another's, which an override naming its own source makes a self-assignment.
    assign: extern "C" fn(*mut TranslationTable, *const TranslationTable),
}

/// The four translation tables' leaves.
#[repr(C)]
pub struct Tables {
    /// `GRFFile::cargo_list`'s.
    pub(crate) cargo_list: Services,
    /// `GRFFile::railtype_list`'s.
    pub(crate) railtype_list: Services,
    /// `GRFFile::roadtype_list`'s.
    pub(crate) roadtype_list: Services,
    /// `GRFFile::tramtype_list`'s.
    pub(crate) tramtype_list: Services,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTranslationServices" ["engine"] => Services { gettable, clear, reserve, push_back, assign };
    "OpenTTDTranslationTables" ["engine"] => Tables { cargo_list, railtype_list, roadtype_list, tramtype_list };
}

/// Load a cargo- or railtype-translation table.
/// @param first ID of the first translation table entry.
/// @param last ID of the last translation table entry.
/// @param buf The property value.
/// @param name Name of the table for debug output.
/// @return `ChangeInfoResult`.
///
/// `file` is `_cur_gps.grffile`, `s` holds `gettable`, the function to get storage for the
/// translation table, and `engine_loading` the GRF overrides.
pub(crate) fn load_translation_table(
    s: &Services,
    engine_loading: &crate::engine_loading::Services,
    buf: &mut ByteReader,
    file: GRFFileRef<'_>,
    first: u32,
    last: u32,
    name: &[u8],
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    if first != 0 {
        grf_msg!(
            1,
            "LoadTranslationTable: {} translation table must start at zero",
            Bytes(name)
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    let translation_table = (s.gettable)(file.as_ptr().cast_mut());
    (s.clear)(translation_table);
    (s.reserve)(translation_table, last);
    for _id in first..last {
        (s.push_back)(translation_table, buf.read_dword()?.swap_bytes());
    }

    let grf_override = crate::engine_loading::get_current_grf_override(engine_loading, file);
    if let Some(grf_override) = grf_override {
        /* GRF override is present, copy the translation table to the overridden GRF as well. */
        grf_msg!(
            1,
            "LoadTranslationTable: Copying {} translation table to override GRFID {:08X}",
            Bytes(name),
            grf_override.grfid().swap_bytes()
        );
        let override_table = (s.gettable)(grf_override.as_ptr().cast_mut());
        (s.assign)(override_table, translation_table);
    }

    Ok(ChangeInfoResult::CIR_SUCCESS)
}
