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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subdirectory(u8);
impl Subdirectory {
    /// Subdirectory for all base data (base sets, intro game)
    pub const BASESET_DIR: Self = Self(7);
    /// Subdirectory for all `NewGRFs`
    pub const NEWGRF_DIR: Self = Self(8);
    /// Subdirectory for all %AI files
    pub const AI_DIR: Self = Self(10);
    /// Subdirectory for all %AI libraries
    pub const AI_LIBRARY_DIR: Self = Self(11);
    /// Subdirectory for all game scripts
    pub const GAME_DIR: Self = Self(12);
    /// Subdirectory for all GS libraries
    pub const GAME_LIBRARY_DIR: Self = Self(13);
}
