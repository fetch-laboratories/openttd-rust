/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act12.cpp`: `NewGRF` Action 0x12 handler.
//!
//! # Contract
//!
//! The loader runs Action 0x12 under the game-state mutex, with `_cur_gps` naming a live
//! sprite file. Each access to `_cur_gps` is a field-sized load or store that ends with its
//! statement, so no borrow of it lives across a leaf.
use crate::debug::grf_msg;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfx_type::FontSize;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_loading::cur_gps;
use crate::sprite_file_type::SpriteFileRef;
use crate::spritecache::load_next_sprite;

/// `LoadFontGlyph`: Action 0x12.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn load_font_glyph(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <12> <num_def> <font_size> <num_char> <base_char>
    //
    // B num_def      Number of definitions
    // B font_size    Size of font (0 = normal, 1 = small, 2 = large, 3 = mono)
    // B num_char     Number of consecutive glyphs
    // W base_char    First character index

    let num_def = buf.read_byte()?;

    let gps = cur_gps();
    for _ in 0..num_def {
        let size = FontSize::from_underlying(buf.read_byte()?);
        let num_char = buf.read_byte()?;
        let base_char = buf.read_word()?;

        if size >= FontSize::FS_END {
            grf_msg!(
                1,
                "LoadFontGlyph: Size {} is not supported, ignoring",
                size.to_underlying()
            );
        }

        grf_msg!(
            7,
            "LoadFontGlyph: Loading {} glyph(s) at 0x{:04X} for size {}",
            num_char,
            base_char,
            size.to_underlying()
        );

        for c in 0..u32::from(num_char) {
            if size < FontSize::FS_END {
                // SAFETY: The module's contract; each access ends with its statement.
                let spriteid = unsafe { (*gps).spriteid };
                set_unicode_glyph(size, u32::from(base_char).wrapping_add(c), spriteid);
            }
            // SAFETY: As above.
            let (load_index, file, nfo_line) = unsafe {
                (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1);
                let load_index = (*gps).spriteid;
                (*gps).spriteid = load_index.wrapping_add(1);
                (load_index, (*gps).file, (*gps).nfo_line)
            };
            load_next_sprite(load_index, SpriteFileRef::at(file), nfo_line);
        }
    }
    Ok(())
}

/// `SkipAct12`: Action 0x12 (SKIP).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn skip_act12(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <12> <num_def> <font_size> <num_char> <base_char>
    //
    // B num_def      Number of definitions
    // B font_size    Size of font (0 = normal, 1 = small, 2 = large)
    // B num_char     Number of consecutive glyphs
    // W base_char    First character index

    let num_def = buf.read_byte()?;

    let gps = cur_gps();
    for _ in 0..num_def {
        // Ignore 'size' byte
        buf.read_byte()?;

        // Sum up number of characters
        let num_char = i32::from(buf.read_byte()?);
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe { (*gps).skip_sprites = (*gps).skip_sprites.wrapping_add(num_char) };

        // Ignore 'base_char' word
        buf.read_word()?;
    }

    // SAFETY: The module's contract; the access ends with its statement.
    grf_msg!(3, "SkipAct12: Skipping {} sprites", unsafe {
        (*gps).skip_sprites
    });
    Ok(())
}
