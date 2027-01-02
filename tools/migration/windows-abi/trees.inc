#pragma once
#include "rust/trees_ffi.h"
#include "rust/landscape_loop_ffi.h"
#include "rust/company_ffi.h"
#include "rust/movement_table.h"
#include "tree_map.h"
#include "../../simulation/session-fixture.hpp"
#include "rust/shared_services_table.h"
extern "C" void openttd_test_observe_generation_progress(uint8_t (*)(uint8_t, uint8_t, uint32_t) noexcept);

// ABI probe, not simulation evidence. The full game harness compares map/DATE.
struct TreeProbe {
	bool abort = false;
};
static TreeProbe tree_probe;
static const OpenTTDTreeServices tree_probe_services{
	.cos = [](float value) noexcept { return value; },
	.sin = [](float value) noexcept { return value; },
};
static void Trees()
{
	OpenTTDSharedServices shared{};
	_current_company = CompanyID::Begin();
	shared.local_company = []() noexcept -> uint8_t { return 0; };
	/* No company: an empty company pool. */
	static const RustPoolDescriptor no_companies{};
	static const RustPoolDescriptor *const no_companies_address = &no_companies;
	static OpenTTDCompanyIdentityServices identity{};
	identity.pool = &no_companies_address;
	shared.company_identity = []() noexcept -> const OpenTTDCompanyIdentityServices * { return &identity; };
	static const OpenTTDMovementServices movement{};
	shared.movement = &movement;
	/* Tile 1 is clear grass of density 2; tile 2 holds four trees. */
	static OpenTTDFixtureMap map{6, 4096};
	for (uint32_t tile = 0; tile < map.size; ++tile) map.base[tile].type = MP_STATION << 4;
	map.base[1].type = MP_CLEAR << 4;
	map.base[1].m5 = 2;
	map.base[2].type = MP_TREES << 4;
	map.base[2].m5 = 3 << 6;
	shared.map = &map.statics;
	/* The settings the probe found, which it restores at its end. */
	const GameCreationSettings saved_game_creation = _settings_game.game_creation;
	const ConstructionSettings saved_construction = _settings_game.construction;
	_settings_game.game_creation.landscape = LandscapeType::Arctic;
	_settings_game.game_creation.tree_placer = 1;
	_settings_game.construction.freeform_edges = true;
	_settings_game.construction.map_height_limit = 15;

	uint8_t *counter = openttd_rust_tree_counter();
	*counter = 37; // Same boundary write made by DATE/TTD descriptors.
	const auto Tick = [&](uint32_t size, uint8_t extra) {
		SessionFixture fixture;
		auto tick_shared = shared;
		OpenTTDFixtureMap tick_map{6};
		tick_map.size = size;
		_settings_game.construction.extra_tree_placement = extra;
		tick_shared.map = &tick_map.statics;
		TimerGameTick::counter = 0;
		fixture.services.shared = &tick_shared;
		fixture.services.trees = &tree_probe_services;
		CHECK(fixture.Run());
	};
	/* The decrement ends both ticks before any map read: it does not wrap at 64x64, and
	 * ETP_SPREAD_RAINFOREST stops the wrapping 4096x4096 tick. */
	Tick(4096, 2);
	CHECK(*counter == 36 && counter == openttd_rust_tree_counter());
	Tick(4096 * 4096, 1);
	CHECK(*counter == 36);

	tree_probe.abort = true;
	openttd_test_observe_generation_progress([](uint8_t is_set, uint8_t, uint32_t) noexcept -> uint8_t {
		return is_set == 0 && tree_probe.abort;
	});
	CHECK(openttd_test_trees_generate(&tree_probe_services, &shared));
	openttd_test_observe_generation_progress(nullptr);
	_settings_game.game_creation = saved_game_creation;
	_settings_game.construction = saved_construction;
	std::printf("tree_direct_services_counter_and_abort passed\n");
}
ABI_PROBE(Trees);
