/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `randomizer_sl.cpp`: code handling saving and loading of script randomizers. The states
//! are `ScriptObject`'s process-wide array (`script_object.rs`), which the table addresses in
//! place, one owner's randomizer per row.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, sle_var};
use super::header::sl_table_header;
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, Status, VarTypes, iterate_array, set_array_index,
};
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
