/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Caching of sprites (`spritecache.cpp`): the entries of all sprites, the files they come from,
//! and the reading, resizing and padding of a sprite before the blitter encodes it.
//!
//! Contract: everything here runs under the game-state mutex or at startup. Every sprite that is
//! asked for by its number needs the base set's sprites, among them `SPR_IMG_QUERY`.
//!
//! The address of a sprite, which [`get_raw_sprite`] returns, ends only at [`increase_sprite_lru`]
//! (once per game loop), [`gfx_clear_sprite_cache`], [`gfx_clear_font_sprite_cache`],
//! [`gfx_init_sprite_mem`], or [`dup_sprite`] onto its number. Loading a sprite never evicts
//! another, and growing the table moves the entries but not the sprites. A file lives, at one
//! address, until [`gfx_init_sprite_mem`].
//!
//! An encoder, an error box and a debug line can each ask for another sprite. So no borrow of the
//! table lasts longer than one [`with_cache`], and an entry is looked up again after such a call.
//!
//! `_spritecache_bytes_used` is not exact, and stays that way. `LoadNextSprite` replaces the length
//! of an entry whose sprite stays loaded, and `DupSprite` subtracts the length of an entry without
//! a sprite. The count can wrap below zero, and the next [`increase_sprite_lru`] then clears every
//! sprite.

use crate::blitter::current_blitter;
use crate::debug::{debug, format};
use crate::error_func::user_error;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_func::screen::font_zoom;
use crate::gfx_type::{SpriteID, SpriteType};
use crate::math::align;
use crate::owned_record::Owned;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_client;
use crate::sprite_file_type::{SpriteFile, SpriteFileRef};
use crate::spritecache_type::{Sprite, SpriteCacheCtrlFlag, SpriteCacheCtrlFlags};
use crate::spriteloader::grf::{AvailableSprites, SpriteSource};
use crate::spriteloader::{
    self, NativeSpriteEncoder, SpriteAllocator, SpriteCollection, SpriteComponents, SpriteEncoder,
    makeindexed,
};
use crate::sprites::{
    MAX_SPRITES, PALETTE_TO_DARK_BLUE, SPR_IMG_QUERY, SPR_MAPGEN_BEGIN, SPR_MAPGEN_END,
};
use crate::stdio::{SEEK_CUR, SEEK_SET};
use crate::table::palette_convert::{PALMAP_D2W, PALMAP_W2D};
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom};
use crate::zoom_type::{ZoomLevel, ZoomLevels};
use std::alloc::Layout;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::ffi::c_void;

/// `_sprite_cache_size`: default of 4MB spritecache. C++ reads and writes it in place.
#[unsafe(export_name = "_sprite_cache_size")]
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
pub(crate) static SPRITE_CACHE_SIZE: GameState<u32> = GameState::new(4);

/// The data of a loaded sprite: `std::unique_ptr<std::byte[]>`, aligned for any record.
///
/// C++ holds the address, and the sprite aligner writes the sprite's offsets through it, so no
/// `Box` may own the memory. The size of the allocation stands in front of the data, because an
/// entry's `length` can be another one.
#[repr(transparent)]
#[derive(Debug)]
pub(crate) struct SpriteData(*mut u8);

impl SpriteData {
    /// The bytes in front of the data, which also are its alignment.
    const HEADER: usize = 16;

    /// No data.
    const NULL: Self = Self(std::ptr::null_mut());

    /// `std::make_unique<std::byte[]>(size)`: `size` zeroed bytes.
    #[expect(unsafe_code, reason = "makes the allocation this owns")]
    fn new(size: usize) -> Self {
        #[cfg(test)]
        testing::count_data(true);
        let layout = Self::layout(size);
        // SAFETY: The layout has the header's size at least, which the first store fills.
        unsafe {
            let header = std::alloc::alloc_zeroed(layout);
            if header.is_null() {
                std::alloc::handle_alloc_error(layout);
            }
            header.cast::<usize>().write_unaligned(size);
            Self(header.add(Self::HEADER))
        }
    }

    /// The allocation for `size` bytes of data.
    fn layout(size: usize) -> Layout {
        Layout::from_size_align(size + Self::HEADER, Self::HEADER)
            .expect("a sprite is smaller than the address space")
    }

    const fn is_null(&self) -> bool {
        self.0.is_null()
    }

    /// The sprite in the data, which lives as long as this does.
    pub(crate) const fn sprite(&self) -> *const Sprite {
        self.0.cast_const().cast()
    }
}

impl Drop for SpriteData {
    #[expect(unsafe_code, reason = "frees the allocation this owns")]
    fn drop(&mut self) {
        if !self.is_null() {
            #[cfg(test)]
            testing::count_data(false);
            // SAFETY: `new` made the allocation with the size it stored in the header, and only
            // this drop frees it.
            unsafe {
                let header = self.0.sub(Self::HEADER);
                let size = header.cast::<usize>().read_unaligned();
                std::alloc::dealloc(header, Self::layout(size));
            }
        }
    }
}

/// `SpriteCache`: what is known of one sprite.
struct SpriteCache {
    ptr: SpriteData,
    file_pos: usize,
    /// The file the sprite in this entry can be found in.
    file: *mut SpriteFile,
    /// Length of sprite data.
    length: u32,
    id: u32,
    lru: u32,
    /// In some cases a single sprite is misused by two `NewGRF`s. Once as real sprite and once as
    /// recolour sprite. If the recolour sprite gets into the cache it might be drawn as real sprite
    /// which causes enormous trouble.
    r#type: SpriteType,
    /// True iff the user has been warned about incorrect use of this sprite
    warned: bool,
    /// Control flags, see [`SpriteCacheCtrlFlags`]
    control_flags: SpriteCacheCtrlFlags,
}

/// The size of the original's entry, which a debug message prints.
#[cfg(target_pointer_width = "64")]
const _: [(); 40] = [(); size_of::<SpriteCache>()];

impl Default for SpriteCache {
    fn default() -> Self {
        Self {
            ptr: SpriteData::NULL,
            file_pos: 0,
            file: std::ptr::null_mut(),
            length: 0,
            id: 0,
            lru: 0,
            r#type: SpriteType::Invalid,
            warned: false,
            control_flags: SpriteCacheCtrlFlags::default(),
        }
    }
}

/// `GrfSpriteOffset`.
#[derive(Clone, Copy, Default)]
struct GrfSpriteOffset {
    file_pos: usize,
    control_flags: SpriteCacheCtrlFlags,
}

/// The statics of `spritecache.cpp`.
struct Cache {
    /// `_spritecache`.
    entries: Vec<SpriteCache>,
    /// `_spritecache_bytes_used`.
    bytes_used: usize,
    /// `_sprite_lru_counter`.
    lru_counter: u32,
    /// `_sprite_files`.
    files: Vec<Owned<SpriteFile>>,
    /// `_grf_sprite_offsets`: map from sprite numbers to position in the GRF file.
    grf_sprite_offsets: BTreeMap<u32, GrfSpriteOffset>,
}

static CACHE: GameState<Cache> = GameState::new(Cache {
    entries: Vec::new(),
    bytes_used: 0,
    lru_counter: 0,
    files: Vec::new(),
    grf_sprite_offsets: BTreeMap::new(),
});

/// Use the cache in `access`, which calls nothing that uses it too.
#[expect(unsafe_code, reason = "borrows the static for one access")]
fn with_cache<R>(access: impl FnOnce(&mut Cache) -> R) -> R {
    // SAFETY: The module's contract; each `access` here only reaches the cache it gets.
    access(unsafe { &mut *CACHE.get() })
}

/// Use one entry, as [`with_cache`] does.
fn with_entry<R>(sprite: SpriteID, access: impl FnOnce(&mut SpriteCache) -> R) -> R {
    with_cache(|cache| access(cache.entry(sprite)))
}

impl Cache {
    /// `GetSpriteCache`.
    fn entry(&mut self, index: SpriteID) -> &mut SpriteCache {
        &mut self.entries[index as usize]
    }

    /// `SpriteCache::ClearSpriteData`.
    fn clear_sprite_data(&mut self, index: SpriteID) {
        let sc = self.entry(index);
        sc.ptr = SpriteData::NULL;
        let length = sc.length as usize;
        self.bytes_used = self.bytes_used.wrapping_sub(length);
    }

    /// Clear the sprite of each entry that has one and that `is_cleared` selects.
    fn clear_sprites(&mut self, is_cleared: impl Fn(&SpriteCache) -> bool) {
        for index in 0..self.len() {
            let sc = self.entry(index);
            if !sc.ptr.is_null() && is_cleared(sc) {
                self.clear_sprite_data(index);
            }
        }
    }

    /// The candidate for deletion that entry `index` is, when its sprite is loaded.
    fn loaded_sprite(&mut self, index: SpriteID) -> Option<SpriteInfo> {
        let sc = self.entry(index);
        let info = SpriteInfo {
            lru: sc.lru,
            id: index,
            size: sc.length as usize,
        };
        (!sc.ptr.is_null()).then_some(info)
    }

    /// The number of entries.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`static_cast<SpriteID>(_spritecache.size())`"
    )]
    const fn len(&self) -> SpriteID {
        self.entries.len() as SpriteID
    }
}

/// `IsMapgenSpriteID`.
pub(crate) fn is_mapgen_sprite_id(sprite: SpriteID) -> bool {
    (SPR_MAPGEN_BEGIN..SPR_MAPGEN_END).contains(&sprite)
}

/// `AllocateSpriteCache`: make sure that there is an entry `index`.
fn allocate_sprite_cache(index: SpriteID) {
    if index >= get_max_sprite_id() {
        // Add another 1024 items to the 'pool'
        let items = align(index as usize + 1, 1024);

        debug!(
            sprite,
            4,
            "Increasing sprite cache to {items} items ({} bytes)",
            items * size_of::<SpriteCache>()
        );

        with_cache(|cache| cache.entries.resize_with(items, SpriteCache::default));
    }
}

/// `GetCachedSpriteFileByName`: get the cached `SpriteFile` given the name of the file at the disk.
fn get_cached_sprite_file_by_name(filename: &[u8]) -> Option<SpriteFileRef> {
    with_cache(|cache| {
        cache
            .files
            .iter()
            .find(|file| file.get().get_filename() == filename)
            .map(|file| SpriteFileRef::at(file.as_ptr()))
    })
}

/// `OpenCachedSpriteFile`: open/get the `SpriteFile` that is cached for use in the sprite cache.
/// `filename` is the name of the file at the disk, `subdir` the sub directory to search this file
/// in and `palette_remap` whether a palette remap needs to be performed for this file.
pub(crate) fn open_cached_sprite_file(
    filename: &[u8],
    subdir: Subdirectory,
    palette_remap: bool,
) -> SpriteFileRef {
    if let Some(file) = get_cached_sprite_file_by_name(filename) {
        file.seek_to_begin();
        return file;
    }
    let file = Owned::new(SpriteFile::new(filename, subdir, palette_remap));
    let opened = SpriteFileRef::at(file.as_ptr());
    with_cache(|cache| cache.files.push(file));
    opened
}

/// `SkipSpriteData`: skip the given amount of sprite graphics data. `type` is the type of sprite
/// (compressed etc) and `num` the amount of sprites to skip. True if the data could be correctly
/// skipped.
pub(crate) fn skip_sprite_data(file: SpriteFileRef, r#type: u8, mut num: u16) -> bool {
    if r#type & 2 != 0 {
        file.skip_bytes(num.into());
    } else {
        while num > 0 {
            let i = file.read_byte().cast_signed();
            if i >= 0 {
                let size = if i == 0 {
                    0x80
                } else {
                    u16::from(i.unsigned_abs())
                };
                if size > num {
                    return false;
                }
                num -= size;
                file.skip_bytes(size.into());
            } else {
                num = num.wrapping_sub((i >> 3).unsigned_abs().into());
                file.read_byte();
            }
        }
    }
    true
}

/// `SpriteExists`: check if the given Sprite ID exists.
#[must_use]
pub fn sprite_exists(id: SpriteID) -> bool {
    with_cache(|cache| {
        if id >= cache.len() {
            return false;
        }

        // Special case for Sprite ID zero -- its position is also 0...
        if id == 0 {
            return true;
        }
        let sc = cache.entry(id);
        !(sc.file_pos == 0 && sc.file.is_null())
    })
}

/// `GetSpriteType`: get the sprite type of a given sprite.
#[must_use]
pub fn get_sprite_type(sprite: SpriteID) -> SpriteType {
    if !sprite_exists(sprite) {
        return SpriteType::Invalid;
    }
    with_entry(sprite, |sc| sc.r#type)
}

/// `GetSpriteLocalID`: get the GRF-local sprite id of a given sprite.
#[must_use]
pub fn get_sprite_local_id(sprite: SpriteID) -> u32 {
    if !sprite_exists(sprite) {
        return 0;
    }
    with_entry(sprite, |sc| sc.id)
}

/// `GetSpriteCountForFile`: count the sprites which originate from a specific file, by its name, in
/// a range of `SpriteID`s.
pub(crate) fn get_sprite_count_for_file(
    filename: &[u8],
    sprites: std::ops::Range<SpriteID>,
) -> u32 {
    let Some(file) = get_cached_sprite_file_by_name(filename) else {
        return 0;
    };

    let mut count = 0;
    for i in sprites {
        if sprite_exists(i) && with_entry(i, |sc| sc.file) == file.as_ptr() {
            count += 1;
            debug!(sprite, 4, "Sprite: {i}");
        }
    }
    count
}

/// `GetMaxSpriteID`: get a reasonable upper-bound estimate of the maximum `SpriteID` used.
///
/// There will be no sprites with a higher `SpriteID`, although there might be up to roughly a
/// thousand unused `SpriteID`s below this number. It's actually the number of spritecache items.
#[must_use]
pub fn get_max_sprite_id() -> SpriteID {
    with_cache(|cache| cache.len())
}

/// Number of cached [`SpriteFile`]s (`GetCachedSpriteFiles().size()`).
#[must_use]
pub fn cached_sprite_file_count() -> usize {
    with_cache(|cache| cache.files.len())
}

/// `GetOriginFile`: the origin [`SpriteFile`] of `sprite`, or null if absent.
fn origin_file_ptr(sprite: SpriteID) -> *mut SpriteFile {
    if !sprite_exists(sprite) {
        return std::ptr::null_mut();
    }
    with_entry(sprite, |sc| sc.file)
}

/// Format `string` with `[Text(simplified_filename), Integer(local_id)]` for the cached
/// [`SpriteFile`] at `index` without allocating an intermediate filename copy.
#[expect(unsafe_code, reason = "borrows the pinned cached sprite file's name")]
#[must_use]
pub fn format_cached_sprite_file_string(
    index: usize,
    string: crate::strings_type::StringID,
    local_id: u64,
) -> Vec<u8> {
    let file: *const SpriteFile = with_cache(|cache| cache.files[index].as_ptr());
    // SAFETY: The module's contract: every cached file stays at its address until
    // `gfx_init_sprite_mem`, and `get_string` does not reset the sprite cache.
    let name = unsafe { (*file).get_simplified_filename() };
    crate::strings_func::get_string(
        string,
        [
            crate::strings_type::StringParameterData::String(name),
            crate::strings_type::StringParameterData::Integer(local_id),
        ],
    )
}

/// Format `string` with `[prefix..., Text(simplified_filename), Integer(local_id)]` for the
/// origin [`SpriteFile`] of `sprite` (`GetOriginFile(sprite)`), or `None` if `sprite` has no
/// origin file.
#[expect(unsafe_code, reason = "borrows the pinned origin sprite file's name")]
#[must_use]
pub fn format_origin_file_string(
    sprite: SpriteID,
    string: crate::strings_type::StringID,
    prefix: &[u64],
    local_id: u64,
) -> Option<Vec<u8>> {
    use crate::strings_type::StringParameterData::{Integer, String as Text};
    let file = origin_file_ptr(sprite);
    if file.is_null() {
        return None;
    }
    // SAFETY: The module's contract: every cached file stays at its address until
    // `gfx_init_sprite_mem`, and `get_string` does not reset the sprite cache.
    let name = unsafe { (*file).get_simplified_filename() };
    let formatted = match prefix {
        [] => crate::strings_func::get_string(string, [Text(name), Integer(local_id)]),
        [a] => {
            crate::strings_func::get_string(string, [Integer(*a), Text(name), Integer(local_id)])
        }
        [a, b] => crate::strings_func::get_string(
            string,
            [Integer(*a), Integer(*b), Text(name), Integer(local_id)],
        ),
        _ => crate::services_assert::not_reached(),
    };
    Some(formatted)
}

/// `GetSprite(sprite, SpriteType::Normal)`'s `(x_offs, y_offs)`, fetched once.
#[expect(unsafe_code, reason = "field-sized loads of the loaded sprite header")]
#[must_use]
pub fn sprite_offsets(sprite: SpriteID) -> (i16, i16) {
    let spr = get_sprite(sprite, SpriteType::Normal);
    (
        crate::raw_field::read_field!(spr, x_offs),
        crate::raw_field::read_field!(spr, y_offs),
    )
}

/// `GetSprite(sprite, SpriteType::Normal)`'s `(width, height, x_offs, y_offs)`, fetched once.
#[expect(unsafe_code, reason = "field-sized loads of the loaded sprite header")]
#[must_use]
pub fn sprite_size_and_offsets(sprite: SpriteID) -> (u16, u16, i16, i16) {
    let spr = get_sprite(sprite, SpriteType::Normal);
    (
        crate::raw_field::read_field!(spr, width),
        crate::raw_field::read_field!(spr, height),
        crate::raw_field::read_field!(spr, x_offs),
        crate::raw_field::read_field!(spr, y_offs),
    )
}

/// Fetch `GetSprite(sprite, SpriteType::Normal)` once, add `(dx, dy)` to its `(x_offs, y_offs)`
/// in place, and return the pre-nudge `(x_offs, y_offs)`.
#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of the loaded sprite header"
)]
#[must_use]
pub fn nudge_sprite_offsets(sprite: SpriteID, dx: i16, dy: i16) -> (i16, i16) {
    let spr = get_sprite(sprite, SpriteType::Normal);
    let old_x = crate::raw_field::read_field!(spr, x_offs);
    let old_y = crate::raw_field::read_field!(spr, y_offs);
    crate::raw_field::write_field!(spr, x_offs, old_x.wrapping_add(dx));
    crate::raw_field::write_field!(spr, y_offs, old_y.wrapping_add(dy));
    (old_x, old_y)
}

/// `ResizeSpriteIn`: scale the sprite at `src` up to `tgt`. False when it would be too large.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the `int` products in the sprite's 16-bit offsets"
)]
fn resize_sprite_in(sprite: &mut SpriteCollection, src: ZoomLevel, tgt: ZoomLevel) -> bool {
    let levels = i32::from(src.to_underlying()) - i32::from(tgt.to_underlying());
    let scaled_1 = 1u16 << levels;
    let src_sprite = sprite[src];

    // Check for possible memory overflow.
    let (Some(width), Some(height)) = (
        src_sprite.width.checked_mul(scaled_1),
        src_sprite.height.checked_mul(scaled_1),
    ) else {
        return false;
    };

    let dest_sprite = &mut sprite[tgt];
    dest_sprite.width = width;
    dest_sprite.height = height;
    dest_sprite.x_offs = (i32::from(src_sprite.x_offs) << levels) as i16;
    dest_sprite.y_offs = (i32::from(src_sprite.y_offs) << levels) as i16;
    dest_sprite.colours = src_sprite.colours;

    dest_sprite.allocate_data(tgt);
    if width == 0 {
        return true;
    }

    let scaled_1 = usize::from(scaled_1);
    let dst_rows = dest_sprite
        .pixels_mut()
        .chunks_exact_mut(usize::from(width));
    for (y, dst_ln) in dst_rows.enumerate() {
        let src_width = usize::from(src_sprite.width);
        let src_ln = &src_sprite.pixels()[y / scaled_1 * src_width..][..src_width];
        for (dst, src) in dst_ln.chunks_exact_mut(scaled_1).zip(src_ln) {
            dst.fill(*src);
        }
    }

    true
}

/// The size of the most detailed level at `zoom`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "scaling a 16-bit size down leaves one"
)]
fn un_scale_size(size: u16, zoom: ZoomLevel) -> u16 {
    un_scale_by_zoom(size.into(), zoom) as u16
}

/// The offset of the most detailed level at `zoom`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "scaling a 16-bit offset down leaves one"
)]
fn un_scale_offs(offs: i16, zoom: ZoomLevel) -> i16 {
    un_scale_by_zoom(offs.into(), zoom) as i16
}

/// `ResizeSpriteOut`: make the sprite at `zoom` from the one a level below it.
fn resize_sprite_out(sprite: &mut SpriteCollection, zoom: ZoomLevel) {
    let root_sprite = *sprite.root();
    let src_sprite = sprite[zoom - 1];
    let dest_sprite = &mut sprite[zoom];

    // Algorithm based on 32bpp_Optimized::ResizeSprite()
    dest_sprite.width = un_scale_size(root_sprite.width, zoom);
    dest_sprite.height = un_scale_size(root_sprite.height, zoom);
    dest_sprite.x_offs = un_scale_offs(root_sprite.x_offs, zoom);
    dest_sprite.y_offs = un_scale_offs(root_sprite.y_offs, zoom);
    dest_sprite.colours = root_sprite.colours;

    dest_sprite.allocate_data(zoom);
    if dest_sprite.width == 0 {
        return;
    }

    // Every second row, and of it every second pixel or the one after it that is not transparent.
    let width = usize::from(dest_sprite.width);
    let src_rows = src_sprite
        .pixels()
        .chunks_exact(src_sprite.width.into())
        .step_by(2);
    for (dst_ln, src_ln) in dest_sprite
        .pixels_mut()
        .chunks_exact_mut(width)
        .zip(src_rows)
    {
        for (dst, src) in dst_ln.iter_mut().zip(src_ln.chunks(2)) {
            *dst = *src.get(1).filter(|second| second.a != 0).unwrap_or(&src[0]);
        }
    }
}

/// The padding of a sprite.
struct Padding {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

/// `PadSingleSprite`: false when the sprite would be too large.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original subtracts the `uint` padding from the sprite's 16-bit offsets"
)]
fn pad_single_sprite(sprite: &mut spriteloader::Sprite, zoom: ZoomLevel, pad: &Padding) -> bool {
    let src_width = usize::from(sprite.width);
    let (Ok(width), Ok(height)) = (
        u16::try_from(src_width + pad.left + pad.right),
        u16::try_from(usize::from(sprite.height) + pad.top + pad.bottom),
    ) else {
        return false;
    };

    // Copy source data and reallocate sprite memory.
    let src_data = sprite.pixels().to_vec();

    // Update sprite size.
    sprite.width = width;
    sprite.height = height;
    sprite.x_offs = sprite.x_offs.wrapping_sub(pad.left as i16);
    sprite.y_offs = sprite.y_offs.wrapping_sub(pad.top as i16);
    sprite.allocate_data(zoom);

    // Copy with padding to destination. The top, bottom, left and right padding is empty already.
    if src_width != 0 {
        let rows = sprite.pixels_mut().chunks_exact_mut(width.into());
        for (dst_ln, src_ln) in rows.skip(pad.top).zip(src_data.chunks_exact(src_width)) {
            dst_ln[pad.left..][..src_width].copy_from_slice(src_ln);
        }
    }

    true
}

/// `Align` of an `int` that is not negative.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "`Align<int>` of the size of a sprite"
)]
const fn align_size(size: i32, alignment: u32) -> i32 {
    align(size as usize, alignment as usize) as i32
}

/// `PadSprites`: false when a sprite would be too large.
fn pad_sprites(
    sprite: &mut SpriteCollection,
    sprite_avail: ZoomLevels,
    encoder: &dyn SpriteEncoder,
) -> bool {
    // Get minimum top left corner coordinates.
    let mut min_left = i32::MAX;
    let mut min_top = i32::MAX;
    for zoom in sprite_avail.iter() {
        min_left = min_left.min(scale_by_zoom(sprite[zoom].x_offs.into(), zoom));
        min_top = min_top.min(scale_by_zoom(sprite[zoom].y_offs.into(), zoom));
    }

    // How far a sprite starts after the minimum corner.
    let before = |offs: i16, min: i32, zoom| i32::from(offs) - un_scale_by_zoom(min, zoom);

    // Get maximum dimensions taking necessary padding at the top left into account.
    let mut max_width = i32::MIN;
    let mut max_height = i32::MIN;
    for zoom in sprite_avail.iter() {
        let cur_sprite = &sprite[zoom];
        let width = i32::from(cur_sprite.width) + before(cur_sprite.x_offs, min_left, zoom);
        let height = i32::from(cur_sprite.height) + before(cur_sprite.y_offs, min_top, zoom);
        max_width = max_width.max(scale_by_zoom(width, zoom));
        max_height = max_height.max(scale_by_zoom(height, zoom));
    }

    // Align height and width if required to match the needs of the sprite encoder.
    let align = encoder.sprite_alignment();
    if align != 0 {
        max_width = align_size(max_width, align);
        max_height = align_size(max_height, align);
    }

    // Pad sprites where needed.
    for zoom in sprite_avail.iter() {
        let cur_sprite = &mut sprite[zoom];
        // Scaling the sprite dimensions in the blitter is done with rounding up,
        // so a negative padding here is not an error.
        let positive = |padding: i32| usize::try_from(padding).unwrap_or(0);
        let left = before(cur_sprite.x_offs, min_left, zoom).max(0);
        let top = before(cur_sprite.y_offs, min_top, zoom).max(0);
        let pad = Padding {
            left: positive(left),
            top: positive(top),
            right: positive(un_scale_by_zoom(max_width, zoom) - i32::from(cur_sprite.width) - left),
            bottom: positive(
                un_scale_by_zoom(max_height, zoom) - i32::from(cur_sprite.height) - top,
            ),
        };

        if (pad.left > 0 || pad.right > 0 || pad.top > 0 || pad.bottom > 0)
            && !pad_single_sprite(cur_sprite, zoom, &pad)
        {
            return false;
        }
    }

    true
}

/// `ResizeSprites`: make every zoom level that is not available. False when a sprite would be too
/// large.
fn resize_sprites(
    sprite: &mut SpriteCollection,
    mut sprite_avail: ZoomLevels,
    encoder: &dyn SpriteEncoder,
) -> bool {
    // Create a fully zoomed image if it does not exist
    let first_avail = sprite_avail.iter().next().unwrap_or(ZoomLevel::End);
    if first_avail != ZoomLevel::End && first_avail != ZoomLevel::Min {
        if !resize_sprite_in(sprite, first_avail, ZoomLevel::Min) {
            return false;
        }
        sprite_avail = sprite_avail.set(ZoomLevel::Min);
    }

    // Pad sprites to make sizes match.
    if !pad_sprites(sprite, sprite_avail, encoder) {
        return false;
    }

    // Create other missing zoom levels
    for zoom in ZoomLevel::range_inclusive(ZoomLevel::In2x, ZoomLevel::Max) {
        if sprite_avail.test(zoom) {
            // Check that size and offsets match the fully zoomed image.
            let (root_sprite, dest_sprite) = (sprite.root(), &sprite[zoom]);
            native_assert!(dest_sprite.width == un_scale_size(root_sprite.width, zoom));
            native_assert!(dest_sprite.height == un_scale_size(root_sprite.height, zoom));
            native_assert!(dest_sprite.x_offs == un_scale_offs(root_sprite.x_offs, zoom));
            native_assert!(dest_sprite.y_offs == un_scale_offs(root_sprite.y_offs, zoom));
        } else {
            // Zoom level is not available, or unusable, so create it
            resize_sprite_out(sprite, zoom);
        }
    }

    // Replace sprites with higher resolution than the desired maximum source resolution with scaled
    // up sprites, if not already done.
    let sprite_zoom_min = settings_client().gui.sprite_zoom_min.get();
    if first_avail < sprite_zoom_min {
        let mut zoom = ZoomLevel::Normal.min(sprite_zoom_min);
        while zoom > ZoomLevel::Min {
            resize_sprite_in(sprite, zoom, zoom - 1);
            zoom = zoom - 1;
        }
    }

    true
}

/// `ReadRecolourSprite`: load a recolour sprite into memory. `num` is the size of the sprite in the
/// GRF and `file_pos` its position.
#[expect(unsafe_code, reason = "fills the allocation this function makes")]
fn read_recolour_sprite(file: SpriteFileRef, file_pos: usize, num: u32) -> CacheAllocation {
    // "Normal" recolour sprites are ALWAYS 257 bytes. Then there is a small
    // number of recolour sprites that are 17 bytes that only exist in DOS
    // GRFs which are the same as 257 byte recolour sprites, but with the last
    // 240 bytes zeroed.
    const RECOLOUR_SPRITE_SIZE: usize = 257;
    let num = num as usize;
    let size = num.max(RECOLOUR_SPRITE_SIZE);
    let data = SpriteData::new(size);
    // SAFETY: The new allocation has `size` initialized bytes, which nothing else reaches yet.
    let dest = unsafe { std::slice::from_raw_parts_mut(data.0, size) };

    file.seek_to(file_pos, SEEK_SET);
    if file.needs_palette_remap() {
        // Only a few recolour sprites are less than 257 bytes
        let mut dest_tmp = vec![0; size];
        file.read_block(&mut dest_tmp[..num]);

        // The data of index 0 is never used; "literal 00" according to the (New)GRF specs.
        for (dest, d2w) in dest[1..].iter_mut().zip(PALMAP_D2W) {
            *dest = PALMAP_W2D[usize::from(dest_tmp[usize::from(d2w) + 1])];
        }
    } else {
        file.read_block(&mut dest[..num]);
    }

    CacheAllocation { data, size }
}

/// `ReadSprite`: read a sprite from disk. `id` is the sprite's number, `sprite_type` its type and
/// `encoder` the sprite encoder to use, the current blitter if no other is given.
fn read_sprite(
    id: SpriteID,
    sprite_type: SpriteType,
    allocator: &mut SpriteAllocator,
    encoder: Option<&dyn SpriteEncoder>,
) -> *mut c_void {
    // Use current blitter if no other sprite encoder is given.
    let encoder = encoder.unwrap_or_else(|| current_blitter());

    let source = with_entry(id, |sc| SpriteSource {
        file: SpriteFileRef::at(sc.file),
        file_pos: sc.file_pos,
        sprite_type: sc.r#type,
        control_flags: sc.control_flags,
    });

    native_assert!(sprite_type != SpriteType::Recolour);
    native_assert!(is_mapgen_sprite_id(id) == (sprite_type == SpriteType::MapGen));
    native_assert!(source.sprite_type == sprite_type);

    debug!(sprite, 9, "Load sprite {id}");

    let mut sprite = SpriteCollection::default();
    let mut avail = AvailableSprites::default();
    let is_32bpp_supported = encoder.is_32bpp_supported();

    let mut sprite_avail = ZoomLevels::default();
    if sprite_type != SpriteType::MapGen && is_32bpp_supported {
        // Try for 32bpp sprites first.
        sprite_avail = source.load_sprite(&mut sprite, true, &mut avail);
    }
    if sprite_avail.is_empty() {
        sprite_avail = source.load_sprite(&mut sprite, false, &mut avail);
        if sprite_type == SpriteType::Normal
            && !avail.bpp32.is_empty()
            && !is_32bpp_supported
            && sprite_avail.is_empty()
        {
            // No 8bpp available, try converting from 32bpp.
            sprite_avail = makeindexed::load_sprite(&source, &mut sprite, &mut avail);
        }
    }

    if sprite_avail.is_empty() {
        if sprite_type == SpriteType::MapGen {
            return std::ptr::null_mut();
        }
        if id == SPR_IMG_QUERY {
            user_error(b"Okay... something went horribly wrong. I couldn't load the fallback sprite. What should I do?");
        }
        return get_raw_sprite(
            SPR_IMG_QUERY,
            SpriteType::Normal,
            Some(allocator),
            Some(encoder),
        );
    }

    if sprite_type == SpriteType::MapGen {
        return store_mapgen_sprite(sprite.root(), allocator);
    }

    if !resize_sprites(&mut sprite, sprite_avail, encoder) {
        if id == SPR_IMG_QUERY {
            user_error(b"Okay... something went horribly wrong. I couldn't resize the fallback sprite. What should I do?");
        }
        return get_raw_sprite(
            SPR_IMG_QUERY,
            SpriteType::Normal,
            Some(allocator),
            Some(encoder),
        );
    }

    if sprite_type == SpriteType::Font && font_zoom() != ZoomLevel::Min {
        // Make ZoomLevel::Min the desired font zoom level.
        sprite[ZoomLevel::Min] = sprite[font_zoom()];
    }

    encoder.encode(sprite_type, &sprite, allocator).cast()
}

/// Store a map generator sprite.
///
/// Ugly hack to work around the problem that the old landscape generator assumes that those
/// sprites are stored uncompressed in the memory, and they are only read directly by the code,
/// never send to the blitter. So do not send it to the blitter (which will result in a data array
/// in the format the blitter likes most), but extract the data directly and store that as sprite.
/// Ugly: yes. Other solution: no. Blame the original author or something ;) The image should
/// really have been a data-stream (so type = 0xFF basically).
#[expect(unsafe_code, reason = "fills the data of the sprite it allocates")]
fn store_mapgen_sprite(
    root_sprite: &spriteloader::Sprite,
    allocator: &mut SpriteAllocator,
) -> *mut c_void {
    let src = root_sprite.pixels();
    let s = allocator.allocate_sprite(root_sprite, src.len());
    let dest = Sprite::data(s);
    for (i, pixel) in src.iter().enumerate() {
        // SAFETY: The sprite was allocated with a byte for each pixel.
        unsafe { dest.add(i).write(pixel.m) };
    }
    s.cast()
}

/// `GetGRFSpriteOffset`: get the file offset for a specific sprite, by its number, in the sprite
/// section of a GRF. The position of the sprite in the sprite section or `SIZE_MAX` if no such
/// sprite is present.
pub(crate) fn get_grf_sprite_offset(id: u32) -> usize {
    with_cache(|cache| {
        cache
            .grf_sprite_offsets
            .get(&id)
            .map_or(usize::MAX, |offset| offset.file_pos)
    })
}

/// The flags that an image in the sprite section gives its sprite, by its colour components and its
/// GRF zoom.
fn control_flags_of(colour: SpriteComponents, zoom: u8) -> SpriteCacheCtrlFlags {
    let is_32bpp = colour != SpriteComponents::PALETTE;
    let (min_1x, min_2x) = if is_32bpp {
        (
            SpriteCacheCtrlFlag::AllowZoomMin1x32bpp,
            SpriteCacheCtrlFlag::AllowZoomMin2x32bpp,
        )
    } else {
        (
            SpriteCacheCtrlFlag::AllowZoomMin1xPal,
            SpriteCacheCtrlFlag::AllowZoomMin2xPal,
        )
    };
    let flags = SpriteCacheCtrlFlags::default();
    match zoom {
        _ if !colour.is_any() => flags,
        0 => flags.set(min_1x).set(min_2x), // ZoomLevel::Normal (normal zoom)
        2 => flags.set(min_2x),             // ZoomLevel::In2x (2x zoomed in)
        _ => flags,
    }
}

/// `ReadGRFSpriteOffsets`: parse the sprite section of GRFs.
pub(crate) fn read_grf_sprite_offsets(file: SpriteFileRef) {
    let mut offsets = BTreeMap::new();

    if file.get_container_version() >= 2 {
        // Seek to sprite section of the GRF.
        let data_offset = file.read_dword() as usize;
        let old_pos = file.get_pos();
        file.seek_to(data_offset, SEEK_CUR);

        let mut offset = GrfSpriteOffset::default();

        // Loop over all sprite section entries and store the file
        // offset for each newly encountered ID.
        let mut prev_id = 0;
        loop {
            let id = file.read_dword();
            if id == 0 {
                break;
            }
            if id != prev_id {
                offsets.insert(prev_id, offset);
                offset = GrfSpriteOffset {
                    file_pos: file.get_pos().wrapping_sub(4),
                    control_flags: SpriteCacheCtrlFlags::default(),
                };
            }
            prev_id = id;
            let mut length = file.read_dword();
            if length > 0 {
                let colour = SpriteComponents::from_data(file.read_byte());
                length -= 1;
                if length > 0 {
                    let zoom = file.read_byte();
                    length -= 1;
                    offset.control_flags =
                        offset.control_flags.with(control_flags_of(colour, zoom));
                }
            }
            file.skip_bytes(length as usize);
        }
        if prev_id != 0 {
            offsets.insert(prev_id, offset);
        }

        // Continue processing the data section.
        file.seek_to(old_pos, SEEK_SET);
    }

    with_cache(|cache| cache.grf_sprite_offsets = offsets);
}

/// The place, the type and the control flags of the sprite at the position of `file`, whose size is
/// `num` and whose type in the GRF `grf_type`. `None` when there is none to load.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SkipSpriteData` takes the low 16 bits of the size"
)]
fn read_sprite_place(
    file: SpriteFileRef,
    start_pos: usize,
    num: u32,
    grf_type: u8,
) -> Option<(GrfSpriteOffset, SpriteType)> {
    let has_sprite_section = file.get_container_version() >= 2;
    if grf_type == 0xFF {
        // Some NewGRF files have "empty" pseudo-sprites which are 1
        // byte long. Catch these so the sprites won't be displayed.
        if num == 1 {
            file.read_byte();
            return None;
        }
        let place = GrfSpriteOffset {
            file_pos: file.get_pos(),
            ..GrfSpriteOffset::default()
        };
        file.skip_bytes(num as usize);
        Some((place, SpriteType::Recolour))
    } else if has_sprite_section && grf_type == 0xFD {
        if num != 4 {
            // Invalid sprite section include, ignore.
            file.skip_bytes(num as usize);
            return None;
        }
        // It is not an error if no sprite with the provided ID is found in the sprite section.
        let id = file.read_dword();
        let place = with_cache(|cache| cache.grf_sprite_offsets.get(&id).copied());
        let missing = GrfSpriteOffset {
            file_pos: usize::MAX,
            ..GrfSpriteOffset::default()
        };
        Some((place.unwrap_or(missing), SpriteType::Normal))
    } else {
        file.skip_bytes(7);
        let is_skipped = skip_sprite_data(file, grf_type, num.wrapping_sub(8) as u16);
        // Inline sprites are not supported for container version >= 2.
        let place = GrfSpriteOffset {
            file_pos: start_pos,
            ..GrfSpriteOffset::default()
        };
        (is_skipped && !has_sprite_section).then_some((place, SpriteType::Normal))
    }
}

/// `LoadNextSprite`: load a real or recolour sprite. `load_index` is the global sprite index, `file`
/// the GRF to load from and `file_sprite_id` the sprite number in the GRF. True if a valid sprite
/// was loaded, false on any error.
pub(crate) fn load_next_sprite(
    load_index: SpriteID,
    file: SpriteFileRef,
    file_sprite_id: u32,
) -> bool {
    let file_pos = file.get_pos();

    // Read sprite header.
    let num = if file.get_container_version() >= 2 {
        file.read_dword()
    } else {
        file.read_word().into()
    };
    if num == 0 {
        return false;
    }
    let grf_type = file.read_byte();

    let Some((place, mut r#type)) = read_sprite_place(file, file_pos, num, grf_type) else {
        return false;
    };

    if load_index >= MAX_SPRITES {
        user_error(&format(format_args!(
            "Tried to load too many sprites (#{load_index}; max {MAX_SPRITES})"
        )));
    }

    if is_mapgen_sprite_id(load_index) {
        if r#type != SpriteType::Normal {
            user_error(b"Uhm, would you be so kind not to load a NewGRF that changes the type of the map generator sprites?");
        }
        r#type = SpriteType::MapGen;
    }

    allocate_sprite_cache(load_index);
    with_entry(load_index, |sc| {
        sc.file = file.as_ptr();
        sc.file_pos = place.file_pos;
        sc.length = num;
        sc.lru = 0;
        sc.id = file_sprite_id;
        sc.r#type = r#type;
        sc.warned = false;
        sc.control_flags = place.control_flags;
    });

    true
}

/// `DupSprite`.
pub(crate) fn dup_sprite(old_spr: SpriteID, new_spr: SpriteID) {
    allocate_sprite_cache(new_spr); // may reallocate: so put it first
    with_cache(|cache| {
        let scold = cache.entry(old_spr);
        let (file, file_pos, id) = (scold.file, scold.file_pos, scold.id);
        let (r#type, control_flags) = (scold.r#type, scold.control_flags);

        cache.clear_sprite_data(new_spr);
        let scnew = cache.entry(new_spr);
        scnew.file = file;
        scnew.file_pos = file_pos;
        scnew.id = id;
        scnew.r#type = r#type;
        scnew.warned = false;
        scnew.control_flags = control_flags;
    });
}

/// `SpriteInfo`: a loaded sprite, ordered by its LRU value.
#[derive(Clone, Copy)]
struct SpriteInfo {
    lru: u32,
    id: SpriteID,
    size: usize,
}
impl Ord for SpriteInfo {
    fn cmp(&self, other: &Self) -> Ordering {
        self.lru.cmp(&other.lru)
    }
}
impl PartialOrd for SpriteInfo {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for SpriteInfo {
    fn eq(&self, other: &Self) -> bool {
        self.lru == other.lru
    }
}
impl Eq for SpriteInfo {}

/// The sprites that [`delete_entries_from_sprite_cache`] is about to delete.
#[derive(Default)]
struct Candidates {
    /// max heap, ordered by LRU
    heap: BinaryHeap<SpriteInfo>,
    /// total bytes that would be released when clearing all sprites in candidates
    bytes: usize,
}
impl Candidates {
    fn push(&mut self, info: SpriteInfo) {
        self.heap.push(info);
        self.bytes += info.size;
    }

    /// Drop the most recently used sprites that `to_remove` bytes do not need.
    fn shrink(&mut self, to_remove: usize) {
        while let Some(top) = self.heap.peek()
            && self.bytes - top.size >= to_remove
        {
            self.bytes -= top.size;
            self.heap.pop();
        }
    }
}

impl Cache {
    /// Delete the least recently used sprites until `to_remove` bytes are free, and return them.
    fn delete_entries(&mut self, to_remove: usize) -> Candidates {
        let mut candidates = Candidates::default();

        let mut i = 0;
        while i != self.len() && candidates.bytes < to_remove {
            if let Some(info) = self.loaded_sprite(i) {
                candidates.push(info);
                // The original leaves its loop before `i` advances. So the sprite that completes the
                // bytes is a candidate twice, and its bytes count twice.
                if candidates.bytes >= to_remove {
                    break;
                }
            }
            i += 1;
        }
        // candidates now contains enough bytes to meet to_remove.
        // only sprites with LRU values <= the maximum (i.e. the top of the heap) need to be considered
        for i in i..self.len() {
            if let Some(info) = self.loaded_sprite(i)
                && candidates
                    .heap
                    .peek()
                    .is_some_and(|top| info.lru <= top.lru)
            {
                candidates.push(info);
                candidates.shrink(to_remove);
            }
        }

        for it in &candidates.heap {
            self.clear_sprite_data(it.id);
        }
        candidates
    }
}

/// `DeleteEntriesFromSpriteCache`: delete entries from the sprite cache to remove the requested
/// number of bytes. Sprite data is removed in order of LRU values. The total number of bytes removed
/// may be larger than the number requested.
fn delete_entries_from_sprite_cache(to_remove: usize) {
    let initial_in_use = with_cache(|cache| cache.bytes_used);
    let candidates = with_cache(|cache| cache.delete_entries(to_remove));
    let in_use = with_cache(|cache| cache.bytes_used);

    debug!(
        sprite,
        3,
        "DeleteEntriesFromSpriteCache, deleted: {}, freed: {}, in use: {initial_in_use} --> {in_use}, requested: {to_remove}",
        candidates.heap.len(),
        candidates.bytes
    );
}

/// `IncreaseSpriteLRU`: once per game loop, delete sprites when the cache is too large, and keep
/// the LRU counter from overflowing.
#[expect(unsafe_code, reason = "one load of the cache size")]
pub(crate) fn increase_sprite_lru() {
    let bpp = u32::from(current_blitter().screen_depth());
    // SAFETY: The module's contract.
    let sprite_cache_size = unsafe { SPRITE_CACHE_SIZE.get().read() };
    let mebibytes = if bpp > 0 {
        sprite_cache_size.wrapping_mul(bpp) / 8
    } else {
        1
    };
    let target_size = mebibytes.wrapping_mul(1024 * 1024) as usize;
    let bytes_used = with_cache(|cache| cache.bytes_used);
    if bytes_used > target_size {
        delete_entries_from_sprite_cache((bytes_used - target_size).wrapping_add(512 * 1024));
    }

    let (lru_counter, bytes_used) = with_cache(|cache| (cache.lru_counter, cache.bytes_used));
    if lru_counter >= 0xC000_0000 {
        debug!(sprite, 3, "Fixing lru {lru_counter}, inuse={bytes_used}");

        with_cache(|cache| {
            for sc in &mut cache.entries {
                if !sc.ptr.is_null() {
                    sc.lru = sc.lru.saturating_sub(0x8000_0000);
                }
            }
            cache.lru_counter -= 0x8000_0000;
        });
    }
}

/// `HandleInvalidSpriteRequest`: handles the case when a sprite of different type is requested than
/// is present in the `SpriteCache`. For `SpriteType::Font` sprites, it is normal. In other cases,
/// default sprite is loaded instead. This function will do `UserError()` in the case the fallback
/// sprite isn't available.
fn handle_invalid_sprite_request(
    sprite: SpriteID,
    requested: SpriteType,
    allocator: Option<&mut SpriteAllocator>,
    encoder: Option<&dyn SpriteEncoder>,
) -> *mut c_void {
    const SPRITE_TYPES: [&str; 4] = [
        "normal",        // SpriteType::Normal
        "map generator", // SpriteType::MapGen
        "character",     // SpriteType::Font
        "recolour",      // SpriteType::Recolour
    ];
    let name = |sprite_type: SpriteType| SPRITE_TYPES[usize::from(sprite_type.to_underlying())];

    let available = with_entry(sprite, |sc| sc.r#type);
    if requested == SpriteType::Font && available == SpriteType::Normal {
        let r#type = with_entry(sprite, |sc| {
            if sc.ptr.is_null() {
                sc.r#type = SpriteType::Font;
            }
            sc.r#type
        });
        return get_raw_sprite(sprite, r#type, allocator, encoder);
    }

    let was_warned = with_entry(sprite, |sc| std::mem::replace(&mut sc.warned, true));
    let warning_level = if was_warned { 6 } else { 0 };
    debug!(
        sprite,
        warning_level,
        "Tried to load {} sprite #{sprite} as a {} sprite. Probable cause: NewGRF interference",
        name(available),
        name(requested)
    );

    match requested {
        SpriteType::Normal | SpriteType::Font => {
            if requested == SpriteType::Normal && sprite == SPR_IMG_QUERY {
                user_error(b"Uhm, would you be so kind not to load a NewGRF that makes the 'query' sprite a non-normal sprite?");
            }
            get_raw_sprite(SPR_IMG_QUERY, SpriteType::Normal, allocator, encoder)
        }
        SpriteType::Recolour => {
            if sprite == PALETTE_TO_DARK_BLUE {
                user_error(b"Uhm, would you be so kind not to load a NewGRF that makes the 'PALETTE_TO_DARK_BLUE' sprite a non-remap sprite?");
            }
            get_raw_sprite(
                PALETTE_TO_DARK_BLUE,
                SpriteType::Recolour,
                allocator,
                encoder,
            )
        }
        // SpriteType::MapGen: this shouldn't happen, overriding of SpriteType::MapGen sprites is
        // checked in LoadNextSprite() (the only case the check fails is when these sprites weren't
        // even loaded...)
        _ => not_reached(),
    }
}

/// `UniquePtrSpriteAllocator`.
struct CacheAllocation {
    data: SpriteData,
    size: usize,
}

impl CacheAllocation {
    /// Nothing allocated.
    const NONE: Self = Self {
        data: SpriteData::NULL,
        size: 0,
    };

    /// The allocator that fills this allocation, which may not move while an encoder has it.
    fn allocator(&mut self) -> SpriteAllocator {
        SpriteAllocator {
            context: (&raw mut *self).cast(),
            allocate: Self::allocate,
        }
    }

    /// `AllocatePtr` of the allocation at `context`; the sprite it had before is freed.
    #[expect(unsafe_code, reason = "a callback that fills its caller's allocation")]
    extern "C" fn allocate(context: *mut c_void, size: usize) -> *mut c_void {
        let allocation = Self {
            data: SpriteData::new(size),
            size,
        };
        let data = allocation.data.0;
        // SAFETY: `allocator` names a live allocation, which its owner only uses afterwards.
        unsafe { *context.cast::<Self>() = allocation };
        data.cast()
    }
}

/// `BlitterFactory::GetCurrentBlitter()->Encode(sprite_type, sprite, allocator)` with a
/// `UniquePtrSpriteAllocator`, whose data this returns.
#[cfg(any(windows, feature = "freetype"))]
pub(crate) fn encode_sprite(sprite_type: SpriteType, sprite: &SpriteCollection) -> SpriteData {
    let mut allocation = CacheAllocation::NONE;
    current_blitter().encode(sprite_type, sprite, &mut allocation.allocator());
    allocation.data
}

/// Load a sprite into its entry.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<uint32_t>(cache_allocator.size)`"
)]
fn load_sprite(sprite: SpriteID, r#type: SpriteType) {
    let CacheAllocation { data, size } = if r#type == SpriteType::Recolour {
        let (file, file_pos, num) = with_entry(sprite, |sc| (sc.file, sc.file_pos, sc.length));
        read_recolour_sprite(SpriteFileRef::at(file), file_pos, num)
    } else {
        let mut allocation = CacheAllocation::NONE;
        read_sprite(sprite, r#type, &mut allocation.allocator(), None);
        allocation
    };
    with_cache(|cache| {
        let sc = cache.entry(sprite);
        sc.ptr = data;
        sc.length = size as u32;
        let length = sc.length as usize;
        cache.bytes_used = cache.bytes_used.wrapping_add(length);
    });
}

/// `GetRawSprite`: reads a sprite (from disk or sprite cache). If the sprite is not available or of
/// wrong type, a fallback sprite is returned.
///
/// `allocator` is `None` to use the usual sprite cache, and `encoder` is `None` to use the currently
/// active blitter. The sprite raw data.
pub(crate) fn get_raw_sprite(
    mut sprite: SpriteID,
    r#type: SpriteType,
    allocator: Option<&mut SpriteAllocator>,
    encoder: Option<&dyn SpriteEncoder>,
) -> *mut c_void {
    native_assert!(r#type != SpriteType::MapGen || is_mapgen_sprite_id(sprite));
    native_assert!(r#type.to_underlying() < SpriteType::Invalid.to_underlying());

    if !sprite_exists(sprite) {
        debug!(
            sprite,
            1, "Tried to load non-existing sprite #{sprite}. Probable cause: Wrong/missing NewGRFs"
        );

        // SPR_IMG_QUERY is a BIG FAT RED ?
        sprite = SPR_IMG_QUERY;
    }

    if with_entry(sprite, |sc| sc.r#type) != r#type {
        return handle_invalid_sprite_request(sprite, r#type, allocator, encoder);
    }

    if allocator.is_none() && encoder.is_none() {
        // Load sprite into/from spritecache

        // Update LRU
        let is_loaded = with_cache(|cache| {
            cache.lru_counter = cache.lru_counter.wrapping_add(1);
            let lru = cache.lru_counter;
            let sc = cache.entry(sprite);
            sc.lru = lru;
            !sc.ptr.is_null()
        });

        // Load the sprite, if it is not loaded, yet
        if !is_loaded {
            load_sprite(sprite, r#type);
        }

        with_entry(sprite, |sc| sc.ptr.0.cast())
    } else {
        // Do not use the spritecache, but a different allocator.
        let allocator = allocator.expect("a caller with its own encoder has its own allocator");
        read_sprite(sprite, r#type, allocator, encoder)
    }
}

/// `GetSprite` of the usual sprite cache.
pub(crate) fn get_sprite(sprite: SpriteID, r#type: SpriteType) -> *mut Sprite {
    native_assert!(r#type != SpriteType::Recolour);
    get_raw_sprite(sprite, r#type, None, None).cast()
}

/// `GetNonSprite` of a recolour sprite.
pub(crate) fn get_non_sprite(sprite: SpriteID, r#type: SpriteType) -> *const u8 {
    native_assert!(r#type == SpriteType::Recolour);
    get_raw_sprite(sprite, r#type, None, None).cast()
}

/// `GfxInitSpriteMem`.
pub(crate) fn gfx_init_sprite_mem() {
    with_cache(|cache| {
        // Reset the spritecache 'pool'
        cache.entries = Vec::new();

        cache.files.clear();
        cache.bytes_used = 0;
    });
}

/// `GfxClearSpriteCache`: remove all encoded sprites from the sprite cache without discarding
/// sprite location information.
pub(crate) fn gfx_clear_sprite_cache() {
    // Clear sprite ptr for all cached items
    with_cache(|cache| cache.clear_sprites(|_| true));

    crate::gfxinit::clear_system_sprites();
}

/// `GfxClearFontSpriteCache`: remove all encoded font sprites from the sprite cache without
/// discarding sprite location information.
pub(crate) fn gfx_clear_font_sprite_cache() {
    // Clear sprite ptr for all cached font items
    with_cache(|cache| cache.clear_sprites(|sc| sc.r#type == SpriteType::Font));
}

/* Exports for spritecache.h. */

/// `GetRawSprite`, of the usual sprite cache when both `allocator` and `encoder` are null.
///
/// # Safety
/// `allocator` and `encoder` are null or live for the call, and nothing else uses the allocator
/// meanwhile.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that borrows its caller's records")]
pub unsafe extern "C" fn openttd_rust_get_raw_sprite(
    sprite: SpriteID,
    r#type: SpriteType,
    allocator: *mut SpriteAllocator,
    encoder: *const NativeSpriteEncoder,
) -> *mut c_void {
    // SAFETY: This function's contract.
    let (allocator, encoder) = unsafe { (allocator.as_mut(), encoder.as_ref()) };
    let encoder = encoder.map(|encoder| encoder as &dyn SpriteEncoder);
    get_raw_sprite(sprite, r#type, allocator, encoder)
}

/// `SpriteExists`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_sprite_exists(sprite: SpriteID) -> u8 {
    u8::from(sprite_exists(sprite))
}

/// [`get_sprite_type`] for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_sprite_type(sprite: SpriteID) -> SpriteType {
    get_sprite_type(sprite)
}

/// `GetOriginFile`: get the `SpriteFile` of a given sprite.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_origin_file(sprite: SpriteID) -> *mut SpriteFile {
    origin_file_ptr(sprite)
}

/// [`get_sprite_local_id`] for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_sprite_local_id(sprite: SpriteID) -> u32 {
    get_sprite_local_id(sprite)
}

/// [`get_max_sprite_id`] for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_max_sprite_id() -> SpriteID {
    get_max_sprite_id()
}

/// `GetCachedSpriteFiles`: get the list of cached `SpriteFile`s, which lives until the next file is
/// opened. Stores their number in `count`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_cached_sprite_files(
    count: &mut usize,
) -> *const Owned<SpriteFile> {
    with_cache(|cache| {
        *count = cache.files.len();
        cache.files.as_ptr()
    })
}

/// [`gfx_clear_sprite_cache`] for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_gfx_clear_sprite_cache() {
    gfx_clear_sprite_cache();
}

#[cfg(any(test, feature = "native-test-support", feature = "test-kit"))]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
