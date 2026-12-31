/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file driver_ffi.h Rust's registry of the drivers (driver.rs), which driver.h and driver.cpp give the C++ drivers and their callers. */
#ifndef RUST_DRIVER_FFI_H
#define RUST_DRIVER_FFI_H
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
struct MusicSongInfo;
extern "C" {
/** The name of the active driver of the type, which lives for the process; a null pointer without one. */
OpenTTDByteSpan openttd_rust_driver_active_name(uint8_t type);
void openttd_rust_driver_destroy_active();
void openttd_rust_driver_mark_video_operational();
/** A view of the value in the parameter p, or a null pointer if it is not of the name. */
OpenTTDByteSpan openttd_rust_driver_param(OpenTTDByteSpan p, OpenTTDByteSpan name);
/** The integer p that a parameter gives the name; another text ends the game. */
int32_t openttd_rust_driver_param_int(OpenTTDByteSpan name, OpenTTDByteSpan p);
/** Whether no driver of the type had the name yet. The texts live for the process. */
uint8_t openttd_rust_driver_register(uint8_t type, int32_t priority, OpenTTDByteSpan name, OpenTTDByteSpan description, const void *factory);
/** Whether a driver of the type had the name. */
uint8_t openttd_rust_driver_unregister(uint8_t type, OpenTTDByteSpan name);
/* The active music driver (`music_driver.rs`). */
uint8_t openttd_rust_music_driver_is_song_playing();
void openttd_rust_music_driver_play_song(const MusicSongInfo *song);
void openttd_rust_music_driver_set_volume(uint8_t vol);
void openttd_rust_music_driver_stop_song();
}
#endif /* RUST_DRIVER_FFI_H */
