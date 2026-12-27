/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file mixer.h Functions to mix sound samples. */

#ifndef MIXER_H
#define MIXER_H

/**
 * Type of callback functions for supplying PCM music.
 * A music decoder/renderer implements this function and installs it with MxSetMusicSource, which also returns the sample rate used.
 * @param buffer Pointer to interleaved 2-channel signed 16 bit PCM data buffer, guaranteed to be 0-initialized.
 * @param samples number of samples that must be filled into \c buffer.
 */
typedef void(*MxStreamCallback)(int16_t *buffer, size_t samples);

/* The mixer is Rust's (mixer.rs). These calls serve the sound and music drivers and the volume sliders (#1448). */
extern "C" {
	void openttd_rust_mx_initialize(uint32_t rate);
	void openttd_rust_mx_mix_samples(void *buffer, uint32_t samples);
	uint32_t openttd_rust_mx_set_music_source(MxStreamCallback music_callback);
	void openttd_rust_set_effect_volume(uint8_t volume);
}

inline bool MxInitialize(uint rate) { openttd_rust_mx_initialize(rate); return true; }
inline void MxMixSamples(void *buffer, uint samples) { openttd_rust_mx_mix_samples(buffer, samples); }

inline uint32_t MxSetMusicSource(MxStreamCallback music_callback) { return openttd_rust_mx_set_music_source(music_callback); }

inline void SetEffectVolume(uint8_t volume) { openttd_rust_set_effect_volume(volume); }

#endif /* MIXER_H */
