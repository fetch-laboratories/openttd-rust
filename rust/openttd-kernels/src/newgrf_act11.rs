/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act11.cpp`: `NewGRF` Action 0x11 handler.
//!
//! The sounds stay C++ records of `newgrf_sound.cpp`'s `_sounds`, written through
//! [`SoundEntryRef`].
//!
//! # Contract
//!
//! The loader runs Action 0x11 under the game-state mutex, with `_cur_gps` naming a live
//! sprite file and file. A file `GetFileByGRFID` returns is a live record of `_grf_files`,
//! which no call of this body clears. Each access to `_cur_gps` is a field-sized load or store
//! that ends with its statement, so no borrow of it lives across a leaf.
use crate::debug::grf_msg;
use crate::newgrf::{GRFFileRef, GrfLoadingStage};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal, Read};
use crate::newgrf_loading::{Services, cur_gps, cur_grffile};
use crate::newgrf_sound::{SoundEntryRef, allocate_sound, get_num_sounds, get_sound};
use crate::sound_type::{SOUND_EFFECT_MAX_VOLUME, SoundID, SoundSource};

/// `ImportGRFSound`: process a sound import from another GRF file. `sound` and `index` name
/// the destination for sound.
#[allow(
    unsafe_code,
    reason = "a field of `_cur_gps` and a file of `_grf_files` (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the SoundID argument of GetSound(file->sound_offset + sound_id) (newgrf/newgrf_act11.cpp)"
)]
fn import_grf_sound(s: &Services, sound: SoundEntryRef<'_>, index: usize) {
    // SAFETY: The module's contract.
    let cur_file = unsafe { (*cur_gps()).file };
    let grfid = (s.read_dword)(cur_file);
    let sound_id = SoundID::from_base((s.read_word)(cur_file));

    // SAFETY: As above.
    let file = unsafe { GRFFileRef::new(s.shared(), (s.engine().get_file_by_grfid)(grfid)) };
    let Some(file) = file.filter(|file| file.sound_offset() != 0) else {
        grf_msg!(1, "ImportGRFSound: Source file not available");
        return;
    };

    if sound_id.base() >= file.num_sounds() {
        grf_msg!(
            1,
            "ImportGRFSound: Sound effect {} is invalid",
            sound_id.base()
        );
        return;
    }

    grf_msg!(
        2,
        "ImportGRFSound: Copying sound {} ({}) from file {:x}",
        sound_id.base(),
        file.sound_offset().wrapping_add(u32::from(sound_id.base())),
        grfid
    );

    let source =
        SoundID::from_base(file.sound_offset().wrapping_add(u32::from(sound_id.base())) as u16);
    sound.assign(index, get_sound(s.shared(), source));

    // Reset volume and priority, which TTDPatch doesn't copy
    sound.set_volume(index, SOUND_EFFECT_MAX_VOLUME);
    sound.set_priority(index, 0);
}

/// `LoadGRFSound`: load a sound from a file. `offs` is the file offset to read sound from,
/// `sound` and `index` name the destination for sound.
#[allow(unsafe_code, reason = "a field of `_cur_gps` (the module's contract)")]
fn load_grf_sound(s: &Services, offs: usize, sound: SoundEntryRef<'_>, index: usize) {
    // Set default volume and priority
    sound.set_volume(index, SOUND_EFFECT_MAX_VOLUME);
    sound.set_priority(index, 0);

    if offs != usize::MAX {
        // Sound is present in the NewGRF.
        // SAFETY: The module's contract.
        let file = unsafe { (*cur_gps()).file };
        sound.set_file(index, file);
        sound.set_file_offset(index, offs);
        sound.set_source(index, SoundSource::NewGRF);
        sound.set_grf_container_ver(index, (s.get_container_version)(file));
    }
}

/// `GRFSound`: Action 0x11.
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the SoundID argument of GetSound(sound_offset) and the uint16_t length of SkipSpriteData (newgrf/newgrf_act11.cpp)"
)]
#[allow(
    clippy::cast_sign_loss,
    reason = "`sound + i` of the original's non-negative int index (newgrf/newgrf_act11.cpp)"
)]
pub(crate) fn grf_sound(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <11> <num>
    //
    // W num      Number of sound files that follow

    let num = buf.read_word()?;
    if num == 0 {
        return Ok(());
    }

    let grffile = cur_grffile(s);
    let sound = if grffile.sound_offset() == 0 {
        grffile.set_sound_offset(get_num_sounds(s.shared()));
        grffile.set_num_sounds(num);
        allocate_sound(s.shared(), u32::from(num))
    } else {
        get_sound(
            s.shared(),
            SoundID::from_base(grffile.sound_offset() as u16),
        )
    };

    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    let file = unsafe { (*gps).file };
    let grf_container_version = (s.get_container_version)(file);
    for i in 0..i32::from(num) {
        // SAFETY: As above.
        unsafe { (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1) };

        // Check whether the index is in range. This might happen if multiple action 11 are
        // present. While this is invalid, we do not check for this. But we should prevent it
        // from causing bigger trouble
        let invalid = i >= i32::from(grffile.num_sounds());

        let offs = (s.get_pos)(file);

        let len = if grf_container_version >= 2 {
            (s.read_dword)(file)
        } else {
            u32::from((s.read_word)(file))
        };
        let r#type = (s.read_byte)(file);

        if grf_container_version >= 2 && r#type == 0xFD {
            // Reference to sprite section.
            if invalid {
                grf_msg!(
                    1,
                    "GRFSound: Sound index out of range (multiple Action 11?)"
                );
                (s.skip_bytes)(file, len as usize);
            } else if len != 4 {
                grf_msg!(1, "GRFSound: Invalid sprite section import");
                (s.skip_bytes)(file, len as usize);
            } else {
                let id = (s.read_dword)(file);
                // SAFETY: As above.
                if unsafe { (*gps).stage } == GrfLoadingStage::GLS_INIT {
                    load_grf_sound(s, (s.get_grf_sprite_offset)(id), sound, i as usize);
                }
            }
            continue;
        }

        if r#type != 0xFF {
            grf_msg!(1, "GRFSound: Unexpected RealSprite found, skipping");
            (s.skip_bytes)(file, 7);
            (s.skip_sprite_data)(file, r#type, len.wrapping_sub(8) as u16);
            continue;
        }

        if invalid {
            grf_msg!(
                1,
                "GRFSound: Sound index out of range (multiple Action 11?)"
            );
            (s.skip_bytes)(file, len as usize);
        }

        let action = (s.read_byte)(file);
        // SAFETY: As above.
        let stage = unsafe { (*gps).stage };
        match action {
            0xFF => {
                // Allocate sound only in init stage.
                if stage == GrfLoadingStage::GLS_INIT {
                    if grf_container_version >= 2 {
                        grf_msg!(
                            1,
                            "GRFSound: Inline sounds are not supported for container version >= 2"
                        );
                    } else {
                        load_grf_sound(s, offs, sound, i as usize);
                    }
                }
                (s.skip_bytes)(file, len.wrapping_sub(1) as usize); // already read <action>
            }

            0xFE => {
                if stage == GrfLoadingStage::GLS_ACTIVATION {
                    // XXX 'Action 0xFE' isn't really specified. It is only mentioned for
                    // importing sounds, so this is probably all wrong...
                    if (s.read_byte)(file) != 0 {
                        grf_msg!(1, "GRFSound: Import type mismatch");
                    }
                    import_grf_sound(s, sound, i as usize);
                } else {
                    (s.skip_bytes)(file, len.wrapping_sub(1) as usize); // already read <action>
                }
            }

            _ => {
                grf_msg!(
                    1,
                    "GRFSound: Unexpected Action {:x} found, skipping",
                    action
                );
                (s.skip_bytes)(file, len.wrapping_sub(1) as usize); // already read <action>
            }
        }
    }
    Ok(())
}

/// `SkipAct11`: Action 0x11 (SKIP).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn skip_act11(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <11> <num>
    //
    // W num      Number of sound files that follow

    let skip_sprites = i32::from(buf.read_word()?);
    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*gps).skip_sprites = skip_sprites };

    // SAFETY: The module's contract; the access ends with its statement.
    grf_msg!(3, "SkipAct11: Skipping {} sprites", unsafe {
        (*gps).skip_sprites
    });
    Ok(())
}
