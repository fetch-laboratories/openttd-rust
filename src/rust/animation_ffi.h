/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file animation_ffi.h The Rust animated-tile list and the tables its AnimateTile reaches. */
#ifndef RUST_ANIMATION_FFI_H
#define RUST_ANIMATION_FFI_H
#include "services_ffi.h"
#include "../animated_tile_map.h"
#include "town_ffi.h"
#include "industry_ffi.h"
struct OpenTTDAnimationServices {
	const OpenTTDIndustryConstructionServices *construction;
	const OpenTTDIndustryServices *industries;
	const OpenTTDIndustryTileServices *industry_tiles;
	const OpenTTDSharedServices *shared;
	const OpenTTDTownLeaves *town;
};
extern "C" {
const OpenTTDAnimationServices *openttd_rust_animation_exchange(const OpenTTDAnimationServices *);
void openttd_rust_animation_add(uint32_t, bool);
void openttd_rust_animation_delete(uint32_t, bool);
void openttd_rust_animation_initialize();
size_t openttd_rust_animation_count();
uint32_t openttd_rust_animation_at(size_t);
void openttd_rust_animation_append(uint32_t);
void openttd_rust_animation_afterload_remove_invalid();
void openttd_rust_animation_afterload_set_state();
}
#endif /* RUST_ANIMATION_FFI_H */
