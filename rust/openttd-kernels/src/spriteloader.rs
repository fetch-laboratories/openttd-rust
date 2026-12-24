/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Base for loading sprites, from `spriteloader/spriteloader.hpp`: what a loader hands to a
//! blitter, and what a blitter needs to encode it.
//!
//! Contract: a [`Sprite`] with a size has the pixels its loader allocated, `width * height` of
//! them, initialized; they stay unchanged while the sprite is encoded. A [`SpriteAllocator`]
//! lives for the call that takes it, and returns memory of the size asked for, aligned for
//! any record.
use crate::gfx_type::SpriteType;
use crate::services::ffi_slice;
use crate::spritecache_type::Sprite as CachedSprite;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;
use std::ops::{Index, IndexMut};

/// `SpriteComponent`: the different colour components a sprite can have.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteComponent(u8);
#[expect(
    non_upper_case_globals,
    reason = "`SpriteComponent`'s enumerators (spriteloader/spriteloader.hpp)"
)]
impl SpriteComponent {
    /// Sprite has RGB.
    pub const RGB: Self = Self(0);
    /// Sprite has alpha.
    pub const Alpha: Self = Self(1);
    /// Sprite has palette data.
    pub const Palette: Self = Self(2);
}

/// `SpriteComponents`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteComponents(u8);
openttd_core::impl_enum_bitset!(
    SpriteComponents, SpriteComponent, u8;
    test, set, is_any
);

/// `SpriteCollMap`: map zoom level to data.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SpriteCollMap<T>([T; index(ZoomLevel::END)]);

impl<T> SpriteCollMap<T> {
    /// `Root()`: the data of the most detailed zoom level.
    pub const fn root(&self) -> &T {
        &self.0[0]
    }
}

impl<T> From<[T; index(ZoomLevel::END)]> for SpriteCollMap<T> {
    fn from(data: [T; index(ZoomLevel::END)]) -> Self {
        Self(data)
    }
}

/// `data[to_underlying(zoom)]`; a level outside the map fails the bounds check.
#[expect(clippy::cast_sign_loss, reason = "`data[to_underlying(zoom)]`")]
const fn index(zoom: ZoomLevel) -> usize {
    zoom.to_underlying() as usize
}

impl<T> Index<ZoomLevel> for SpriteCollMap<T> {
    type Output = T;
    fn index(&self, index: ZoomLevel) -> &T {
        &self.0[self::index(index)]
    }
}

impl<T> IndexMut<ZoomLevel> for SpriteCollMap<T> {
    fn index_mut(&mut self, index: ZoomLevel) -> &mut T {
        &mut self.0[self::index(index)]
    }
}

/// `SpriteLoader::CommonPixel`: definition of a common pixel in `OpenTTD`'s realm.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommonPixel {
    /// Red-channel
    pub r: u8,
    /// Green-channel
    pub g: u8,
    /// Blue-channel
    pub b: u8,
    /// Alpha-channel
    pub a: u8,
    /// Remap-channel
    pub m: u8,
}

/// `SpriteLoader::Sprite`: structure for passing information from the sprite loader to the
/// blitter. The loader owns the pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    /// Height of the sprite
    pub height: u16,
    /// Width of the sprite
    pub width: u16,
    /// The x-offset of where the sprite will be drawn
    pub x_offs: i16,
    /// The y-offset of where the sprite will be drawn
    pub y_offs: i16,
    /// The colour components of the sprite with useful information.
    pub colours: SpriteComponents,
    /// The sprite itself
    pub data: *mut CommonPixel,
}

impl Sprite {
    /// The sprite's pixels, row by row.
    #[expect(unsafe_code, reason = "a slice over the loader's pixels")]
    pub(crate) fn pixels(&self) -> &[CommonPixel] {
        // SAFETY: The module's contract; the borrow ends with the encoding.
        unsafe {
            ffi_slice(
                self.data,
                usize::from(self.width) * usize::from(self.height),
            )
        }
    }
}

/// `SpriteLoader::SpriteCollection`: a collection of sprites, one for each zoom level.
pub type SpriteCollection = SpriteCollMap<Sprite>;

crate::abi::shared_records! {
    fn abi_record;
    /// `SpriteAllocator`: something that can allocate memory for a sprite.
    #[derive(Debug)]
    "OpenTTDSpriteAllocator" ["spriteloader"] => pub struct SpriteAllocator {
        /// The allocator `allocate` works for.
        pub context: *mut c_void,
        /// `AllocatePtr(size)` of the context: memory for a sprite of `size` bytes.
        pub allocate: extern "C" fn(*mut c_void, usize) -> *mut c_void,
    }
}

impl SpriteAllocator {
    /// Allocate a sprite with `data_size` bytes of data after its header, and set the header
    /// from the `root` sprite.
    #[expect(unsafe_code, reason = "stores the header in the allocator's memory")]
    pub(crate) fn allocate_sprite(&mut self, root: &Sprite, data_size: usize) -> *mut CachedSprite {
        let size = size_of::<CachedSprite>() + data_size;
        let dest_sprite: *mut CachedSprite = (self.allocate)(self.context, size).cast();
        // SAFETY: The module's contract: the memory holds the header and is aligned for it.
        unsafe {
            dest_sprite.write(CachedSprite {
                height: root.height,
                width: root.width,
                x_offs: root.x_offs,
                y_offs: root.y_offs,
            });
        }
        dest_sprite
    }
}

/// `SpriteEncoder`: something that can encode a sprite.
pub trait SpriteEncoder {
    /// `Is32BppSupported`: can the sprite encoder make use of RGBA sprites?
    fn is_32bpp_supported(&self) -> bool;

    /// `Encode`: convert a sprite from the loader to our own format, in memory of `allocator`.
    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut CachedSprite;

    /// `GetSpriteAlignment`: the value which the height and width on a sprite have to be
    /// aligned by, or 0 if any alignment is accepted.
    fn sprite_alignment(&self) -> u32 {
        0
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "SpriteLoader::CommonPixel" ["blitter"] => CommonPixel { r, g, b, a, m, };
    "SpriteLoader::Sprite" ["blitter"] => Sprite { height, width, x_offs, y_offs, colours, data, };
    "SpriteLoader::SpriteCollection" ["blitter"] => SpriteCollection { };
}
