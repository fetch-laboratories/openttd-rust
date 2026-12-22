/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `newgrf_sound.cpp`: the sound pool `_sounds`, the sound IDs of `NewGRF`s and the sound
//! events of `newgrf_sound.h`. The bodies that load and play samples stay C++.
//!
//! # Contract
//!
//! `_sounds` is a process-wide static that C++ reads in place (`newgrf_sound.h`). Rust owns
//! its allocation, count, growth and clear, under the game-state mutex. An entry's `data` is a
//! `std::shared_ptr`, so Rust begins, moves and ends its lifetime only through the shared table's
//! `sound_entries_*` leaves and copies it only through `sound_data_assign`; Rust accesses every
//! other member as a field. The C++ sound bodies assign whole entries themselves. No pointer into the pool is held across [`allocate_sound`] or
//! [`initialize_sound_pool`].

use crate::game_state::GameState;
use crate::newgrf::GRFFileRef;
use crate::raw_field::{read_field, write_field};
use crate::services::Services as Shared;
use crate::sound_type::{ORIGINAL_SAMPLE_COUNT, SoundEntry, SoundID, SoundSource};
use crate::sprite_file_type::SpriteFile;
use std::mem::MaybeUninit;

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
    "RustVector<SoundEntry>" ["sound_entry"] => Sounds { items, count, capacity };
}

/// `_sounds`'s vector, declared to C++ as `RustVector<SoundEntry>`. It is not a `NativeVec`,
/// whose edits and drop would move and end entries as Rust values.
#[repr(C)]
struct Sounds {
    items: *mut SoundEntry,
    count: usize,
    capacity: usize,
}

/// `_sounds`.
static SOUNDS: GameState<Sounds> = GameState::new(Sounds {
    items: std::ptr::NonNull::dangling().as_ptr(),
    count: 0,
    capacity: 0,
});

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
    /// `*(base + index) = *source`, which shares the data as the original's assignment does.
    pub(crate) fn assign(self, shared: &Shared, index: usize, source: Self) {
        let (target, source) = (self.entry(index), source.base);
        (shared.sound_data_assign)(target, source);
        write_field!(target, file, read_field!(source, file));
        write_field!(target, file_offset, read_field!(source, file_offset));
        write_field!(target, file_size, read_field!(source, file_size));
        write_field!(target, rate, read_field!(source, rate));
        write_field!(
            target,
            bits_per_sample,
            read_field!(source, bits_per_sample)
        );
        write_field!(target, channels, read_field!(source, channels));
        write_field!(target, volume, read_field!(source, volume));
        write_field!(target, priority, read_field!(source, priority));
        write_field!(target, source, read_field!(source, source));
        write_field!(
            target,
            grf_container_ver,
            read_field!(source, grf_container_ver)
        );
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
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the pool's words, and its old block, whose entries the leaf has moved out"
)]
pub(crate) fn allocate_sound(shared: &Shared, num: u32) -> SoundEntryRef {
    let sounds = SOUNDS.get();
    let pos = read_field!(sounds, count);
    let capacity = read_field!(sounds, capacity);
    let count = pos + num as usize;
    if count > capacity {
        let grown = count.max(capacity * 2);
        let mut block =
            std::mem::ManuallyDrop::new(Vec::<MaybeUninit<SoundEntry>>::with_capacity(grown));
        let items: *mut SoundEntry = block.as_mut_ptr().cast();
        let old = read_field!(sounds, items);
        (shared.sound_entries_relocate)(items, old, pos);
        // SAFETY: The module's contract: `old` is empty or a block of `capacity` slots this
        // function allocated, and no entry in it is live any more.
        drop(unsafe { Vec::from_raw_parts(old.cast::<MaybeUninit<SoundEntry>>(), 0, capacity) });
        write_field!(sounds, items, items);
        write_field!(sounds, capacity, block.capacity());
    }
    let base = read_field!(sounds, items).wrapping_add(pos);
    (shared.sound_entries_construct)(base, num as usize);
    write_field!(sounds, count, count);
    SoundEntryRef { base }
}

/// `InitializeSoundPool`.
pub(crate) fn initialize_sound_pool(s: &crate::newgrf_loading::Services) {
    clear(s.shared());

    /* Copy original sound data to the pool */
    (s.snd_copy_to_pool)();
}

/// `_sounds.clear()`, which keeps the allocation.
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the pool's words (the module's contract)"
)]
fn clear(shared: &Shared) {
    let sounds = SOUNDS.get();
    (shared.sound_entries_destroy)(read_field!(sounds, items), read_field!(sounds, count));
    write_field!(sounds, count, 0);
}

/// `GetSound`: the entry of `index`, null past the end, as a block.
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the pool's words (the module's contract)"
)]
pub(crate) fn get_sound(index: SoundID) -> SoundEntryRef {
    let sounds = SOUNDS.get();
    let index = usize::from(index.base());
    SoundEntryRef {
        base: if index >= read_field!(sounds, count) {
            std::ptr::null_mut()
        } else {
            read_field!(sounds, items).wrapping_add(index)
        },
    }
}

/// `GetNumSounds`.
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the pool's words (the module's contract)"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "(uint)_sounds.size() (newgrf_sound.cpp)"
)]
pub(crate) fn get_num_sounds() -> u32 {
    read_field!(SOUNDS.get(), count) as u32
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

/// `_sounds`, for C++'s reference (`newgrf_sound.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_sounds() -> *mut Sounds {
    SOUNDS.get()
}

/// [`allocate_sound`] for C++'s `AllocateSound` facade.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_allocate_sound(shared: &Shared, num: u32) -> *mut SoundEntry {
    allocate_sound(shared, num).base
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
