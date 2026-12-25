/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The reader of TTO, TTD and `TTDPatch` savegames, from `oldloader.cpp`: the run-length
//! decoding of the file, the walk over an `OldChunks` table, the header's type and name, and
//! the load that dispatches to the game's main procedure.
//!
//! One [`LoadgameState`] lives on the stack of [`load_old_save_game`] for the whole load, and
//! each procedure reaches it through a [`State`], by loads and stores of one member, with no
//! reference held across a call. The service table and the file the native facade opened outlive
//! the load, and the globals an [`OldChunks`] table addresses live for the process.
//!
//! Where the original throws, a procedure returns [`Threw`], which the load itself discards, as
//! the original's `catch (...)` does. It is not the `false` a procedure may return: only that one
//! prints `Loading failed`.

use super::SavegameType;
use super::misc_sl::DateAddresses;
use super::oldloader_sl::{load_ttd_main, load_tto_main};
use crate::debug::{Bytes, debug};
use crate::openttd::{PauseMode, PauseModes};
use crate::services_assert::not_reached;
use crate::stdio::{SEEK_SET, read_file, seek_file, tell_file};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_GAME_SAVELOAD_ERROR_DATA_INTEGRITY_CHECK_FAILED, STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE,
    STR_NULL,
};
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicU32, Ordering};

/// `BUFFER_SIZE` in `oldloader.h`.
pub const BUFFER_SIZE: usize = 4096;
/// `OLD_MAP_SIZE` in `oldloader.h`.
pub(crate) const OLD_MAP_SIZE: u32 = 256;

const TTO_HEADER_SIZE: usize = 41;
const TTD_HEADER_SIZE: usize = 49;
/// The size of the checksum in the name/header of the TTD/TTO savegames.
const HEADER_CHECKSUM_SIZE: usize = 2;

/// `OldChunkType` in `oldloader.h`: the kind of an `OldChunks` entry, the game it is valid
/// for, and the variable and file types of a value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OldChunkType(u32);
impl OldChunkType {
    pub(crate) const OC_SIMPLE: Self = Self(0);
    pub(crate) const OC_NULL: Self = Self(1);
    pub(crate) const OC_CHUNK: Self = Self(2);
    pub(crate) const OC_ASSERT: Self = Self(3);
    /// Chunk is valid ONLY for TTD savegames.
    pub(crate) const OC_TTD: Self = Self(1 << 4);
    /// -//- TTO (default is neither of these).
    pub(crate) const OC_TTO: Self = Self(1 << 5);

    pub(crate) const OC_VAR_I8: Self = Self(1 << 8);
    pub(crate) const OC_VAR_U8: Self = Self(2 << 8);
    pub(crate) const OC_VAR_I16: Self = Self(3 << 8);
    pub(crate) const OC_VAR_U16: Self = Self(4 << 8);
    pub(crate) const OC_VAR_I32: Self = Self(5 << 8);
    pub(crate) const OC_VAR_U32: Self = Self(6 << 8);
    pub(crate) const OC_VAR_I64: Self = Self(7 << 8);
    pub(crate) const OC_VAR_U64: Self = Self(8 << 8);

    pub(crate) const OC_FILE_I8: Self = Self(1 << 16);
    pub(crate) const OC_FILE_U8: Self = Self(2 << 16);
    pub(crate) const OC_FILE_I16: Self = Self(3 << 16);
    pub(crate) const OC_FILE_U16: Self = Self(4 << 16);
    pub(crate) const OC_FILE_I32: Self = Self(5 << 16);
    pub(crate) const OC_FILE_U32: Self = Self(6 << 16);

    pub(crate) const OC_UINT8: Self = Self::OC_VAR_U8.or(Self::OC_FILE_U8);
    pub(crate) const OC_INT16: Self = Self::OC_VAR_I16.or(Self::OC_FILE_I16);
    pub(crate) const OC_UINT16: Self = Self::OC_VAR_U16.or(Self::OC_FILE_U16);
    pub(crate) const OC_UINT32: Self = Self::OC_VAR_U32.or(Self::OC_FILE_U32);

    pub(crate) const OC_TILE: Self = Self::OC_VAR_U32.or(Self::OC_FILE_U16);

    /// `type | flag` of the bit set.
    pub(crate) const fn or(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    /// `type & flag` of the bit set, tested for any bit.
    fn any(self, flag: Self) -> bool {
        self.0 & flag.0 != 0
    }
}

/// `GetOldChunkType`.
fn get_old_chunk_type(kind: OldChunkType) -> OldChunkType {
    OldChunkType(crate::bitmath_func::gb(kind.0, 0, 4))
}
/// `GetOldChunkVarType`.
fn get_old_chunk_var_type(kind: OldChunkType) -> OldChunkType {
    OldChunkType(crate::bitmath_func::gb(kind.0, 8, 8) << 8)
}
/// `GetOldChunkFileType`.
fn get_old_chunk_file_type(kind: OldChunkType) -> OldChunkType {
    OldChunkType(crate::bitmath_func::gb(kind.0, 16, 8) << 16)
}

/// `CalcOldVarLen`: return expected size in bytes of a `OldChunkType`.
fn calc_old_var_len(kind: OldChunkType) -> usize {
    match get_old_chunk_var_type(kind) {
        OldChunkType::OC_VAR_I8 | OldChunkType::OC_VAR_U8 => 1,
        OldChunkType::OC_VAR_I16 | OldChunkType::OC_VAR_U16 => 2,
        OldChunkType::OC_VAR_I32 | OldChunkType::OC_VAR_U32 => 4,
        OldChunkType::OC_VAR_I64 | OldChunkType::OC_VAR_U64 => 8,
        _ => not_reached(),
    }
}

/// An `OC_CHUNK` procedure: whether it returns true or false, or that it threw.
pub(crate) type OldChunkProc = fn(ls: State, num: i32) -> Result<bool, Threw>;

/// `_ttdp_version`: version of TTDP savegame (if applicable). It keeps its value between loads.
static TTDP_VERSION: AtomicU32 = AtomicU32::new(0);

/// `_ttdp_version`.
pub(crate) fn ttdp_version() -> u32 {
    TTDP_VERSION.load(Ordering::Relaxed)
}

/// `_ttdp_version = value`.
pub(crate) fn set_ttdp_version(value: u32) {
    TTDP_VERSION.store(value, Ordering::Relaxed);
}

/// Where the original throws, which ends the load.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Threw;

crate::abi::service_table! {
    fn abi_service_table;
    /// The tables and globals the reader reaches of C++.
    "OpenTTDOldLoaderServices" ["oldloader"] => pub struct OldLoaderServices {
        /// The clocks' table.
        pub clock: *const crate::timer_game_common::ClockServices,
        /// The random state, the tick counter and the competitor timeout, with the other globals
        /// of the `DATE` chunk.
        pub date_addresses: *const DateAddresses,
        /// The engine table, for `FixTTOEngines`.
        pub engines: *const crate::engine::Services,
        /// `&_savegame_type`.
        pub savegame_type: *mut SavegameType => "SavegameType *",
        /// The shared services.
        pub shared: *const crate::services::Services,
        /// The sign table, for the deletion of a sign.
        pub signs: *const crate::signs_cmd::Services,
        /// The town command table, for the deletion of a town.
        pub town_commands: *const crate::town::commands::CommandServices,
    }
}

/// `LoadgameState`: one load of an old savegame. The file statics of the original's
/// reader and its `TTDPatch` flags are members, so every load starts from a fresh state.
pub struct LoadgameState {
    /// The reader's native leaves.
    pub services: *const OldLoaderServices,
    /// The `FILE *` of the native facade's `FileHandle`.
    pub file: *mut c_void,
    pub chunk_size: u32,
    pub decoding: bool,
    pub decode_char: u8,
    pub buffer_count: u32,
    pub buffer_cur: u32,
    pub buffer: [u8; BUFFER_SIZE],
    pub total_read: u32,
    /// `TTDPatch` vehicle multiplier.
    pub vehicle_multiplier: u8,
    /// `_read_ttdpatch_flags`: have we (tried to) read `TTDPatch` extra flags?
    pub read_ttdpatch_flags: bool,
    /// `_old_extra_chunk_nums`: number of extra `TTDPatch` chunks.
    pub old_extra_chunk_nums: u16,
    /// `_bump_assert_value`.
    pub bump_assert_value: u32,
    /// Names of the loaded vehicles, by vehicle index.
    pub vehicle_names: Vec<StringID>,
}

impl LoadgameState {
    /// The state at the start of a load of `file`.
    pub(crate) fn new(services: *const OldLoaderServices, file: *mut c_void) -> Self {
        Self {
            services,
            file,
            chunk_size: 0,
            decoding: false,
            decode_char: 0,
            buffer_count: 0,
            buffer_cur: 0,
            buffer: [0; BUFFER_SIZE],
            total_read: 0,
            vehicle_multiplier: 1,
            read_ttdpatch_flags: false,
            old_extra_chunk_nums: 0,
            bump_assert_value: 0,
            vehicle_names: Vec::new(),
        }
    }
}

/// `OldChunks`: one entry of a table that describes part of an old savegame.
#[derive(Clone, Copy)]
pub(crate) struct OldChunks {
    /// Type of field.
    r#type: OldChunkType,
    /// Amount of fields.
    amount: u32,
    /// Pointer where to save the data, or an `OC_ASSERT` entry's size.
    ptr: *mut c_void,
    /// Pointer to function that is called with `OC_CHUNK`.
    r#proc: Option<OldChunkProc>,
}

/// `OCL_VAR`: load `type` to a global var.
pub(crate) const fn ocl_var<T>(r#type: OldChunkType, amount: u32, pointer: *mut T) -> OldChunks {
    OldChunks {
        r#type,
        amount,
        ptr: pointer.cast(),
        r#proc: None,
    }
}
/// `OCL_CNULL`: `OCL_NULL` for the savegames of `type` alone.
pub(crate) const fn ocl_cnull(r#type: OldChunkType, amount: u32) -> OldChunks {
    ocl_var::<c_void>(
        r#type.or(OldChunkType::OC_NULL),
        amount,
        std::ptr::null_mut(),
    )
}
/// `OCL_NULL`: read `amount` of bytes and send them to /dev/null or something.
pub(crate) const fn ocl_null(amount: u32) -> OldChunks {
    ocl_cnull(OldChunkType(0), amount)
}
/// `OCL_CCHUNK`: `OCL_CHUNK` for the savegames of `type` alone.
pub(crate) const fn ocl_cchunk(
    r#type: OldChunkType,
    amount: u32,
    r#proc: OldChunkProc,
) -> OldChunks {
    OldChunks {
        r#proc: Some(r#proc),
        ..ocl_var::<c_void>(
            r#type.or(OldChunkType::OC_CHUNK),
            amount,
            std::ptr::null_mut(),
        )
    }
}
/// `OCL_CHUNK`: load another proc to load a part of the savegame, `amount` times.
pub(crate) const fn ocl_chunk(amount: u32, r#proc: OldChunkProc) -> OldChunks {
    ocl_cchunk(OldChunkType(0), amount, r#proc)
}
/// `OCL_ASSERT`: to check if we are really at the place we expect to be.. because old savegames
/// are too binary to be sure ;)
pub(crate) const fn ocl_assert(r#type: OldChunkType, size: usize) -> OldChunks {
    ocl_var::<c_void>(
        r#type.or(OldChunkType::OC_ASSERT),
        1,
        std::ptr::without_provenance_mut(size),
    )
}

/// A load's state, which the procedures share.
#[derive(Clone, Copy)]
pub(crate) struct State(pub(crate) *mut LoadgameState);

#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of the state every procedure shares"
)]
impl State {
    /// The reader's native leaves.
    pub(crate) fn services(self) -> &'static OldLoaderServices {
        // SAFETY: The module contract: the state is live, and its table lives for the process.
        unsafe { &*(*self.0).services }
    }
    /// The shared services.
    pub(crate) fn shared(self) -> &'static crate::services::Services {
        // SAFETY: As `services`; the shared table lives for the process.
        unsafe { &*self.services().shared }
    }
    /// `_savegame_type`.
    pub(crate) fn savegame_type(self) -> SavegameType {
        // SAFETY: The table addresses the native global, serialized by the game-state mutex.
        unsafe { *self.services().savegame_type }
    }
    /// `_savegame_type = value`.
    pub(crate) fn set_savegame_type(self, value: SavegameType) {
        // SAFETY: As `savegame_type`.
        unsafe { *self.services().savegame_type = value }
    }
    pub(crate) fn total_read(self) -> u32 {
        // SAFETY: The module contract.
        unsafe { (*self.0).total_read }
    }
    pub(crate) fn vehicle_multiplier(self) -> u8 {
        // SAFETY: The module contract.
        unsafe { (*self.0).vehicle_multiplier }
    }
    pub(crate) fn set_vehicle_multiplier(self, value: u8) {
        // SAFETY: The module contract.
        unsafe { (*self.0).vehicle_multiplier = value }
    }
    pub(crate) fn read_ttdpatch_flags(self) -> bool {
        // SAFETY: The module contract.
        unsafe { (*self.0).read_ttdpatch_flags }
    }
    pub(crate) fn set_read_ttdpatch_flags(self, value: bool) {
        // SAFETY: The module contract.
        unsafe { (*self.0).read_ttdpatch_flags = value }
    }
    pub(crate) fn old_extra_chunk_nums(self) -> u16 {
        // SAFETY: The module contract.
        unsafe { (*self.0).old_extra_chunk_nums }
    }
    pub(crate) fn set_old_extra_chunk_nums(self, value: u16) {
        // SAFETY: The module contract.
        unsafe { (*self.0).old_extra_chunk_nums = value }
    }
    pub(crate) fn bump_assert_value(self) -> u32 {
        // SAFETY: The module contract.
        unsafe { (*self.0).bump_assert_value }
    }
    pub(crate) fn set_bump_assert_value(self, value: u32) {
        // SAFETY: The module contract.
        unsafe { (*self.0).bump_assert_value = value }
    }

    /// `vehicle_names[index]`, for an index below the size that `ReadTTDPatchFlags` gave the
    /// names.
    pub(crate) fn vehicle_name(self, index: usize) -> StringID {
        // SAFETY: The module contract; the borrow ends with the read.
        unsafe { (&(*self.0).vehicle_names)[index] }
    }
    /// `vehicle_names[index] = name`, for an index as `vehicle_name`'s.
    pub(crate) fn set_vehicle_name(self, index: usize, name: StringID) {
        // SAFETY: The module contract; the borrow ends with the store.
        unsafe { (&mut (*self.0).vehicle_names)[index] = name }
    }
    /// `vehicle_names.resize(count)`: the names kept, then zeroes.
    pub(crate) fn resize_vehicle_names(self, count: usize) {
        // SAFETY: The module contract; the borrow ends with the resize.
        unsafe {
            (*self.0)
                .vehicle_names
                .resize(count, StringID::from_base(0));
        }
    }

    /// `ReadByteFromFile`: reads a byte from a file (do not call yourself, use
    /// [`read_byte`]).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "static_cast<int> of fread's size_t count, stored in the uint buffer_count"
    )]
    fn read_byte_from_file(self) -> Result<u8, Threw> {
        let ls = self.0;
        // SAFETY: The module contract; the buffer is read and written only here.
        unsafe {
            /* To avoid slow reads, we read BUFFER_SIZE of bytes per time
            and just return a byte per time */
            if (*ls).buffer_cur >= (*ls).buffer_count {
                /* Read some new bytes from the file */
                let count =
                    read_file((*ls).file, (&raw mut (*ls).buffer).cast(), BUFFER_SIZE) as c_int;

                /* We tried to read, but there is nothing in the file anymore.. */
                if count == 0 {
                    debug!(oldloader, 0, "Read past end of file, loading failed");
                    return Err(Threw);
                }

                (*ls).buffer_count = count as u32;
                (*ls).buffer_cur = 0;
            }

            let cur = (*ls).buffer_cur;
            (*ls).buffer_cur = cur + 1;
            Ok((*ls).buffer[cur as usize])
        }
    }

    /// `ReadByte`: reads a byte from the buffer and decompress if needed.
    #[expect(
        clippy::cast_sign_loss,
        reason = "the uint chunk_size takes ReadByte's int expressions"
    )]
    pub(crate) fn read_byte(self) -> Result<u8, Threw> {
        let ls = self.0;
        /* Old savegames have a nice compression algorithm (RLE)
        which means that we have a chunk, which starts with a length
        byte. If that byte is negative, we have to repeat the next byte
        that many times ( + 1). Else, we need to read that amount of bytes.
        Works pretty well if you have many zeros behind each other */

        // SAFETY: The module contract; no reference to the state is live across the reads.
        unsafe {
            if (*ls).chunk_size == 0 {
                /* Read new chunk */
                let new_byte = i8::from_ne_bytes([self.read_byte_from_file()?]);

                if new_byte < 0 {
                    /* Repeat next char for new_byte times */
                    (*ls).decoding = true;
                    (*ls).decode_char = self.read_byte_from_file()?;
                    (*ls).chunk_size = (-i32::from(new_byte) + 1) as u32;
                } else {
                    (*ls).decoding = false;
                    (*ls).chunk_size = (i32::from(new_byte) + 1) as u32;
                }
            }

            (*ls).total_read = (*ls).total_read.wrapping_add(1);
            (*ls).chunk_size -= 1;

            if (*ls).decoding {
                Ok((*ls).decode_char)
            } else {
                self.read_byte_from_file()
            }
        }
    }
}

#[cfg(test)]
impl State {
    /// Give a test's state the bytes `data`, in literal runs of 128, in place of its buffer.
    #[expect(unsafe_code, reason = "fills the state of a test's load")]
    pub(crate) fn fill_with_runs(self, data: &[u8]) {
        let file: Vec<u8> = data
            .chunks(128)
            .flat_map(|run| [&[(run.len() - 1) as u8], run].concat())
            .collect();
        // SAFETY: The module contract; the borrow ends with the copy.
        unsafe {
            (&mut (*self.0).buffer)[..file.len()].copy_from_slice(&file);
            (*self.0).buffer_count = file.len() as u32;
        }
    }
}

/// `ReadUint16`.
pub(crate) fn read_uint16(ls: State) -> Result<u16, Threw> {
    let x = ls.read_byte()?;
    Ok(u16::from(x) | u16::from(ls.read_byte()?) << 8)
}

/// `ReadUint32`.
pub(crate) fn read_uint32(ls: State) -> Result<u32, Threw> {
    let x = read_uint16(ls)?;
    Ok(u32::from(x) | u32::from(read_uint16(ls)?) << 16)
}

/// One `OCL_SIMPLE` value read from the file, by its file type.
#[expect(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "the (intN_t) casts of LoadChunk, then the uint64_t res"
)]
fn read_value(ls: State, kind: OldChunkType) -> Result<u64, Threw> {
    Ok(match get_old_chunk_file_type(kind) {
        OldChunkType::OC_FILE_I8 => i64::from(ls.read_byte()? as i8) as u64,
        OldChunkType::OC_FILE_U8 => u64::from(ls.read_byte()?),
        OldChunkType::OC_FILE_I16 => i64::from(read_uint16(ls)? as i16) as u64,
        OldChunkType::OC_FILE_U16 => u64::from(read_uint16(ls)?),
        OldChunkType::OC_FILE_I32 => i64::from(read_uint32(ls)? as i32) as u64,
        OldChunkType::OC_FILE_U32 => u64::from(read_uint32(ls)?),
        _ => not_reached(),
    })
}

/// Write the data: `res` stored at `ptr` by the variable type.
#[expect(unsafe_code, reason = "a store through the table's member address")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the narrowing stores of GB(res, 0, N) and res in LoadChunk"
)]
fn write_value(ptr: *mut u8, kind: OldChunkType, res: u64) {
    // SAFETY: The table names a member of the variable type at `ptr`, which no reference
    // covers.
    unsafe {
        match get_old_chunk_var_type(kind) {
            OldChunkType::OC_VAR_I8 => ptr.cast::<i8>().write_unaligned(res as u8 as i8),
            OldChunkType::OC_VAR_U8 => ptr.write_unaligned(res as u8),
            OldChunkType::OC_VAR_I16 => ptr.cast::<i16>().write_unaligned(res as u16 as i16),
            OldChunkType::OC_VAR_U16 => ptr.cast::<u16>().write_unaligned(res as u16),
            OldChunkType::OC_VAR_I32 => ptr.cast::<i32>().write_unaligned(res as i32),
            OldChunkType::OC_VAR_U32 => ptr.cast::<u32>().write_unaligned(res as u32),
            OldChunkType::OC_VAR_I64 => ptr.cast::<i64>().write_unaligned(res as i64),
            OldChunkType::OC_VAR_U64 => ptr.cast::<u64>().write_unaligned(res),
            _ => not_reached(),
        }
    }
}

/// `LoadChunk`: loads a chunk from the old savegame.
#[expect(
    clippy::cast_possible_wrap,
    reason = "LoadChunk passes the uint i as the procedure's int num"
)]
pub(crate) fn load_chunk(ls: State, chunks: &[OldChunks]) -> Result<bool, Threw> {
    for chunk in chunks {
        let savegame_type = ls.savegame_type();
        if (chunk.r#type.any(OldChunkType::OC_TTD) && savegame_type == SavegameType::SGT_TTO)
            || (chunk.r#type.any(OldChunkType::OC_TTO) && savegame_type != SavegameType::SGT_TTO)
        {
            /* TTD(P)-only chunk, but TTO savegame || TTO-only chunk, but TTD/TTDP savegame */
            continue;
        }

        let mut ptr = chunk.ptr.cast::<u8>();

        for i in 0..chunk.amount {
            if get_old_chunk_type(chunk.r#type) == OldChunkType::OC_SIMPLE {
                /* Reading from the file: bits 16 to 23 have the FILE type */
                let res = read_value(ls, chunk.r#type)?;

                /* Write the data */
                write_value(ptr, chunk.r#type, res);

                /* Increase pointer base for arrays when looping */
                if chunk.amount > 1 {
                    ptr = ptr.wrapping_add(calc_old_var_len(chunk.r#type));
                }
            } else {
                /* Handle simple types */
                match get_old_chunk_type(chunk.r#type) {
                    /* Just read the byte and forget about it */
                    OldChunkType::OC_NULL => {
                        ls.read_byte()?;
                    }

                    OldChunkType::OC_CHUNK => {
                        /* Call function, with 'i' as parameter to tell which item we
                         * are going to read */
                        let Some(proc) = chunk.r#proc else {
                            not_reached()
                        };
                        if !proc(ls, i as i32)? {
                            return Ok(false);
                        }
                    }

                    OldChunkType::OC_ASSERT => {
                        let expected = chunk
                            .ptr
                            .addr()
                            .wrapping_add(ls.bump_assert_value() as usize);
                        debug!(
                            oldloader,
                            4,
                            "Assert point: 0x{:X} / 0x{:X}",
                            ls.total_read(),
                            expected
                        );
                        if ls.total_read() as usize != expected {
                            return Err(Threw);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(true)
}

/// `VerifyOldNameChecksum`: verifies the title has a valid checksum. `title` holds the
/// title and checksum; `len` is the length of the title to read/checksum.
#[expect(
    clippy::cast_sign_loss,
    reason = "VerifyOldNameChecksum's uint16_t sum and sum2 take the promoted char"
)]
fn verify_old_name_checksum(title: &[c_char], len: usize) -> bool {
    let mut sum: u16 = 0;
    for &c in &title[..len - HEADER_CHECKSUM_SIZE] {
        // `sum += title[i]` adds the promoted `char`, which sign-extends where it is signed.
        sum = (i32::from(sum) + i32::from(c)) as u16;
        sum = sum.rotate_left(1);
    }

    sum ^= 0xAAAA; // computed checksum

    let mut sum2 = i32::from(title[len - HEADER_CHECKSUM_SIZE]) as u16; // checksum in file
    crate::bitmath_func::sb_u16(
        &mut sum2,
        8,
        8,
        i32::from(title[len - HEADER_CHECKSUM_SIZE + 1]) as u16,
    );

    sum == sum2
}

/// `"(prefix) " + StrMakeValid(title)`.
fn title_name(prefix: &[u8], title: &[c_char]) -> Vec<u8> {
    let bytes: Vec<u8> = title.iter().map(|&c| c.to_ne_bytes()[0]).collect();
    let mut name = prefix.to_vec();
    name.extend(crate::string_validation::str_make_valid(&bytes));
    name
}

/// `DetermineOldSavegameTypeAndName`.
#[expect(
    clippy::cast_sign_loss,
    reason = "pos is not negative where DetermineOldSavegameTypeAndName adds the header sizes"
)]
#[expect(unsafe_code, reason = "a read into a local buffer")]
fn determine_old_savegame_type_and_name(f: *mut c_void) -> (SavegameType, Vec<u8>) {
    let pos = tell_file(f);
    let mut buffer: [c_char; TTD_HEADER_SIZE] = [0; TTD_HEADER_SIZE];
    // SAFETY: `f` is the open file of the native facade, and `buffer` is writable.
    if pos < 0 || unsafe { read_file(f, buffer.as_mut_ptr().cast(), buffer.len()) } != buffer.len()
    {
        return (
            SavegameType::SGT_INVALID,
            b"(broken) Unable to read file".to_vec(),
        );
    }

    if verify_old_name_checksum(&buffer, TTO_HEADER_SIZE)
        && seek_file(f, pos as usize + TTO_HEADER_SIZE, SEEK_SET) == 0
    {
        return (
            SavegameType::SGT_TTO,
            title_name(b"(TTO) ", &buffer[..TTO_HEADER_SIZE - HEADER_CHECKSUM_SIZE]),
        );
    }

    if verify_old_name_checksum(&buffer, TTD_HEADER_SIZE)
        && seek_file(f, pos as usize + TTD_HEADER_SIZE, SEEK_SET) == 0
    {
        return (
            SavegameType::SGT_TTD,
            title_name(b"(TTD) ", &buffer[..TTD_HEADER_SIZE - HEADER_CHECKSUM_SIZE]),
        );
    }

    (SavegameType::SGT_INVALID, b"(broken) Unknown".to_vec())
}

/// `LoadOldSaveGame`, from the open file on: the error the native facade sets, or
/// `STR_NULL` when the game loaded. `file` is null where the facade could not open `name`.
fn load_old_save_game(services: &OldLoaderServices, file: *mut c_void, name: &[u8]) -> StringID {
    let mut state = LoadgameState::new(services, file);
    let ls = State(&raw mut state);
    let shared = ls.shared();

    debug!(oldloader, 3, "Trying to load a TTD(Patch) savegame");

    shared.settings().set_freeform_edges(false); // disable so we can convert map array (SetTileType is still used)

    /* Open file */
    if file.is_null() {
        debug!(oldloader, 0, "Cannot open file '{}'", Bytes(name));
        return STR_GAME_SAVELOAD_ERROR_FILE_NOT_READABLE;
    }

    let (kind, _) = determine_old_savegame_type_and_name(file);

    let proc = match kind {
        SavegameType::SGT_TTO => Some(load_tto_main as fn(State) -> Result<bool, Threw>),
        SavegameType::SGT_TTD => Some(load_ttd_main as _),
        _ => {
            debug!(oldloader, 0, "Unknown savegame type; cannot be loaded");
            None
        }
    };

    ls.set_savegame_type(kind);

    let game_loaded = proc.is_some_and(|proc| proc(ls) == Ok(true));

    if !game_loaded {
        return STR_GAME_SAVELOAD_ERROR_DATA_INTEGRITY_CHECK_FAILED;
    }

    crate::session::set_pause_mode(PauseModes::from_element(PauseMode::SaveLoad));

    STR_NULL
}

/// `LoadOldSaveGame` after the native facade opened the file: returns the `StringID` the
/// facade passes to `SetSaveLoadError`, or `STR_NULL` when the game loaded.
///
/// # Safety
/// `file` is null or an open `FILE *`; when `name_length` is nonzero, `name` points to
/// `name_length` initialized bytes of one live allocation, unchanged for the call, and it
/// may be null when `name_length` is 0; the call holds the game-state mutex.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_oldloader_load(
    services: &OldLoaderServices,
    file: *mut c_void,
    name: *const u8,
    name_length: usize,
) -> u32 {
    // SAFETY: The caller's contract.
    let name = unsafe { crate::services::ffi_slice(name, name_length) };
    load_old_save_game(services, file, name).base()
}

/// `GetOldSaveGameName` on the file the native facade opened: the name goes to `sink`.
///
/// # Safety
/// `file` is an open `FILE *`; `sink` takes `target` and the bytes during the call.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_oldloader_save_game_name(
    file: *mut c_void,
    sink: extern "C" fn(target: *mut c_void, bytes: *const u8, length: usize),
    target: *mut c_void,
) {
    let (_, name) = determine_old_savegame_type_and_name(file);
    sink(target, name.as_ptr(), name.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failing_proc(_: State, _: i32) -> Result<bool, Threw> {
        Ok(false)
    }

    /// `LoadChunk` over `chunks` from an in-memory state whose buffer holds every byte.
    fn load(chunks: &[OldChunks]) -> (Result<bool, Threw>, u32) {
        let mut savegame_type = SavegameType::SGT_TTD;
        let services = OldLoaderServices {
            savegame_type: &raw mut savegame_type,
            ..OldLoaderServices::TEST_TABLE
        };
        let mut state = LoadgameState::new(&raw const services, std::ptr::null_mut());
        // One literal run of 16 bytes.
        state.buffer_count = 17;
        state.buffer[0] = 15;
        let result = load_chunk(State(&raw mut state), chunks);
        (result, state.total_read)
    }

    /// An `OC_ASSERT` entry at the wrong offset throws in the original, so it is not the `false`
    /// a procedure returns: after a `false` `LoadTTDMain` prints `Loading failed`, after an
    /// exception nothing.
    #[test]
    fn a_wrong_assert_offset_throws_where_a_failed_procedure_returns_false() {
        let skip = ocl_null(2);
        let (result, read) = load(&[skip, ocl_assert(OldChunkType(0), 2)]);
        assert!(matches!(result, Ok(true)));
        assert_eq!(read, 2);

        let (result, read) = load(&[skip, ocl_assert(OldChunkType(0), 3)]);
        assert!(matches!(result, Err(Threw)));
        assert_eq!(read, 2);

        let (result, _) = load(&[skip, ocl_chunk(1, failing_proc)]);
        assert!(matches!(result, Ok(false)));
    }

    /// A TTO-only entry is skipped in a TTD save: its byte is not read.
    #[test]
    fn a_tto_only_entry_reads_nothing_from_a_ttd_save() {
        let (result, read) = load(&[ocl_cnull(OldChunkType::OC_TTO, 1)]);
        assert!(matches!(result, Ok(true)));
        assert_eq!(read, 0);
    }
}
