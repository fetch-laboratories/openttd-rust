/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Chunk traversal from `saveload.cpp`: `SlLoadChunk`, `SlLoadCheckChunk`, `SlSaveChunk`,
//! `SlSaveChunks`, `SlFindChunkHandler`, `SlLoadChunks`, `SlLoadCheckChunks`,
//! `SlFixPointers` and `SlNullPointers`, the default `ChunkHandler::LoadCheck`, and the
//! registry they walk.
//!
//! The registry is [`CHUNK_HANDLERS`], every chunk in the original's order: a Rust handler,
//! or the ID of a native one. The native handlers are the records `ChunkHandlers()` fills,
//! which live unchanged for the process; each native entry is resolved to its record once,
//! when the registry is first used, as the original builds its vector once. A native entry
//! with no record is left out of every walk, and a record with no entry is found by no
//! lookup; `src/tests/session.cpp` holds the two to one another. Each native
//! `ChunkHandler` virtual runs in a named native frame; no codec state is borrowed across
//! it, since a handler reenters the codec and `SlError` reenters [`null_pointers`]. A Rust
//! handler runs in no native frame and returns the codec's status.

#![deny(unsafe_code)]
use super::{
    ChunkType, NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction,
    SaveLoadVersion, Status, action, block_mode, corrupt, header, iterate_array, native,
    not_reached, read_byte, read_size, read_uint16, read_uint32, set_version, shared, skip_array,
    skip_bytes, write_byte, write_simple_gamma, write_uint32,
};
use crate::debug::{Char, debug};
use crate::game_state::GameState;
use crate::services_assert::native_assert;
use std::fmt;

/// The native `ChunkHandler`, reached only through the codec's chunk frames.
#[repr(C)]
pub struct ChunkHandler {
    _private: [u8; 0],
}

/// One registered native chunk handler: `ChunkHandler::id`, `ChunkHandler::type`, whether it
/// overrides `LoadCheck`, and the handler.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Chunk {
    /// Unique ID (4 letters).
    pub id: u32,
    /// Type of the chunk.
    pub r#type: ChunkType,
    /// The handler overrides `ChunkHandler::LoadCheck`.
    pub load_check: bool,
    /// The native handler.
    pub handler: *const ChunkHandler,
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSaveLoadChunk" ["probe"] => Chunk { id, r#type => type, load_check, handler };
}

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
            skip_array(services)
        }
        ChunkType::CH_ARRAY | ChunkType::CH_SPARSE_ARRAY => skip_array(services),
        ChunkType::CH_RIFF => skip_bytes(services, len),
        _ => not_reached(services),
    }
}

/// An entry of the registry.
enum Entry {
    /// A handler written in Rust.
    Rust(&'static dyn RustChunkHandler),
    /// The ID of a native handler, one of the records `ChunkHandlers()` fills.
    Native(u32),
}

/// A native entry for the four letters of `id`.
const fn native_entry(id: [u8; 4]) -> Entry {
    Entry::Native(u32::from_be_bytes(id))
}

/// The number of registered chunks.
const CHUNK_COUNT: usize = 71;

/// List of all chunks in a savegame: the original's tables in order, and within each table
/// its chunks in order.
static CHUNK_HANDLERS: [Entry; CHUNK_COUNT] = [
    // _gamelog_chunk_handlers
    Entry::Rust(&super::gamelog_sl::GLOG),
    // _map_chunk_handlers
    Entry::Rust(&super::map_sl::MAPS),
    Entry::Rust(&super::map_sl::MAPT),
    Entry::Rust(&super::map_sl::MAPH),
    Entry::Rust(&super::map_sl::MAPO),
    Entry::Rust(&super::map_sl::MAP2),
    Entry::Rust(&super::map_sl::M3LO),
    Entry::Rust(&super::map_sl::M3HI),
    Entry::Rust(&super::map_sl::MAP5),
    Entry::Rust(&super::map_sl::MAPE),
    Entry::Rust(&super::map_sl::MAP7),
    Entry::Rust(&super::map_sl::MAP8),
    // _misc_chunk_handlers
    Entry::Rust(&super::misc_sl::DATE),
    Entry::Rust(&super::misc_sl::VIEW),
    // _name_chunk_handlers
    Entry::Rust(&super::strings_sl::NAME),
    // _cheat_chunk_handlers
    Entry::Rust(&super::cheat_sl::CHTS),
    // _setting_chunk_handlers
    native_entry(*b"OPTS"),
    native_entry(*b"PATS"),
    // _veh_chunk_handlers
    Entry::Rust(&super::vehicle_sl::VEHS),
    // _waypoint_chunk_handlers
    Entry::Rust(&super::waypoint_sl::CHKP),
    // _depot_chunk_handlers
    Entry::Rust(&super::depot_sl::DEPT),
    // _order_chunk_handlers
    Entry::Rust(&super::order_sl::BKOR),
    Entry::Rust(&super::order_sl::ORDR),
    Entry::Rust(&super::order_sl::ORDL),
    // _industry_chunk_handlers
    Entry::Rust(&super::industry_sl::INDY),
    Entry::Rust(&super::industry_sl::IIDS),
    Entry::Rust(&super::industry_sl::TIDS),
    Entry::Rust(&super::industry_sl::IBLD),
    Entry::Rust(&super::industry_sl::ITBL),
    // _economy_chunk_handlers
    Entry::Rust(&super::economy_sl::CAPY),
    Entry::Rust(&super::economy_sl::PRIC),
    Entry::Rust(&super::economy_sl::CAPR),
    Entry::Rust(&super::economy_sl::ECMY),
    // _subsidy_chunk_handlers
    Entry::Rust(&super::subsidy_sl::SUBS),
    // _cargomonitor_chunk_handlers
    Entry::Rust(&super::cargomonitor_sl::CMDL),
    Entry::Rust(&super::cargomonitor_sl::CMPU),
    // _goal_chunk_handlers
    Entry::Rust(&super::goal_sl::GOAL),
    // _story_page_chunk_handlers
    Entry::Rust(&super::story_sl::STPE),
    Entry::Rust(&super::story_sl::STPA),
    // _league_chunk_handlers
    Entry::Rust(&super::league_sl::LEAE),
    Entry::Rust(&super::league_sl::LEAT),
    // _engine_chunk_handlers
    Entry::Rust(&super::engine_sl::EIDS),
    Entry::Rust(&super::engine_sl::ENGN),
    Entry::Rust(&super::engine_sl::ENGS),
    // _town_chunk_handlers
    Entry::Rust(&super::town_sl::HIDS),
    Entry::Rust(&super::town_sl::CITY),
    // _sign_chunk_handlers
    Entry::Rust(&super::signs_sl::SIGN),
    // _station_chunk_handlers
    Entry::Rust(&super::station_sl::STNS),
    Entry::Rust(&super::station_sl::STNN),
    Entry::Rust(&super::station_sl::ROAD),
    // _company_chunk_handlers
    Entry::Rust(&super::company_sl::PLYR),
    // _ai_chunk_handlers
    Entry::Rust(&super::ai_sl::AIPL),
    // _game_chunk_handlers
    Entry::Rust(&super::game_sl::GSTR),
    Entry::Rust(&super::game_sl::GSDT),
    // _animated_tile_chunk_handlers
    Entry::Rust(&super::animated_tile_sl::ANIT),
    // _newgrf_chunk_handlers
    Entry::Rust(&super::newgrf_sl::NGRF),
    // _group_chunk_handlers
    Entry::Rust(&super::group_sl::GRPS),
    // _cargopacket_chunk_handlers
    Entry::Rust(&super::cargopacket_sl::CAPA),
    // _autoreplace_chunk_handlers
    Entry::Rust(&super::autoreplace_sl::ERNW),
    // _labelmaps_chunk_handlers
    Entry::Rust(&super::labelmaps_sl::RAIL),
    Entry::Rust(&super::labelmaps_sl::ROTT),
    // _linkgraph_chunk_handlers
    Entry::Rust(&super::linkgraph_sl::LGRP),
    Entry::Rust(&super::linkgraph_sl::LGRJ),
    Entry::Rust(&super::linkgraph_sl::LGRS),
    // _airport_chunk_handlers
    Entry::Rust(&super::airport_sl::ATID),
    Entry::Rust(&super::airport_sl::APID),
    // _object_chunk_handlers
    Entry::Rust(&super::object_sl::OBID),
    Entry::Rust(&super::object_sl::OBJS),
    // _persistent_storage_chunk_handlers
    Entry::Rust(&super::storage_sl::PSAC),
    // _water_region_chunk_handlers
    Entry::Rust(&super::water_regions_sl::WRGN),
    // _randomizer_chunk_handlers
    Entry::Rust(&super::randomizer_sl::SRND),
];

/// No record for a native entry.
const UNRESOLVED: u16 = u16::MAX;

/// The index of each native entry's record, set when the registry is first used.
static RESOLVED: GameState<Option<[u16; CHUNK_COUNT]>> = GameState::new(None);

/// A registered chunk handler.
#[derive(Clone, Copy)]
pub(super) enum Registered<'a> {
    Rust(&'static dyn RustChunkHandler),
    Native(&'a Chunk),
}

impl Registered<'_> {
    /// `ChunkHandler::id`.
    fn id(self) -> u32 {
        match self {
            Self::Rust(handler) => handler.id(),
            Self::Native(chunk) => chunk.id,
        }
    }

    /// `ChunkHandler::type`.
    fn r#type(self) -> ChunkType {
        match self {
            Self::Rust(handler) => handler.r#type(),
            Self::Native(chunk) => chunk.r#type,
        }
    }

    /// `ChunkHandler::Load`.
    fn load(self, services: &OpenTTDSaveLoadServices) -> Status {
        match self {
            Self::Rust(handler) => handler.load(services),
            Self::Native(chunk) => native((services.chunk_load)(chunk.handler)),
        }
    }

    /// `ChunkHandler::LoadCheck(len)`: a native handler's override in its frame, else the
    /// default.
    fn load_check(self, services: &OpenTTDSaveLoadServices, len: usize) -> Status {
        match self {
            Self::Rust(handler) => handler.load_check(services, len),
            Self::Native(chunk) if chunk.load_check => {
                native((services.chunk_load_check)(chunk.handler, len))
            }
            Self::Native(_) => default_load_check(services, len),
        }
    }

    /// `ChunkHandler::Save`.
    fn save(self, services: &OpenTTDSaveLoadServices) -> Status {
        match self {
            Self::Rust(handler) => handler.save(services),
            Self::Native(chunk) => native((services.chunk_save)(chunk.handler)),
        }
    }

    /// `ChunkHandler::FixPointers`.
    fn fix_pointers(self, services: &OpenTTDSaveLoadServices) -> Status {
        match self {
            Self::Rust(handler) => handler.fix_pointers(services),
            Self::Native(chunk) => native((services.chunk_fix_pointers)(chunk.handler)),
        }
    }
}

/// The index of each native entry's record in `records`.
fn resolve(records: &[Chunk]) -> [u16; CHUNK_COUNT] {
    let mut resolved = [UNRESOLVED; CHUNK_COUNT];
    for (slot, entry) in resolved.iter_mut().zip(&CHUNK_HANDLERS) {
        if let Entry::Native(id) = *entry
            && let Some(index) = records.iter().position(|record| record.id == id)
        {
            *slot = index as u16;
        }
    }
    resolved
}

/// The registered chunk handlers in order, over the native `records`.
#[allow(
    unsafe_code,
    reason = "the process-wide resolution, set once under the codec's serialization"
)]
pub(super) fn registry(records: &[Chunk]) -> impl Iterator<Item = Registered<'_>> {
    // SAFETY: Save, load and their error paths are serialized, and the borrow ends here.
    let resolved = *unsafe { &mut *RESOLVED.get() }.get_or_insert_with(|| resolve(records));
    CHUNK_HANDLERS
        .iter()
        .zip(resolved)
        .filter_map(move |(entry, index)| match *entry {
            Entry::Rust(handler) => Some(Registered::Rust(handler)),
            Entry::Native(_) if index == UNRESOLVED => None,
            Entry::Native(_) => Some(Registered::Native(&records[usize::from(index)])),
        })
}

/// The ID of the registry's entry `index` and whether it is native; ID 0 past its end.
pub(super) fn entry(index: usize) -> (u32, bool) {
    match CHUNK_HANDLERS.get(index) {
        Some(Entry::Rust(handler)) => (handler.id(), false),
        Some(Entry::Native(id)) => (*id, true),
        None => (0, false),
    }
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
fn check_riff(chunk: Registered<'_>, len: usize, start_pos: usize) -> Status {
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
pub(super) fn load_chunk(services: &OpenTTDSaveLoadServices, chunk: Registered<'_>) -> Status {
    let m = read_byte(services)?;
    match begin_load(services, m)? {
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
            let len = riff_length(services, m)?;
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
    chunk: Registered<'_>,
) -> Status {
    let m = read_byte(services)?;
    match begin_load(services, m)? {
        ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
            shared(|s| s.array_index = 0);
            chunk.load_check(services, 0)?;
        }
        ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
            chunk.load_check(services, 0)?;
        }
        ChunkType::CH_RIFF => {
            let len = riff_length(services, m)?;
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
pub(super) fn save_chunk(services: &OpenTTDSaveLoadServices, chunk: Registered<'_>) -> Status {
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

/// `SlSaveChunks`: save all chunks.
pub(super) fn save_chunks(services: &OpenTTDSaveLoadServices, records: &[Chunk]) -> Status {
    for chunk in registry(records) {
        save_chunk(services, chunk)?;
    }

    // Terminator
    write_uint32(0);
    Ok(())
}

/// `SlFindChunkHandler`: find the `ChunkHandler` that will be used for processing the found
/// chunk in the savegame or in memory.
pub(super) fn find_chunk_handler(records: &[Chunk], id: u32) -> Option<Registered<'_>> {
    registry(records).find(|chunk| chunk.id() == id)
}

/// The loop of `SlLoadChunks` and `SlLoadCheckChunks`, loading each chunk with `load`.
fn load_each(
    services: &OpenTTDSaveLoadServices,
    records: &[Chunk],
    load: fn(&OpenTTDSaveLoadServices, Registered<'_>) -> Status,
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

        let Some(chunk) = find_chunk_handler(records, id) else {
            return Err(corrupt("Unknown chunk type"));
        };
        load(services, chunk)?;
        id = read_uint32(services)?;
    }
    Ok(())
}

/// `SlLoadChunks`: load all chunks.
pub(super) fn load_chunks(services: &OpenTTDSaveLoadServices, records: &[Chunk]) -> Status {
    load_each(services, records, load_chunk)
}

/// `SlLoadCheckChunks`: load all chunks for savegame checking.
pub(super) fn load_check_chunks(services: &OpenTTDSaveLoadServices, records: &[Chunk]) -> Status {
    load_each(services, records, load_check_chunk)
}

/// `SlFixPointers`: fix all pointers (convert index -> pointer).
pub(super) fn fix_pointers(services: &OpenTTDSaveLoadServices, records: &[Chunk]) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_PTRS.0);

    for chunk in registry(records) {
        debug!(sl, 3, "Fixing pointers for {}", Name(chunk.id()));
        chunk.fix_pointers(services)?;
    }

    native_assert!(action() == SaveLoadAction::SLA_PTRS);
    Ok(())
}

/// `SlNullPointers`: null all pointers (convert index -> nullptr).
pub(super) fn null_pointers(services: &OpenTTDSaveLoadServices, records: &[Chunk]) -> Status {
    shared(|s| s.action = SaveLoadAction::SLA_NULL.0);

    // We don't want any savegame conversion code to run during NULLing; especially those
    // that try to get pointers from other pools.
    set_version(SaveLoadVersion::SAVEGAME_VERSION);

    for chunk in registry(records) {
        debug!(sl, 3, "Nulling pointers for {}", Name(chunk.id()));
        chunk.fix_pointers(services)?;
    }

    native_assert!(action() == SaveLoadAction::SLA_NULL);
    Ok(())
}
