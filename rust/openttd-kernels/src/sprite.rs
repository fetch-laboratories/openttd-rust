/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sprite-layout records of `sprite.h` and `core/geometry_type.hpp`, in their native layouts.
//!
//! C++ builds these records in its constant tables (`table/*.h`) and in the `NewGRF` sprite
//! layouts Rust allocates; both languages read them in place.
use crate::gfx_type::PalSpriteID;

/// `Coord3D<T>`: a coordinate with three dimensions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coord3D<T> {
    /// X coordinate.
    pub x: T,
    /// Y coordinate.
    pub y: T,
    /// Z coordinate.
    pub z: T,
}

/// `SpriteBounds`: the bounding box of a sprite.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteBounds {
    /// Position of northern corner within tile.
    pub origin: Coord3D<i8>,
    /// Size of bounding box.
    pub extent: Coord3D<u8>,
    /// Relative position of sprite from bounding box.
    pub offset: Coord3D<i8>,
}

/// `DrawTileSeqStruct`: a tile child sprite and palette to draw for stations etc, with 3D
/// bounding box. The members of its `SpriteBounds` base come first, as in the native layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawTileSeqStruct {
    /// Position of northern corner within tile.
    pub origin: Coord3D<i8>,
    /// Size of bounding box.
    pub extent: Coord3D<u8>,
    /// Relative position of sprite from bounding box.
    pub offset: Coord3D<i8>,
    /// The sprite and palette.
    pub image: PalSpriteID,
}

impl DrawTileSeqStruct {
    /// `DrawTileSeqStruct::IsParentSprite`: check whether this is a parent sprite with a
    /// boundingbox.
    #[expect(
        clippy::cast_sign_loss,
        reason = "static_cast<uint8_t>(this->origin.z) of IsParentSprite"
    )]
    pub const fn is_parent_sprite(&self) -> bool {
        self.origin.z as u8 != 0x80
    }
}

/// The `std::span<const DrawTileSeqStruct>` of a `DrawTileSpriteSpan`: its data pointer and
/// its length, in the order the ABI probe checks.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DrawTileSeqSpan {
    /// `seq.data()`.
    pub data: *const DrawTileSeqStruct,
    /// `seq.size()`.
    pub len: usize,
}

/// `DrawTileSpriteSpan`: ground palette sprite of a tile, together with its sprite layout,
/// for static sprite layouts in the code. Its `DrawTileSprites` base has a virtual table.
#[repr(C)]
#[derive(Debug)]
pub struct DrawTileSpriteSpan {
    /// The `DrawTileSprites` virtual-table pointer, which Rust never reads.
    vtable: *const std::ffi::c_void,
    /// Palette and sprite for the ground.
    pub ground: PalSpriteID,
    /// Child sprites.
    pub seq: DrawTileSeqSpan,
}

impl DrawTileSpriteSpan {
    /// `GetSequence()`: the child sprites.
    ///
    /// # Safety
    /// `self` is a live native `DrawTileSpriteSpan`, such as an entry of a constant table, whose
    /// span names live elements for the borrow.
    #[expect(unsafe_code, reason = "views the native span's elements")]
    pub unsafe fn get_sequence(&self) -> &[DrawTileSeqStruct] {
        if self.seq.len == 0 {
            return &[];
        }
        // SAFETY: The caller's contract.
        unsafe { std::slice::from_raw_parts(self.seq.data, self.seq.len) }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Coord3D<int8_t>" ["sprite"] => Coord3D<i8> { x, y, z };
    "DrawTileSeqStruct" ["sprite"] => DrawTileSeqStruct { origin, extent, offset, image };
    "DrawTileSpriteSpan" ["sprite"] => DrawTileSpriteSpan { ground, seq };
    "SpriteBounds" ["sprite"] => SpriteBounds { origin, extent, offset };
}

