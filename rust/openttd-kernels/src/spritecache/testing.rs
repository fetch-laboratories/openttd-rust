/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Sprites that no file has, for the tests of what draws or asks for one.

#[cfg(test)]
use super::with_entry;
use super::{SpriteCache, SpriteData, allocate_sprite_cache, with_cache};
use crate::gfx_type::{SpriteID, SpriteType};

/// Put a loaded sprite with `data` in the entry `sprite`, without counting its bytes. It has no file,
/// so it only exists at a `file_pos` other than 0.
#[expect(unsafe_code, reason = "fills the allocation this function makes")]
pub(crate) fn set_sprite(sprite: SpriteID, r#type: SpriteType, file_pos: usize, data: &[u8]) {
    let ptr = SpriteData::new(data.len());
    // SAFETY: The new allocation has as many bytes as `data`.
    unsafe { ptr.0.copy_from_nonoverlapping(data.as_ptr(), data.len()) };
    let length = data.len().try_into().expect("a sprite of a test is small");
    allocate_sprite_cache(sprite);
    with_cache(|cache| {
        *cache.entry(sprite) = SpriteCache {
            ptr,
            file_pos,
            length,
            r#type,
            ..SpriteCache::default()
        };
    });
}

/// Whether the data of `sprite` is loaded.
#[cfg(test)]
pub(crate) fn is_loaded(sprite: SpriteID) -> bool {
    with_entry(sprite, |sc| !sc.ptr.is_null())
}
