/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ContentType`, `PacketContentType` and `ContentInfo` from `network/core/tcp_content_type.h`,
//! and `tcp_content.cpp`: where a content's files are. Rust makes and frees each `ContentInfo`,
//! and both languages access its fields in place. An export's `info` is a live record.

use crate::base_media_base::BaseSetKind;
use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::newgrf_config::{FindGRFConfigMode, find_grf_config};
use crate::script_info::ScriptInfoKind;
use crate::services::ByteSpan;
use crate::textfile_gui::get_textfile;
use crate::textfile_type::TextfileType;

/// `ContentInfo::State`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContentInfoState(u8);
crate::enum_type::impl_underlying!(ContentInfoState, u8; to_underlying);

impl ContentInfoState {
    /// The content has not been selected.
    pub const Unselected: Self = Self(0);
    /// The content has been manually selected.
    pub const Selected: Self = Self(1);
    /// The content has been selected as a dependency.
    pub const Autoselected: Self = Self(2);
    /// The content is already at the client side.
    pub const AlreadyHere: Self = Self(3);
    /// The content does not exist in the content system.
    pub const DoesNotExist: Self = Self(4);
    /// The content is invalid.
    pub const Invalid: Self = Self(5);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ContentInfo`: container for all important information about a piece of content.
    #[derive(Debug)]
    "ContentInfo" ["content"] => pub struct ContentInfo {
        /// Type of content
        pub r#type: u8 => "ContentType",
        /// Unique (server side) ID for the content
        pub id: u32 => "ContentID",
        /// Size of the file
        pub filesize: u32,
        /// Filename (for the .tar.gz; only valid on download)
        pub filename: NativeVec<u8> => "RustText",
        /// Name of the content
        pub name: NativeVec<u8> => "RustText",
        /// Version of the content
        pub version: NativeVec<u8> => "RustText",
        /// URL related to the content
        pub url: NativeVec<u8> => "RustText",
        /// Description of the content
        pub description: NativeVec<u8> => "RustText",
        /// Unique ID; either GRF ID or shortname
        pub unique_id: u32,
        /// The MD5 checksum
        pub md5sum: [u8; 16] => "MD5Hash",
        /// The dependencies (unique server side ids)
        pub dependencies: NativeVec<u32> => "RustVector<ContentID>",
        /// Tags associated with the content
        pub tags: NativeVec<NativeVec<u8>> => "RustVector<RustText>",
        /// Whether the content info is selected (for download)
        pub state: u8 => "ContentInfoState",
        /// This item is an upgrade
        pub upgrade: bool,
    }
}

impl Default for ContentInfo {
    fn default() -> Self {
        Self {
            r#type: ContentType::INVALID_CONTENT_TYPE.0,
            id: ContentID::INVALID_CONTENT_ID.0,
            filesize: 0,
            filename: NativeVec::new(),
            name: NativeVec::new(),
            version: NativeVec::new(),
            url: NativeVec::new(),
            description: NativeVec::new(),
            unique_id: 0,
            md5sum: [0; 16],
            dependencies: NativeVec::new(),
            tags: NativeVec::new(),
            state: ContentInfoState::Unselected.0,
            upgrade: false,
        }
    }
}

impl ContentInfo {
    /// Typed view of the shared native content type.
    #[must_use]
    pub fn r#type(&self) -> ContentType {
        ContentType(self.r#type)
    }
    /// Typed view of the shared native content identifier.
    #[must_use]
    pub fn id(&self) -> ContentID {
        ContentID(self.id)
    }
    /// Typed view of the shared native selection state.
    #[must_use]
    pub fn state(&self) -> ContentInfoState {
        ContentInfoState(self.state)
    }
    /// Store the selection state in its shared native field.
    pub fn set_state(&mut self, state: ContentInfoState) {
        self.state = state.0;
    }

    /// `ContentInfo::IsSelected`.
    #[must_use]
    pub fn is_selected(&self) -> bool {
        matches!(
            self.state(),
            ContentInfoState::Selected
                | ContentInfoState::Autoselected
                | ContentInfoState::AlreadyHere
        )
    }
    /// `ContentInfo::IsValid`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.state() < ContentInfoState::Invalid
            && self.r#type() >= ContentType::CONTENT_TYPE_BEGIN
            && self.r#type() < ContentType::CONTENT_TYPE_END
    }

    /// `GetTextfile`: search a textfile file next to the file of this content. `r#type` is the type
    /// of the textfile to search for. Returns the filename for the textfile.
    #[expect(unsafe_code, reason = "borrows the name that the search found")]
    #[must_use]
    pub fn get_textfile(&self, r#type: TextfileType) -> Option<Vec<u8>> {
        let main_file = self.find_main_file()?;
        // SAFETY: The name stays until the next scan, which opening a file does not start.
        let main_file = unsafe { main_file.bytes() };
        get_textfile(r#type, get_content_info_sub_dir(self.r#type()), main_file)
    }

    /// `ContentInfo::GetTextfile`'s search: the file next to which the text files of this content
    /// lie, whose name stays until the next scan for content of its type.
    #[expect(unsafe_code, reason = "borrows the name of a live config")]
    fn find_main_file(&self) -> Option<ByteSpan> {
        if self.state() == ContentInfoState::Invalid {
            return None;
        }
        let script = |kind| crate::script_scanner::find_main_script(kind, self, true);
        let base_set = |kind| crate::base_media_func::try_get_file(kind, self);
        match self.r#type() {
            ContentType::CONTENT_TYPE_AI => script(ScriptInfoKind::AI_INFO),
            ContentType::CONTENT_TYPE_AI_LIBRARY => script(ScriptInfoKind::AI_LIBRARY),
            ContentType::CONTENT_TYPE_GAME => script(ScriptInfoKind::GAME_INFO),
            ContentType::CONTENT_TYPE_GAME_LIBRARY => script(ScriptInfoKind::GAME_LIBRARY),
            ContentType::CONTENT_TYPE_NEWGRF => {
                let gc = find_grf_config(
                    self.unique_id.swap_bytes(),
                    FindGRFConfigMode::FGCM_EXACT,
                    Some(&self.md5sum),
                    0,
                );
                // SAFETY: The config is null or in the list of all configs, which a scan replaces.
                unsafe { gc.as_ref() }.map(|gc| ByteSpan::of(&gc.filename))
            }
            ContentType::CONTENT_TYPE_BASE_GRAPHICS => base_set(BaseSetKind::GRAPHICS),
            ContentType::CONTENT_TYPE_BASE_SOUNDS => base_set(BaseSetKind::SOUNDS),
            ContentType::CONTENT_TYPE_BASE_MUSIC => base_set(BaseSetKind::MUSIC),
            ContentType::CONTENT_TYPE_SCENARIO | ContentType::CONTENT_TYPE_HEIGHTMAP => {
                crate::fios::find_scenario(self, true)
            }
            _ => crate::services_assert::not_reached(),
        }
    }
}

/// `GetContentInfoSubDir`: helper to get the subdirectory a [`ContentInfo`] is located in.
#[must_use]
pub fn get_content_info_sub_dir(r#type: ContentType) -> Subdirectory {
    match r#type {
        ContentType::CONTENT_TYPE_AI => Subdirectory::AI_DIR,
        ContentType::CONTENT_TYPE_AI_LIBRARY => Subdirectory::AI_LIBRARY_DIR,
        ContentType::CONTENT_TYPE_GAME => Subdirectory::GAME_DIR,
        ContentType::CONTENT_TYPE_GAME_LIBRARY => Subdirectory::GAME_LIBRARY_DIR,
        ContentType::CONTENT_TYPE_NEWGRF => Subdirectory::NEWGRF_DIR,

        ContentType::CONTENT_TYPE_BASE_GRAPHICS
        | ContentType::CONTENT_TYPE_BASE_SOUNDS
        | ContentType::CONTENT_TYPE_BASE_MUSIC => Subdirectory::BASESET_DIR,

        ContentType::CONTENT_TYPE_SCENARIO => Subdirectory::SCENARIO_DIR,
        ContentType::CONTENT_TYPE_HEIGHTMAP => Subdirectory::HEIGHTMAP_DIR,
        _ => Subdirectory::NO_DIRECTORY,
    }
}

/// `std::make_unique<ContentInfo>()`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_content_info_new() -> *mut ContentInfo {
    Box::into_raw(Box::default())
}

/// `delete info`.
///
/// # Safety
/// `info` came from [`openttd_rust_content_info_new`], and its owner gives it up.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_content_info_delete(info: *mut ContentInfo) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(info) });
}

/// Native `ContentType`: these values are database keys. Every underlying byte is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentType(u8);
crate::enum_type::impl_underlying!(ContentType, u8);

impl ContentType {
    /// Helper to mark the begin of the types
    pub const CONTENT_TYPE_BEGIN: Self = Self(1);
    /// The content consists of base graphics
    pub const CONTENT_TYPE_BASE_GRAPHICS: Self = Self(1);
    /// The content consists of a `NewGRF`
    pub const CONTENT_TYPE_NEWGRF: Self = Self(2);
    /// The content consists of an AI
    pub const CONTENT_TYPE_AI: Self = Self(3);
    /// The content consists of an AI library
    pub const CONTENT_TYPE_AI_LIBRARY: Self = Self(4);
    /// The content consists of a scenario
    pub const CONTENT_TYPE_SCENARIO: Self = Self(5);
    /// The content consists of a heightmap
    pub const CONTENT_TYPE_HEIGHTMAP: Self = Self(6);
    /// The content consists of base sounds
    pub const CONTENT_TYPE_BASE_SOUNDS: Self = Self(7);
    /// The content consists of base music
    pub const CONTENT_TYPE_BASE_MUSIC: Self = Self(8);
    /// The content consists of a game script
    pub const CONTENT_TYPE_GAME: Self = Self(9);
    /// The content consists of a GS library
    pub const CONTENT_TYPE_GAME_LIBRARY: Self = Self(10);
    /// Helper to mark the end of the types
    pub const CONTENT_TYPE_END: Self = Self(11);
    /// Invalid/uninitialized content
    pub const INVALID_CONTENT_TYPE: Self = Self(255);
}

/// `ContentTypes`: bitset of [`ContentType`] values (`1..CONTENT_TYPE_END`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentTypes(u16);
crate::base_bitset_type::impl_enum_bitset!(
    ContentTypes, ContentType, u16;
    EMPTY, test, set, is_any, is_empty
);

impl ContentTypes {
    /// Iterate set content types in enum order (`CONTENT_TYPE_BEGIN..CONTENT_TYPE_END`).
    pub fn iter(self) -> impl Iterator<Item = ContentType> {
        (ContentType::CONTENT_TYPE_BEGIN.to_underlying()
            ..ContentType::CONTENT_TYPE_END.to_underlying())
            .map(ContentType::from_underlying)
            .filter(move |&ctype| self.test(ctype))
    }
}

/// Native `PacketContentType`: packet order must not change. Every underlying byte is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PacketContentType(u8);
crate::enum_type::impl_underlying!(PacketContentType, u8);

impl PacketContentType {
    /// Queries the content server for a list of info of a given content type
    pub const PACKET_CONTENT_CLIENT_INFO_LIST: Self = Self(0);
    /// Queries the content server for information about a list of internal IDs
    pub const PACKET_CONTENT_CLIENT_INFO_ID: Self = Self(1);
    /// Queries the content server for information about a list of external IDs
    pub const PACKET_CONTENT_CLIENT_INFO_EXTID: Self = Self(2);
    /// Queries the content server for information about a list of external IDs and MD5
    pub const PACKET_CONTENT_CLIENT_INFO_EXTID_MD5: Self = Self(3);
    /// Reply of content server with information about content
    pub const PACKET_CONTENT_SERVER_INFO: Self = Self(4);
    /// Request a content file given an internal ID
    pub const PACKET_CONTENT_CLIENT_CONTENT: Self = Self(5);
    /// Reply with the content of the given ID
    pub const PACKET_CONTENT_SERVER_CONTENT: Self = Self(6);
    /// Must ALWAYS be on the end of this list!! (period)
    pub const PACKET_CONTENT_END: Self = Self(7);
}

/// Native `ContentID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentID(u32);
crate::strong_typedef_type::impl_base!(ContentID, u32);

impl ContentID {
    /// Invalid content identifier.
    pub const INVALID_CONTENT_ID: Self = Self(u32::MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_and_validity_follow_the_original_state_order() {
        let mut info = ContentInfo {
            r#type: ContentType::CONTENT_TYPE_AI.0,
            id: 1,
            ..ContentInfo::default()
        };
        let selected = [false, true, true, true, false, false];
        for (value, expected) in selected.into_iter().enumerate() {
            info.state = u8::try_from(value).unwrap();
            assert_eq!(info.is_selected(), expected);
            assert_eq!(info.is_valid(), value < 5);
        }
        info.state = ContentInfoState::Unselected.0;
        for (kind, expected) in [(0, false), (1, true), (10, true), (11, false), (255, false)] {
            info.r#type = kind;
            assert_eq!(info.is_valid(), expected);
        }
    }
}
