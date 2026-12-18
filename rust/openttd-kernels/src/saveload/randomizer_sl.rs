/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `randomizer_sl.cpp`: code handling saving and loading of script randomizers. The states
//! are `ScriptObject`'s process-wide array (`script_object.rs`), which the table addresses in
//! place, one owner's randomizer per row.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, sle_var};
use super::header::sl_table_header;
use super::object::sl_object;
use super::{ChunkType, OpenTTDSaveLoadServices, Status, VarTypes, iterate_array, set_array_index};
use crate::company_type::Owner;
use crate::random_func::Randomizer;
use crate::script_object::get_randomizer;
use std::mem::offset_of;

/// `_randomizer_desc`.
static RANDOMIZER_DESC: [SaveLoad; 2] = [
    sle_var(
        b"state[0]",
        offset_of!(Randomizer, state),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"state[1]",
        offset_of!(Randomizer, state) + size_of::<u32>(),
        VarTypes::SLE_UINT32,
    ),
];

/// The script randomizers.
pub(super) struct SrndChunkHandler;

/// The chunk of the script randomizers.
pub(super) static SRND: SrndChunkHandler = SrndChunkHandler;

impl RustChunkHandler for SrndChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"SRND")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &RANDOMIZER_DESC)?;

        let mut owner = Owner::OWNER_BEGIN;
        while owner < Owner::OWNER_END {
            set_array_index(u32::from(owner.base()));
            sl_object(services, get_randomizer(owner).cast(), &RANDOMIZER_DESC)?;
            owner.increment();
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        // The header is read and checked; each row is read with the fixed description.
        sl_table_header(services, &RANDOMIZER_DESC)?;

        loop {
            // `(Owner)SlIterateArray() != (Owner)-1`: both sides are truncated to the owner's
            // `uint8_t`.
            let index = Owner::from_base(iterate_array(services)? as u8);
            if index == Owner::from_base(u8::MAX) {
                break;
            }
            sl_object(services, get_randomizer(index).cast(), &RANDOMIZER_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_SPARSE_TABLE, FILE_U32, TestCodec, array, field, gamma};
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::SRND;
    use crate::company_type::Owner;
    use crate::script_object::get_randomizer;

    /// A sparse row at `index` holding `state`.
    fn row(index: usize, state: [u32; 2]) -> Vec<u8> {
        [
            gamma(index),
            state[0].to_be_bytes().to_vec(),
            state[1].to_be_bytes().to_vec(),
        ]
        .concat()
    }

    /// Each owner's state, read in place.
    #[expect(unsafe_code, reason = "reads the states the test lock serializes")]
    fn states() -> Vec<[u32; 2]> {
        (0..Owner::OWNER_END.base())
            // SAFETY: The test holds `town::GLOBAL_LOCK`; each owner is below `OWNER_END`.
            .map(|owner| unsafe { (*get_randomizer(Owner::from_base(owner))).state })
            .collect()
    }

    /// Restore each owner's state.
    #[expect(unsafe_code, reason = "writes the states the test lock serializes")]
    fn restore(saved: &[[u32; 2]]) {
        for (owner, state) in saved.iter().enumerate() {
            // SAFETY: As `states`.
            unsafe { (*get_randomizer(Owner::from_base(owner as u8))).state = *state };
        }
    }

    /// Rows land in their owners' states, and a row whose index truncates to the owner
    /// `0xFF` ends the loop with that row unread, so the chunk is corrupt and no state
    /// changes.
    #[test]
    fn rows_land_in_their_owners_and_index_255_ends_the_load() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let saved = states();
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [
            field(FILE_U32, b"state[0]"),
            field(FILE_U32, b"state[1]"),
            vec![0],
        ]
        .concat();
        let loaded = codec.load(
            &SRND,
            &array(
                CH_SPARSE_TABLE,
                Some(&header),
                &[&row(3, [1, 2]), &row(7, [3, 4])],
            ),
        );
        assert_eq!(loaded.status, Ok(()));
        let mut expected = saved.clone();
        expected[3] = [1, 2];
        expected[7] = [3, 4];
        assert_eq!(states(), expected);

        // The header's order does not choose the row's: a header that lists `state[1]` first
        // still reads the row as `state[0]`, then `state[1]`.
        let reversed = [
            field(FILE_U32, b"state[1]"),
            field(FILE_U32, b"state[0]"),
            vec![0],
        ]
        .concat();
        let loaded = codec.load(
            &SRND,
            &array(CH_SPARSE_TABLE, Some(&reversed), &[&row(5, [7, 8])]),
        );
        assert_eq!(loaded.status, Ok(()));
        expected[5] = [7, 8];
        assert_eq!(states(), expected);

        let before = states();
        let loaded = codec.load(
            &SRND,
            &array(CH_SPARSE_TABLE, Some(&header), &[&row(255, [5, 6])]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Invalid array length");
        assert_eq!(states(), before);
        restore(&saved);
    }
}
