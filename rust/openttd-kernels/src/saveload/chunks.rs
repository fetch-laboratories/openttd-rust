/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Chunk traversal from `saveload.cpp`: `SlLoadChunk`, `SlLoadCheckChunk`, `SlSaveChunk`,
//! `SlSaveChunks`, `SlFindChunkHandler`, `SlLoadChunks`, `SlLoadCheckChunks`,
//! `SlFixPointers` and `SlNullPointers`.
//!
//! The registry is the native `ChunkHandlers()` list, flattened once into [`Chunk`] records
//! that are never changed afterwards. Each `ChunkHandler` virtual runs in a named native
//! frame; no codec state is borrowed across it, since a handler reenters the codec and
//! `SlError` reenters [`null_pointers`].

use super::{
    ChunkType, NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction,
    SaveLoadVersion, Status, action, corrupt, iterate_array, native, not_reached, read_byte,
    read_size, read_uint16, read_uint32, set_version, shared, write_byte, write_simple_gamma,
    write_uint32,
};
use crate::debug::{Char, debug};
use crate::services_assert::native_assert;
use std::fmt;

/// The native `ChunkHandler`, reached only through the codec's chunk frames.
#[repr(C)]
pub struct ChunkHandler {
    _private: [u8; 0],
}

/// One registered chunk handler: `ChunkHandler::id`, `ChunkHandler::type` and the handler.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Chunk {
    /// Unique ID (4 letters).
    pub id: u32,
    /// Type of the chunk.
    pub chunk_type: ChunkType,
    /// The native handler.
    pub handler: *const ChunkHandler,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSaveLoadChunk" ["probe"] => Chunk { id, chunk_type => type, handler };
}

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
fn riff_length(
    services: &OpenTTDSaveLoadServices,
    m: u8,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    // Read length
    let mut len = (usize::from(read_byte(services)?) << 16) | (usize::from(m >> 4) << 24);
    len += usize::from(read_uint16(services)?);
    Ok(len)
}

/// Start a chunk whose type byte is `m`: set the block mode and read the table header
/// marker. Returns the block mode.
fn begin_load(
    services: &OpenTTDSaveLoadServices,
    m: u8,
) -> Result<ChunkType, OpenTTDRustSaveLoadStatus> {
    let block_mode = ChunkType(m & ChunkType::CH_TYPE_MASK);
    let expect_table_header = shared(|s| {
        s.block_mode = block_mode.0;
        s.obj_len = 0;
        s.expect_table_header = block_mode.is_table();
        s.expect_table_header
    });

    // The header should always be at the start. Read the length; the Load() should as first
    // action process the header.
    if expect_table_header && iterate_array(services)? != i32::MAX {
        return Err(corrupt("Table chunk without header"));
    }
    Ok(block_mode)
}

/// A `CH_RIFF` chunk ends at the length its header gives.
fn check_riff(chunk: &Chunk, len: usize, start_pos: usize) -> Status {
    if read_size() != start_pos.wrapping_add(len) {
        return Err(corrupt(crate::debug::format(format_args!(
            "Invalid chunk size in RIFF in {} - expected {}, got {}",
            Name(chunk.id),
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
pub(super) fn load_chunk(services: &OpenTTDSaveLoadServices, chunk: &Chunk) -> Status {
    let m = read_byte(services)?;
    match begin_load(services, m)? {
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.array_index = 0);
            native((services.chunk_load)(chunk.handler))?;
            check_array_end()?;
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            native((services.chunk_load)(chunk.handler))?;
            check_array_end()?;
        }
        ChunkType::CH_RIFF => {
            let len = riff_length(services, m)?;
            shared(|s| s.obj_len = len);
            let start_pos = read_size();
            native((services.chunk_load)(chunk.handler))?;
            check_riff(chunk, len, start_pos)?;
        }
        _ => return Err(corrupt("Invalid chunk type")),
    }

    check_table_header()
}

/// `SlLoadCheckChunk`: load a chunk of data for checking savegames.
fn load_check_chunk(services: &OpenTTDSaveLoadServices, chunk: &Chunk) -> Status {
    let m = read_byte(services)?;
    match begin_load(services, m)? {
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.array_index = 0);
            native((services.chunk_load_check)(chunk.handler, 0))?;
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            native((services.chunk_load_check)(chunk.handler, 0))?;
        }
        ChunkType::CH_RIFF => {
            let len = riff_length(services, m)?;
            shared(|s| s.obj_len = len);
            let start_pos = read_size();
            native((services.chunk_load_check)(chunk.handler, len))?;
            check_riff(chunk, len, start_pos)?;
        }
        _ => return Err(corrupt("Invalid chunk type")),
    }

    check_table_header()
}

/// `SlSaveChunk`: save a chunk of data (eg. vehicles, stations, etc.). Each chunk is prefixed
/// by an ID identifying it, followed by data, and terminator where appropriate.
pub(super) fn save_chunk(services: &OpenTTDSaveLoadServices, chunk: &Chunk) -> Status {
    if chunk.chunk_type == ChunkType::CH_READONLY {
        return Ok(());
    }

    write_uint32(chunk.id);
    debug!(sl, 2, "Saving chunk {}", Name(chunk.id));

    let block_mode = chunk.chunk_type;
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
        ChunkType::CH_RIFF => native((services.chunk_save)(chunk.handler))?,
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.last_array_index = 0);
            write_byte(block_mode.0);
            native((services.chunk_save)(chunk.handler))?;
            write_simple_gamma(0); // Terminate arrays
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            write_byte(block_mode.0);
            native((services.chunk_save)(chunk.handler))?;
            write_simple_gamma(0); // Terminate arrays
        }
        _ => not_reached(services),
    }

    check_table_header()
}

/// `SlSaveChunks`: save all chunks.
pub(super) fn save_chunks(services: &OpenTTDSaveLoadServices, chunks: &[Chunk]) -> Status {
    for chunk in chunks {
        save_chunk(services, chunk)?;
    }

    // Terminator
    write_uint32(0);
    Ok(())
}

/// `SlFindChunkHandler`: find the `ChunkHandler` that will be used for processing the found
/// chunk in the savegame or in memory.
fn find_chunk_handler(chunks: &[Chunk], id: u32) -> Option<&Chunk> {
    chunks.iter().find(|chunk| chunk.id == id)
}

/// The loop of `SlLoadChunks` and `SlLoadCheckChunks`, loading each chunk with `load`.
fn load_each(
    services: &OpenTTDSaveLoadServices,
    chunks: &[Chunk],
    load: fn(&OpenTTDSaveLoadServices, &Chunk) -> Status,
) -> Status {
    let mut id = read_uint32(services)?;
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

        let Some(chunk) = find_chunk_handler(chunks, id) else {
            return Err(corrupt("Unknown chunk type"));
        };
        load(services, chunk)?;
        id = read_uint32(services)?;
    }
    Ok(())
}

/// `SlLoadChunks`: load all chunks.
pub(super) fn load_chunks(services: &OpenTTDSaveLoadServices, chunks: &[Chunk]) -> Status {
    load_each(services, chunks, load_chunk)
}

/// `SlLoadCheckChunks`: load all chunks for savegame checking.
pub(super) fn load_check_chunks(services: &OpenTTDSaveLoadServices, chunks: &[Chunk]) -> Status {
    load_each(services, chunks, load_check_chunk)
}

/// `SlFixPointers`: fix all pointers (convert index -> pointer).
pub(super) fn fix_pointers(services: &OpenTTDSaveLoadServices, chunks: &[Chunk]) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_PTRS.0);

    for chunk in chunks {
        debug!(sl, 3, "Fixing pointers for {}", Name(chunk.id));
        native((services.chunk_fix_pointers)(chunk.handler))?;
    }

    native_assert!(action() == SaveLoadAction::SLA_PTRS);
    Ok(())
}

/// `SlNullPointers`: null all pointers (convert index -> nullptr).
pub(super) fn null_pointers(services: &OpenTTDSaveLoadServices, chunks: &[Chunk]) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_NULL.0);

    // We don't want any savegame conversion code to run during NULLing; especially those
    // that try to get pointers from other pools.
    set_version(SaveLoadVersion::SAVEGAME_VERSION);

    for chunk in chunks {
        debug!(sl, 3, "Nulling pointers for {}", Name(chunk.id));
        native((services.chunk_fix_pointers)(chunk.handler))?;
    }

    native_assert!(action() == SaveLoadAction::SLA_NULL);
    Ok(())
}
