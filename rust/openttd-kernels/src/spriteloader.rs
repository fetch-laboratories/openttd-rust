/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Base for loading sprites, from `spriteloader/spriteloader.hpp`: what a loader hands to a
//! blitter, and what a blitter needs to encode it.
//!
//! Contract: a [`Sprite`] with a size has the pixels its loader allocated, `width * height` of
//! them, initialized; they stay unchanged while the sprite is encoded. There is one set of pixel
//! buffers, one for each zoom level: allocating the data of a level ends the pixels that a sprite
//! had there. It is used under the game-state mutex or at startup. A [`SpriteAllocator`]
//! lives for the call that takes it, and returns memory of the size asked for, aligned for
//! any record.

pub(crate) mod grf;
pub(crate) mod makeindexed;

use crate::game_state::GameState;
use crate::gfx_type::SpriteType;
use crate::services::{ffi_slice, ffi_slice_mut};
use crate::spritecache_type::Sprite as CachedSprite;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;
use std::ops::{Index, IndexMut};

/// `SpriteComponent`: the different colour components a sprite can have.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteComponent(u8);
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
impl SpriteComponents {
    /// `MASK`: mask of valid values.
    pub const MASK: u8 = Self(0)
        .set(SpriteComponent::RGB)
        .set(SpriteComponent::Alpha)
        .set(SpriteComponent::Palette)
        .0;
    /// `{SpriteComponent::Palette}`: palette data alone.
    pub const PALETTE: Self = Self(0).set(SpriteComponent::Palette);

    /// `SpriteComponents{data}`: the valid bits of `data`.
    pub(crate) const fn from_data(data: u8) -> Self {
        Self(data & Self::MASK)
    }

    /// The bytes of a pixel with these components in a GRF.
    pub(crate) fn pixel_size(self) -> usize {
        let mut bpp = 0;
        if self.test(SpriteComponent::RGB) {
            bpp += 3; // Has RGB data.
        }
        if self.test(SpriteComponent::Alpha) {
            bpp += 1; // Has alpha data.
        }
        if self.test(SpriteComponent::Palette) {
            bpp += 1; // Has palette data.
        }
        bpp
    }
}

/// `SpriteCollMap`: map zoom level to data.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SpriteCollMap<T>([T; index(ZoomLevel::End)]);

impl<T> SpriteCollMap<T> {
    /// `Root()`: the data of the most detailed zoom level.
    pub const fn root(&self) -> &T {
        &self.0[0]
    }
}

impl<T> From<[T; index(ZoomLevel::End)]> for SpriteCollMap<T> {
    fn from(data: [T; index(ZoomLevel::End)]) -> Self {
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

impl Default for Sprite {
    /// A sprite without a size, before its loader fills it.
    fn default() -> Self {
        Self {
            height: 0,
            width: 0,
            x_offs: 0,
            y_offs: 0,
            colours: SpriteComponents::default(),
            data: std::ptr::null_mut(),
        }
    }
}

/// `SpriteLoader::Sprite::buffer`: allocated memory to pass sprite data around. This is to prevent
/// thousands of malloc + frees just to load a sprite.
static BUFFER: GameState<[Vec<CommonPixel>; index(ZoomLevel::End)]> =
    GameState::new([const { Vec::new() }; _]);

/// `buffer[zoom].ZeroAllocate(size)`: `size` empty pixels for a sprite at `zoom`.
#[expect(unsafe_code, reason = "resizes the static buffer of one zoom level")]
fn zero_allocate(zoom: ZoomLevel, size: usize) -> *mut CommonPixel {
    // SAFETY: The module's contract; the borrow ends with this function.
    let buffer = unsafe { &mut (*BUFFER.get())[index(zoom)] };
    buffer.clear();
    buffer.resize(size, CommonPixel::default());
    buffer.as_mut_ptr()
}

impl Sprite {
    /// `AllocateData`: allocate the sprite data of this sprite, as many empty pixels as its size
    /// has, in the buffer of the zoom level.
    pub(crate) fn allocate_data(&mut self, zoom: ZoomLevel) {
        self.data = zero_allocate(zoom, usize::from(self.width) * usize::from(self.height));
    }

    /// The sprite's pixels, row by row, for the loader that fills them.
    #[expect(unsafe_code, reason = "a slice over the loader's pixels")]
    pub(crate) fn pixels_mut(&mut self) -> &mut [CommonPixel] {
        // SAFETY: The module's contract; the borrow of the sprite covers its buffer.
        unsafe {
            ffi_slice_mut(
                self.data,
                usize::from(self.width) * usize::from(self.height),
            )
        }
    }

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
    /// A C++ `SpriteEncoder`, which encodes into the memory of a C++ allocator. Only the console
    /// fixture of the sprite cache (`sprite-cache-console.cpp`) has one.
    #[derive(Debug)]
    "OpenTTDSpriteEncoder" ["spriteloader"] => pub struct NativeSpriteEncoder {
        /// The encoder.
        pub context: *mut c_void,
        /// `Encode` of the context, of a `SpriteCollection` into a `Sprite`.
        pub encode: extern "C" fn(
            *mut c_void,
            SpriteType,
            *const c_void,
            *mut SpriteAllocator,
        ) -> *mut c_void,
        /// `GetSpriteAlignment()` of the context.
        pub sprite_alignment: u32,
        /// `Is32BppSupported()` of the context.
        pub is_32bpp_supported: bool,
    }
}

impl SpriteEncoder for NativeSpriteEncoder {
    fn is_32bpp_supported(&self) -> bool {
        self.is_32bpp_supported
    }

    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut CachedSprite {
        let sprite = std::ptr::from_ref(sprite).cast();
        (self.encode)(self.context, sprite_type, sprite, allocator).cast()
    }

    fn sprite_alignment(&self) -> u32 {
        self.sprite_alignment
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

/// `SpriteLoader::Sprite::AllocateData` for the font files, which are C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sprite_allocate_data(
    zoom: ZoomLevel,
    size: usize,
) -> *mut CommonPixel {
    zero_allocate(zoom, size)
}

crate::abi::layouts! {
    fn abi_layout;
    "SpriteLoader::CommonPixel" ["blitter"] => CommonPixel { r, g, b, a, m, };
    "SpriteLoader::Sprite" ["blitter"] => Sprite { height, width, x_offs, y_offs, colours, data, };
    "SpriteLoader::SpriteCollection" ["blitter"] => SpriteCollection { };
}
