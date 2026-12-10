/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file effect_protocol.hpp Native direct-service checks for transient effects absent from saves. */
#ifndef EFFECT_PROTOCOL_HPP
#define EFFECT_PROTOCOL_HPP
#include "../rust/effect_ffi.h"
#include "../rust/vehicle_record_ffi.h"
#include "../rust/vehicle_ffi.h"
#include "../rust/newgrf_vehicle_table.h"
#include "../rust/shared_services_table.h"
#include "../rust/vehicle_services_table.h"
#include "abi-record-setting_addresses.h"
#include <array>
#include <memory>

#include "../rust/animation_save.hpp"
#include "../animated_tile_map.h"
#include "../industry_map.h"
#include "../sound_type.h"
#include "fixture_map.hpp"
struct EffectTestView {
	int32_t x, y, z;
	uint32_t sprite;
	uint8_t progress, spritenum, subtype;
	bool ambient;
};
struct EffectTestWorld {
	EffectTestView view{};
	OpenTTDVehicle record{};
	OpenTTDEffectState *owner = nullptr;
	EffectTestWorld() { this->record.shell = reinterpret_cast<OpenTTDVehicleShell *>(this); this->record.type = VEH_EFFECT; }
	uint32_t random = UINT32_MAX, draws = 0, queries = 0, writes = 0, viewports = 0;
	IndustryGfx gfx = 0; ///< The industry graphics under the bubble.
	uint8_t sound = 0; ///< Last sound played: 1 fail, 2 success, or 0 for none.
};
static inline EffectTestWorld *effect_test_world;
static inline EffectTestWorld &EffectTestRecordWorld(OpenTTDVehicle *record) noexcept { return *reinterpret_cast<EffectTestWorld *>(record->shell); }
static inline void OPENTTD_RUST_CALL EffectTestWrite(OpenTTDVehicle *record, uint8_t field, uint32_t value) noexcept
{
	auto &w = EffectTestRecordWorld(record);
	w.writes++;
	switch (field) {
		case 3: case 4: w.view.sprite = value; break;
		case 6: w.view.spritenum = static_cast<uint8_t>(value); break;
	}
}
static inline OpenTTDVehicleServices EffectTestVehicles()
{
	static OpenTTDVehicleResolverServices resolver{};
	resolver.spritenum = [](OpenTTDVehicle *record) noexcept { return EffectTestRecordWorld(record).view.spritenum; };
	OpenTTDVehicleServices vehicles{};
	vehicles.base_viewport = [](OpenTTDVehicle *record) noexcept { EffectTestRecordWorld(record).viewports++; };
	vehicles.can_allocate = [](size_t) noexcept { return true; };
	vehicles.first_sprite = [](OpenTTDVehicle *record) noexcept { return EffectTestRecordWorld(record).view.sprite; };
	vehicles.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	vehicles.play_sound = [](OpenTTDVehicle *record, uint16_t sound) noexcept { EffectTestRecordWorld(record).sound = sound == SND_2F_BUBBLE_GENERATOR_FAIL ? 1 : sound == SND_31_BUBBLE_GENERATOR_SUCCESS ? 2 : UINT8_MAX; };
	vehicles.update_delta = [](OpenTTDVehicle *) noexcept {};
	vehicles.write_first_sprite = [](OpenTTDVehicle *record, uint32_t v) noexcept { EffectTestWrite(record, 4, v); };
	vehicles.write_sprite_seq = [](OpenTTDVehicle *record, uint32_t v) noexcept { EffectTestWrite(record, 3, v); };
	vehicles.write_spritenum = [](OpenTTDVehicle *record, uint8_t v) noexcept { EffectTestWrite(record, 6, v); };
	return vehicles;
}

static inline uint32_t EffectTestRandom(void *context) noexcept
{
	auto &w = *static_cast<EffectTestWorld *>(context);
	w.draws++;
	return w.random;
}

template <typename Check> void CheckEffectProtocol(Check check)
{
	/* Persistent state is covered by simulation. These pinned-source fixtures
	 * observe immediate writes, transient services and RNG short circuit. */
	EffectTestWorld w;
	effect_test_world = &w;
	const OpenTTDVehicleServices vehicles = EffectTestVehicles();
	auto services = OpenTTDFixtureSharedServices(&w, EffectTestRandom);
	/* A 64 by 64 map; the bubble at (10, 20) is over tile TileVirtXY(10, 20) == 64. */
	OpenTTDFixtureMap map{6, 4096};
	services.map = &map.statics;
	services.industry_gfx = [](uint32_t) noexcept { effect_test_world->queries++; return effect_test_world->gfx; };
	OpenTTDSettingAddresses settings{};
	settings.ambient = &w.view.ambient;
	services.settings = &settings;
	auto animation_shared = services;
	animation_shared.mark_dirty = [](uint32_t) noexcept {};
	auto animation = OpenTTDAnimationServices{};
	animation.shared = &animation_shared;
	RustAnimationScope animation_scope(animation);

	auto owner = std::unique_ptr<OpenTTDEffectState, decltype(&openttd_rust_effect_destroy)>(openttd_rust_effect_new(), openttd_rust_effect_destroy);
	w.owner = owner.get();
	const OpenTTDEffectCreationServices creation{
		.allocate = []() noexcept { auto &w = *effect_test_world; return OpenTTDEffectAllocation{&w.record, w.owner}; },
		.shared = &services,
		.vehicles = &vehicles,
	};
	const auto *previous_creation = openttd_rust_effect_bind(&creation);
	check(openttd_rust_effect_get_animation(owner.get()) == 0 && openttd_rust_effect_get_substate(owner.get()) == 0);
	openttd_rust_effect_set_animation(owner.get(), 65535);
	openttd_rust_effect_set_substate(owner.get(), static_cast<uint8_t>(511));
	check(openttd_rust_effect_get_substate(owner.get()) == 255);
	const std::array<uint32_t, 12> sprites{3708,3079,3073,3084,2040,3709,3737,3725,1416,4751,2040,2040};
	const std::array<uint8_t, 12> progress{7,12,0,1,12,0,0,0,0,0,12,12};
	auto run = [&](uint8_t init = 0) -> uint8_t {
		w.writes = w.viewports = w.sound = 0;
		w.record.x_pos = w.view.x; w.record.y_pos = w.view.y; w.record.z_pos = w.view.z;
		w.record.progress = w.view.progress; w.record.subtype = w.view.subtype;
		uint8_t alive = 1;
		if (init != 0) check(openttd_rust_effect_create(w.view.x, w.view.y, w.view.z, w.view.subtype) == reinterpret_cast<OpenTTDEffectVehicle *>(&w));
		else alive = openttd_rust_effect_run(owner.get(), &w.record, &vehicles, &services);
		w.view.x = w.record.x_pos; w.view.y = w.record.y_pos; w.view.z = w.record.z_pos;
		w.view.progress = w.record.progress;
		return alive;
	};
	for (uint8_t subtype = 0; subtype < 12; subtype++) {
		w.view = {13,-9,21,0,0,99,subtype,1};
		check(run(1) == 1 && w.view.sprite == sprites[subtype] && w.view.progress == progress[subtype]);
		check(w.view.x == 13 && w.view.y == -9 && w.view.z == 21);
		check(openttd_rust_effect_get_animation(owner.get()) == (subtype < 8 ? 65535 : 0));
		check(openttd_rust_effect_get_substate(owner.get()) == (subtype < 8 ? 255 : 0));
		check(w.view.spritenum == (subtype == 9 ? 0 : 99));
	}
	check(w.draws == 1);
	for (uint16_t duration : {uint16_t{0}, uint16_t{1}, uint16_t{65535}}) {
		w.view = {0,0,0,3740,255,0,6,0};
		openttd_rust_effect_set_animation(owner.get(), duration);
		check(run() == (duration == 1 ? 0 : 1));
		check(w.view.progress == 0 && w.view.sprite == 3737 && w.viewports == 1);
		check(openttd_rust_effect_get_animation(owner.get()) == static_cast<uint16_t>(duration - 1));
	}
	w.view = {0,0,0,UINT32_MAX,3,0,5,0};
	check(run() == 1 && w.view.sprite == 0);
	w.view = {0,0,0,3724,3,0,5,0};
	check(run() == 0); // Deletion occurs only after return.
	for (uint32_t random : {0U, 682U, 683U, 65536U}) {
		w.view = {10,20,180,4748,3,1,9,1}; w.random = random; w.draws = 0;
		openttd_rust_effect_set_animation(owner.get(), 3);
		check(run() == 1 && w.draws == 1);
		const bool burst = random != 683;
		check(w.view.spritenum == (burst ? 5 : 1));
		check(w.sound == (burst ? 1 : 0));
		check(w.view.z == 181 && openttd_rust_effect_get_animation(owner.get()) == 0);
	}
	w.view = {10,20,181,4748,3,1,9,1}; w.draws = 0;
	openttd_rust_effect_set_animation(owner.get(), 3);
	check(run() == 1 && w.draws == 0 && w.view.spritenum == 5 && w.sound == 1 && w.view.z == 182);
	/* The tile is not an industry, an industry of other graphics, then the bubble catcher. */
	for (uint32_t industry : {0U, 1U, 2U}) {
		w.view = {10,20,100,4748,3,6,9,1}; w.queries = 0;
		map.base[64].type = (industry == 0 ? MP_CLEAR : MP_INDUSTRY) << 4;
		/* The animated-tile state in the low bits of m6: Deleted, so starting the animation
		 * leaves the animated-tile list as it is. */
		map.extended[64].m6 = to_underlying(AnimatedTileState::Deleted);
		w.gfx = industry == 2 ? GFX_BUBBLE_CATCHER : GFX_BUBBLE_GENERATOR;
		openttd_rust_effect_set_animation(owner.get(), 77);
		const bool alive = run() == 1;
		const auto state = static_cast<AnimatedTileState>(GB(map.extended[64].m6, 0, 2));
		check(alive && w.queries == (industry == 0 ? 0 : 1) && w.sound == 2 && state == (industry == 2 ? AnimatedTileState::Animated : AnimatedTileState::Deleted));
		check(openttd_rust_effect_get_animation(owner.get()) == 79 && w.view.sprite == 4758 && w.view.x == 10 && w.view.y == 20 && w.view.z == 100);
	}
	w.view = {0,0,0,4757,3,5,9,0};
	openttd_rust_effect_set_animation(owner.get(), 3);
	check(run() == 0);
	owner.reset();
	openttd_rust_effect_bind(previous_creation);
	effect_test_world = nullptr;
}
#endif /* EFFECT_PROTOCOL_HPP */
