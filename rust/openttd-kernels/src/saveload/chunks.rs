/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Chunk traversal from `saveload.cpp`: `SlLoadChunk`, `SlLoadCheckChunk`, `SlSaveChunk`,
//! `SlSaveChunks`, `SlFindChunkHandler`, `SlLoadChunks`, `SlLoadCheckChunks`,
//! `SlFixPointers` and `SlNullPointers`, the default `ChunkHandler::LoadCheck`, and the
//! registry they walk.
//!
//! The registry is [`CHUNK_HANDLERS`], every chunk in the original's order. No codec state is
//! borrowed across a handler, which reenters the codec, and `SlError` reenters
//! [`null_pointers`].

#![deny(unsafe_code)]
use super::{
    ChunkType, NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction,
    SaveLoadVersion, Status, action, block_mode, corrupt, header, iterate_array, not_reached,
    read_byte, read_size, read_uint16, read_uint32, set_version, shared, skip_array, skip_bytes,
    write_byte, write_simple_gamma, write_uint32,
};
use crate::debug::{Char, debug};
use crate::services_assert::native_assert;
use std::fmt;

/// A chunk handler written in Rust: `ChunkHandler` and its virtuals.
pub(super) trait RustChunkHandler: Sync {
    /// Unique ID (4 letters).
    fn id(&self) -> u32;

    /// Type of the chunk.
    fn r#type(&self) -> ChunkType;

    /// Save the chunk. Must be overridden, unless Chunk type is `CH_READONLY`.
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        not_reached(services)
    }

    /// Load the chunk.
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status;

    /// Fix the pointers. Pointers are saved using the index of the pointed object. On load,
    /// pointers are filled with indices and need to be fixed to point to the real object.
    /// Must be overridden if the chunk saves any pointer.
    fn fix_pointers(&self, _services: &OpenTTDSaveLoadServices) -> Status {
        Ok(())
    }

    /// Load the chunk for game preview. Default implementation just skips the data; `len` is
    /// the number of bytes to skip.
    fn load_check(&self, services: &OpenTTDSaveLoadServices, len: usize) -> Status {
        default_load_check(services, len)
    }
}

/// The ID and type of a [`RustChunkHandler`], which the original passes to `ChunkHandler`'s
/// constructor: `chunk!(b"DEPT", CH_TABLE);`.
macro_rules! chunk {
    ($id:literal, $type:ident) => {
        $crate::saveload::chunks::chunk!(@ *$id, $type);
    };
    ($id:expr, $type:ident) => {
        $crate::saveload::chunks::chunk!(@ $id, $type);
    };
    (@ $id:expr, $type:ident) => {
        fn id(&self) -> u32 {
            u32::from_be_bytes($id)
        }

        fn r#type(&self) -> $crate::saveload::ChunkType {
            $crate::saveload::ChunkType::$type
        }
    };
}
pub(super) use chunk;

/// The default `ChunkHandler::LoadCheck`: skip the chunk's data.
pub(super) fn default_load_check(services: &OpenTTDSaveLoadServices, len: usize) -> Status {
    match block_mode() {
        ChunkType::CH_TABLE | ChunkType::CH_SPARSE_TABLE => {
            header::skip_table_header(services)?;
            skip_array()
        }
        ChunkType::CH_ARRAY | ChunkType::CH_SPARSE_ARRAY => skip_array(),
        ChunkType::CH_RIFF => skip_bytes(len),
        _ => not_reached(services),
    }
}

/// The number of registered chunks.
const CHUNK_COUNT: usize = 71;

/// List of all chunks in a savegame: the original's tables in order, and within each table
/// its chunks in order.
static CHUNK_HANDLERS: [&dyn RustChunkHandler; CHUNK_COUNT] = [
    // _gamelog_chunk_handlers
    &super::gamelog_sl::GLOG,
    // _map_chunk_handlers
    &super::map_sl::MAPS,
    &super::map_sl::MAPT,
    &super::map_sl::MAPH,
    &super::map_sl::MAPO,
    &super::map_sl::MAP2,
    &super::map_sl::M3LO,
    &super::map_sl::M3HI,
    &super::map_sl::MAP5,
    &super::map_sl::MAPE,
    &super::map_sl::MAP7,
    &super::map_sl::MAP8,
    // _misc_chunk_handlers
    &super::misc_sl::DATE,
    &super::misc_sl::VIEW,
    // _name_chunk_handlers
    &super::strings_sl::NAME,
    // _cheat_chunk_handlers
    &super::cheat_sl::CHTS,
    // _setting_chunk_handlers
    &super::settings_sl::OPTS,
    &super::settings_sl::PATS,
    // _veh_chunk_handlers
    &super::vehicle_sl::VEHS,
    // _waypoint_chunk_handlers
    &super::waypoint_sl::CHKP,
    // _depot_chunk_handlers
    &super::depot_sl::DEPT,
    // _order_chunk_handlers
    &super::order_sl::BKOR,
    &super::order_sl::ORDR,
    &super::order_sl::ORDL,
    // _industry_chunk_handlers
    &super::industry_sl::INDY,
    &super::industry_sl::IIDS,
    &super::industry_sl::TIDS,
    &super::industry_sl::IBLD,
    &super::industry_sl::ITBL,
    // _economy_chunk_handlers
    &super::economy_sl::CAPY,
    &super::economy_sl::PRIC,
    &super::economy_sl::CAPR,
    &super::economy_sl::ECMY,
    // _subsidy_chunk_handlers
    &super::subsidy_sl::SUBS,
    // _cargomonitor_chunk_handlers
    &super::cargomonitor_sl::CMDL,
    &super::cargomonitor_sl::CMPU,
    // _goal_chunk_handlers
    &super::goal_sl::GOAL,
    // _story_page_chunk_handlers
    &super::story_sl::STPE,
    &super::story_sl::STPA,
    // _league_chunk_handlers
    &super::league_sl::LEAE,
    &super::league_sl::LEAT,
    // _engine_chunk_handlers
    &super::engine_sl::EIDS,
    &super::engine_sl::ENGN,
    &super::engine_sl::ENGS,
    // _town_chunk_handlers
    &super::town_sl::HIDS,
    &super::town_sl::CITY,
    // _sign_chunk_handlers
    &super::signs_sl::SIGN,
    // _station_chunk_handlers
    &super::station_sl::STNS,
    &super::station_sl::STNN,
    &super::station_sl::ROAD,
    // _company_chunk_handlers
    &super::company_sl::PLYR,
    // _ai_chunk_handlers
    &super::ai_sl::AIPL,
    // _game_chunk_handlers
    &super::game_sl::GSTR,
    &super::game_sl::GSDT,
    // _animated_tile_chunk_handlers
    &super::animated_tile_sl::ANIT,
    // _newgrf_chunk_handlers
    &super::newgrf_sl::NGRF,
    // _group_chunk_handlers
    &super::group_sl::GRPS,
    // _cargopacket_chunk_handlers
    &super::cargopacket_sl::CAPA,
    // _autoreplace_chunk_handlers
    &super::autoreplace_sl::ERNW,
    // _labelmaps_chunk_handlers
    &super::labelmaps_sl::RAIL,
    &super::labelmaps_sl::ROTT,
    // _linkgraph_chunk_handlers
    &super::linkgraph_sl::LGRP,
    &super::linkgraph_sl::LGRJ,
    &super::linkgraph_sl::LGRS,
    // _airport_chunk_handlers
    &super::airport_sl::ATID,
    &super::airport_sl::APID,
    // _object_chunk_handlers
    &super::object_sl::OBID,
    &super::object_sl::OBJS,
    // _persistent_storage_chunk_handlers
    &super::storage_sl::PSAC,
    // _water_region_chunk_handlers
    &super::water_regions_sl::WRGN,
    // _randomizer_chunk_handlers
    &super::randomizer_sl::SRND,
];

/// `ChunkHandler::GetName`: the four letters of a chunk ID, each converted to `char`.
struct Name(u32);
impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for shift in [24, 16, 8, 0] {
            fmt::Display::fmt(&Char((self.0 >> shift) as u8), f)?;
        }
        Ok(())
    }
}

/// The `CH_RIFF` length after the chunk type `m`: the lower 24 bits follow the type byte,
/// and the type's upper 4 bits are bits 24:27.
fn riff_length(m: u8) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    // Read length
    let mut len = (usize::from(read_byte()?) << 16) | (usize::from(m >> 4) << 24);
    len += usize::from(read_uint16()?);
    Ok(len)
}

/// Start a chunk whose type byte is `m`: set the block mode and read the table header
/// marker. Returns the block mode.
fn begin_load(m: u8) -> Result<ChunkType, OpenTTDRustSaveLoadStatus> {
    let block_mode = ChunkType(m & ChunkType::CH_TYPE_MASK);
    let expect_table_header = shared(|s| {
        s.block_mode = block_mode.0;
        s.obj_len = 0;
        s.expect_table_header = block_mode.is_table();
        s.expect_table_header
    });

    // The header should always be at the start. Read the length; the Load() should as first
    // action process the header.
    if expect_table_header && iterate_array()? != i32::MAX {
        return Err(corrupt("Table chunk without header"));
    }
    Ok(block_mode)
}

/// A `CH_RIFF` chunk ends at the length its header gives.
fn check_riff(chunk: &dyn RustChunkHandler, len: usize, start_pos: usize) -> Status {
    if read_size() != start_pos.wrapping_add(len) {
        return Err(corrupt(crate::debug::format(format_args!(
            "Invalid chunk size in RIFF in {} - expected {}, got {}",
            Name(chunk.id()),
            len,
            read_size().wrapping_sub(start_pos)
        ))));
    }
    Ok(())
}

/// The array of a chunk has ended at its terminator.
fn check_array_end() -> Status {
    if shared(|s| s.next_offs) != 0 {
        return Err(corrupt("Invalid array length"));
    }
    Ok(())
}

/// A table chunk has processed its header.
fn check_table_header() -> Status {
    if shared(|s| s.expect_table_header) {
        return Err(corrupt("Table chunk without header"));
    }
    Ok(())
}

/// `SlLoadChunk`: load a chunk of data (eg vehicles, stations, etc.).
pub(super) fn load_chunk(
    services: &OpenTTDSaveLoadServices,
    chunk: &dyn RustChunkHandler,
) -> Status {
    let m = read_byte()?;
    match begin_load(m)? {
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.array_index = 0);
            chunk.load(services)?;
            check_array_end()?;
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            chunk.load(services)?;
            check_array_end()?;
        }
        ChunkType::CH_RIFF => {
            let len = riff_length(m)?;
            shared(|s| s.obj_len = len);
            let start_pos = read_size();
            chunk.load(services)?;
            check_riff(chunk, len, start_pos)?;
        }
        _ => return Err(corrupt("Invalid chunk type")),
    }

    check_table_header()
}

/// `SlLoadCheckChunk`: load a chunk of data for checking savegames.
pub(super) fn load_check_chunk(
    services: &OpenTTDSaveLoadServices,
    chunk: &dyn RustChunkHandler,
) -> Status {
    let m = read_byte()?;
    match begin_load(m)? {
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.array_index = 0);
            chunk.load_check(services, 0)?;
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            chunk.load_check(services, 0)?;
        }
        ChunkType::CH_RIFF => {
            let len = riff_length(m)?;
            shared(|s| s.obj_len = len);
            let start_pos = read_size();
            chunk.load_check(services, len)?;
            check_riff(chunk, len, start_pos)?;
        }
        _ => return Err(corrupt("Invalid chunk type")),
    }

    check_table_header()
}

/// `SlSaveChunk`: save a chunk of data (eg. vehicles, stations, etc.). Each chunk is prefixed
/// by an ID identifying it, followed by data, and terminator where appropriate.
pub(super) fn save_chunk(
    services: &OpenTTDSaveLoadServices,
    chunk: &dyn RustChunkHandler,
) -> Status {
    if chunk.r#type() == ChunkType::CH_READONLY {
        return Ok(());
    }

    write_uint32(chunk.id());
    debug!(sl, 2, "Saving chunk {}", Name(chunk.id()));

    let block_mode = chunk.r#type();
    shared(|s| {
        s.block_mode = block_mode.0;
        s.expect_table_header = block_mode.is_table();
        s.need_length = if s.expect_table_header || block_mode == ChunkType::CH_RIFF {
            NeedLength::NL_WANTLENGTH.0
        } else {
            NeedLength::NL_NONE.0
        };
    });

    match block_mode {
        ChunkType::CH_RIFF => chunk.save(services)?,
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.last_array_index = 0);
            write_byte(block_mode.0);
            chunk.save(services)?;
            write_simple_gamma(0); // Terminate arrays
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            write_byte(block_mode.0);
            chunk.save(services)?;
            write_simple_gamma(0); // Terminate arrays
        }
        _ => not_reached(services),
    }

    check_table_header()
}

/// `ChunkHandlers()`.
fn chunk_handlers() -> &'static [&'static dyn RustChunkHandler] {
    #[cfg(test)]
    if testing::EMPTY.get() {
        return &[];
    }
    /* These define the chunks */
    &CHUNK_HANDLERS
}

/// `SlSaveChunks`: save all chunks.
pub(super) fn save_chunks(services: &OpenTTDSaveLoadServices) -> Status {
    for chunk in chunk_handlers() {
        save_chunk(services, *chunk)?;
    }

    // Terminator
    write_uint32(0);
    Ok(())
}

/// `SlFindChunkHandler`: find the `ChunkHandler` that will be used for processing the found
/// chunk in the savegame or in memory.
pub(super) fn find_chunk_handler(id: u32) -> Option<&'static dyn RustChunkHandler> {
    CHUNK_HANDLERS
        .iter()
        .copied()
        .find(|chunk| chunk.id() == id)
}

/// The loop of `SlLoadChunks` and `SlLoadCheckChunks`, loading each chunk with `load`.
fn load_each(
    services: &OpenTTDSaveLoadServices,
    load: fn(&OpenTTDSaveLoadServices, &dyn RustChunkHandler) -> Status,
) -> Status {
    let mut id = read_uint32()?;
    while id != 0 {
        debug!(
            sl,
            2,
            "Loading chunk {}{}{}{}",
            Char((id >> 24) as u8),
            Char((id >> 16) as u8),
            Char((id >> 8) as u8),
            Char(id as u8)
        );

        let Some(chunk) = find_chunk_handler(id) else {
            return Err(corrupt("Unknown chunk type"));
        };
        load(services, chunk)?;
        id = read_uint32()?;
    }
    Ok(())
}

/// `SlLoadChunks`: load all chunks.
pub(super) fn load_chunks(services: &OpenTTDSaveLoadServices) -> Status {
    load_each(services, load_chunk)
}

/// `SlLoadCheckChunks`: load all chunks for savegame checking.
pub(super) fn load_check_chunks(services: &OpenTTDSaveLoadServices) -> Status {
    load_each(services, load_check_chunk)
}

/// `SlFixPointers`: fix all pointers (convert index -> pointer).
pub(super) fn fix_pointers(services: &OpenTTDSaveLoadServices) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_PTRS.0);

    for chunk in CHUNK_HANDLERS {
        debug!(sl, 3, "Fixing pointers for {}", Name(chunk.id()));
        chunk.fix_pointers(services)?;
    }

    native_assert!(action() == SaveLoadAction::SLA_PTRS);
    Ok(())
}

/// `SlNullPointers`: null all pointers (convert index -> nullptr).
pub(super) fn null_pointers(services: &OpenTTDSaveLoadServices) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_NULL.0);

    // We don't want any savegame conversion code to run during NULLing; especially those
    // that try to get pointers from other pools.
    set_version(SaveLoadVersion::SAVEGAME_VERSION);

    for chunk in CHUNK_HANDLERS {
        debug!(sl, 3, "Nulling pointers for {}", Name(chunk.id()));
        chunk.fix_pointers(services)?;
    }

    native_assert!(action() == SaveLoadAction::SLA_NULL);
    Ok(())
}

/// What the tests of the callers set.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::Cell;

    thread_local! {
        pub(super) static EMPTY: Cell<bool> = const { Cell::new(false) };
    }

    /// Have this thread save games without a chunk, for a test that has no whole game.
    pub(crate) fn save_no_chunks() {
        EMPTY.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_HANDLERS, find_chunk_handler};

    /// Each ID is registered once, so a load finds every chunk that a save writes.
    #[test]
    fn each_chunk_is_registered_once() {
        let mut ids = std::collections::HashSet::new();
        for chunk in CHUNK_HANDLERS {
            assert!(ids.insert(chunk.id()), "{}", super::Name(chunk.id()));
            assert!(find_chunk_handler(chunk.id()).is_some());
        }
    }
}
