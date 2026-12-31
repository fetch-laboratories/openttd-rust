/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file midifile_ffi.h The MIDI file that the C++ music drivers of Windows play (`midifile.rs`). */
#ifndef RUST_MIDIFILE_FFI_H
#define RUST_MIDIFILE_FFI_H
#include "rust_vector.h"
#include "abi-record-midifile.h"
struct MusicSongInfo;
extern "C" {
/** Start the life of an object in the storage, and register the console's command for the first one. */
void openttd_rust_midi_file_construct(OpenTTDMidiFile *file);
void openttd_rust_midi_file_destroy(OpenTTDMidiFile *file);
/** Whether the song could be loaded. */
uint8_t openttd_rust_midi_file_load_song(OpenTTDMidiFile *file, const MusicSongInfo *song);
void openttd_rust_midi_file_move_from(OpenTTDMidiFile *file, OpenTTDMidiFile *other);
}
#endif /* RUST_MIDIFILE_FFI_H */
