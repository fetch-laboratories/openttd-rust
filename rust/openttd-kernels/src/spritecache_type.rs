/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to the sprite cache, from `spritecache_type.h`.

/// `Sprite`: data structure describing a sprite.
///
/// The sprite data, in the form of the blitter that encoded it, follows this header in the same
/// allocation; [`Sprite::data`] is its address, and a reference to the header does not cover
/// it.
#[repr(C)]
#[derive(Debug)]
pub struct Sprite {
    /// Height of the sprite.
    pub height: u16,
    /// Width of the sprite.
    pub width: u16,
    /// Number of pixels to shift the sprite to the right.
    pub x_offs: i16,
    /// Number of pixels to shift the sprite downwards.
    pub y_offs: i16,
}

impl Sprite {
    /// `data`: the address of the sprite data of the sprite at `this`.
    pub const fn data(this: *mut Self) -> *mut u8 {
        this.wrapping_add(1).cast()
    }
}

/// `SpriteCacheCtrlFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteCacheCtrlFlag(u8);
impl SpriteCacheCtrlFlag {
    /// Allow use of sprite min zoom setting at 1x in palette mode.
    pub const AllowZoomMin1xPal: Self = Self(0);
    /// Allow use of sprite min zoom setting at 1x in 32bpp mode.
    pub const AllowZoomMin1x32bpp: Self = Self(1);
    /// Allow use of sprite min zoom setting at 2x in palette mode.
    pub const AllowZoomMin2xPal: Self = Self(2);
    /// Allow use of sprite min zoom setting at 2x in 32bpp mode.
    pub const AllowZoomMin2x32bpp: Self = Self(3);
}

/// `SpriteCacheCtrlFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteCacheCtrlFlags(u8);
openttd_core::impl_enum_bitset!(SpriteCacheCtrlFlags, SpriteCacheCtrlFlag, u8; test, set, with);

crate::abi::layouts! {
    fn abi_layout;
    "Sprite" ["blitter"] => Sprite { height, width, x_offs, y_offs, };
}
