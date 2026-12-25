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

#[cfg(test)]
mod tests {
    use super::{Label, load_translation_table};
    use crate::engine_loading::{Services as EngineLoadingServices, set_new_grf_override};
    use crate::industrytype::NativeVec;
    use crate::newgrf::{GRFFile, GRFFileRef, get_file_by_grfid};
    use crate::newgrf_bytereader::ByteReader;
    use crate::newgrf_internal::ChangeInfoResult;

    const SOURCE: u32 = 0x5441_0001;
    const TARGET: u32 = 0x5441_0002;

    /// A table cut short keeps the labels read before the end and is not copied to the file it
    /// overrides; a whole one replaces it there too. The reader keeps the bytes of the label
    /// that it could not read.
    #[expect(unsafe_code, reason = "the test's own two files")]
    fn cut_short_and_whole<T: Label + std::fmt::Debug + PartialEq>(
        table: fn(GRFFileRef<'static>) -> *mut NativeVec<T>,
    ) {
        let label = |text: &[u8; 4]| T::from_label(u32::from_be_bytes(*text));
        let file = |grfid| {
            // SAFETY: The installed file is live until the guard drops, after the last use.
            unsafe { GRFFileRef::of(&crate::test_tables::SHARED, get_file_by_grfid(grfid)) }
        };
        let (source, target) = (file(SOURCE), file(TARGET));
        let labels = |file| {
            // SAFETY: As above; the borrow ends with the copy.
            unsafe { (*table(file)).to_vec() }
        };
        let load = |last, bytes: &'static [u8]| {
            // SAFETY: The bytes are static.
            let mut buf = unsafe { ByteReader::new(bytes.as_ptr(), bytes.len()) };
            let read = load_translation_table(
                &EngineLoadingServices::TEST_TABLE,
                &mut buf,
                source,
                table,
                0,
                last,
                b"T",
            );
            (read.ok(), buf.remaining())
        };
        // SAFETY: As above.
        unsafe { (*table(target)).push(label(b"MISS")) };
        assert_eq!(load(2, b"P4AA\0"), (None, 1));
        assert_eq!(labels(source), [label(b"P4AA")]);
        assert_eq!(labels(target), [label(b"MISS")]);
        assert_eq!(load(1, b"O4VR"), (Some(ChangeInfoResult::CIR_SUCCESS), 0));
        assert_eq!(labels(source), [label(b"O4VR")]);
        assert_eq!(labels(target), [label(b"O4VR")]);
    }

    /// The four tables that `LoadTranslationTable` loads, for a file that overrides another.
    #[test]
    fn a_table_cut_short_is_not_copied_to_the_overridden_file() {
        let files = [SOURCE, TARGET].map(|grfid| {
            let mut file = GRFFile::new();
            file.grfid = grfid;
            file
        });
        let _files = crate::newgrf::testing::install(files.into(), 2);
        set_new_grf_override(SOURCE, TARGET);
        cut_short_and_whole(GRFFileRef::cargo_list_table);
        cut_short_and_whole(GRFFileRef::railtype_list_table);
        cut_short_and_whole(GRFFileRef::roadtype_list_table);
        cut_short_and_whole(GRFFileRef::tramtype_list_table);
        set_new_grf_override(SOURCE, 0);
    }
}
