/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! A codec over memory for the chunk tests: a chunk loads from a byte buffer and saves into
//! the dumper, through the production codec and chunk entries.
#![deny(unsafe_code)]

use super::chunks::{self, Registered, RustChunkHandler};
use super::tests::{CODEC_TEST, SERVICES};
use super::{
    OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadVersion, Status, codec, dumper_close,
    dumper_open, dumper_size, shared,
};
use std::ffi::c_void;
use std::sync::MutexGuard;

/// The reader's end of input: a refill reads nothing.
#[allow(unsafe_code, reason = "the codec's count output")]
extern "C" fn end_of_input(_: *mut c_void, _: *mut u8, _: usize, read: *mut usize) -> bool {
    // SAFETY: The codec passes its writable count.
    unsafe { *read = 0 };
    true
}

/// `RustIndustryBuilderState()` for the tests: one builder for the test binary.
pub(crate) extern "C" fn test_builder() -> *mut crate::industry::Builder {
    static BUILDER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    std::ptr::with_exposed_provenance_mut(
        *BUILDER.get_or_init(|| {
            crate::industry::openttd_rust_industry_builder_new().expose_provenance()
        }),
    )
}

/// `GetRustSpriteGroupServices()` for the tests: the test table with the test builder, made
/// once for the test binary.
pub(crate) extern "C" fn test_sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    std::ptr::with_exposed_provenance(*TABLE.get_or_init(|| {
        let mut table = crate::newgrf_spritegroup::TEST_TABLE;
        table.industry_builder = test_builder;
        Box::into_raw(Box::new(table)).expose_provenance()
    }))
}

/// The serialized test codec, with the version of the file it reads or writes.
pub(crate) struct TestCodec {
    _lock: MutexGuard<'static, ()>,
    version: Box<u16>,
    minor_version: Box<u8>,
    shared_services: Box<crate::services::Services>,
}

/// The outcome of a load: its status, the corruption message and the bytes left unread.
pub(crate) struct Loaded {
    pub(crate) status: Status,
    pub(crate) error: Vec<u8>,
    pub(crate) unread: usize,
}

impl TestCodec {
    /// Take the codec for a file of `version`.
    pub(crate) fn new(version: SaveLoadVersion) -> Self {
        extern "C" fn unused_random(_: *mut c_void) -> u32 {
            unreachable!()
        }
        let lock = CODEC_TEST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::debug::tests::take();
        let mut codec = Self {
            _lock: lock,
            version: Box::new(version.0),
            minor_version: Box::new(0),
            shared_services: Box::new(crate::services::Services {
                sprite_groups: test_sprite_groups,
                ..crate::services::fixture(std::ptr::null_mut(), unused_random)
            }),
        };
        let (version, minor) = (&raw mut *codec.version, &raw const *codec.minor_version);
        shared(|s| {
            s.version = version;
            s.minor_version = minor;
        });
        codec
    }

    /// The file's version becomes `version`.
    pub(super) fn set_version(&mut self, version: SaveLoadVersion) {
        *self.version = version.0;
    }

    /// The services the chunks run with: memory input that ends, the shared test table and
    /// the test industry builder.
    pub(crate) fn services(&self) -> OpenTTDSaveLoadServices {
        OpenTTDSaveLoadServices {
            shared: &raw const *self.shared_services,
            read: end_of_input,
            ..SERVICES
        }
    }

    /// `SlLoadChunk` of `handler` over `bytes`, the chunk's data after its ID.
    pub(super) fn load(&self, handler: &'static dyn RustChunkHandler, bytes: &[u8]) -> Loaded {
        self.read(SaveLoadAction::SLA_LOAD, bytes, |services| {
            chunks::load_chunk(services, Registered::Rust(handler))
        })
    }

    /// `SlLoadChunk` of `handler` over `bytes` with `services`.
    pub(super) fn load_with(
        services: &OpenTTDSaveLoadServices,
        handler: &'static dyn RustChunkHandler,
        bytes: &[u8],
    ) -> Loaded {
        Self::read_with(services, SaveLoadAction::SLA_LOAD, bytes, |services| {
            chunks::load_chunk(services, Registered::Rust(handler))
        })
    }

    /// `SlLoadCheckChunk` of `handler` over `bytes` with `services`.
    pub(super) fn load_check_with(
        services: &OpenTTDSaveLoadServices,
        handler: &'static dyn RustChunkHandler,
        bytes: &[u8],
    ) -> Loaded {
        Self::read_with(
            services,
            SaveLoadAction::SLA_LOAD_CHECK,
            bytes,
            |services| chunks::load_check_chunk(services, Registered::Rust(handler)),
        )
    }

    /// Run `f` loading `bytes` from memory.
    pub(crate) fn read_load(
        &self,
        bytes: &[u8],
        f: impl FnOnce(&OpenTTDSaveLoadServices) -> Status,
    ) -> Loaded {
        self.read(SaveLoadAction::SLA_LOAD, bytes, f)
    }

    /// Run `f` reading `bytes` from memory with `action`.
    pub(super) fn read(
        &self,
        action: SaveLoadAction,
        bytes: &[u8],
        f: impl FnOnce(&OpenTTDSaveLoadServices) -> Status,
    ) -> Loaded {
        Self::read_with(&self.services(), action, bytes, f)
    }

    /// Run `f` with `services` reading `bytes` from memory with `action`.
    pub(super) fn read_with(
        services: &OpenTTDSaveLoadServices,
        action: SaveLoadAction,
        bytes: &[u8],
        f: impl FnOnce(&OpenTTDSaveLoadServices) -> Status,
    ) -> Loaded {
        let mut bytes = bytes.to_vec();
        let start = bytes.as_mut_ptr();
        let len = bytes.len();
        codec(|c| {
            c.read = len;
            c.error.clear();
            c.shared.read_cursor = start;
            c.shared.read_end = start.wrapping_add(len);
            c.shared.next_offs = 0;
            c.shared.obj_len = 0;
            c.shared.array_index = 0;
            c.shared.action = action.0;
            c.shared.expect_table_header = false;
        });
        let status = f(services);
        let unread = shared(|s| s.read_end as usize - s.read_cursor as usize);
        let error = codec(|c| {
            c.read = 0;
            c.shared.read_cursor = std::ptr::null_mut();
            c.shared.read_end = std::ptr::null_mut();
            std::mem::take(&mut c.error)
        });
        Loaded {
            status,
            error,
            unread,
        }
    }

    /// Run `f` saving into the dumper: its status and the bytes written.
    pub(crate) fn write(
        &self,
        f: impl FnOnce(&OpenTTDSaveLoadServices) -> Status,
    ) -> (Status, Vec<u8>) {
        Self::write_with(&self.services(), f)
    }

    /// Run `f` with `services` saving into the dumper: its status and the bytes written.
    pub(crate) fn write_with(
        services: &OpenTTDSaveLoadServices,
        f: impl FnOnce(&OpenTTDSaveLoadServices) -> Status,
    ) -> (Status, Vec<u8>) {
        dumper_open();
        shared(|s| {
            s.action = SaveLoadAction::SLA_SAVE.0;
            s.need_length = super::NeedLength::NL_NONE.0;
        });
        let status = f(services);
        let size = dumper_size();
        let bytes = codec(|c| {
            c.blocks
                .iter()
                .flat_map(|b| b.iter().copied())
                .take(size)
                .collect()
        });
        dumper_close();
        (status, bytes)
    }

    /// `SlSaveChunk` of `handler`: its status and the bytes written, from the chunk's ID.
    pub(super) fn save(&self, handler: &'static dyn RustChunkHandler) -> (Status, Vec<u8>) {
        Self::save_with(&self.services(), handler)
    }

    /// `SlSaveChunk` of `handler` with `services`: its status and the bytes written, from the
    /// chunk's ID.
    pub(super) fn save_with(
        services: &OpenTTDSaveLoadServices,
        handler: &'static dyn RustChunkHandler,
    ) -> (Status, Vec<u8>) {
        dumper_open();
        shared(|s| s.action = SaveLoadAction::SLA_SAVE.0);
        let status = chunks::save_chunk(services, Registered::Rust(handler));
        let size = dumper_size();
        let bytes = codec(|c| {
            c.blocks
                .iter()
                .flat_map(|b| b.iter().copied())
                .take(size)
                .collect()
        });
        dumper_close();
        (status, bytes)
    }
}

/// The gamma encoding of `value`, from the table of its forms.
pub(super) fn gamma(value: usize) -> Vec<u8> {
    let bytes = (value as u32).to_be_bytes();
    if value < 0x80 {
        vec![bytes[3]]
    } else if value < 0x4000 {
        vec![0x80 | bytes[2], bytes[3]]
    } else if value < 0x20_0000 {
        vec![0xC0 | bytes[1], bytes[2], bytes[3]]
    } else if value < 0x1000_0000 {
        vec![0xE0 | bytes[0], bytes[1], bytes[2], bytes[3]]
    } else {
        vec![0xF0, bytes[0], bytes[1], bytes[2], bytes[3]]
    }
}

/// A table header entry: the file type and the gamma-prefixed name.
pub(super) fn field(file_type: u8, name: &[u8]) -> Vec<u8> {
    [vec![file_type], gamma(name.len()), name.to_vec()].concat()
}

/// A chunk of `chunk_type` after its ID: `header`, when given, as the first element, then
/// each row as an element and the terminator.
pub(super) fn array(chunk_type: u8, header: Option<&[u8]>, rows: &[&[u8]]) -> Vec<u8> {
    let mut bytes = vec![chunk_type];
    for element in header.into_iter().chain(rows.iter().copied()) {
        bytes.extend(gamma(element.len() + 1));
        bytes.extend_from_slice(element);
    }
    bytes.push(0);
    bytes
}

/// File types of table header entries.
pub(super) const FILE_I8: u8 = 1;
pub(super) const FILE_U8: u8 = 2;
pub(super) const FILE_I16: u8 = 3;
pub(super) const FILE_U16: u8 = 4;
pub(super) const FILE_I32: u8 = 5;
pub(super) const FILE_U32: u8 = 6;
pub(super) const FILE_U64: u8 = 8;
pub(super) const FILE_STRING: u8 = 0x0A | 0x10;
pub(super) const FILE_STRUCT: u8 = 0x0B | 0x10;
/// Chunk types.
pub(super) const CH_RIFF: u8 = 0;
pub(super) const CH_ARRAY: u8 = 1;
pub(super) const CH_TABLE: u8 = 3;
pub(super) const CH_SPARSE_TABLE: u8 = 4;

/// A `CH_RIFF` chunk after its ID holding `data`, then one byte past the chunk.
pub(super) fn riff(data: &[u8]) -> Vec<u8> {
    let length = data.len();
    let mut bytes = vec![
        CH_RIFF,
        (length >> 16) as u8,
        (length >> 8) as u8,
        length as u8,
    ];
    bytes.extend_from_slice(data);
    bytes.push(0xFF);
    bytes
}
