/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file driver_ffi.h The active music driver (`music_driver.rs`), for music_driver.hpp. */
#ifndef RUST_DRIVER_FFI_H
#define RUST_DRIVER_FFI_H
#include <stdint.h>
struct MusicSongInfo;
extern "C" {
uint8_t openttd_rust_music_driver_is_song_playing();
void openttd_rust_music_driver_play_song(const MusicSongInfo *song);
void openttd_rust_music_driver_set_volume(uint8_t vol);
void openttd_rust_music_driver_stop_song();
}
#endif /* RUST_DRIVER_FFI_H */
