/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `cheat_sl.cpp` and `compat/cheat_sl_compat.h`: code handling saving and loading of cheats.
//! The table addresses `_cheats`, a Rust static (`cheat.rs`), in place.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt,
    get_field_length, iterate_array, set_array_index, version_before,
};
use crate::cheat::cheats;
use crate::cheat_type::Cheats;
use std::mem::offset_of;

/// `_cheats_desc`.
static CHEATS_DESC: [SaveLoad; 18] = [
    sle_var(
        b"magic_bulldozer.been_used",
        offset_of!(Cheats, magic_bulldozer.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"magic_bulldozer.value",
        offset_of!(Cheats, magic_bulldozer.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"switch_company.been_used",
        offset_of!(Cheats, switch_company.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"switch_company.value",
        offset_of!(Cheats, switch_company.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"money.been_used",
        offset_of!(Cheats, money.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"money.value",
        offset_of!(Cheats, money.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"crossing_tunnels.been_used",
        offset_of!(Cheats, crossing_tunnels.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"crossing_tunnels.value",
        offset_of!(Cheats, crossing_tunnels.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"no_jetcrash.been_used",
        offset_of!(Cheats, no_jetcrash.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"no_jetcrash.value",
        offset_of!(Cheats, no_jetcrash.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"change_date.been_used",
        offset_of!(Cheats, change_date.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"change_date.value",
        offset_of!(Cheats, change_date.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"setup_prod.been_used",
        offset_of!(Cheats, setup_prod.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"setup_prod.value",
        offset_of!(Cheats, setup_prod.value),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"edit_max_hl.been_used",
        offset_of!(Cheats, edit_max_hl.been_used),
        VarTypes::SLE_BOOL,
    ),
    sle_var(
        b"edit_max_hl.value",
        offset_of!(Cheats, edit_max_hl.value),
        VarTypes::SLE_BOOL,
    ),
    sle_condvar(
        b"station_rating.been_used",
        offset_of!(Cheats, station_rating.been_used),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_STATION_RATING_CHEAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"station_rating.value",
        offset_of!(Cheats, station_rating.value),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_STATION_RATING_CHEAT,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_cheats_desc`.
static CHEATS_SL_COMPAT: [SaveLoadCompat; 22] = [
    slc_var(b"magic_bulldozer.been_used"),
    slc_var(b"magic_bulldozer.value"),
    slc_var(b"switch_company.been_used"),
    slc_var(b"switch_company.value"),
    slc_var(b"money.been_used"),
    slc_var(b"money.value"),
    slc_var(b"crossing_tunnels.been_used"),
    slc_var(b"crossing_tunnels.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"no_jetcrash.been_used"),
    slc_var(b"no_jetcrash.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"change_date.been_used"),
    slc_var(b"change_date.value"),
    slc_var(b"setup_prod.been_used"),
    slc_var(b"setup_prod.value"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    // Need to be two NULL fields. See Load_CHTS().
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"edit_max_hl.been_used"),
    slc_var(b"edit_max_hl.value"),
];

/// The cheats.
pub(super) struct ChtsChunkHandler;

/// The chunk of the cheats.
pub(super) static CHTS: ChtsChunkHandler = ChtsChunkHandler;

impl RustChunkHandler for ChtsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CHTS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &CHEATS_DESC)?;

        set_array_index(0);
        sl_object(services, cheats().cast(), &CHEATS_DESC)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut slt = sl_compat_table_header(services, &CHEATS_DESC, &CHEATS_SL_COMPAT)?;

        if version_before(SaveLoadVersion::SLV_TABLE_CHUNKS) {
            let mut count = get_field_length();
            let mut oslt = Vec::new();

            /* Cheats were added over the years without a savegame bump. They are
             * stored as 2 SLE_BOOLs per entry. "count" indicates how many SLE_BOOLs
             * are stored for this savegame. So read only "count" SLE_BOOLs (and in
             * result "count / 2" cheats). */
            for sld in slt {
                // `count` is a `size_t`: a field length of 0 wraps, and every entry is kept.
                count = count.wrapping_sub(1);
                oslt.push(sld);

                if count == 0 {
                    break;
                }
            }
            slt = oslt;
        }

        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
            return Ok(());
        }
        sl_object(services, cheats().cast(), &slt)?;
        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
            return Err(corrupt("Too many CHTS entries"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_TABLE, FILE_I8, TestCodec, array, field, riff};
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::CHTS;
    use crate::cheat::{TestCheats, cheats};
    use crate::cheat_type::{Cheat, Cheats};

    /// Every cheat used and active.
    const ALL: Cheat = Cheat {
        been_used: true,
        value: true,
    };

    /// The cheats now in `_cheats`.
    #[expect(unsafe_code, reason = "a copy of the static the test lock serializes")]
    fn current() -> Cheats {
        // SAFETY: The test holds `town::GLOBAL_LOCK`.
        unsafe { cheats().read() }
    }

    /// Before `SLV_TABLE_CHUNKS` the field length counts the booleans stored: a chunk of six
    /// reads the first three cheats in the compat order and leaves the later ones as they
    /// were.
    #[test]
    fn old_chunk_reads_only_the_stored_booleans() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let _cheats = TestCheats::set(Cheats {
            crossing_tunnels: ALL,
            no_jetcrash: ALL,
            station_rating: ALL,
            ..Cheats::NONE
        });
        let codec = TestCodec::new(SaveLoadVersion(200));
        let loaded = codec.load(&CHTS, &riff(&[1, 0, 0, 1, 1, 1]));
        assert_eq!(loaded.status, Ok(()));
        assert_eq!(loaded.unread, 1);
        let c = current();
        assert!(c.magic_bulldozer.been_used && !c.magic_bulldozer.value);
        assert!(!c.switch_company.been_used && c.switch_company.value);
        assert!(c.money.been_used && c.money.value);
        assert!(c.crossing_tunnels.been_used && c.crossing_tunnels.value);
        assert!(c.no_jetcrash.been_used && c.no_jetcrash.value);
        assert!(c.station_rating.been_used && c.station_rating.value);
        assert!(!c.change_date.value && !c.edit_max_hl.value);
    }

    /// From `SLV_RIFF_TO_ARRAY` the cheats are one row; a second row is corrupt, after the
    /// first is loaded through the file's header.
    #[test]
    fn second_row_is_too_many() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let _cheats = TestCheats::set(Cheats::NONE);
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [field(FILE_I8, b"money.value"), vec![0]].concat();
        let loaded = codec.load(&CHTS, &array(CH_TABLE, Some(&header), &[&[1], &[0]]));
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many CHTS entries");
        assert!(current().money.value);
    }

    /// The saved row holds the 18 booleans in the table's order after the header.
    #[test]
    fn save_writes_every_cheat_in_order() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let _cheats = TestCheats::set(Cheats {
            money: Cheat {
                been_used: true,
                value: false,
            },
            station_rating: Cheat {
                been_used: false,
                value: true,
            },
            ..Cheats::NONE
        });
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let (status, bytes) = codec.save(&CHTS);
        assert_eq!(status, Ok(()));
        let mut row = vec![0; 18];
        row[4] = 1;
        row[17] = 1;
        // The row is the last element: its length, the 18 booleans and the terminator.
        assert_eq!(
            bytes[bytes.len() - 20..],
            [[19].as_slice(), &row, &[0]].concat()
        );
    }
}
