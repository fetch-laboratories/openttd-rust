/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Opaque native sprite-layout records, and the call-local sequence `StationChangeInfo`
//! builds. Rust holds the sequence vector's storage on its stack and controls its
//! construction, move and destruction through the station table: a guard constructs it in
//! place and destroys it when it leaves scope. Field addresses belong to one appended item
//! and end before emplace/move/destroy;
//! no Rust reference or field access crosses a checked helper writing that payload.

/// `NewGRFSpriteLayout` (`newgrf_commons.h`), opaque.
#[repr(C)]
pub(crate) struct NewGRFSpriteLayout {
    _opaque: [u8; 0],
}
/// `PalSpriteID` (`gfx_type.h`), opaque.
#[repr(C)]
pub(crate) struct PalSpriteID {
    _opaque: [u8; 0],
}
/// The native facade's call-local `std::vector<DrawTileSeqStruct>`, which has no name in the
/// original; opaque.
#[repr(C)]
pub(crate) struct Sequence {
    _opaque: [u8; 0],
}
/// Uninitialized storage for the call-local `std::vector<DrawTileSeqStruct>`, which the
/// station table's `sequence_construct` begins in place. C++ asserts that the vector fits it
/// in size and alignment.
#[repr(C, align(8))]
pub(crate) struct SequenceStorage {
    /// Uninterpreted capacity lent to the native constructor.
    pub(crate) storage: [std::mem::MaybeUninit<u8>; 32],
}
impl SequenceStorage {
    /// Storage for one vector, uninitialized.
    pub(crate) const fn new() -> Self {
        Self {
            storage: [std::mem::MaybeUninit::uninit(); 32],
        }
    }
}
/// `DrawTileSeqStruct` (`sprite.h`), opaque.
#[repr(C)]
pub(crate) struct DrawTileSeqStruct {
    _opaque: [u8; 0],
}
