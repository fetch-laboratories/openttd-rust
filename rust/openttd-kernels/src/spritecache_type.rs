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

crate::abi::layouts! {
    fn abi_layout;
    "Sprite" ["blitter"] => Sprite { height, width, x_offs, y_offs, };
}
