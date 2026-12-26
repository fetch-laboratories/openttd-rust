/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file sound.cpp The calls of windows and InitializeGame() to the sounds in Rust (sound.rs). */

#include "stdafx.h"
#include "newgrf_sound.h"
#include "settings_type.h"
#include "sound_func.h"
#include "vehicle_base.h"
#include "rust/services_ffi.h"
#include "rust/session_ffi.h"
#include "rust/vehicle_ffi.h"

#include "safeguards.h"

extern "C" {
	void openttd_rust_change_sound_set(const OpenTTDSessionServices *, int32_t);
	void openttd_rust_initialize_sound();
	void openttd_rust_snd_play_fx(uint16_t);
	void openttd_rust_snd_play_tile_fx(const OpenTTDSharedServices *, uint16_t, uint32_t);
	size_t openttd_rust_sound_pool_allocated_memory();
	void openttd_rust_vehicle_play_leave_station_sound(const OpenTTDVehicleServices *, OpenTTDVehicle *, bool);
}

/* Called by InitializeGame(), and retires with it (#1400). */
void InitializeSound() { openttd_rust_initialize_sound(); }

/* The rest is called by windows, and retires with them (#1448). */

/**
 * Get size of memory allocated to sound effects.
 * @return Approximate memory allocated by loaded sound effects.
 */
size_t GetSoundPoolAllocatedMemory() { return openttd_rust_sound_pool_allocated_memory(); }

/**
 * Change the configured sound set and reset sounds.
 * @param index Index of sound set to switch to.
 */
void ChangeSoundSet(int index) { openttd_rust_change_sound_set(&GetRustSessionServices(), index); }

void SndPlayTileFx(SoundID sound, TileIndex tile) { openttd_rust_snd_play_tile_fx(&GetRustSharedServices(), sound, tile.base()); }
void SndPlayFx(SoundID sound) { openttd_rust_snd_play_fx(sound); }

/**
 * Play the sound associated with leaving the station
 * @param force Should we play the sound even if sound effects are muted? (horn hotkey)
 */
void Vehicle::PlayLeaveStationSound(bool force) const { openttd_rust_vehicle_play_leave_station_sound(&GetRustVehicleServices(), this->record, force); }

/**
 * Play a beep sound for a click event if enabled in settings.
 */
void SndClickBeep()
{
	if (_settings_client.sound.click_beep) SndPlayFx(SND_15_BEEP);
}

/**
 * Play a beep sound for a confirm event if enabled in settings.
 */
void SndConfirmBeep()
{
	if (_settings_client.sound.confirm) SndPlayFx(SND_15_BEEP);
}
