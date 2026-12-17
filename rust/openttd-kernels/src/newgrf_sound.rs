/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared sound events from `newgrf_sound.h`, and the `SoundEntry` records of
//! `newgrf_sound.cpp`'s `_sounds`, which stay in C++ until that file's port.

use crate::services::Services as Shared;
use crate::sound_type::{SoundEntry, SoundID, SoundSource};
use crate::sprite_file_type::SpriteFile;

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

/// A block of `SoundEntry` records in `_sounds`, addressed from its first entry as the
/// original addresses `sound + i`: each member writer takes the index and C++ writes
/// `base[index]`, the entry an index past the block included.
///
/// The block is a call-time value of the `NewGRF` loader: `_sounds` grows only through
/// `AllocateSound` and clears only in `InitializeSoundPool`, and the loader holds a block
/// only while it makes neither call.
#[derive(Clone, Copy)]
pub(crate) struct SoundEntryRef<'a> {
    shared: &'a Shared,
    base: *mut SoundEntry,
}

impl SoundEntryRef<'_> {
    /// `*(base + index) = *source`: the native assignment, which shares the data pointer as
    /// the original's does.
    pub(crate) fn assign(self, index: usize, source: SoundEntryRef<'_>) {
        (self.shared.sound_entry_assign)(self.base, index, source.base);
    }

    /// Store `(base + index)->volume`.
    pub(crate) fn set_volume(self, index: usize, volume: u8) {
        (self.shared.sound_entry_set_volume)(self.base, index, volume);
    }

    /// Store `(base + index)->priority`.
    pub(crate) fn set_priority(self, index: usize, priority: u8) {
        (self.shared.sound_entry_set_priority)(self.base, index, priority);
    }

    /// Store `(base + index)->file`.
    pub(crate) fn set_file(self, index: usize, file: *mut SpriteFile) {
        (self.shared.sound_entry_set_file)(self.base, index, file);
    }

    /// Store `(base + index)->file_offset`.
    pub(crate) fn set_file_offset(self, index: usize, file_offset: usize) {
        (self.shared.sound_entry_set_file_offset)(self.base, index, file_offset);
    }

    /// Store `(base + index)->source`.
    pub(crate) fn set_source(self, index: usize, source: SoundSource) {
        (self.shared.sound_entry_set_source)(self.base, index, source);
    }

    /// Store `(base + index)->grf_container_ver`.
    pub(crate) fn set_grf_container_ver(self, index: usize, grf_container_ver: u8) {
        (self.shared.sound_entry_set_grf_container_ver)(self.base, index, grf_container_ver);
    }
}

/// `AllocateSound`: allocate `num` new sounds; the block of the first.
pub(crate) fn allocate_sound(shared: &Shared, num: u32) -> SoundEntryRef<'_> {
    SoundEntryRef {
        shared,
        base: (shared.allocate_sound)(num),
    }
}

/// `GetSound`: the entry of `sound_id`, null past the end, as a block.
pub(crate) fn get_sound(shared: &Shared, sound_id: SoundID) -> SoundEntryRef<'_> {
    SoundEntryRef {
        shared,
        base: (shared.get_sound)(sound_id.base()),
    }
}

/// `GetNumSounds`.
pub(crate) fn get_num_sounds(shared: &Shared) -> u32 {
    (shared.get_num_sounds)()
}
