/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! File types and subdirectories from `fileio_type.h`.

/// Native `AbstractFileType : uint8_t`: the different abstract types of files that the system
/// knows about. Every underlying byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AbstractFileType(u8);
impl AbstractFileType {
    /// old or new savegame
    pub(crate) const FT_SAVEGAME: Self = Self(1);
    /// old or new scenario
    pub(crate) const FT_SCENARIO: Self = Self(2);
    /// heightmap file
    pub(crate) const FT_HEIGHTMAP: Self = Self(3);
}

/// Native `DetailedFileType : uint8_t`: kinds of files in each `AbstractFileType`.
/// Every underlying byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DetailedFileType(u8);
crate::enum_type::impl_underlying!(DetailedFileType, u8; from_underlying);
impl DetailedFileType {
    /// Old save game or scenario file.
    pub(crate) const DFT_OLD_GAME_FILE: Self = Self(0);
    /// Save game or scenario file.
    pub(crate) const DFT_GAME_FILE: Self = Self(1);
    /// BMP file.
    pub(crate) const DFT_HEIGHTMAP_BMP: Self = Self(2);
    /// PNG file.
    pub(crate) const DFT_HEIGHTMAP_PNG: Self = Self(3);
}

/// Native `SaveLoadOperation : uint8_t`: operation performed on the file. Every underlying
/// byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SaveLoadOperation(u8);
impl SaveLoadOperation {
    /// File is being loaded.
    pub(crate) const SLO_LOAD: Self = Self(1);
}

/// Native `Subdirectory : uint8_t`: the different kinds of subdirectories `OpenTTD` uses.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Subdirectory(u8);
impl Subdirectory {
    /// Base directory for all subdirectories
    pub const BASE_DIR: Self = Self(0);
    /// Base directory for all savegames
    pub const SAVE_DIR: Self = Self(1);
    /// Subdirectory of save for autosaves
    pub const AUTOSAVE_DIR: Self = Self(2);
    /// Base directory for all scenarios
    pub const SCENARIO_DIR: Self = Self(3);
    /// Subdirectory of scenario for heightmaps
    pub const HEIGHTMAP_DIR: Self = Self(4);
    /// Old subdirectory for the music
    pub const OLD_GM_DIR: Self = Self(5);
    /// Old subdirectory for the data.
    pub const OLD_DATA_DIR: Self = Self(6);
    /// Subdirectory for all base data (base sets, intro game)
    pub const BASESET_DIR: Self = Self(7);
    /// Subdirectory for all `NewGRFs`
    pub const NEWGRF_DIR: Self = Self(8);
    /// Subdirectory for all translation files
    pub const LANG_DIR: Self = Self(9);
    /// Subdirectory for all AI files
    pub const AI_DIR: Self = Self(10);
    /// Subdirectory for all AI libraries
    pub const AI_LIBRARY_DIR: Self = Self(11);
    /// Subdirectory for all game scripts
    pub const GAME_DIR: Self = Self(12);
    /// Subdirectory for all GS libraries
    pub const GAME_LIBRARY_DIR: Self = Self(13);
    /// Subdirectory for all screenshots
    pub const SCREENSHOT_DIR: Self = Self(14);
    /// Subdirectory for all social integration plugins
    pub const SOCIAL_INTEGRATION_DIR: Self = Self(15);
    /// Number of subdirectories
    pub const NUM_SUBDIRS: Self = Self(17);
    /// A path without any base directory
    pub const NO_DIRECTORY: Self = Self(18);

    /// The place of the directory in an array of `NUM_SUBDIRS`.
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Native `Searchpath : uint8_t`: types of searchpaths `OpenTTD` might use.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Searchpath(u8);
impl Searchpath {
    /// Search in the working directory
    pub const SP_WORKING_DIR: Self = Self(0);
    /// Search in the personal directory from the XDG specification
    pub const SP_PERSONAL_DIR_XDG: Self = Self(1);
    /// Search in the personal directory
    pub const SP_PERSONAL_DIR: Self = Self(2);
    /// Search in the shared directory, like 'Shared Files' under Windows
    pub const SP_SHARED_DIR: Self = Self(3);
    /// Search in the directory where the binary resides
    pub const SP_BINARY_DIR: Self = Self(4);
    /// Search in the installation directory
    pub const SP_INSTALLATION_DIR: Self = Self(5);
    /// Search within the application bundle
    pub const SP_APPLICATION_BUNDLE_DIR: Self = Self(6);
    /// Search within the autodownload directory
    pub const SP_AUTODOWNLOAD_DIR: Self = Self(7);
    /// Search within the autodownload directory located in the personal directory
    pub const SP_AUTODOWNLOAD_PERSONAL_DIR: Self = Self(8);
    /// Search within the autodownload directory located in the personal directory (XDG variant)
    pub const SP_AUTODOWNLOAD_PERSONAL_DIR_XDG: Self = Self(9);
    /// Number of search paths
    pub const NUM_SEARCHPATHS: usize = 10;

    /// Every search path from `SP_FIRST_DIR` on, in the order of the enumeration.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        [
            Self::SP_WORKING_DIR,
            Self::SP_PERSONAL_DIR_XDG,
            Self::SP_PERSONAL_DIR,
            Self::SP_SHARED_DIR,
            Self::SP_BINARY_DIR,
            Self::SP_INSTALLATION_DIR,
            Self::SP_APPLICATION_BUNDLE_DIR,
            Self::SP_AUTODOWNLOAD_DIR,
            Self::SP_AUTODOWNLOAD_PERSONAL_DIR,
            Self::SP_AUTODOWNLOAD_PERSONAL_DIR_XDG,
        ]
        .into_iter()
    }

    /// The place of the path in `_searchpaths`.
    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }
}
