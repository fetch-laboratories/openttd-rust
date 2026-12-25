/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Reading graphics data from (New)GRF files (`spriteloader/grf.cpp`).
//!
//! A sprite whose row table or a row lies outside its decompressed data is corrupt. The original
//! reads outside its buffer there before it can tell.

use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::gfx_type::SpriteType;
use crate::settings_type::settings_client;
use crate::sprite_file_type::SpriteFileRef;
use crate::spritecache_type::{SpriteCacheCtrlFlag, SpriteCacheCtrlFlags};
use crate::spriteloader::{
    CommonPixel, Sprite, SpriteCollection, SpriteComponent, SpriteComponents,
};
use crate::stdio::SEEK_SET;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::palette_convert::PALMAP_W2D;
use crate::table::strings::STR_NEWGRF_ERROR_CORRUPT_SPRITE;
use crate::zoom_type::{ZoomLevel, ZoomLevels};
use std::sync::atomic::{AtomicU8, Ordering};

/// The arguments of `SpriteLoader::LoadSprite` that stay the same while a sprite is loaded.
#[derive(Clone, Copy)]
pub(crate) struct SpriteSource {
    /// The file "descriptor" of the file we read from.
    pub(crate) file: SpriteFileRef,
    /// The position within the file the image begins.
    pub(crate) file_pos: usize,
    /// The type of sprite we're trying to load.
    pub(crate) sprite_type: SpriteType,
    /// Control flags, see [`SpriteCacheCtrlFlags`].
    pub(crate) control_flags: SpriteCacheCtrlFlags,
}

/// The zoom levels a sprite has in the file, by their colour depth.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AvailableSprites {
    /// Available 8bpp sprites.
    pub(crate) bpp8: ZoomLevels,
    /// Available 32bpp sprites.
    pub(crate) bpp32: ZoomLevels,
}

/// The sprite contains invalid data or is too small for the given dimensions; the warning is out.
struct Corrupt;

/// The level of a warning that is shown the first time, and then only for debugging.
fn next_warning_level(warning_level: &AtomicU8) -> i32 {
    warning_level.swap(6, Ordering::Relaxed).into()
}

/// How the bytes of a pixel become a pixel.
#[derive(Clone, Copy)]
struct PixelFormat {
    colours: SpriteComponents,
    sprite_type: SpriteType,
    needs_palette_remap: bool,
}

impl PixelFormat {
    /// Decode as many pixels as `pixels` has from the start of `bytes`.
    fn decode(self, bytes: &[u8], pixels: &mut [CommonPixel]) {
        let has_rgb = self.colours.test(SpriteComponent::RGB);
        let has_alpha = self.colours.test(SpriteComponent::Alpha);
        let has_palette = self.colours.test(SpriteComponent::Palette);

        for (pixel, bytes) in pixels
            .iter_mut()
            .zip(bytes.chunks_exact(self.colours.pixel_size()))
        {
            let mut bytes = bytes.iter().copied();
            let mut next = || bytes.next().unwrap_or_default();
            if has_rgb {
                pixel.r = next();
                pixel.g = next();
                pixel.b = next();
            }
            pixel.a = if has_alpha { next() } else { 0xFF };
            if has_palette {
                let index = next();
                pixel.m = match self.sprite_type {
                    SpriteType::Normal if self.needs_palette_remap => {
                        PALMAP_W2D[usize::from(index)]
                    }
                    SpriteType::Font => index.min(2),
                    _ => index,
                };
                // Magic blue.
                if self.colours == SpriteComponents::PALETTE && index == 0 {
                    pixel.a = 0x00;
                }
            }
        }
    }
}

/// The offset of a row's data, from the table at the start of the decompressed data. `None` when it
/// is not inside the data.
fn row_offset(data: &[u8], y: usize, is_long: bool) -> Option<usize> {
    if is_long {
        let offset = data.get(y * 4..)?.first_chunk()?;
        usize::try_from(i32::from_le_bytes(*offset)).ok()
    } else {
        let offset = data.get(y * 2..)?.first_chunk()?;
        Some(u16::from_le_bytes(*offset).into())
    }
}

/// The header of a run of pixels in a row.
struct Run {
    header_size: usize,
    length: usize,
    /// The transparent pixels before the run, from the start of the row.
    skip: usize,
    last_item: bool,
}

impl Run {
    /// The header at `dest`, or `None` when the data ends before it does.
    fn read(data: &[u8], dest: usize, is_long: bool) -> Option<Self> {
        let header = data.get(dest..)?;
        if is_long {
            //  0 .. 14  - length
            //  15       - last_item
            //  16 .. 31 - transparency bytes
            let &[length, last, skip, skip_high] = header.first_chunk()?;
            Some(Self {
                header_size: 4,
                length: u16::from_le_bytes([length, last & 0x7F]).into(),
                skip: u16::from_le_bytes([skip, skip_high]).into(),
                last_item: last & 0x80 != 0,
            })
        } else {
            //  0 .. 6  - length
            //  7       - last_item
            //  8 .. 15 - transparency bytes
            let &[length, skip] = header.first_chunk()?;
            Some(Self {
                header_size: 2,
                length: (length & 0x7F).into(),
                skip: skip.into(),
                last_item: length & 0x80 != 0,
            })
        }
    }
}

impl SpriteSource {
    /// `WarnCorruptSprite`: we found a corrupted sprite. This means that the sprite itself contains
    /// invalid data or is too small for the given dimensions. `line` is the line of the original
    /// `grf.cpp` where the error occurs.
    fn warn_corrupt_sprite(&self, line: u32) -> Corrupt {
        static WARNING_LEVEL: AtomicU8 = AtomicU8::new(0);
        if WARNING_LEVEL.load(Ordering::Relaxed) == 0 {
            show_error_message(
                &get_encoded_string(
                    STR_NEWGRF_ERROR_CORRUPT_SPRITE,
                    &[StringParameterData::String(
                        &self.file.get_simplified_filename(),
                    )],
                ),
                &EncodedString::default(),
                WarningLevel::WL_ERROR,
                0,
                0,
                &EncodedString::default(),
                CompanyID::Invalid,
            );
        }
        debug!(
            sprite,
            next_warning_level(&WARNING_LEVEL),
            "[{line}] Loading corrupted sprite from {} at position {}",
            Bytes(&self.file.get_simplified_filename()),
            self.file_pos
        );
        Corrupt
    }

    /// Read the compressed data of a sprite, `num` bytes when it is decompressed.
    fn decompress(&self, num: i64) -> Result<Vec<u8>, Corrupt> {
        // Original sprite height was max 255 pixels, with 4x extra zoom => 1020 pixels.
        // Original maximum width for sprites was 640 pixels, with 4x extra zoom => 2560 pixels.
        // Now up to 5 bytes per pixel => 1020 * 2560 * 5 => ~ 12.5 MiB.
        //
        // So, any sprite data more than 64 MiB is way larger that we would even expect; prevent
        // allocating more memory!
        let dest_size = usize::try_from(num)
            .ok()
            .filter(|&num| num <= 64 * 1024 * 1024)
            .ok_or_else(|| self.warn_corrupt_sprite(66))?;

        let mut dest_orig = vec![0; dest_size];
        let mut dest = 0;

        // Read the file, which has some kind of compression
        while dest < dest_size {
            let code = self.file.read_byte().cast_signed();

            if code >= 0 {
                // Plain bytes to read
                let size = if code == 0 {
                    0x80
                } else {
                    usize::from(code.unsigned_abs())
                };
                let plain = dest_orig
                    .get_mut(dest..dest + size)
                    .ok_or_else(|| self.warn_corrupt_sprite(80))?;
                for byte in plain {
                    *byte = self.file.read_byte();
                }
                dest += size;
            } else {
                // Copy bytes from earlier in the sprite
                let data_offset =
                    usize::from(code.cast_unsigned() & 7) << 8 | usize::from(self.file.read_byte());
                if dest < data_offset {
                    return Err(self.warn_corrupt_sprite(88));
                }
                let size = usize::from((code >> 3).unsigned_abs());
                if size > dest_size - dest {
                    return Err(self.warn_corrupt_sprite(91));
                }
                for to in dest..dest + size {
                    dest_orig[to] = dest_orig[to - data_offset];
                }
                dest += size;
            }
        }

        // The loop ends with exactly the wanted bytes, so nothing is left for the original's
        // warning of line 99.
        Ok(dest_orig)
    }

    /// `DecodeSingleSprite`: decode the image data of a single sprite, whose size and colour
    /// format `sprite` has. `num` is the size of the decompressed sprite, `type` the type of the
    /// encoded sprite and `container_format` the container format of the GRF this sprite is in.
    fn decode_single_sprite(
        &self,
        sprite: &mut Sprite,
        num: i64,
        r#type: u8,
        zoom_lvl: ZoomLevel,
        container_format: u8,
    ) -> Result<(), Corrupt> {
        let data = self.decompress(num)?;

        sprite.allocate_data(zoom_lvl);

        let format = PixelFormat {
            colours: sprite.colours,
            sprite_type: self.sprite_type,
            needs_palette_remap: self.file.needs_palette_remap(),
        };

        // When there are transparency pixels, this format has another trick.. decode it
        if r#type & 0x08 != 0 {
            return self.decode_rows(sprite, &data, format, container_format);
        }

        // Convert colour depth to pixel size.
        let bpp = sprite.colours.pixel_size();
        let pixels = sprite.pixels_mut();
        let sprite_size = pixels.len() * bpp;
        if data.len() < sprite_size {
            return Err(self.warn_corrupt_sprite(179));
        }

        if data.len() > sprite_size {
            static WARNING_LEVEL: AtomicU8 = AtomicU8::new(0);
            debug!(
                sprite,
                next_warning_level(&WARNING_LEVEL),
                "Ignoring {} unused extra bytes from the sprite from {} at position {}",
                data.len() - sprite_size,
                Bytes(&self.file.get_simplified_filename()),
                self.file_pos
            );
        }

        format.decode(&data, pixels);
        Ok(())
    }

    /// Decode a sprite whose rows are runs of pixels between transparent ones.
    fn decode_rows(
        &self,
        sprite: &mut Sprite,
        data: &[u8],
        format: PixelFormat,
        container_format: u8,
    ) -> Result<(), Corrupt> {
        let bpp = sprite.colours.pixel_size();
        let width = usize::from(sprite.width);
        let has_long_offsets = container_format >= 2 && data.len() > usize::from(u16::MAX);
        let has_long_runs = container_format >= 2 && width > 256;
        let height = usize::from(sprite.height);
        let pixels = sprite.pixels_mut();

        for y in 0..height {
            let row = &mut pixels[y * width..][..width];
            // Look up in the header-table where the real data is stored for this row, and go to
            // that row
            let mut dest = row_offset(data, y, has_long_offsets)
                .ok_or_else(|| self.warn_corrupt_sprite(126))?;

            loop {
                // Read the header.
                let run = Run::read(data, dest, has_long_runs)
                    .ok_or_else(|| self.warn_corrupt_sprite(126))?;
                dest += run.header_size;

                let (Some(pixels), Some(bytes)) = (
                    row.get_mut(run.skip..run.skip + run.length),
                    data.get(dest..dest + run.length * bpp),
                ) else {
                    return Err(self.warn_corrupt_sprite(152));
                };
                format.decode(bytes, pixels);
                dest += bytes.len();

                if run.last_item {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Read a size or an offset of the sprite's header, stored as the original's `int16_t`.
    fn read_offset(&self) -> i16 {
        self.file.read_word().cast_signed()
    }

    /// `LoadSpriteV1`: the sprite has one zoom level, in 8bpp.
    fn load_sprite_v1(
        &self,
        sprite: &mut SpriteCollection,
        load_32bpp: bool,
        avail: &mut AvailableSprites,
    ) -> ZoomLevels {
        let file = self.file;

        // Check the requested colour depth.
        if load_32bpp {
            return ZoomLevels::default();
        }

        // Open the right file and go to the correct position
        file.seek_to(self.file_pos, SEEK_SET);

        // Read the size and type
        let num = i64::from(file.read_word());
        let r#type = file.read_byte();

        // Type 0xFF indicates either a colourmap or some other non-sprite info; we do not handle
        // them here
        if r#type == 0xFF {
            return ZoomLevels::default();
        }

        let zoom_lvl = if self.sprite_type == SpriteType::MapGen {
            ZoomLevel::Min
        } else {
            ZoomLevel::Normal
        };
        let dest_sprite = &mut sprite[zoom_lvl];

        dest_sprite.height = file.read_byte().into();
        dest_sprite.width = file.read_word();
        dest_sprite.x_offs = self.read_offset();
        dest_sprite.y_offs = self.read_offset();
        dest_sprite.colours = SpriteComponents::PALETTE;

        if dest_sprite.width > i16::MAX.cast_unsigned() {
            self.warn_corrupt_sprite(240);
            return ZoomLevels::default();
        }

        // 0x02 indicates it is a compressed sprite, so we can't rely on 'num' to be valid.
        // In case it is uncompressed, the size is 'num' - 8 (header-size).
        let num = if r#type & 0x02 != 0 {
            i64::from(dest_sprite.width) * i64::from(dest_sprite.height)
        } else {
            num - 8
        };

        if self
            .decode_single_sprite(dest_sprite, num, r#type, zoom_lvl, 1)
            .is_ok()
        {
            avail.bpp8 = avail.bpp8.set(zoom_lvl);
            return avail.bpp8;
        }

        ZoomLevels::default()
    }

    /// Whether the settings and the sprite's control flags want its image at a zoom level.
    fn is_wanted_zoom_lvl(&self, zoom_lvl: ZoomLevel, load_32bpp: bool) -> bool {
        let zoom_min = if self.sprite_type == SpriteType::Font {
            ZoomLevel::Min
        } else {
            settings_client().gui.sprite_zoom_min.get()
        };
        let (allow_2x, allow_1x) = if load_32bpp {
            (
                SpriteCacheCtrlFlag::AllowZoomMin2x32bpp,
                SpriteCacheCtrlFlag::AllowZoomMin1x32bpp,
            )
        } else {
            (
                SpriteCacheCtrlFlag::AllowZoomMin2xPal,
                SpriteCacheCtrlFlag::AllowZoomMin1xPal,
            )
        };
        let is_replaced = |level: ZoomLevel, flag: SpriteCacheCtrlFlag| {
            zoom_min >= level && self.control_flags.test(flag) && zoom_lvl < level
        };
        !is_replaced(ZoomLevel::In2x, allow_2x) && !is_replaced(ZoomLevel::Normal, allow_1x)
    }

    /// The zoom level of an image whose GRF zoom is `zoom`, when it is wanted. An image of a normal
    /// or font sprite is noted in `avail`, wanted or not.
    fn wanted_zoom_lvl(
        &self,
        zoom: u8,
        colour: SpriteComponents,
        load_32bpp: bool,
        avail: &mut AvailableSprites,
    ) -> Option<ZoomLevel> {
        const ZOOM_LVL_MAP: [ZoomLevel; 6] = [
            ZoomLevel::Normal,
            ZoomLevel::In4x,
            ZoomLevel::In2x,
            ZoomLevel::Out2x,
            ZoomLevel::Out4x,
            ZoomLevel::Out8x,
        ];

        if self.sprite_type == SpriteType::MapGen {
            return (zoom == 0).then_some(ZoomLevel::Min);
        }

        let zoom_lvl = *ZOOM_LVL_MAP.get(usize::from(zoom))?;
        if colour == SpriteComponents::PALETTE {
            avail.bpp8 = avail.bpp8.set(zoom_lvl);
        } else {
            avail.bpp32 = avail.bpp32.set(zoom_lvl);
        }
        self.is_wanted_zoom_lvl(zoom_lvl, load_32bpp)
            .then_some(zoom_lvl)
    }

    /// `LoadSpriteV2`: the sprite has an image for each of some zoom levels and colour depths.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`SkipBytes(num - 2)` and `start_pos + num` convert the `int64_t` to `size_t`"
    )]
    fn load_sprite_v2(
        &self,
        sprite: &mut SpriteCollection,
        load_32bpp: bool,
        avail: &mut AvailableSprites,
    ) -> ZoomLevels {
        let file = self.file;

        // Is the sprite not present/stripped in the GRF?
        if self.file_pos == usize::MAX {
            return ZoomLevels::default();
        }

        // Open the right file and go to the correct position
        file.seek_to(self.file_pos, SEEK_SET);

        let id = file.read_dword();

        let mut loaded_sprites = ZoomLevels::default();
        loop {
            let num = i64::from(file.read_dword());
            let start_pos = file.get_pos();
            let r#type = file.read_byte();

            // Type 0xFF indicates either a colourmap or some other non-sprite info; we do not
            // handle them here.
            if r#type == 0xFF {
                return ZoomLevels::default();
            }

            let colour = SpriteComponents::from_data(r#type);
            // Mask out colour component information from type.
            let r#type = r#type & !SpriteComponents::MASK;

            let zoom = file.read_byte();

            let is_wanted_colour_depth =
                colour.is_any() && load_32bpp == (colour != SpriteComponents::PALETTE);
            let zoom_lvl = self
                .wanted_zoom_lvl(zoom, colour, load_32bpp, avail)
                .filter(|_| is_wanted_colour_depth);

            match zoom_lvl {
                // Not the wanted zoom level or colour depth, continue searching.
                None => file.skip_bytes((num - 2) as usize),
                Some(zoom_lvl) if loaded_sprites.test(zoom_lvl) => {
                    // We already have this zoom level, skip sprite.
                    debug!(
                        sprite,
                        1,
                        "Ignoring duplicate zoom level sprite {id} from {}",
                        Bytes(&file.get_simplified_filename())
                    );
                    file.skip_bytes((num - 2) as usize);
                }
                Some(zoom_lvl) => {
                    let dest_sprite = &mut sprite[zoom_lvl];
                    dest_sprite.colours = colour;
                    let Ok(is_valid) = self.load_image_v2(dest_sprite, r#type, zoom_lvl) else {
                        return ZoomLevels::default();
                    };
                    if file.get_pos() != start_pos.wrapping_add(num as usize) {
                        self.warn_corrupt_sprite(344);
                        return ZoomLevels::default();
                    }

                    if is_valid {
                        loaded_sprites = loaded_sprites.set(zoom_lvl);
                    }
                }
            }

            if file.read_dword() != id {
                return loaded_sprites;
            }
        }
    }

    /// Read the rest of the header of one image and decode it. An error means that its size is
    /// corrupt, and `false` that its data is.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a pixel has at most 5 bytes"
    )]
    fn load_image_v2(
        &self,
        dest_sprite: &mut Sprite,
        r#type: u8,
        zoom_lvl: ZoomLevel,
    ) -> Result<bool, Corrupt> {
        let file = self.file;
        dest_sprite.height = file.read_word();
        dest_sprite.width = file.read_word();
        dest_sprite.x_offs = self.read_offset();
        dest_sprite.y_offs = self.read_offset();

        if dest_sprite.width > i16::MAX.cast_unsigned()
            || dest_sprite.height > i16::MAX.cast_unsigned()
        {
            return Err(self.warn_corrupt_sprite(326));
        }

        // For chunked encoding we store the decompressed size in the file,
        // otherwise we can calculate it from the image dimensions. The product wraps for the
        // largest ones.
        let decomp_size = if r#type & 0x08 != 0 {
            file.read_dword()
        } else {
            (u32::from(dest_sprite.width) * u32::from(dest_sprite.height))
                .wrapping_mul(dest_sprite.colours.pixel_size() as u32)
        };

        Ok(self
            .decode_single_sprite(dest_sprite, decomp_size.into(), r#type, zoom_lvl, 2)
            .is_ok())
    }

    /// `SpriteLoaderGrf::LoadSprite`: load a sprite from the disk. Fills the sprites with data and
    /// `avail` with the images the file has. The available sprites matching `load_32bpp`: true if
    /// 32bpp sprites should be loaded, false for a 8bpp sprite.
    pub(crate) fn load_sprite(
        &self,
        sprite: &mut SpriteCollection,
        load_32bpp: bool,
        avail: &mut AvailableSprites,
    ) -> ZoomLevels {
        if self.file.get_container_version() >= 2 {
            self.load_sprite_v2(sprite, load_32bpp, avail)
        } else {
            self.load_sprite_v1(sprite, load_32bpp, avail)
        }
    }
}

#[cfg(test)]
mod tests;
