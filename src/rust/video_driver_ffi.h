/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file video_driver_ffi.h The active video driver (`video_driver.rs`), for video_driver.hpp and video_driver.cpp. */
#ifndef RUST_VIDEO_DRIVER_FFI_H
#define RUST_VIDEO_DRIVER_FFI_H
#include <stdint.h>
#include "string_sink_ffi.h"
struct Dimension;
struct OpenTTDSessionFrame;
struct OpenTTDSessionServices;
extern "C" {
void openttd_rust_video_driver_drain_command_queue();
void openttd_rust_video_driver_game_loop_pause();
uint8_t openttd_rust_video_driver_has_instance();
void openttd_rust_video_driver_info_string(OpenTTDRustStringSink sink, void *target);
void openttd_rust_video_driver_main_loop(const OpenTTDSessionServices *services, OpenTTDSessionFrame *frame);
void openttd_rust_video_driver_make_dirty(int32_t left, int32_t top, int32_t width, int32_t height);
void openttd_rust_video_driver_monitor_refresh_rates(void (*push)(void *, int32_t) noexcept, void *target);
void openttd_rust_video_driver_queue_on_main_thread(void (*func)(void *), void *data);
void openttd_rust_video_driver_toggle_vsync(uint8_t vsync);
void openttd_rust_video_driver_update_auto_resolution(void (*get_screen_size)(void *, Dimension *) noexcept, void *driver);
}
#endif /* RUST_VIDEO_DRIVER_FFI_H */
