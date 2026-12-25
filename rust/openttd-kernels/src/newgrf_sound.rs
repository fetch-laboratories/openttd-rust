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
use crate::raw_field::write_field;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::sound::{snd_copy_to_pool, snd_play_tile_fx, snd_play_vehicle_fx};
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundID, SoundSource};
use crate::soundloader::{file_at, load_sound_data};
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

crate::abi::layouts! {
    fn abi_layout;
    "VehicleSoundEvent" ["maintenance"] => VehicleSoundEvent {
    };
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

    /// `*sound`, or `None` for a null `sound`.
    pub(crate) fn get<'a>(self) -> Option<&'a mut SoundEntry> {
        // SAFETY: The module's contract; the caller ends the borrow before another access.
        unsafe { self.base.as_mut() }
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
fn get_sound_pool_allocated_memory() -> usize {
    with_sounds(|sounds| {
        let data = sounds.iter().filter_map(|sound| sound.data.as_ref());
        data.map(|data| data.capacity()).sum()
    })
}

/// `LoadNewGRFSound`: extract meta data from a `NewGRF` sound. `sound` is the sound to load.
/// Returns true if a valid sound was loaded.
pub(crate) fn load_new_grf_sound(sound: &mut SoundEntry, sound_id: SoundID) -> bool {
    if sound.file_offset == usize::MAX || sound.file.is_null() {
        return false;
    }

    let file = file_at(sound.file);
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

    if load_sound_data(sound, true, sound_id, &str_make_valid(&name)) {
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
    if !s.shared.settings().vehicle_sound() && !force {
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

/// `GetSoundPoolAllocatedMemory`, for the framerate window.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_sound_pool_allocated_memory() -> usize {
    get_sound_pool_allocated_memory()
}

/// `_sounds`, for the consoles that print the pool.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_sounds() -> *mut NativeVec<SoundEntry> {
    SOUNDS.get()
}

#[cfg(test)]
mod tests {
    use super::{SOUNDS, allocate_sound, clear, get_new_grf_sound_id, get_num_sounds, get_sound};
    use crate::newgrf::{GRFFile, GRFFileRef};
    use crate::raw_field::read_field;
    use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundID};
    use std::cell::RefCell;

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

    thread_local! {
        /// The range leaves' calls: the leaf, its first entry (the source of a move) and count.
        static CALLS: RefCell<Vec<(&'static str, usize, usize)>> = const { RefCell::new(Vec::new()) };
    }
    fn record(leaf: &'static str, first: *mut SoundEntry, count: usize) {
        CALLS.with_borrow_mut(|calls| calls.push((leaf, first.addr(), count)));
    }
    #[expect(
        unsafe_code,
        reason = "zero entries, as value construction leaves them"
    )]
    extern "C" fn construct(first: *mut SoundEntry, count: usize) {
        record("construct", first, count);
        // SAFETY: The pool's `count` unused slots.
        unsafe { first.write_bytes(0, count) };
    }
    extern "C" fn destroy(first: *mut SoundEntry, count: usize) {
        record("destroy", first, count);
    }
    #[expect(unsafe_code, reason = "a byte move of entries that own nothing")]
    extern "C" fn relocate(target: *mut SoundEntry, source: *mut SoundEntry, count: usize) {
        record("relocate", source, count);
        // SAFETY: The pool's live entries and the unused slots of its new block.
        unsafe { target.copy_from_nonoverlapping(source, count) };
    }

    /// `AllocateSound`'s `_sounds.insert` and `InitializeSoundPool`'s `_sounds.clear`
    /// (`newgrf_sound.cpp`): growth moves each live entry once and then constructs each new one
    /// once, entries keep their members at the new address, and the clear ends each live entry
    /// once and keeps the storage. This is the only test that uses the pool.
    #[test]
    #[expect(unsafe_code, reason = "field reads of the pool's live entries")]
    fn growth_and_clear_begin_and_end_each_entry_once() {
        let shared = crate::services::Services {
            sound_entries_construct: construct,
            sound_entries_destroy: destroy,
            sound_entries_relocate: relocate,
            ..crate::test_tables::SHARED
        };
        let first = allocate_sound(&shared, 2);
        first.set_volume(0, 11);
        first.set_priority(1, 12);
        CALLS.take();
        let old = first.base;
        let capacity = read_field!(SOUNDS.get(), capacity);
        let num = u32::try_from(capacity).unwrap();

        let added = allocate_sound(&shared, num);
        let base = get_sound(SoundID::from_base(0)).base;
        assert_ne!(base, old);
        assert_eq!(added.base, base.wrapping_add(2));
        assert_eq!(
            CALLS.take(),
            [
                ("relocate", old.addr(), 2),
                ("construct", added.base.addr(), capacity)
            ]
        );
        assert_eq!(
            (
                read_field!(base, volume),
                read_field!(base.wrapping_add(1), priority)
            ),
            (11, 12)
        );
        let count = num + 2;
        assert_eq!(get_num_sounds(), count);
        let end = SoundID::from_base(u16::try_from(count).unwrap());
        assert!(get_sound(end).base.is_null());

        clear(&shared);
        assert_eq!(CALLS.take(), [("destroy", base.addr(), capacity + 2)]);
        assert_eq!(get_num_sounds(), 0);
        assert!(get_sound(SoundID::from_base(0)).base.is_null());
        // The storage stays: the next allocation constructs in it and moves nothing.
        assert_eq!(allocate_sound(&shared, 1).base, base);
        assert_eq!(CALLS.take(), [("construct", base.addr(), 1)]);
        clear(&shared);
        CALLS.take();
    }
}
