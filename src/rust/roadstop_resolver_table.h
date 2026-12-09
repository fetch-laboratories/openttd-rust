/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file roadstop_resolver_table.h The road stop table C++ fills for `newgrf_roadstop.rs`. */
#ifndef RUST_ROADSTOP_RESOLVER_TABLE_H
#define RUST_ROADSTOP_RESOLVER_TABLE_H
#include "services_ffi.h"
#include "roadstop_resolver_ffi.h"
struct SpriteGroup; struct Town;
struct OpenTTDSpriteGroupServices;
struct OpenTTDRoadStopResolverServices {
	uint16_t (*animation_triggers)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(animation_triggers);
	uint8_t (*build_cost_multiplier)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(build_cost_multiplier);
	uint16_t (*cached_roadstop_anim_triggers)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(cached_roadstop_anim_triggers);
	CargoTypes (*cached_roadstop_cargo_triggers)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(cached_roadstop_cargo_triggers);
	CargoTypes (*cargo_triggers)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_triggers);
	uint8_t (*clear_cost_multiplier)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(clear_cost_multiplier);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	size_t (*custom_roadstop_tile_data_size)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(custom_roadstop_tile_data_size);
	uint32_t (*custom_roadstop_tile_data_tile)(BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(custom_roadstop_tile_data_tile);
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	uint8_t (*flags)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(flags);
	uint8_t (*get_road_stop_animation_frame)(BaseStation *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_road_stop_animation_frame);
	uint8_t (*get_road_stop_random_bits)(const BaseStation *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_road_stop_random_bits);
	const SpriteGroup *(*get_sprite_group)(const RoadStopSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(get_sprite_group);
	bool (*is_custom_road_stop_spec_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(is_custom_road_stop_spec_index);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	void (*roadstop_speclist_clear)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_clear);
	uint32_t (*roadstop_speclist_grfid)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_grfid);
	uint16_t (*roadstop_speclist_localidx)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_localidx);
	void (*roadstop_speclist_resize)(BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_resize);
	size_t (*roadstop_speclist_size)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_size);
	const RoadStopSpec *(*roadstop_speclist_spec)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(roadstop_speclist_spec);
	void (*set_cached_roadstop_anim_triggers)(BaseStation *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_cached_roadstop_anim_triggers);
	void (*set_cached_roadstop_cargo_triggers)(BaseStation *, CargoTypes) noexcept OPENTTD_SERVICE_DEFAULT(set_cached_roadstop_cargo_triggers);
	bool (*set_road_stop_animation_frame)(BaseStation *, uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_stop_animation_frame);
	void (*set_road_stop_random_bits)(BaseStation *, uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_road_stop_random_bits);
	void (*set_roadstop_speclist)(BaseStation *, size_t, const RoadStopSpec *, uint32_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_roadstop_speclist);
	void (*set_roadstop_speclist_spec)(BaseStation *, size_t, const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(set_roadstop_speclist_spec);
	const OpenTTDSharedServices *shared;
	uint8_t (*spritegroups_cargo)(const RoadStopSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(spritegroups_cargo);
	size_t (*spritegroups_size)(const RoadStopSpec *) noexcept OPENTTD_SERVICE_DEFAULT(spritegroups_size);
};
const OpenTTDRoadStopResolverServices &GetRoadStopResolverServices() noexcept;
extern "C" const OpenTTDRoadStopResolverServices *openttd_rust_roadstop_resolver_exchange(const OpenTTDRoadStopResolverServices *);
#endif
