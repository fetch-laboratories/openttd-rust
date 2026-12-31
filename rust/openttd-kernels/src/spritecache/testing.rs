/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Sprites that no file has, for the tests of what draws or asks for one.

#[cfg(test)]
use super::with_entry;
use super::{SpriteCache, SpriteData, allocate_sprite_cache, with_cache};
use crate::gfx_type::{SpriteID, SpriteType};
#[cfg(test)]
use std::sync::atomic::{AtomicIsize, Ordering};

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

/// Load the sprite that stands for every one that is missing, of 10 by 10 pixels.
#[cfg(feature = "test-kit")]
pub fn install_missing_sprite() {
    // A sprite's height, width and offsets, and no pixels.
    let sprite: Vec<u8> = [10u16, 10, 0, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    set_sprite(
        crate::sprites::SPR_IMG_QUERY,
        SpriteType::Normal,
        1,
        &sprite,
    );
}

/// Whether the data of `sprite` is loaded.
#[cfg(test)]
pub(crate) fn is_loaded(sprite: SpriteID) -> bool {
    with_entry(sprite, |sc| !sc.ptr.is_null())
}

/// The number of [`SpriteData`] that are not freed.
#[cfg(test)]
static LIVE_DATA: AtomicIsize = AtomicIsize::new(0);

/// Count a [`SpriteData`] that is made or freed.
#[cfg(test)]
pub(super) fn count_data(is_new: bool) {
    LIVE_DATA.fetch_add(if is_new { 1 } else { -1 }, Ordering::Relaxed);
}

/// The number of sprites whose data is in memory, glyphs included.
#[cfg(all(test, windows))]
pub(crate) fn live_data() -> isize {
    LIVE_DATA.load(Ordering::Relaxed)
}
