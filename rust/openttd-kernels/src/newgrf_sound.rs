/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `newgrf_sound.cpp`: the sound pool `_sounds`, the sounds and sound IDs of `NewGRF`s, and the
//! sound events of `newgrf_sound.h`.
//!
//! # Contract
//!
//! `_sounds` is a process-wide static, used under the game-state mutex. No pointer into the pool
//! is held across [`allocate_sound`] or [`initialize_sound_pool`].

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, VehicleCallbackMask};
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_vehicle::get_vehicle_callback;
use crate::random_access_file_type::RandomAccessFile;
use crate::raw_field::write_field;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::sound::{snd_copy_to_pool, snd_play_tile_fx, snd_play_vehicle_fx};
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundID, SoundSource};
use crate::soundloader::load_sound_data;
use crate::sprite_file_type::SpriteFile;
use crate::stdio::SEEK_SET;
use crate::tile_type::TileIndex;
use crate::vehicle::{VehicleRef, VehicleServices};
use openttd_core::string_validation::str_make_valid;

/// `VehicleSoundEvent`: events at which a sound might be played.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VehicleSoundEvent(u8);
crate::enum_type::impl_underlying!(VehicleSoundEvent, u8; #[cfg(test)] to_underlying);

impl VehicleSoundEvent {
    /// Vehicle starting, i.e. leaving, the station.
    pub const VSE_START: Self = Self(1);
    /// Train entering a tunnel.
    pub const VSE_TUNNEL: Self = Self(2);
    /// Vehicle breaking down.
    pub const VSE_BREAKDOWN: Self = Self(3);
    /// Vehicle running normally.
    pub const VSE_RUNNING: Self = Self(4);
    /// Whenever a plane touches down.
    pub const VSE_TOUCHDOWN: Self = Self(5);
    /// Vehicle visual effect (steam, diesel smoke or electric spark) is shown.
    pub const VSE_VISUAL_EFFECT: Self = Self(6);
    /// Every 16 ticks while the vehicle is running (speed > 0).
    pub const VSE_RUNNING_16: Self = Self(7);
    /// Every 16 ticks while the vehicle is stopped (speed == 0).
    pub const VSE_STOPPED_16: Self = Self(8);
    /// Whenever cargo payment is made for a vehicle.
    pub const VSE_LOAD_UNLOAD: Self = Self(9);
}

/// `_sounds`.
static SOUNDS: GameState<NativeVec<SoundEntry>> = GameState::new(NativeVec::new());

/// Work on `_sounds`, which `work` reaches by no other way.
#[expect(unsafe_code, reason = "a borrow of the static (the module's contract)")]
fn with_sounds<R>(work: impl FnOnce(&mut NativeVec<SoundEntry>) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `work`.
    work(unsafe { &mut *SOUNDS.get() })
}

/// A block of `SoundEntry` records in `_sounds`, addressed from its first entry as the
/// original addresses `sound + i`: each member access takes the index and is a field-sized
/// store at `base + index`, the entry an index past the block included.
///
/// The block is a call-time value of the `NewGRF` loader: `_sounds` grows only through
/// [`allocate_sound`] and clears only in [`initialize_sound_pool`], and the loader holds a
/// block only while it makes neither call.
#[derive(Clone, Copy)]
pub(crate) struct SoundEntryRef {
    base: *mut SoundEntry,
}

impl SoundEntryRef {
    /// `base + index`.
    fn entry(self, index: usize) -> *mut SoundEntry {
        self.base.wrapping_add(index)
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized accesses of pool entries (the module's contract)"
)]
impl SoundEntryRef {
    /// `*(base + index) = *source`, which shares the data.
    pub(crate) fn assign(self, index: usize, source: Self) {
        // SAFETY: The module's contract: both are live entries, and each borrow ends with its
        // statement, since `source` may be the entry itself.
        unsafe {
            let source = (*source.base).clone();
            *self.entry(index) = source;
        }
    }

    /// `*(base + index) = sound`.
    pub(crate) fn set(self, index: usize, sound: SoundEntry) {
        // SAFETY: The module's contract; the borrow ends with the statement.
        unsafe { *self.entry(index) = sound };
    }

    /// Work on `*sound`, which `work` reaches by no other way, or `None` for a null `sound`.
    pub(crate) fn with<R>(self, work: impl FnOnce(&mut SoundEntry) -> R) -> Option<R> {
        // SAFETY: The module's contract; the borrow ends with `work`.
        unsafe { self.base.as_mut() }.map(work)
    }

    /// Store `(base + index)->volume`.
    pub(crate) fn set_volume(self, index: usize, volume: u8) {
        write_field!(self.entry(index), volume, volume);
    }

    /// Store `(base + index)->priority`.
    pub(crate) fn set_priority(self, index: usize, priority: u8) {
        write_field!(self.entry(index), priority, priority);
    }

    /// Store `(base + index)->file`: a `SpriteFile` is at the address of the
    /// `RandomAccessFile` it derives from.
    pub(crate) fn set_file(self, index: usize, file: *mut SpriteFile) {
        write_field!(self.entry(index), file, file.cast());
    }

    /// Store `(base + index)->file_offset`.
    pub(crate) fn set_file_offset(self, index: usize, file_offset: usize) {
        write_field!(self.entry(index), file_offset, file_offset);
    }

    /// Store `(base + index)->source`.
    pub(crate) fn set_source(self, index: usize, source: SoundSource) {
        write_field!(self.entry(index), source, source);
    }

    /// Store `(base + index)->grf_container_ver`.
    pub(crate) fn set_grf_container_ver(self, index: usize, grf_container_ver: u8) {
        write_field!(self.entry(index), grf_container_ver, grf_container_ver);
    }
}

/// `AllocateSound`: allocate sound slots. `num` is the number of slots to allocate. Returns
/// the first allocated slot.
pub(crate) fn allocate_sound(num: u32) -> SoundEntryRef {
    with_sounds(|sounds| {
        let pos = sounds.len();
        sounds.resize(pos + num as usize, SoundEntry::new());
        SoundEntryRef {
            base: sounds.as_mut_ptr().wrapping_add(pos),
        }
    })
}

/// `InitializeSoundPool`.
pub(crate) fn initialize_sound_pool() {
    with_sounds(NativeVec::clear);

    /* Copy original sound data to the pool */
    snd_copy_to_pool();
}

/// `GetSound`: the entry of `index`, null past the end, as a block.
pub(crate) fn get_sound(index: SoundID) -> SoundEntryRef {
    let index = usize::from(index.base());
    with_sounds(|sounds| SoundEntryRef {
        base: if index >= sounds.len() {
            std::ptr::null_mut()
        } else {
            sounds.as_mut_ptr().wrapping_add(index)
        },
    })
}

/// `GetNumSounds`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "(uint)_sounds.size() (newgrf_sound.cpp)"
)]
pub(crate) fn get_num_sounds() -> u32 {
    with_sounds(|sounds| sounds.len() as u32)
}

/// `GetSoundPoolAllocatedMemory`: get size of memory allocated to sound effects. Returns the
/// approximate memory allocated by loaded sound effects.
pub(crate) fn get_sound_pool_allocated_memory() -> usize {
    with_sounds(|sounds| {
        let data = sounds.iter().filter_map(|sound| sound.data.as_ref());
        data.map(|data| data.capacity()).sum()
    })
}

/// `LoadNewGRFSound`: extract meta data from a `NewGRF` sound. `sound` is the sound to load.
/// `file` is `*sound.file`, or `None` for a null one. Returns true if a valid sound was loaded.
pub(crate) fn load_new_grf_sound(
    sound: &mut SoundEntry,
    file: Option<&mut RandomAccessFile>,
    sound_id: SoundID,
) -> bool {
    let Some(file) = file.filter(|_| sound.file_offset != usize::MAX) else {
        return false;
    };

    file.seek_to(sound.file_offset, SEEK_SET);

    // Skip ID for container version >= 2 as we only look at the first
    // entry and ignore any further entries with the same ID.
    if sound.grf_container_ver >= 2 {
        file.read_dword();
    }

    // Format: <num> <FF> <FF> <name_len> <name> '\0' <data>

    sound.file_size = if sound.grf_container_ver >= 2 {
        file.read_dword() as usize
    } else {
        usize::from(file.read_word())
    };
    if file.read_byte() != 0xFF {
        return false;
    }
    if file.read_byte() != 0xFF {
        return false;
    }

    let name_len = usize::from(file.read_byte());
    let mut name = vec![0; name_len + 1];
    file.read_block(&mut name);

    // Test string termination
    if name[name_len] != 0 {
        debug!(
            grf,
            2,
            "LoadNewGRFSound [{}]: Name not properly terminated",
            Bytes(&file.simplified_filename)
        );
        return false;
    }

    if load_sound_data(sound, file, true, sound_id, &str_make_valid(&name)) {
        return true;
    }

    debug!(
        grf,
        1,
        "LoadNewGRFSound [{}]: does not contain any sound data",
        Bytes(&file.simplified_filename)
    );

    // Clear everything that was read
    *sound = SoundEntry::new();
    false
}

/// `GetNewGRFSoundID`: resolve `NewGRF` sound ID. `file` is the `NewGRF` to get sound from,
/// `sound_id` the GRF-specific sound ID (GRF-local for IDs above `ORIGINAL_SAMPLE_COUNT`).
/// Returns the translated (global) sound ID, or `INVALID_SOUND`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the SoundID GetNewGRFSoundID returns of a uint sum (newgrf_sound.cpp)"
)]
pub(crate) fn get_new_grf_sound_id(file: Option<GRFFileRef<'_>>, sound_id: SoundID) -> SoundID {
    /* Global sound? */
    let Some(sound_id) = u32::from(sound_id.base()).checked_sub(ORIGINAL_SAMPLE_COUNT) else {
        return sound_id;
    };

    match file {
        Some(file) if sound_id < u32::from(file.num_sounds()) => {
            SoundID::from_base(file.sound_offset().wrapping_add(sound_id) as u16)
        }
        _ => SoundID::INVALID_SOUND,
    }
}

/// `PlayVehicleSound`: checks whether a `NewGRF` wants to play a different vehicle sound effect.
/// `v` is the vehicle to play sound effect for, `event` the trigger for the sound effect and
/// `force` whether we should play the sound effect even if vehicle sound effects are muted.
/// Returns false if the default sound effect shall be played instead.
pub(crate) fn play_vehicle_sound(
    vs: &VehicleServices,
    v: VehicleRef,
    event: VehicleSoundEvent,
    force: bool,
) -> bool {
    let s = vs.newgrf();
    if !settings_client().sound.vehicle.get() && !force {
        return true;
    }

    let engine = v.get_engine(vs);
    // If the engine has no GRF ID associated it can't ever play any new sounds
    let Some(file) = engine.get_grf(s.shared) else {
        return false;
    };

    // Check that the vehicle type uses the sound effect callback
    let callback_mask = engine.info().callback_mask();
    if !callback_mask.test(VehicleCallbackMask::SoundEffect) {
        return false;
    }

    let callback = get_vehicle_callback(
        s,
        CallbackID::CBID_VEHICLE_SOUND_EFFECT,
        u32::from(event.0),
        0,
        v.engine_type(),
        Some(v),
        RegisterSpan::EMPTY,
    );
    // Play default sound if callback fails
    if callback == CALLBACK_FAILED {
        return false;
    }

    let sound = get_new_grf_sound_id(Some(file), SoundID::from_base(callback));

    // Play no sound, if result is invalid
    if sound == SoundID::INVALID_SOUND {
        return true;
    }

    native_assert!(u32::from(sound.base()) < get_num_sounds());
    snd_play_vehicle_fx(sound, v);
    true
}

/// `PlayTileSound`: play a `NewGRF` sound effect at the location of a specific tile. `file` is
/// the `NewGRF` triggering the sound effect, `sound_id` the sound effect the `NewGRF` wants to
/// play and `tile` the location of the effect.
pub(crate) fn play_tile_sound(
    shared: &Shared,
    file: Option<GRFFileRef<'_>>,
    sound_id: SoundID,
    tile: TileIndex,
) {
    let sound_id = get_new_grf_sound_id(file, sound_id);
    if sound_id == SoundID::INVALID_SOUND {
        return;
    }

    native_assert!(u32::from(sound_id.base()) < get_num_sounds());
    snd_play_tile_fx(shared, sound_id, tile);
}

/// `GetSoundPoolAllocatedMemory`, for `sound-console.cpp` (#1777).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_sound_pool_allocated_memory() -> usize {
    get_sound_pool_allocated_memory()
}

/// `_sounds`, for the consoles that print the pool.
#[cfg(feature = "native-test-support")]
pub(crate) fn sounds() -> *mut NativeVec<SoundEntry> {
    SOUNDS.get()
}

/// The pool, for the tests that listen to sounds.
#[cfg(any(test, feature = "test-kit"))]
pub(crate) mod testing {
    use crate::sound_type::SoundEntry;

    /// Replace the entries of `_sounds`.
    pub(crate) fn fill(entries: impl Iterator<Item = SoundEntry>) {
        super::with_sounds(|sounds| {
            sounds.clear();
            sounds.edit(|sounds| sounds.extend(entries));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        VehicleSoundEvent, allocate_sound, get_new_grf_sound_id, get_num_sounds, get_sound,
        load_new_grf_sound, play_vehicle_sound, with_sounds,
    };
    use crate::industrytype::NativeVec;
    use crate::newgrf::{GRFFile, GRFFileRef};
    use crate::settings_type::settings_client;
    use crate::sound::testing::{heard, listen, set_custom, with_event_sounds};
    use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundID};
    use crate::test_kit::leak;
    use crate::vehicle::{EngineRef, VehicleRef};
    use crate::vehicle_type::VehicleType;
    use std::sync::Arc;

    /// `GetNewGRFSoundID` (`newgrf_sound.cpp`): an ID below `ORIGINAL_SAMPLE_COUNT` is global,
    /// also without a file; a local ID below the file's `num_sounds` is offset by its
    /// `sound_offset`; any other is `INVALID_SOUND`.
    #[test]
    #[expect(unsafe_code, reason = "a live record the test owns")]
    fn sound_ids_translate_from_the_file() {
        let mut record = GRFFile::new();
        record.sound_offset = 500;
        record.num_sounds = 3;
        // SAFETY: `record` is live for the test, and only the handle reaches it.
        let file = Some(unsafe { GRFFileRef::of(&crate::test_tables::SHARED, &raw const record) });
        let original = u16::try_from(ORIGINAL_SAMPLE_COUNT).unwrap();
        let get = |file, id| get_new_grf_sound_id(file, SoundID::from_base(id)).base();
        for id in [0, original - 1] {
            assert_eq!((get(file, id), get(None, id)), (id, id));
        }
        assert_eq!([0, 1, 2].map(|i| get(file, original + i)), [500, 501, 502]);
        let invalid = SoundID::INVALID_SOUND.base();
        assert_eq!(
            (get(file, original + 3), get(None, original)),
            (invalid, invalid)
        );
    }

    /// `AllocateSound`'s `_sounds.insert`, `InitializeSoundPool`'s `_sounds.clear` and the
    /// assignments of Actions 0 and 11 (`newgrf_sound.cpp`): growth keeps an entry's loaded
    /// sample, an import shares it, the clear releases it and a channel keeps it. The counts are
    /// those of the original's `std::shared_ptr`.
    #[test]
    fn growth_shares_and_clear_releases_a_loaded_sample() {
        let at = |id| get_sound(SoundID::from_base(id));
        let first = allocate_sound(2);
        first.set_volume(0, 11);
        first.set_priority(1, 12);
        let sample = Arc::new(vec![0x12, 0x34, 0]);
        at(1).with(|sound| sound.data = Some(Arc::clone(&sample)));

        let num = 1000;
        let added = allocate_sound(num);
        assert_eq!(get_num_sounds(), num + 2);
        assert_eq!(added.base, at(2).base);
        assert_eq!(at(2).with(|sound| sound.data.is_none()), Some(true));
        assert_eq!(at(1002).with(|_| ()), None);
        assert_eq!(at(0).with(|sound| sound.volume), Some(11));
        assert_eq!(at(1).with(|sound| sound.priority), Some(12));
        let is_sample = |data: &Arc<Vec<u8>>| Arc::ptr_eq(data, &sample);
        let kept = at(1).with(|sound| sound.data.as_ref().is_some_and(is_sample));
        assert_eq!(kept, Some(true));
        assert_eq!(Arc::strong_count(&sample), 2);

        added.assign(5, at(1));
        assert_eq!(at(7).with(|sound| sound.priority), Some(12));
        assert_eq!(Arc::strong_count(&sample), 3);
        let mut mc = crate::mixer::mx_allocate_channel().expect("a free channel");
        crate::mixer::mx_set_channel_raw_src(&mut mc, &sample, 11025, false);
        assert_eq!(Arc::strong_count(&sample), 4);

        with_sounds(NativeVec::clear);
        assert_eq!(get_num_sounds(), 0);
        assert_eq!(at(0).with(|_| ()), None);
        assert_eq!(Arc::strong_count(&sample), 2);
    }

    /// `LoadNewGRFSound` returns without a change where there is no file, or no place in it.
    #[test]
    fn a_sound_without_a_place_in_a_file_is_not_loaded() {
        let mut sound = SoundEntry {
            volume: 7,
            ..SoundEntry::new()
        };
        assert!(!load_new_grf_sound(
            &mut sound,
            None,
            SoundID::from_base(80)
        ));
        assert_eq!(sound.volume, 7);
    }

    /// `PlayVehicleSound` (`newgrf_sound.cpp`): each gate in its order, with its result and the
    /// sound that is heard.
    #[test]
    fn a_vehicle_sound_passes_the_gates_of_its_engine() {
        const ENGINE: crate::engine_type::EngineID = crate::engine_type::EngineID::from_base(7);
        const EVENT: VehicleSoundEvent = VehicleSoundEvent::VSE_BREAKDOWN;
        listen(None);
        let vs = with_event_sounds(
            &crate::test_tables::VEHICLE,
            &crate::test_tables::SHARED,
            ENGINE,
            VehicleType::VEH_TRAIN,
        );
        let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_TRAIN,
        ));
        v.set_engine_type(ENGINE);
        crate::vehicle::viewport::testing::place(v);
        let engine: EngineRef = v.get_engine(vs);
        let play = |force| (play_vehicle_sound(vs, v, EVENT, force), heard());
        let sound = |ids: &[u16]| ids.to_vec();

        assert_eq!(play(false), (true, sound(&[3])), "a valid sound");

        set_custom(false);
        assert_eq!(play(false), (false, sound(&[])), "a failed callback");
        set_custom(true);

        // The event as a file's own sound, which it has not.
        let file = leak(GRFFile::new());
        engine.grf_prop().set_grf_file(file);
        crate::sound::testing::set_answer(Some(ORIGINAL_SAMPLE_COUNT + 1));
        assert_eq!(play(false), (true, sound(&[])), "an invalid sound");
        // And as one that it has.
        let mut file = GRFFile::new();
        file.sound_offset = 200;
        file.num_sounds = 2;
        engine.grf_prop().set_grf_file(leak(file));
        assert_eq!(play(false), (true, sound(&[201])), "a file's own sound");
        crate::sound::testing::set_answer(None);

        settings_client().sound.vehicle.set(false);
        assert_eq!(play(false), (true, sound(&[])), "muted");
        assert_eq!(play(true), (true, sound(&[3])), "muted, with force");
        settings_client().sound.vehicle.set(true);

        let mask = engine.info().callback_mask();
        engine
            .info()
            .set_callback_mask(crate::newgrf_callbacks::VehicleCallbackMasks::EMPTY);
        assert_eq!(play(false), (false, sound(&[])), "no callback");
        engine.info().set_callback_mask(mask);

        engine.grf_prop().set_grf_file(std::ptr::null());
        assert_eq!(play(false), (false, sound(&[])), "no file");
    }
}
