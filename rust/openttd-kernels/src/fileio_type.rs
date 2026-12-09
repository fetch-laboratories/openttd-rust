/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Native abstract file kinds.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AbstractFileType(pub u8);
pub(crate) const FT_SAVEGAME: AbstractFileType = AbstractFileType(1);
pub(crate) const FT_SCENARIO: AbstractFileType = AbstractFileType(2);
pub(crate) const FT_HEIGHTMAP: AbstractFileType = AbstractFileType(3);

/// Native `DetailedFileType : uint8_t`: kinds of files in each `AbstractFileType`.
/// Every underlying byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DetailedFileType(pub u8);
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
pub(crate) struct SaveLoadOperation(pub u8);
impl SaveLoadOperation {
    /// File is being loaded.
    pub(crate) const SLO_LOAD: Self = Self(1);
}

/// Native `Subdirectory : uint8_t`: the different kinds of subdirectories `OpenTTD` uses.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subdirectory(pub u8);
impl Subdirectory {
    /// Subdirectory for all base data (base sets, intro game)
    pub const BASESET_DIR: Self = Self(7);
    /// Subdirectory for all `NewGRFs`
    pub const NEWGRF_DIR: Self = Self(8);
}
