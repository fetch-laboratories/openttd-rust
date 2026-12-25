/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_acta.cpp`: `NewGRF` Action 0x0A handler. `IsGRMReservedSprite` reads the
//! loader's GRM reservations and stays with them in `newgrf_loading`.
//!
//! # Contract
//!
//! The loader runs Action 0x0A under the game-state mutex, with `_cur_gps` naming a live
//! sprite file and file. Each access to `_cur_gps` is a field-sized load or store that ends
//! with its statement, so no borrow of it lives across a leaf.
use crate::debug::grf_msg;
use crate::gfx_type::SpriteID;
use crate::math::is_inside_mm;
use crate::newgrf::ShoreReplacement;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_loading::{Services, cur_gps, is_grm_reserved_sprite};
use crate::sprite_file_type::SpriteFileRef;
use crate::spritecache::load_next_sprite;
use crate::sprites::{SPR_OPENTTD_BASE, SPR_ORIGINALSHORE_END, SPR_ORIGINALSHORE_START};

/// `SpriteReplace`: Action 0x0A.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint16_t store first_sprite = _cur_gps.spriteid of SpriteReplace (newgrf/newgrf_acta.cpp)"
)]
pub(crate) fn sprite_replace(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    // <0A> <num-sets> <set1> [<set2> ...]
    // <set>: <num-sprites> <first-sprite>
    //
    // B num-sets      How many sets of sprites to replace.
    // Each set:
    // B num-sprites   How many sprites are in this set
    // W first-sprite  First sprite number to replace

    let num_sets = buf.read_byte()?;

    let gps = cur_gps();
    for i in 0..u32::from(num_sets) {
        let num_sprites = buf.read_byte()?;
        let mut first_sprite = buf.read_word()?;

        grf_msg!(
            2,
            "SpriteReplace: [Set {}] Changing {} sprites, beginning with {}",
            i,
            num_sprites,
            first_sprite
        );

        if u32::from(first_sprite) + u32::from(num_sprites) >= SPR_OPENTTD_BASE {
            // Outside allowed range, check for GRM sprite reservations.
            if !is_grm_reserved_sprite(s, SpriteID::from(first_sprite), u16::from(num_sprites)) {
                grf_msg!(
                    0,
                    "SpriteReplace: [Set {}] Changing {} sprites, beginning with {}, above limit of {} and not within reserved range, ignoring.",
                    i,
                    num_sprites,
                    first_sprite,
                    SPR_OPENTTD_BASE
                );

                // Load the sprites at the current location so they will do nothing instead of
                // appearing to work.
                // SAFETY: The module's contract; each access ends with its statement.
                unsafe {
                    first_sprite = (*gps).spriteid as u16;
                    (*gps).spriteid = (*gps).spriteid.wrapping_add(u32::from(num_sprites));
                }
            }
        }

        for j in 0..u32::from(num_sprites) {
            let load_index: SpriteID = u32::from(first_sprite).wrapping_add(j);
            // SAFETY: As above.
            let (file, nfo_line) = unsafe {
                (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1);
                ((*gps).file, (*gps).nfo_line)
            };
            load_next_sprite(load_index, SpriteFileRef::at(file), nfo_line); // XXX

            // Shore sprites now located at different addresses.
            // So detect when the old ones get replaced.
            if is_inside_mm(
                load_index as usize,
                SPR_ORIGINALSHORE_START as usize,
                SPR_ORIGINALSHORE_END as usize + 1,
            ) && crate::newgrf::shore() != ShoreReplacement::SHORE_REPLACE_ACTION_5
            {
                crate::newgrf::set_shore(ShoreReplacement::SHORE_REPLACE_ACTION_A);
            }
        }
    }
    Ok(())
}

/// `SkipActA`: Action 0x0A (SKIP).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn skip_act_a(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    let num_sets = buf.read_byte()?;

    let gps = cur_gps();
    for _ in 0..num_sets {
        // Skip the sprites this replaces
        let num_sprites = i32::from(buf.read_byte()?);
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe { (*gps).skip_sprites = (*gps).skip_sprites.wrapping_add(num_sprites) };
        // But ignore where they go
        buf.read_word()?;
    }

    // SAFETY: The module's contract; the access ends with its statement.
    grf_msg!(3, "SkipActA: Skipping {} sprites", unsafe {
        (*gps).skip_sprites
    });
    Ok(())
}
