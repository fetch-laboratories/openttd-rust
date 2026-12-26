/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The sound pool `_sounds` for the consoles that print it, in both roles. The original's pool
 * is a C++ vector; the candidate's is Rust's (newgrf_sound.rs), which no game source reads any
 * more, so its declarations are here.
 */
#ifndef SOUND_POOL_FIXTURE_HPP
#define SOUND_POOL_FIXTURE_HPP
#include "sound_type.h"
#include "newgrf_sound.h"
#ifdef WITH_RUST
#include "rust/rust_vector.h"
class RandomAccessFile;
enum class SoundSource : uint8_t { BasesetOldFormat, BasesetNewFormat, NewGRF };
#include "abi-record-sound_entry.h"
extern "C" RustVector<SoundEntry> *openttd_test_sounds();
inline SoundEntry *GetSound(SoundID index)
{
	auto &sounds = *openttd_test_sounds();
	return index >= sounds.size() ? nullptr : &sounds[index];
}
inline uint GetNumSounds() { return static_cast<uint>(openttd_test_sounds()->size()); }
#endif
#endif /* SOUND_POOL_FIXTURE_HPP */
