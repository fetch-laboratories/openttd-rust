/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file video_driver_table.h The table C++ fills for the video drivers that are still its objects (`video_driver.rs`), and its entry; only the C++ that fills it includes this header. */
#ifndef RUST_VIDEO_DRIVER_TABLE_H
#define RUST_VIDEO_DRIVER_TABLE_H
#include "byte_span_ffi.h"
#include "abi-table-video_driver.h"
extern "C" void openttd_rust_video_driver_bind(const OpenTTDVideoDriverServices *services);
#endif /* RUST_VIDEO_DRIVER_TABLE_H */
