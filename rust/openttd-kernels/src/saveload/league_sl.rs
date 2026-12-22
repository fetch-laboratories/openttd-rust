/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `league_sl.cpp`: code handling saving and loading of league tables. The rows are
//! the pools' records (`league_base.rs`), which the tables
//! address in place but for their texts; a record is reached only between codec calls. The
//! index converts to the ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, sle_condvar, sle_var, sleg_sstr};
use super::header::sl_table_header;
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index,
};
use crate::league_base::{
    LEAGUE_TABLE_ELEMENT_POOL, LEAGUE_TABLE_POOL, LeagueTable, LeagueTableElement,
    LeagueTableElementRef, league_table_index,
};
use crate::league_type::{LeagueTableElementID, LeagueTableID};
use std::mem::offset_of;

/// `_league_table_elements_desc`, with the texts at the row's staging.
fn league_table_elements_desc([text, score]: [*mut Vec<u8>; 2]) -> [SaveLoad; 8] {
    [
        sle_var(
            b"table",
            offset_of!(LeagueTableElement, table),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"rating",
            offset_of!(LeagueTableElement, rating),
            VarTypes::SLE_FILE_U64.or(VarTypes::SLE_VAR_I64),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_LINKGRAPH_EDGES,
        ),
        sle_condvar(
            b"rating",
            offset_of!(LeagueTableElement, rating),
            VarTypes::SLE_INT64,
            SaveLoadVersion::SLV_LINKGRAPH_EDGES,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(
            b"company",
            offset_of!(LeagueTableElement, company),
            VarTypes::SLE_UINT8,
        ),
        sleg_sstr(
            b"text",
            text,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
        sleg_sstr(
            b"score",
            score,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
        sle_var(
            b"link.type",
            offset_of!(LeagueTableElement, link.r#type),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"link.target",
            offset_of!(LeagueTableElement, link.target),
            VarTypes::SLE_UINT32,
        ),
    ]
}

/// The texts of a `LeagueTableElement`.
#[expect(unsafe_code, reason = "the addresses of a live record's members")]
fn league_table_elements_texts() -> StagedTexts<LeagueTableElement, 2> {
    // SAFETY: Each member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([
        |s| unsafe { &raw mut (*s).text },
        |s| unsafe { &raw mut (*s).score },
    ])
}

/// `LeaeChunkHandler`.
pub(super) struct LeaeChunkHandler;

/// The chunk of the league table elements.
pub(super) static LEAE: LeaeChunkHandler = LeaeChunkHandler;

impl RustChunkHandler for LeaeChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"LEAE")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = league_table_elements_texts();
        let description = league_table_elements_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for s in LEAGUE_TABLE_ELEMENT_POOL.iter() {
            set_array_index(u32::from(LeagueTableElementRef(s).index().base()));
            texts.save(services, s, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "LeagueTableElementID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = league_table_elements_texts();
        let description = league_table_elements_desc(texts.addresses());
        let slt = sl_table_header(services, &description)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = LEAGUE_TABLE_ELEMENT_POOL
                .allocate_at(
                    LeagueTableElementID::from_base(index as u16),
                    LeagueTableElement::new,
                )
                .map_err(corrupt)?;
            texts.load(services, s, &slt)?;
        }
        Ok(())
    }
}

/// `_league_tables_desc`, with the texts at the row's staging.
fn league_tables_desc([title, header, footer]: [*mut Vec<u8>; 3]) -> [SaveLoad; 3] {
    [
        sleg_sstr(
            b"title",
            title,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
        sleg_sstr(
            b"header",
            header,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
        sleg_sstr(
            b"footer",
            footer,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
    ]
}

/// The texts of a `LeagueTable`.
#[expect(unsafe_code, reason = "the addresses of a live record's members")]
fn league_tables_texts() -> StagedTexts<LeagueTable, 3> {
    // SAFETY: Each member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([
        |s| unsafe { &raw mut (*s).title },
        |s| unsafe { &raw mut (*s).header },
        |s| unsafe { &raw mut (*s).footer },
    ])
}

/// `LeatChunkHandler`.
pub(super) struct LeatChunkHandler;

/// The chunk of the league tables.
pub(super) static LEAT: LeatChunkHandler = LeatChunkHandler;

impl RustChunkHandler for LeatChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"LEAT")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = league_tables_texts();
        let description = league_tables_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for s in LEAGUE_TABLE_POOL.iter() {
            set_array_index(u32::from(league_table_index(s).base()));
            texts.save(services, s, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "LeagueTableID(index) converts the int to uint8_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = league_tables_texts();
        let description = league_tables_desc(texts.addresses());
        let slt = sl_table_header(services, &description)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = LEAGUE_TABLE_POOL
                .allocate_at(LeagueTableID::from_base(index as u8), LeagueTable::new)
                .map_err(corrupt)?;
            texts.load(services, s, &slt)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
