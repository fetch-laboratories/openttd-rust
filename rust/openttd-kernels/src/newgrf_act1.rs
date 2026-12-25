/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act1.cpp`: `NewGRF` Action 0x01 handler.
//!
//! # Contract
//!
//! The loader runs Action 1 under the game-state mutex, with `_cur_gps` naming a live sprite
//! file. Each access to `_cur_gps` is a field-sized load or store that ends with its
//! statement, so no borrow of it lives across a leaf.
use crate::debug::grf_msg;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_loading::{GrfProcessingState, cur_gps};
use crate::sprite_file_type::SpriteFileRef;
use crate::spritecache::load_next_sprite;

/// The basic or extended set count and the entry count: `num_sets` and `first_set` are
/// `uint16_t`, read as the original reads them.
fn read_sets(buf: &mut ByteReader) -> Result<(u16, u16, u16), OTTDByteReaderSignal> {
    let mut num_sets = u16::from(buf.read_byte()?);
    let mut first_set = 0;

    if num_sets == 0 && buf.has_data(3) {
        // Extended Action1 format.
        // Some GRFs define zero sets of zero sprites, though there is actually no use in that.
        // Ignore them.
        first_set = buf.read_extended_byte()?;
        num_sets = buf.read_extended_byte()?;
    }
    let num_ents = buf.read_extended_byte()?;
    Ok((first_set, num_sets, num_ents))
}

/// `num_sets * num_ents`: the `int` product of the two promoted 16-bit counts.
fn total(num_sets: u16, num_ents: u16) -> i32 {
    i32::from(num_sets).wrapping_mul(i32::from(num_ents))
}

/// `NewSpriteSet`: Action 0x01.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn new_sprite_set(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // Basic format:    <01> <feature> <num-sets> <num-ent>
    // Extended format: <01> <feature> 00 <first-set> <num-sets> <num-ent>
    //
    // B feature       feature to define sprites for
    //                 0, 1, 2, 3: veh-type, 4: train stations
    // E first-set     first sprite set to define
    // B num-sets      number of sprite sets (extended byte in extended format)
    // E num-ent       how many entries per sprite set
    //                 For vehicles, this is the number of different
    //                         vehicle directions in each sprite set
    //                         Set num-dirs=8, unless your sprites are symmetric.
    //                         In that case, use num-dirs=4.

    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
    let (first_set, num_sets, num_ents) = read_sets(buf)?;

    let gps = cur_gps();
    if feature >= GrfSpecFeature::GSF_END {
        // SAFETY: The module's contract; each access ends with its statement.
        unsafe { (*gps).skip_sprites = total(num_sets, num_ents) };
        grf_msg!(
            1,
            "NewSpriteSet: Unsupported feature 0x{:02X}, skipping {} sprites",
            feature.to_underlying(),
            // SAFETY: The module's contract; the access ends with its statement.
            unsafe { (*gps).skip_sprites }
        );
        return Ok(());
    }

    // SAFETY: As above.
    let spriteid = unsafe { (*gps).spriteid };
    GrfProcessingState::add_sprite_sets(
        feature,
        spriteid,
        u32::from(first_set),
        u32::from(num_sets),
        u32::from(num_ents),
    );

    grf_msg!(
        7,
        "New sprite set at {} of feature 0x{:02X}, consisting of {} sets with {} views each (total {})",
        spriteid,
        feature.to_underlying(),
        num_sets,
        num_ents,
        total(num_sets, num_ents)
    );

    for _ in 0..total(num_sets, num_ents) {
        // SAFETY: As above.
        let (load_index, file, nfo_line) = unsafe {
            (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1);
            let load_index = (*gps).spriteid;
            (*gps).spriteid = load_index.wrapping_add(1);
            (load_index, (*gps).file, (*gps).nfo_line)
        };
        load_next_sprite(load_index, SpriteFileRef::at(file), nfo_line);
    }
    Ok(())
}

/// `SkipAct1`: Action 0x01 (SKIP).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn skip_act1(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    buf.read_byte()?;
    let (_, num_sets, num_ents) = read_sets(buf)?;

    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*gps).skip_sprites = total(num_sets, num_ents) };

    // SAFETY: The module's contract; the access ends with its statement.
    grf_msg!(3, "SkipAct1: Skipping {} sprites", unsafe {
        (*gps).skip_sprites
    });
    Ok(())
}
