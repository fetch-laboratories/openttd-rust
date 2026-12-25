/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of playing sounds (`sound.cpp`).
//!
//! Everything here runs under the game-state mutex. [`crate::newgrf_sound`] states the contract
//! of the pool's entries and [`crate::mixer`] the one of the channels.

use crate::base_media_base::Set;
use crate::base_media_sounds::SoundsSet;
use crate::debug::{Bytes, debug};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::landscape::remap_coords;
use crate::mixer::{
    FreeChannel, mx_activate_channel, mx_allocate_channel, mx_close_all_channels,
    mx_set_channel_raw_src, mx_set_channel_volume,
};
use crate::movement::get_slope_pixel_z;
use crate::newgrf_sound::{VehicleSoundEvent, allocate_sound, get_sound, play_vehicle_sound};
use crate::random_access_file_type::RandomAccessFile;
use crate::services::{ByteSpan, Services};
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundFx, SoundID, SoundSource};
use crate::soundloader::load_sound;
use crate::stdio::SEEK_SET;
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_type::VehicleType;
use crate::window_func::{invalidate_window_data, viewports_from_back};
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use crate::zoom_type::ZoomLevel;

/// `ORIGINAL_SAMPLE_COUNT`, as the length of an array.
const NUM_ORIGINAL_SOUNDS: usize = ORIGINAL_SAMPLE_COUNT as usize;

/// `_original_sounds`.
static ORIGINAL_SOUNDS: GameState<[SoundEntry; NUM_ORIGINAL_SOUNDS]> =
    GameState::new([const { SoundEntry::new() }; NUM_ORIGINAL_SOUNDS]);

/// Work on `_original_sounds`, which `work` reaches by no other way.
#[expect(unsafe_code, reason = "a borrow of the static (the module's contract)")]
fn with_original_sounds<R>(work: impl FnOnce(&mut [SoundEntry; NUM_ORIGINAL_SOUNDS]) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `work`.
    work(unsafe { &mut *ORIGINAL_SOUNDS.get() })
}

/// `OpenBankFile`.
#[expect(
    unsafe_code,
    reason = "a borrow of the function's static (the module's contract)"
)]
fn open_bank_file(filename: &[u8]) {
    /// The sound file for the original sounds, i.e. those not defined/overridden by a `NewGRF`.
    /// Needs to be kept alive during the game as `_original_sounds[n].file` refers to this.
    static ORIGINAL_SOUND_FILE: GameState<Option<RandomAccessFile>> = GameState::new(None);

    with_original_sounds(|sounds| sounds.fill(SoundEntry::new()));

    // If there is no sound file (nosound set), don't load anything
    if filename.is_empty() {
        return;
    }

    let file = RandomAccessFile::open(filename, Subdirectory::BASESET_DIR);
    // SAFETY: The module's contract; no entry's file is in use here.
    let file = unsafe { &mut *ORIGINAL_SOUND_FILE.get() }.insert(file);
    let pos = file.get_pos();
    let mut count = file.read_dword();

    // The new format has the highest bit always set
    let source = if count & (1 << 31) != 0 {
        SoundSource::BasesetNewFormat
    } else {
        SoundSource::BasesetOldFormat
    };
    count &= !(1 << 31);
    count /= 8;

    // Simple check for the correct number of original sounds.
    if count != ORIGINAL_SAMPLE_COUNT {
        /* Corrupt sample data? Just leave the allocated memory as those tell
         * there is no sound to play (size = 0 due to calloc). Not allocating
         * the memory disables valid NewGRFs that replace sounds. */
        debug!(
            misc,
            6,
            "Incorrect number of sounds in '{}', ignoring.",
            Bytes(filename)
        );
        return;
    }

    file.seek_to(pos, SEEK_SET);

    // Read sound file positions.
    with_original_sounds(|sounds| {
        for sound in sounds {
            sound.file_offset = ((file.read_dword() & 0x7FFF_FFFF) as usize).wrapping_add(pos);
            sound.file_size = file.read_dword() as usize;
            sound.source = source;
            sound.file = &raw mut *file;
        }
    });
}

/// `SetBankSource`.
fn set_bank_source(mc: &mut FreeChannel, sound: &mut SoundEntry, sound_id: SoundID) -> bool {
    if !sound.file.is_null() {
        let loaded = load_sound(sound, sound_id);
        // Mark as invalid.
        sound.file = std::ptr::null_mut();
        if !loaded {
            return false;
        }
    }

    // Check for valid sound.
    let data = sound.data.as_ref();
    let data = data.expect("a sound with a sample rate and no file had its data loaded");
    if data.is_empty() {
        return false;
    }

    mx_set_channel_raw_src(mc, data, u32::from(sound.rate), sound.bits_per_sample == 16);

    true
}

/// `InitializeSound`.
fn initialize_sound() {
    debug!(misc, 1, "Loading sound effects...");
    let used_set = SoundsSet::media().used_base_set();
    let used_set = used_set.expect("the game starts with a sound set");
    open_bank_file(&used_set.files[0].filename);
}

/// `StartSound`: low level sound player
fn start_sound(sound_id: SoundID, pan: f32, volume: u32) {
    if volume == 0 {
        return;
    }

    let Some(sound) = get_sound(sound_id).get() else {
        return;
    };

    if sound.rate == 0 {
        // If the sound's sample rate is not set then the sound needs to be loaded, but if the sound's file pointer
        // is empty then an attempt was already made to load the sound but it failed. We don't want to try again.
        if sound.file.is_null() {
            return;
        }
    }

    let Some(mut mc) = mx_allocate_channel() else {
        return;
    };

    if !set_bank_source(&mut mc, sound, sound_id) {
        return;
    }

    // Apply the sound effect's own volume.
    let volume = u32::from(sound.volume) * volume;

    mx_set_channel_volume(&mut mc, volume, pan);
    mx_activate_channel(mc);
}

const VOL_FACTOR_BY_ZOOM: [u8; ZoomLevel::End.to_underlying() as usize] =
    [255, 255, 255, 190, 134, 87];

#[rustfmt::skip]
const SOUND_BASE_VOL: [u8; NUM_ORIGINAL_SOUNDS] = [
    128,  90, 128, 128, 128, 128, 128, 128,
    128,  90,  90, 128, 128, 128, 128, 128,
    128, 128, 128,  80, 128, 128, 128, 128,
    128, 128, 128, 128, 128, 128, 128, 128,
    128, 128,  90,  90,  90, 128,  90, 128,
    128,  90, 128, 128, 128,  90, 128, 128,
    128, 128, 128, 128,  90, 128, 128, 128,
    128,  90, 128, 128, 128, 128, 128, 128,
    128, 128,  90,  90,  90, 128, 128, 128,
     90,
];

#[rustfmt::skip]
const SOUND_IDX: [u8; NUM_ORIGINAL_SOUNDS] = [
     2,  3,  4,  5,  6,  7,  8,  9,
    10, 11, 12, 13, 14, 15, 16, 17,
    18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33,
    34, 35, 36, 37, 38, 39, 40,  0,
     1, 41, 42, 43, 44, 45, 46, 47,
    48, 49, 50, 51, 52, 53, 54, 55,
    56, 57, 58, 59, 60, 61, 62, 63,
    64, 65, 66, 67, 68, 69, 70, 71,
    72,
];

/// The pool's entry of each original sound, in the order of the pool: a copy of the entry in
/// `_original_sounds` with its base volume.
fn original_sounds() -> impl Iterator<Item = SoundEntry> {
    SOUND_IDX.iter().zip(SOUND_BASE_VOL).map(|(&idx, volume)| {
        let sound = with_original_sounds(|sounds| sounds[usize::from(idx)].clone());
        SoundEntry {
            volume,
            priority: 0,
            ..sound
        }
    })
}

/// `SndCopyToPool`.
pub(crate) fn snd_copy_to_pool() {
    let sound = allocate_sound(ORIGINAL_SAMPLE_COUNT);
    for (i, original) in original_sounds().enumerate() {
        sound.set(i, original);
    }
}

/// `ChangeSoundSet`: change the configured sound set and reset sounds. `index` is the index of
/// the sound set to switch to, and `set_ini_set` stores `BaseSounds::ini_set`.
#[expect(unsafe_code, reason = "a borrow of the name of a set in the list")]
fn change_sound_set(set_ini_set: extern "C" fn(ByteSpan), index: i32) {
    let media = SoundsSet::media();
    if media.get_index_of_used_set() == index {
        return;
    }

    let set = media.get_set(index);
    // SAFETY: A set of the list, whose name does not change.
    set_ini_set(ByteSpan::of(unsafe { &(*set).base.name }));
    media.set_set(set);

    mx_close_all_channels();
    initialize_sound();

    /* Replace baseset sounds in the pool with the updated original sounds. This is safe to do as
     * any sound still playing holds its own shared_ptr to the sample data. */
    for (i, original) in (0..).zip(original_sounds()) {
        // GRF Container 0 means the sound comes from the baseset, and isn't overridden by NewGRF.
        if let Some(sound) = get_sound(SoundID::from_base(i)).get()
            && sound.grf_container_ver == 0
        {
            *sound = original;
        }
    }

    invalidate_window_data(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
        0,
        true,
    );
}

/// `SndPlayScreenCoordFx`: decide 'where' (between left and right speaker) to play the sound
/// effect.
///
/// Note: Callers must determine if sound effects are enabled. This plays a sound regardless of
/// the setting. `sound` is the sound effect to play, and `left`, `right`, `top` and `bottom` the
/// edges of the virtual coordinates where the sound is produced.
fn snd_play_screen_coord_fx(sound: SoundID, left: i32, right: i32, top: i32, bottom: i32) {
    // Iterate from back, so that main viewport is checked first
    for vp in viewports_from_back() {
        if left < vp.virtual_left.wrapping_add(vp.virtual_width)
            && right > vp.virtual_left
            && top < vp.virtual_top.wrapping_add(vp.virtual_height)
            && bottom > vp.virtual_top
        {
            let screen_x = (left.wrapping_add(right) / 2).wrapping_sub(vp.virtual_left);
            let width = if vp.virtual_width == 0 {
                1
            } else {
                vp.virtual_width
            };
            #[expect(
                clippy::cast_precision_loss,
                reason = "the original's (float)screen_x / width (sound.cpp)"
            )]
            let panning = screen_x as f32 / width as f32;
            #[expect(
                clippy::cast_sign_loss,
                reason = "the original's to_underlying(vp.zoom) as an index (sound.cpp)"
            )]
            let zoom = vp.zoom.to_underlying() as usize;

            start_sound(sound, panning, u32::from(VOL_FACTOR_BY_ZOOM[zoom]));
            return;
        }
    }
}

/// `SndPlayTileFx`.
pub(crate) fn snd_play_tile_fx(shared: &Services, sound: SoundID, tile: TileIndex) {
    let (tile_x, tile_y) = {
        let world = crate::map_func::World::new(shared);
        let map = world.dimensions;
        (
            (map.max_x() - 1).min(map.tile_x(tile)),
            (crate::map_func::Map::max_y(world.size_y()) - 1).min(map.tile_y(tile)),
        )
    };
    // emits sound from center of the tile
    let x = (tile_x * TILE_SIZE + TILE_SIZE / 2).cast_signed();
    let mut y = (tile_y * TILE_SIZE)
        .wrapping_sub(TILE_SIZE / 2)
        .cast_signed();
    let z = if y < 0 {
        0
    } else {
        get_slope_pixel_z(shared, x, y, false)
    };
    let pt = remap_coords(x, y, z);
    y += 2 * TILE_SIZE.cast_signed();
    let pt2 = remap_coords(x, y, get_slope_pixel_z(shared, x, y, false));
    snd_play_screen_coord_fx(sound, pt.x, pt2.x, pt.y, pt2.y);
}

/// `SndPlayVehicleFx`: play a sound at a vehicle's position.
pub(crate) fn snd_play_vehicle_fx(sound: SoundID, v: VehicleRef) {
    let coord = v.coord();
    snd_play_screen_coord_fx(sound, coord.left, coord.right, coord.top, coord.bottom);
}

/// `SndPlayFx`.
pub(crate) fn snd_play_fx(sound: SoundID) {
    start_sound(sound, 0.5, u32::from(u8::MAX));
}

/// `Vehicle::PlayLeaveStationSound`: play the sound associated with leaving the station. `force`
/// is whether we should play the sound even if sound effects are muted (horn hotkey). Only trains
/// and ships have one.
pub(crate) fn play_leave_station_sound(vs: &VehicleServices, v: VehicleRef, force: bool) {
    let sound: fn(crate::vehicle::EngineRef) -> SoundID = match v.r#type() {
        VehicleType::VEH_TRAIN => |engine| {
            const SFX: [SoundFx; 5] = [
                SoundFx::SND_04_DEPARTURE_STEAM,
                SoundFx::SND_0A_DEPARTURE_TRAIN,
                SoundFx::SND_0A_DEPARTURE_TRAIN,
                SoundFx::SND_47_DEPARTURE_MONORAIL,
                SoundFx::SND_41_DEPARTURE_MAGLEV,
            ];
            SFX[usize::from(engine.rail_veh_info().engclass().to_underlying())].into()
        },
        VehicleType::VEH_SHIP => |engine| engine.ship_veh_info().sfx(),
        _ => return,
    };

    if play_vehicle_sound(vs, v, VehicleSoundEvent::VSE_START, force) {
        return;
    }

    snd_play_vehicle_fx(sound(v.get_engine(vs)), v);
}

/* Exports for the C++ facades of sound_func.h, which retire with the windows (#1448), and
 * InitializeSound with InitializeGame (#1400). */

/// `ChangeSoundSet`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_change_sound_set(s: &crate::session::Services, index: i32) {
    change_sound_set(s.set_sound_ini_set, index);
}

/// `InitializeSound`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_initialize_sound() {
    initialize_sound();
}

/// `SndPlayFx`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_snd_play_fx(sound: u16) {
    snd_play_fx(SoundID::from_base(sound));
}

/// `SndPlayTileFx`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snd_play_tile_fx(shared: &Services, sound: u16, tile: u32) {
    snd_play_tile_fx(
        shared,
        SoundID::from_base(sound),
        TileIndex::from_base(tile),
    );
}

/// `Vehicle::PlayLeaveStationSound(force)`, for the horn of the vehicle window.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_play_leave_station_sound(
    vs: &VehicleServices,
    v: VehicleRef,
    force: bool,
) {
    play_leave_station_sound(vs, v, force);
}
