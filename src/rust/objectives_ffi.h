/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file objectives_ffi.h The goal, story and league commands, their pools and the story counters. */
#ifndef RUST_OBJECTIVES_FFI_H
#define RUST_OBJECTIVES_FFI_H
#include <cstddef>
#include <cstdint>
#include "byte_span_ffi.h"
struct OpenTTDObjectivesServices;
struct OpenTTDStoryState;
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_goal_pool();
RustPoolCore *openttd_rust_league_table_element_pool();
RustPoolCore *openttd_rust_league_table_pool();
RustPoolCore *openttd_rust_story_page_element_pool();
RustPoolCore *openttd_rust_story_page_pool();
OpenTTDStoryState *openttd_rust_story_storage();
}
#endif /* RUST_OBJECTIVES_FFI_H */
