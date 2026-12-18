/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LoadTranslationTable` (`newgrf/newgrf_act0_globalvar.cpp`) for the cargo, rail
//! type, road type and tram type tables.
//!
//! Each table is a vector member of a `GRFFile`, edited in place; no call lies between a
//! table's lookup and its last use but the byte reader's. A failed read returns through the
//! property handler with the labels read before it already in the table.

use crate::debug::{Bytes, grf_msg};
use crate::industrytype::NativeVec;
use crate::newgrf::GRFFileRef;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;

/// The label types of the translation tables: `T(label)` of `LoadTranslationTable`.
pub(crate) trait Label: Clone {
    /// `T(label)`.
    fn from_label(label: u32) -> Self;
}
impl Label for crate::cargo_type::CargoLabel {
    fn from_label(label: u32) -> Self {
        Self::from_base(label)
    }
}
impl Label for crate::rail_type::RailTypeLabel {
    fn from_label(label: u32) -> Self {
        Self::from_base(label)
    }
}
impl Label for crate::road_type::RoadTypeLabel {
    fn from_label(label: u32) -> Self {
        Self::from_base(label)
    }
}

/// Load a cargo- or railtype-translation table.
/// @param first ID of the first translation table entry.
/// @param last ID of the last translation table entry.
/// @param buf The property value.
/// @param name Name of the table for debug output.
/// @return `ChangeInfoResult`.
///
/// `file` is `_cur_gps.grffile`, `gettable` the function to get storage for the translation
/// table and `engine_loading` the table of the GRF overrides.
#[expect(
    unsafe_code,
    reason = "edits of the live files' tables, each ending before the next call"
)]
pub(crate) fn load_translation_table<'a, T: Label>(
    engine_loading: &'a crate::engine_loading::Services,
    buf: &mut ByteReader,
    file: GRFFileRef<'a>,
    gettable: fn(GRFFileRef<'a>) -> *mut NativeVec<T>,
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

    let translation_table = gettable(file);
    // SAFETY: The file is live (`GRFFileRef`'s contract); each borrow of its table ends with
    // its statement, and the reads between them call only the byte reader.
    unsafe { (*translation_table).clear() };
    // SAFETY: As above.
    unsafe { (*translation_table).reserve(last as usize) };
    for _id in first..last {
        let value = T::from_label(buf.read_dword()?.swap_bytes());
        // SAFETY: As above.
        unsafe { (*translation_table).push(value) };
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
        // An override that names its own file assigns the table to itself, which changes
        // nothing.
        if grf_override.as_ptr() != file.as_ptr() {
            let override_table = gettable(grf_override);
            // SAFETY: The two files are distinct live records, so the two borrows do not
            // overlap, and both end with the assignment, which makes no call.
            unsafe { (*override_table).clone_from(&*translation_table) };
        }
    }

    Ok(ChangeInfoResult::CIR_SUCCESS)
}
