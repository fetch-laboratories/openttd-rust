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
use crate::bitmath_func::{clr_bit, gb, has_bit};
use crate::debug::{Bytes, debug};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::landscape::remap_coords;
use crate::mixer::{
    FreeChannel, mx_allocate_channel, mx_close_all_channels, mx_set_channel_raw_src,
    mx_set_channel_volume,
};
use crate::movement::get_slope_pixel_z;
use crate::newgrf_sound::{VehicleSoundEvent, allocate_sound, get_sound, play_vehicle_sound};
use crate::random_access_file_type::RandomAccessFile;
use crate::services::Services;
use crate::settings_type::settings_client;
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
    let source = if has_bit(count, 31) {
        SoundSource::BasesetNewFormat
    } else {
        SoundSource::BasesetOldFormat
    };
    clr_bit(&mut count, 31);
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
        for sound in sounds.iter_mut() {
            sound.file_offset = (gb(file.read_dword(), 0, 31) as usize).wrapping_add(pos);
            sound.file_size = file.read_dword() as usize;
            sound.source = source;
        }
        // The last use of the borrow, so that the entries' pointers stay good.
        let file = std::ptr::from_mut(file);
        for sound in sounds {
            sound.file = file;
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
pub(crate) fn initialize_sound() {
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

    get_sound(sound_id).with(|sound| start_sound_entry(sound, sound_id, pan, volume));
}

/// The rest of `StartSound`, for the entry `sound` of `sound_id`.
fn start_sound_entry(sound: &mut SoundEntry, sound_id: SoundID, pan: f32, volume: u32) {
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
    mc.mx_activate();
}

const VOL_FACTOR_BY_ZOOM: [u8; ZoomLevel::End.to_underlying().cast_unsigned() as usize] =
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
/// the sound set to switch to.
#[expect(unsafe_code, reason = "a borrow of the name of a set in the list")]
fn change_sound_set(index: i32) {
    let media = SoundsSet::media();
    if media.get_index_of_used_set() == index {
        return;
    }

    let set = media.get_set(index);
    // SAFETY: A set of the list, whose name does not change.
    crate::base_media_sounds::set_ini_set(unsafe { &(*set).base.name });
    media.set_set(set);

    mx_close_all_channels();
    initialize_sound();

    /* Replace baseset sounds in the pool with the updated original sounds. This is safe to do as
     * any sound still playing holds its own shared_ptr to the sample data. */
    for (i, original) in (0..).zip(original_sounds()) {
        // GRF Container 0 means the sound comes from the baseset, and isn't overridden by NewGRF.
        get_sound(SoundID::from_base(i)).with(|sound| {
            if sound.grf_container_ver == 0 {
                *sound = original;
            }
        });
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
#[expect(
    clippy::cast_precision_loss,
    reason = "SndPlayScreenCoordFx's (float)screen_x / width (sound.cpp)"
)]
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
            let panning = screen_x as f32 / width as f32;
            let zoom = usize::from(vp.zoom.to_underlying().cast_unsigned());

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

/// `SndClickBeep`: play a beep sound for a click event if enabled in settings.
pub fn snd_click_beep() {
    if settings_client().sound.click_beep.get() {
        snd_play_fx(SoundFx::SND_15_BEEP.into());
    }
}

/// `SndConfirmBeep`: play a beep sound for a confirm event if enabled in settings.
pub fn snd_confirm_beep() {
    if settings_client().sound.confirm.get() {
        snd_play_fx(SoundFx::SND_15_BEEP.into());
    }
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

/* Exports for the C++ facades of sound_func.h, which retire with the windows (#1448). */

/// `ChangeSoundSet`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_change_sound_set(index: i32) {
    change_sound_set(index);
}

/// `SndClickBeep`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_snd_click_beep() {
    snd_click_beep();
}

/// `SndConfirmBeep`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_snd_confirm_beep() {
    snd_confirm_beep();
}

/// `SndPlayFx`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_snd_play_fx(sound: SoundID) {
    snd_play_fx(sound);
}

/// `SndPlayTileFx`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snd_play_tile_fx(
    shared: &Services,
    sound: SoundID,
    tile: TileIndex,
) {
    snd_play_tile_fx(shared, sound, tile);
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

/// The beeps of windows, for the tests of windows. The test's own thread mixes them.
#[cfg(any(test, feature = "test-kit"))]
pub mod beeps {
    use crate::newgrf_sound::testing::fill;
    use crate::settings_type::settings_client;
    use crate::sound_type::{SoundEntry, SoundFx, SoundID};
    use std::sync::Arc;

    /// How many beeps `play` makes with these settings of `sound.click_beep` and `sound.confirm`.
    ///
    /// # Panics
    /// Another sound was played.
    pub fn beeps_of(click_beep: bool, confirm: bool, play: impl FnOnce()) -> usize {
        let beep = SoundID::from(SoundFx::SND_15_BEEP).base();
        fill((0..=beep).map(|id| SoundEntry {
            data: Some(Arc::new(vec![u8::from(id == beep), 0])),
            rate: 11025,
            bits_per_sample: 8,
            channels: 1,
            volume: 128,
            ..SoundEntry::new()
        }));
        settings_client().sound.click_beep.set(click_beep);
        settings_client().sound.confirm.set(confirm);
        play();
        let sounds = crate::mixer::testing::take();
        assert!(sounds.iter().all(|(data, _)| data[0] == 1));
        sounds.len()
    }
}

/// Sounds a test can hear, shared by the tests of every caller.
///
/// The pool holds loaded samples that tell their IDs, and one window's viewport covers the places
/// the test listens to. A sound takes a channel of the mixer, where [`testing::heard`] finds it.
#[cfg(test)]
pub(crate) mod testing {
    use crate::engine_type::EngineID;
    use crate::geometry_type::Rect;
    use crate::newgrf_callbacks::CallbackID;
    use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
    use crate::sound_type::{SoundEntry, SoundID};
    use crate::test_kit::leak;
    use crate::vehicle::VehicleServices;
    use crate::vehicle_type::VehicleType;
    use crate::viewport_type::Viewport;
    use crate::zoom_type::ZoomLevel;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;

    /// The number of sounds in the pool; those past the original ones are a `NewGRF`'s.
    pub(crate) const NUM_SOUNDS: u32 = 400;

    thread_local! {
        static HEARD: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
        static OBSERVER: Cell<Option<fn()>> = const { Cell::new(None) };
        static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
            const { Cell::new(std::ptr::null()) };
        static CUSTOM: Cell<bool> = const { Cell::new(true) };
        static ANSWER: Cell<Option<u16>> = const { Cell::new(None) };
    }

    /// Listen everywhere. `observe` is called as each sound with a place looks for its viewport,
    /// so that the test can read its own state at that moment.
    pub(crate) fn listen(observe: Option<fn()>) {
        let far = i32::MIN / 2;
        let all = [far, far, i32::MAX, i32::MAX];
        listen_through(all, observe);
    }

    /// Listen only to a sound whose box has the centre of `place`, as no box of another tile has:
    /// a viewport without a size touches a box only from inside.
    pub(crate) fn listen_at(place: Rect, observe: Option<fn()>) {
        let x = i32::midpoint(place.left, place.right);
        let y = i32::midpoint(place.top, place.bottom);
        listen_through([x, y, 0, 0], observe);
    }

    fn listen_through([left, top, width, height]: [i32; 4], observe: Option<fn()>) {
        // Binds the recording window table, without a call of a walk over the windows.
        crate::window_func::testing::bind();
        crate::newgrf_sound::testing::fill((0..NUM_SOUNDS).map(|id| {
            let [low, high, ..] = id.to_le_bytes();
            SoundEntry {
                data: Some(Arc::new(vec![low, high, 0])),
                rate: 11025,
                bits_per_sample: 8,
                channels: 1,
                volume: 128,
                ..SoundEntry::new()
            }
        }));
        let viewport = viewport([left, top, width, height], ZoomLevel::Normal);
        OBSERVER.set(observe);
        crate::window_func::testing::set_viewports(leak([None, Some(viewport)]), Some(walk));
        heard();
    }

    /// A viewport of a virtual left and top edge, width and height.
    pub(crate) const fn viewport(
        [virtual_left, virtual_top, virtual_width, virtual_height]: [i32; 4],
        zoom: ZoomLevel,
    ) -> Viewport {
        Viewport {
            left: 0,
            top: 0,
            width: 640,
            height: 480,
            virtual_left,
            virtual_top,
            virtual_width,
            virtual_height,
            zoom,
            follow_vehicle: crate::vehicle_type::VehicleID::Invalid,
            scrollpos_x: virtual_left,
            scrollpos_y: virtual_top,
            dest_scrollpos_x: virtual_left,
            dest_scrollpos_y: virtual_top,
        }
    }

    /// A sound with a place begins: collect the one before it.
    fn walk() {
        collect();
        if let Some(observe) = OBSERVER.get() {
            observe();
        }
    }
    fn collect() {
        let sounds = crate::mixer::testing::take();
        let ids = sounds
            .iter()
            .map(|(data, _)| u16::from_le_bytes([data[0], data[1]]));
        HEARD.with_borrow_mut(|heard| heard.extend(ids));
    }

    /// The IDs of the sounds that were heard since the last call, in their order.
    pub(crate) fn heard() -> Vec<u16> {
        collect();
        HEARD.take()
    }

    /// The virtual box of the sounds of a tile whose ground is at the pixel height `z`.
    pub(crate) fn tile_box(x: i32, y: i32, z: i32) -> Rect {
        let (x, y) = (x * 16 + 8, y * 16 - 8);
        let from = crate::landscape::remap_coords(x, y, z);
        let to = crate::landscape::remap_coords(x, y + 32, z);
        Rect {
            left: from.x,
            top: from.y,
            right: to.x,
            bottom: to.y,
        }
    }

    /// The stand-in sprite group's answer to the sound effect callback: the number of the event,
    /// so that event 4 plays sound 4, or a failure after [`set_custom`] turned it off. Every
    /// other callback fails.
    #[expect(unsafe_code, reason = "the evaluating record")]
    pub(crate) extern "C" fn event_sound(
        _: *const SpriteGroup,
        ro: *mut ResolverObject,
    ) -> ResultValue {
        // SAFETY: The evaluator passes its live record.
        let (callback, event) = unsafe { ((*ro).callback, (*ro).callback_param1) };
        if callback == CallbackID::CBID_VEHICLE_SOUND_EFFECT && CUSTOM.get() {
            let event = u16::try_from(event).expect("a VehicleSoundEvent");
            ResolverResult::CallbackResult(ANSWER.get().unwrap_or(event)).into()
        } else {
            ResolverResult::Monostate.into()
        }
    }
    /// Whether the engine's file chooses a sound for each event.
    pub(crate) fn set_custom(custom: bool) {
        CUSTOM.set(custom);
    }
    /// Answer the sound effect callback with `answer`, or with the event again for `None`.
    pub(crate) fn set_answer(answer: Option<u32>) {
        ANSWER.set(answer.map(|answer| u16::try_from(answer).expect("a SoundID")));
    }
    extern "C" fn groups() -> *const crate::newgrf_spritegroup::Services {
        leak(crate::newgrf_spritegroup::native_table(event_sound))
    }
    fn newgrf() -> *const crate::newgrf_vehicle::Services {
        NEWGRF.get()
    }

    /// `vs` over one engine of the type `kind`, whose file answers the sound callback as
    /// [`event_sound`] does, and turn vehicle sounds on.
    pub(crate) fn with_event_sounds(
        vs: &VehicleServices,
        shared: &'static crate::services::Services,
        id: EngineID,
        kind: VehicleType,
    ) -> &'static VehicleServices {
        crate::settings_type::settings_client()
            .sound
            .vehicle
            .set(true);
        let mut engine = crate::engine::Lifecycle::default();
        engine.r#type = kind;
        engine.vehicle_info_type = kind;
        engine.info.callback_mask = crate::newgrf_callbacks::VehicleCallbackMasks::from_element(
            crate::newgrf_callbacks::VehicleCallbackMask::SoundEffect,
        )
        .base();
        let engine = std::ptr::from_mut(Box::leak(Box::new(engine)));
        let e = crate::vehicle::EngineRef::of(engine);
        e.grf_prop()
            .set_grf_file(leak(crate::newgrf::GRFFile::new()));
        crate::newgrf_vehicle::give_test_group(engine);
        let pool = crate::test_kit::TestEngines::one(id, engine);
        let capabilities = crate::engine_capabilities::test_table_with_shared(shared);
        NEWGRF.set(leak(
            crate::newgrf_vehicle::TEST_TABLE
                .with_capabilities(leak(capabilities.with_pool(pool)))
                .with_shared(shared)
                .with_sprite_groups(groups),
        ));
        leak(VehicleServices {
            engine_pool: pool,
            newgrf: newgrf(),
            ..*vs
        })
    }

    /// The ID of a sound, as [`heard`] gives it.
    pub(crate) fn id(sound: impl Into<SoundID>) -> u16 {
        sound.into().base()
    }
}

#[cfg(test)]
mod tests {
    use super::beeps::beeps_of;
    use super::testing::{heard, listen, set_custom, viewport, with_event_sounds};
    use super::{
        play_leave_station_sound, snd_click_beep, snd_confirm_beep, snd_play_screen_coord_fx,
    };
    use crate::engine_type::{EngineClass, EngineID};
    use crate::sound_type::SoundID;
    use crate::vehicle::{EngineRef, VehicleRef};
    use crate::vehicle_base::VehicleRecord;
    use crate::vehicle_type::VehicleType;
    use crate::viewport_type::Viewport;
    use crate::zoom_type::ZoomLevel;

    const ENGINE: EngineID = EngineID::from_base(7);

    /// `SndClickBeep` and `SndConfirmBeep` (`sound.cpp`): the same sound, each by its own setting.
    #[test]
    fn each_beep_goes_by_its_own_setting() {
        for (click, confirm) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(beeps_of(click, confirm, snd_click_beep), click.into());
            assert_eq!(beeps_of(click, confirm, snd_confirm_beep), confirm.into());
        }
    }

    /// The sounds of `PlayLeaveStationSound` for a vehicle of type `kind`, whose engine `prepare`
    /// changes and whose file has a sound for the event where `custom`.
    fn leave(kind: VehicleType, custom: bool, prepare: impl FnOnce(EngineRef)) -> Vec<u16> {
        listen(None);
        let tables = (&crate::test_tables::VEHICLE, &crate::test_tables::SHARED);
        let vs = with_event_sounds(tables.0, tables.1, ENGINE, kind);
        let v = VehicleRef::of(VehicleRecord::new(std::ptr::null_mut(), kind));
        v.set_engine_type(ENGINE);
        crate::vehicle::viewport::testing::place(v);
        prepare(v.get_engine(vs));
        set_custom(custom);
        play_leave_station_sound(vs, v, false);
        heard()
    }

    /// `Train::PlayLeaveStationSound` (`train_cmd.cpp`), `Ship::PlayLeaveStationSound`
    /// (`ship_cmd.cpp`) and `Vehicle`'s empty one: the sound of the train's engine class or the
    /// ship's own, unless the engine's file has one for `VSE_START`; nothing for another type.
    #[test]
    fn trains_and_ships_have_a_leaving_sound() {
        // Steam, diesel, electric, monorail and maglev.
        for (class, sound) in (0..).zip([2, 8, 8, 71, 65]) {
            let heard = leave(VehicleType::VEH_TRAIN, false, |e| {
                let class = EngineClass::from_underlying(class);
                e.rail_veh_info().set_engclass(class);
            });
            assert_eq!(heard, [sound], "class {class}");
        }
        let ship = |e: EngineRef| e.ship_veh_info().set_sfx(SoundID::from_base(5));
        assert_eq!(leave(VehicleType::VEH_SHIP, false, ship), [5]);
        assert_eq!(leave(VehicleType::VEH_SHIP, true, ship), [1]);
        for kind in [VehicleType::VEH_ROAD, VehicleType::VEH_AIRCRAFT] {
            assert_eq!(leave(kind, true, |_| ()), Vec::<u16>::new());
        }
    }

    /// `SndPlayScreenCoordFx` (`sound.cpp`): the first window from the back whose viewport has a
    /// part of the sound's box plays it; one without a viewport is skipped, and touching edges
    /// have no part. The volumes are `MxSetChannelVolume`'s (`mixer.cpp`) for the factor of the
    /// zoom level and the pan, one of them negative where the sound's middle is outside.
    #[test]
    fn the_first_viewport_from_the_back_plays_the_sound() {
        const NORMAL: ZoomLevel = ZoomLevel::Normal;
        const FAR: ZoomLevel = ZoomLevel::Out8x;
        static TOUCHING: [Option<Viewport>; 7] = [
            None,
            Some(viewport([0, 300, 100, 100], NORMAL)),
            Some(viewport([200, 300, 100, 100], NORMAL)),
            Some(viewport([100, 200, 100, 100], NORMAL)),
            Some(viewport([100, 400, 100, 100], NORMAL)),
            // The first that has a part of it, with its middle in the middle.
            Some(viewport([50, 0, 200, 1000], FAR)),
            Some(viewport([50, 0, 200, 1000], NORMAL)),
        ];
        static LEFT: [Option<Viewport>; 1] = [Some(viewport([175, 0, 100, 1000], NORMAL))];
        static RIGHT: [Option<Viewport>; 1] = [Some(viewport([25, 0, 100, 1000], NORMAL))];
        // The sound's box is 100 to 200 and 300 to 400.
        let volumes = |viewports: &'static [Option<Viewport>]| -> Vec<[i32; 2]> {
            listen(None);
            crate::window_func::testing::set_viewports(viewports, None);
            snd_play_screen_coord_fx(SoundID::from_base(3), 100, 200, 300, 400);
            let sounds = crate::mixer::testing::take();
            sounds.iter().map(|(_, volume)| *volume).collect()
        };
        assert_eq!(volumes(&TOUCHING), [[7874, 7874]]);
        assert_eq!(volumes(&TOUCHING[..5]), Vec::<[i32; 2]>::new());
        assert_eq!(volumes(&LEFT), [[30155, -12490]]);
        assert_eq!(volumes(&RIGHT), [[-12490, 30155]]);
    }
}
