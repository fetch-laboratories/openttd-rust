/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `story_sl.cpp` and `compat/story_sl_compat.h`: code handling saving and loading of story
//! pages. The rows are the pools' records (`story_base.rs`), which the tables
//! address in place but for their texts; a record is reached only between codec calls. The
//! index converts to the ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_var, sleg_sstr};
use super::header::{sl_compat_table_header, sl_table_header};
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index,
};
use crate::story_base::{
    STORY_PAGE_ELEMENT_POOL, STORY_PAGE_POOL, StoryPage, StoryPageElement, StoryPageElementRef,
    StoryPageRef, set_story_page_element_next_sort_value, set_story_page_next_sort_value,
};
use crate::story_type::{StoryPageElementID, StoryPageID};
use std::mem::offset_of;

/// `_story_page_elements_desc`, with the texts at the row's staging.
fn story_page_elements_desc([text]: [*mut Vec<u8>; 1]) -> [SaveLoad; 7] {
    [
        sle_condvar(
            b"sort_value",
            offset_of!(StoryPageElement, sort_value),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_185,
        ),
        sle_condvar(
            b"sort_value",
            offset_of!(StoryPageElement, sort_value),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_185,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(
            b"page",
            offset_of!(StoryPageElement, page),
            VarTypes::SLE_UINT16,
        ),
        sle_condvar(
            b"type",
            offset_of!(StoryPageElement, r#type),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U8),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_185,
        ),
        sle_condvar(
            b"type",
            offset_of!(StoryPageElement, r#type),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_185,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(
            b"referenced_id",
            offset_of!(StoryPageElement, referenced_id),
            VarTypes::SLE_UINT32,
        ),
        sleg_sstr(
            b"text",
            text,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
    ]
}

/// The texts of a `StoryPageElement`.
#[expect(unsafe_code, reason = "the addresses of a live record's members")]
fn story_page_elements_texts() -> StagedTexts<StoryPageElement, 1> {
    // SAFETY: Each member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([|s| unsafe { &raw mut (*s).text }])
}

/// Original field order for `_story_page_elements_desc`.
static STORY_PAGE_ELEMENTS_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"sort_value"),
    slc_var(b"page"),
    slc_var(b"type"),
    slc_var(b"referenced_id"),
    slc_var(b"text"),
];

/// `StpeChunkHandler`.
pub(super) struct StpeChunkHandler;

/// The chunk of the story page elements.
pub(super) static STPE: StpeChunkHandler = StpeChunkHandler;

impl RustChunkHandler for StpeChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"STPE")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = story_page_elements_texts();
        let description = story_page_elements_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for s in STORY_PAGE_ELEMENT_POOL.iter() {
            set_array_index(u32::from(StoryPageElementRef(s).index().base()));
            texts.save(services, s, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "StoryPageElementID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = story_page_elements_texts();
        let description = story_page_elements_desc(texts.addresses());
        let slt = sl_compat_table_header(services, &description, &STORY_PAGE_ELEMENTS_SL_COMPAT)?;

        let mut max_sort_value = 0;
        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = STORY_PAGE_ELEMENT_POOL
                .allocate_at(
                    StoryPageElementID::from_base(index as u16),
                    StoryPageElement::new,
                )
                .map_err(corrupt)?;
            texts.load(services, s, &slt)?;
            max_sort_value = max_sort_value.max(StoryPageElementRef(s).sort_value());
        }
        /* Update the next sort value, so that the next
         * created page is shown after all existing pages.
         */
        set_story_page_element_next_sort_value(max_sort_value.wrapping_add(1));
        Ok(())
    }
}

/// `_story_pages_desc`, with the texts at the row's staging.
fn story_pages_desc([title]: [*mut Vec<u8>; 1]) -> [SaveLoad; 6] {
    [
        sle_condvar(
            b"sort_value",
            offset_of!(StoryPage, sort_value),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_185,
        ),
        sle_condvar(
            b"sort_value",
            offset_of!(StoryPage, sort_value),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_185,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(b"date", offset_of!(StoryPage, date), VarTypes::SLE_UINT32),
        sle_condvar(
            b"company",
            offset_of!(StoryPage, company),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U8),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_185,
        ),
        sle_condvar(
            b"company",
            offset_of!(StoryPage, company),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_185,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_sstr(
            b"title",
            title,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
        ),
    ]
}

/// The texts of a `StoryPage`.
#[expect(unsafe_code, reason = "the addresses of a live record's members")]
fn story_pages_texts() -> StagedTexts<StoryPage, 1> {
    // SAFETY: Each member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([|s| unsafe { &raw mut (*s).title }])
}

/// Original field order for `_story_pages_desc`.
static STORY_PAGES_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"sort_value"),
    slc_var(b"date"),
    slc_var(b"company"),
    slc_var(b"title"),
];

/// `StpaChunkHandler`.
pub(super) struct StpaChunkHandler;

/// The chunk of the story pages.
pub(super) static STPA: StpaChunkHandler = StpaChunkHandler;

impl RustChunkHandler for StpaChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"STPA")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = story_pages_texts();
        let description = story_pages_desc(texts.addresses());
        sl_table_header(services, &description)?;

        for s in STORY_PAGE_POOL.iter() {
            set_array_index(u32::from(StoryPageRef(s).index().base()));
            texts.save(services, s, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "StoryPageID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let texts = story_pages_texts();
        let description = story_pages_desc(texts.addresses());
        let slt = sl_compat_table_header(services, &description, &STORY_PAGES_SL_COMPAT)?;

        let mut max_sort_value = 0;
        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = STORY_PAGE_POOL
                .allocate_at(StoryPageID::from_base(index as u16), StoryPage::new)
                .map_err(corrupt)?;
            texts.load(services, s, &slt)?;
            max_sort_value = max_sort_value.max(StoryPageRef(s).sort_value());
        }
        /* Update the next sort value, so that the next
         * created page is shown after all existing pages.
         */
        set_story_page_next_sort_value(max_sort_value.wrapping_add(1));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
