/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `goal_sl.cpp` and `compat/goal_sl_compat.h`: code handling saving and loading of goals. The
//! rows are the pools' records (`goal_base.rs`), which the tables
//! address in place but for their texts; a record is reached only between codec calls. The
//! index converts to the ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_var, sleg_condsstr, sleg_sstr,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index,
};
use crate::goal_base::{GOAL_POOL, Goal, GoalRef};
use crate::goal_type::GoalID;
use std::mem::offset_of;

/// `_goals_desc`, with the texts at the row's staging.
fn goals_desc([text, progress]: [*mut Vec<u8>; 2]) -> [SaveLoad; 6] {
    [
        sle_var(
            b"company",
            offset_of!(Goal, company),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U8),
        ),
        sle_var(
            b"type",
            offset_of!(Goal, r#type),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U8),
        ),
        sle_var(b"dst", offset_of!(Goal, dst), VarTypes::SLE_UINT32),
        sleg_sstr(
            b"text",
            text,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
        sleg_condsstr(
            b"progress",
            progress,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
            SaveLoadVersion::SLV_182,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"completed",
            offset_of!(Goal, completed),
            VarTypes::SLE_BOOL,
            SaveLoadVersion::SLV_182,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// The texts of a `Goal`.
#[expect(unsafe_code, reason = "the addresses of a live record's members")]
fn goals_texts() -> StagedTexts<Goal, 2> {
    // SAFETY: Each member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([
        |s| unsafe { &raw mut (*s).text },
        |s| unsafe { &raw mut (*s).progress },
    ])
}

/// Original field order for `_goals_desc`.
static GOALS_SL_COMPAT: [SaveLoadCompat; 6] = [
    slc_var(b"company"),
    slc_var(b"type"),
    slc_var(b"dst"),
    slc_var(b"text"),
    slc_var(b"progress"),
    slc_var(b"completed"),
];

/// `GoalChunkHandler`.
pub(super) struct GoalChunkHandler;

/// The chunk of the goals.
pub(super) static GOAL: GoalChunkHandler = GoalChunkHandler;

impl RustChunkHandler for GoalChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"GOAL")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = goals_texts();
        let description = goals_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for s in GOAL_POOL.iter() {
            set_array_index(u32::from(GoalRef(s).index().base()));
            texts.save(services, s, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "GoalID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = goals_texts();
        let description = goals_desc(texts.addresses());
        let slt = sl_compat_table_header(services, &description, &GOALS_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = GOAL_POOL
                .allocate_at(GoalID::from_base(index as u16), Goal::new)
                .map_err(corrupt)?;
            texts.load(services, s, &slt)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
