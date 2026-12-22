/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry.cpp Industry registry, generation and resolver checks, and native ABI checks. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../industry.h"
#include "abi_layout.hpp"
#include "fixture_map.hpp"
#include "../rust/industry_generation_adapter.hpp"
#include "../rust/industry_resolver_ffi.h"
#include "../rust/industry_lifecycle_table.h"
#include "../rust/industry_table.h"
#include "../rust/industry_definition_ffi.h"
#include "../rust/movement_ffi.h"
#include "../newgrf.h"
#include "../newgrf_spritegroup.h"
#include "../../tools/simulation/sprite-group-fixture.hpp"
#include "../rust/newgrf_spritegroup_table.h"
#include "../rust/newgrf_global_ffi.h"
#include "../rust/shared_services_table.h"
#include "../object_base.h"
#include "../industrytype.h"
#include "../water_map.h"
#include "../core/backup_type.hpp"
#include "../economy_func.h"
#include "../settings_type.h"
#include "../table/strings.h"
extern "C" int64_t openttd_test_industry_removal_cost(uint32_t);
static_assert(sizeof(CargoArray::value_type) == sizeof(uint32_t) && sizeof(CargoTypes) == sizeof(uint64_t));
static_assert(std::is_trivially_destructible_v<TileArea>);
static_assert(sizeof(IndustryID) == sizeof(uint16_t) && alignof(IndustryID) == alignof(uint16_t));
static_assert(sizeof(Owner) == sizeof(uint8_t) && alignof(Owner) == alignof(uint8_t));
static_assert(sizeof(Colours) == sizeof(uint8_t));
static_assert(sizeof(TimerGameCalendar::Date) == sizeof(int32_t));

TEST_CASE("Industry - canonical native layouts")
{
	ABI_LAYOUT_CHECK;
/* SubstituteGRFFileProps derives from a base with fields, so offsetof is conditionally supported;
 * no base has tail padding, so Itanium and MSVC agree on its layout. */
#if defined(__GNUC__)
#	pragma GCC diagnostic push
#	pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layout-industry.inc"
#include "abi-layout-industry_spec.inc"
#if defined(__GNUC__)
#	pragma GCC diagnostic pop
#endif

	REQUIRE(std::size(OpenTTDIndustryBuilderFields{}.builddata) == NUM_INDUSTRYTYPES);
	REQUIRE(HISTORY_RECORDS == 61);
	REQUIRE(sizeof(IndustryProducedHistory) == 4);
	REQUIRE(sizeof(IndustryAcceptedHistory) == 4);
	REQUIRE(sizeof(TimerGameEconomy::Year) == sizeof(int32_t));
	REQUIRE(sizeof(TimerGameEconomy::Date) == sizeof(int32_t));
	REQUIRE(sizeof(IndustryControlFlags) == sizeof(uint8_t));
	REQUIRE(sizeof(IndustryTypeBuildData) == sizeof(OpenTTDIndustryBuildFields));
}
TEST_CASE("Industry - ascending type registry")
{
	RustIndustryBuilderOwner builder{openttd_rust_industry_builder_new(), openttd_rust_industry_builder_destroy};
	for (uint16_t id : {9, 1, 9, 5}) openttd_rust_industry_registry_insert(builder.get(), 3, id);
	const uint16_t expected[] = {1, 5, 9};
	auto view = openttd_rust_industry_registry_view(builder.get(), 3);
	CHECK(view.size == 3);
	CHECK(std::equal(std::begin(expected), std::end(expected), static_cast<uint16_t *>(view.data)));
	openttd_rust_industry_registry_erase(builder.get(), 3, 5);
	openttd_rust_industry_registry_erase(builder.get(), 3, 99);
	CHECK(openttd_rust_industry_registry_view(builder.get(), 3).size == 2);
	CHECK(openttd_rust_industry_registry_view(builder.get(), 4).size == 0);
	openttd_rust_industry_registry_insert(builder.get(), 3, 5);
	CHECK(openttd_rust_industry_registry_view(builder.get(), 3).size == 3);
	openttd_rust_industry_registry_clear(builder.get(), 3);
	CHECK(openttd_rust_industry_registry_view(builder.get(), 3).size == 0);
}

TEST_CASE("Industry - native generation handoff retains named cancellation")
{
	OpenTTDIndustryGenerationContext context;
	CHECK(RunGenerationProgress(&context, [] { }));
	CHECK(context.cancellation == nullptr);
	CHECK_FALSE(RunGenerationProgress(&context, [] { throw AbortGenerateWorldSignal(); }));
	REQUIRE(context.cancellation != nullptr);
	bool aborted = false;
	try { std::rethrow_exception(context.cancellation); }
	catch (AbortGenerateWorldSignal &) { aborted = true; }
	CHECK(aborted);
}

namespace {
struct IndustryGenerationFixture {
	static inline uint8_t company;
	static inline uint32_t draws, increases, sets;
	static inline int cancel_set, cancel_increase;
	static inline int town; ///< The address of the one town.

	static OpenTTDIndustryServices World()
	{
		auto world = GetIndustryRustServices();
		static const OpenTTDEnvironmentServices env{
			.editor = []() noexcept -> bool { return false; },
			.freeform_edges = []() noexcept -> bool { return true; },
		};
		static auto shared = GetRustSharedServices();
		shared.random = [](void *) noexcept -> uint32_t { ++draws; return 0; };
		shared.town_index = [](uint32_t) noexcept -> uint16_t { return 0; };
		shared.town_by_id = [](uint32_t) noexcept -> OpenTTDTownHandle * {
			return reinterpret_cast<OpenTTDTownHandle *>(&town);
		};
		world.environment = &env;
		world.shared = &shared;
		world.company_none = []() noexcept -> uint8_t { uint8_t previous = company; company = 255; return previous; };
		world.restore_company = [](uint8_t previous) noexcept { CHECK(company == 255); company = previous; };
		return world;
	}
	static OpenTTDIndustryGenerationServices Generation()
	{
		return {
			.environment = {.editor = []() noexcept -> bool { return false; }, .freeform_edges = []() noexcept -> bool { return true; }},
			.scale_by_land_proportion = [](uint32_t n) noexcept -> uint32_t { return n; },
			.set_progress = [](OpenTTDIndustryGenerationContext *, bool water, uint32_t total) noexcept -> bool { CHECK(company == 9); CHECK(total == 27); ++sets; return cancel_set != int(water); },
			.increase_progress = [](OpenTTDIndustryGenerationContext *, bool) noexcept -> bool { CHECK(company == 255); return int(++increases) != cancel_increase; },
		};
	}
	/** Types 0 and 1 are enabled with one empty layout and appear once; type 1 is built on water. */
	static std::vector<IndustrySpec> Specs()
	{
		static const RustVector<IndustryTileLayoutTile> layout{nullptr, 0, 0};
		IndustrySpec *specs = openttd_rust_industry_specs();
		std::vector<IndustrySpec> saved(specs, specs + NUM_INDUSTRYTYPES);
		for (IndustryType type = 0; type < NUM_INDUSTRYTYPES; ++type) {
			IndustrySpec &spec = specs[type];
			spec.enabled = type <= 1;
			spec.layouts = {&layout, 1, 0};
			spec.behaviour = type == 1 ? IndustryBehaviours{IndustryBehaviour::BuiltOnWater} : IndustryBehaviours{};
			spec.appear_creation[to_underlying(_settings_game.game_creation.landscape)] = 1;
			spec.check_proc = CHECK_NOTHING;
			spec.callback_mask = {};
			spec.conflicting[0] = spec.conflicting[1] = spec.conflicting[2] = IT_INVALID;
			spec.produced_cargo.fill(INVALID_CARGO);
			spec.accepts_cargo.fill(INVALID_CARGO);
		}
		return saved;
	}
};
}

TEST_CASE("Industry - generation cancellation restores company before return")
{
	using F = IndustryGenerationFixture;
	/* On a 256x256 map ScaleByMapSize is the identity. */
	Map::Allocate(256, 256);
	SetTileType(TileIndex{0}, TileType::MP_HOUSE);
	AutoRestoreBackup multiple(_settings_game.economy.multiple_industry_per_town, true);
	/* Normal density selects the generation cancellation cases; the custom count is unused. */
	AutoRestoreBackup density(_settings_game.difficulty.industry_density, uint8_t{4});
	AutoRestoreBackup custom(_settings_game.game_creation.custom_industry_number, uint16_t{0});
	REQUIRE(_industry_pool.GetNumItems() == 0);
	const auto world = F::World();
	const auto generation = F::Generation();
	/* Borrowed views replace the owned specs only for this test; the originals return untouched. */
	const auto saved = F::Specs();
	for (const auto &[cancel_set, cancel_increase, draws, created, increases, sets] : {
		std::tuple{0, -1, 0U, 0U, 0U, 1U},
		std::tuple{-1, 1, 0U, 0U, 1U, 1U},
		std::tuple{-1, 2, 1U, 1U, 2U, 1U},
		std::tuple{1, -1, 26U, 27U, 27U, 2U},
		std::tuple{-1, 28, 26U, 27U, 28U, 2U},
		std::tuple{-1, -1, 52U, 54U, 54U, 2U},
	}) {
		F::company = 9;
		F::draws = F::increases = F::sets = 0;
		F::cancel_set = cancel_set;
		F::cancel_increase = cancel_increase;
		auto *builder = openttd_rust_industry_builder_new();
		auto *fields = openttd_rust_industry_builder_fields(builder);
		fields->wanted_inds = 123;
		const bool complete = openttd_rust_industry_generate(builder, nullptr, &world, &generation);
		CHECK(complete == (cancel_set == -1 && cancel_increase == -1));
		CHECK(F::company == 9);
		CHECK(F::draws == draws + 5U * created);
		CHECK(_industry_pool.GetNumItems() == created);
		for (const Industry *i : _industry_pool.Iterate()) CHECK(i->town == reinterpret_cast<Town *>(&F::town));
		CHECK(F::increases == increases);
		CHECK(F::sets == sets);
		CHECK(fields->wanted_inds == (complete ? created << 16 : 123U));
		openttd_rust_industry_builder_destroy(builder);
		/* The industries have no size: neither their tiles nor their town are reached again. */
		openttd_rust_pool_clean(openttd_rust_industry_pool());
		for (uint8_t type : {0, 1}) openttd_rust_industry_registry_clear(_industry_builder.owner.get(), type);
	}
	std::copy(saved.begin(), saved.end(), openttd_rust_industry_specs());
}

namespace IndustryTemporaryFixture {
static std::vector<uint8_t> trace;
static uint16_t result;
static uint8_t slope, version;
static GRFFile tile_file;
/** GetRelativePosition of tile 456 from the stack industry's tile 123, in the game's map coordinates. */
static uint32_t RelativePosition()
{
	const TileIndex tile{456}, base{123};
	const uint8_t x = static_cast<uint8_t>(TileX(tile) - TileX(base)), y = static_cast<uint8_t>(TileY(tile) - TileY(base));
	return (y & 0xFU) << 20 | (x & 0xFU) << 16 | uint32_t{y} << 8 | x;
}
/**
 * The end of both chains: the frame's own industry, with the checks on it; the inputs the chain stored, on every path; and the
 * case's result.
 */
struct ObserveGroup final : FixtureNativeSpriteGroup {
	ResolverResult Resolve(ResolverObject &object) const override
	{
		/* The self scope is the industries scope of the location check and the tile scope of the shape check. */
		const auto *scope = static_cast<const OpenTTDIndustryResolverContext *>(object.CommonState()->scopes.self_scope.data);
		const Industry *industry = scope->industry;
		CHECK(industry->town == nullptr);
		CHECK(industry->index == IndustryID::Invalid());
		CHECK(industry->location.tile == TileIndex(123));
		CHECK(industry->location.w == 0);
		CHECK(industry->type == 7);
		CHECK(industry->random == 0xABCD);
		CHECK(industry->founder == Owner(2));
		CHECK(industry->accepted.empty());
		CHECK(industry->produced.empty());
		if (object.callback == CBID_INDUSTRY_LOCATION) {
			CHECK(industry->selected_layout == 2);
			CHECK(object.GetRegister(0x100) == 123); CHECK(static_cast<uint32_t>(object.GetRegister(0x101)) == 0x12345678); CHECK(object.GetRegister(0x102) == 2);
			CHECK(object.GetRegister(0x104) == 2); CHECK(object.GetRegister(0x105) == 2);
		} else {
			CHECK(object.callback == CBID_INDTILE_SHAPE_CHECK);
			CHECK(industry->selected_layout == 0);
			CHECK(object.GetRegister(0x100) == 0x302); CHECK(static_cast<uint32_t>(object.GetRegister(0x101)) == RelativePosition());
			CHECK(object.GetRegister(0x104) == 2);
		}
		trace.push_back(3);
		object.SetRegister(0x103, 456);
		if (result == CALLBACK_FAILED) return std::monostate{};
		return CallbackResult{result};
	}
};
static DeterministicSpriteGroupAdjust Read(uint8_t variable, uint32_t mask = UINT32_MAX, DeterministicSpriteGroupAdjustOperation operation = DSGA_OP_RST)
{
	return {.operation = operation, .type = DSGA_TYPE_NONE, .variable = variable, .parameter = 0, .shift_num = 0, .and_mask = mask, .add_val = 0, .divmod_val = 0, .subroutine = nullptr};
}
/** A group of `scope` that stores each variable of `stores` into its register, then resolves `next`. */
static DeterministicSpriteGroup *Stores(VarSpriteGroupScope scope, std::initializer_list<std::pair<uint8_t, uint16_t>> stores, const SpriteGroup *next)
{
	FixtureCanAllocateGroups();
	auto *group = FixtureNew<DeterministicSpriteGroup>();
	group->var_scope = scope;
	group->size = DSG_SIZE_DWORD;
	for (auto [variable, reg] : stores) {
		FixturePush(group->adjusts, Read(variable));
		FixturePush(group->adjusts, Read(0x1A, reg, DSGA_OP_STO));
	}
	group->default_result.group = FixtureBase(next);
	return group;
}
}
TEST_CASE("Industry - stack industry of the location and shape checks and callback policy")
{
	using namespace IndustryTemporaryFixture;
	/* The tile scope's variables read the game's map through the evaluator's resolver table. */
	Map::Allocate(64, 64);
	auto shared = GetRustSharedServices();
	/* The location and shape checks build their resolvers on the Rust stack, over the real
	 * resolver table and this test's shared table. */
	auto resolver = GetIndustryResolverServices();
	resolver.shared = &shared;
	OpenTTDIndustryServices production{};
	production.shared = &shared;
	production.resolver = &resolver;
	OpenTTDIndustryGenerationServices generation{};
	OpenTTDIndustryConstructionServices construction{};
	OpenTTDIndustryTileServices tiles{};
	OpenTTDIndustryCostServices costs{};
	OpenTTDIndustryTransactionServices transaction{};
	/* Industry type 7's groups and the stored tile spec of graphics 8 read what the old
	 * resolver doubles checked: the location's tile (80), seed (8F), layout (86), founder (A7)
	 * and creation type (18); the shape's parameter (18), the offset of tile 456 from the
	 * industry's tile 123 (43) and, through the parent scope, the founder (A7). */
	FixtureCanAllocateGroups();
	auto *observe = new ObserveGroup();
	auto *location = Stores(VSG_SCOPE_SELF, {{0x80, 0x100}, {0x8F, 0x101}, {0x86, 0x102}, {0xA7, 0x104}, {0x18, 0x105}}, observe);
	auto *parent = Stores(VSG_SCOPE_PARENT, {{0xA7, 0x104}}, observe);
	auto *shape = Stores(VSG_SCOPE_SELF, {{0x18, 0x100}, {0x43, 0x101}}, FixtureBase(parent));
	auto *spec = const_cast<IndustrySpec *>(GetIndustrySpec(7));
	auto *tile_spec = const_cast<IndustryTileSpec *>(GetIndustryTileSpec(8));
	Backup<IndustrySpec> spec_backup(*spec);
	Backup<IndustryTileSpec> tile_backup(*tile_spec);
	spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(location));
	spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Purchase, FixtureBase(location));
	tile_spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(shape));
	tile_spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Purchase, FixtureBase(shape));
	tile_spec->grf_prop.grffile = &tile_file;
	/* Tile 123 is the map's only clear tile, so ClosestTownFromTile counts the towns once
	 * there; a lookup of any other tile takes the house branch, which the fixture refuses. */
	const OpenTTDFixtureMap map{Map::LogX(), Map::Size()};
	for (uint32_t t = 0; t < map.size; t++) map.base[t].type = MP_HOUSE << 4;
	map.base[123].type = MP_CLEAR << 4;
	shared.map = &map.statics;
	shared.town_index = [](uint32_t) noexcept -> uint16_t { CHECK(false); return 0; };
	static const OpenTTDMovementServices movement{};
	shared.movement = &movement;
	shared.town_count = []() noexcept -> size_t { trace.push_back(2); return 0; };
	/* Both checks reach the one shared binding: the location check with its spec's file, the shape check with its tile spec's. */
	shared.get_error_message_from_location_callback_result = [](OpenTTDCommandCost *out, uint16_t, const int32_t *callback, size_t count, const GRFFile *grffile, StringID default_error) noexcept {
		CHECK(count == 16); CHECK(default_error == STR_ERROR_SITE_UNSUITABLE);
		if (grffile == &tile_file) {
			CHECK(callback[0] == 0x302); CHECK(static_cast<uint32_t>(callback[1]) == RelativePosition());
			CHECK(callback[3] == 456); CHECK(callback[4] == 2);
		} else {
			CHECK(grffile == GetIndustrySpec(7)->grf_prop.grffile);
			CHECK(callback[0] == 123); CHECK(static_cast<uint32_t>(callback[1]) == 0x12345678); CHECK(callback[2] == 2);
			CHECK(callback[3] == 456); CHECK(callback[4] == 2); CHECK(callback[5] == 2);
		}
		trace.push_back(4); *reinterpret_cast<CommandCost *>(out) = CommandCost(EXPENSES_OTHER, Money(789));
	};
	costs.zero = [](CommandCost *out) noexcept { *out = CommandCost(); };
	costs.error = [](CommandCost *out, uint32_t message) noexcept { *out = CommandCost(message); };
	OpenTTDIndustryTransactionContext context{
		.map = {},
		.builder = nullptr, .production = &production, .generation = &generation,
		.construction = &construction, .tiles = &tiles,
		.command_checks = nullptr, .costs = &costs,
		.transaction = &transaction,
	};
	const auto pool_count = _industry_pool.GetNumItems();
	for (uint16_t callback : {uint16_t{0}, uint16_t{1}, uint16_t{0xFFFF}}) {
		result = callback; trace.clear(); CommandCost cost;
		openttd_rust_industry_location_check(&cost, 123, 7, 258, 0x12345678, 0xABCD, 2, 2, &context);
		CHECK(cost.Succeeded());
		CHECK(cost.GetCost() == (callback == 0xFFFF ? 0 : 789));
		CHECK(trace == (callback == 0xFFFF ? std::vector<uint8_t>{2, 3} : std::vector<uint8_t>{2, 3, 4}));
		/* The shape check reads tile 456's slope in place: a north corner two above the
		 * rest is steep (16), as the refused-slope test distinguishes. */
		static OpenTTDFixtureMap slope_map{6, 4096};
		shared.map = &slope_map.statics;
		for (uint8_t grf_version : {6, 7, 8}) for (uint8_t current_slope : {0, 16}) {
			version = grf_version; tile_file.grf_version = grf_version; slope = current_slope; tile_spec->slopes_refused = SLOPE_FLAT; trace.clear();
			slope_map.base[456].height = current_slope == 0 ? 0 : 2;
			openttd_rust_industry_shape_check(&cost, 123, 456, tile_spec, 7, 8, 258, 0xABCD, 2, 3, &context);
			CHECK(cost.Succeeded() == (callback == 0xFFFF ? slope == 0 : version >= 7 || callback != 0));
			CHECK(cost.GetCost() == (callback != 0xFFFF && version >= 7 ? 789 : 0));
			if (callback == 0xFFFF) { CHECK(cost.GetErrorMessage() == (slope == 0 ? INVALID_STRING_ID : STR_ERROR_SITE_UNSUITABLE)); CHECK(trace == (std::vector<uint8_t>{3})); }
			else if (version < 7) { CHECK(trace == (std::vector<uint8_t>{3})); }
			else { CHECK(trace == (std::vector<uint8_t>{3, 4})); }
		}
		shared.map = &map.statics;
	}
	CHECK(_industry_pool.GetNumItems() == pool_count);
	tile_backup.Restore(); spec_backup.Restore();
	FixtureDelete(shape); FixtureDelete(parent); FixtureDelete(location); delete observe;
}

#include "../newgrf_storage.h"
TEST_CASE("NewGRF storage canonical aliases", "[industry][storage]")
{
	OldPersistentStorage legacy;
	CHECK(legacy.storage.data() == openttd_rust_storage16_data(legacy.rust_storage));
	ABI_LAYOUT_CHECK;
#include "abi-layout-storage.inc"
#include "abi-layout-spritegroup.inc"
	legacy.storage[15] = -7;
	CHECK(legacy.GetValue(15) == -7);
	CHECK(legacy.GetValue(16) == 0);
	legacy.StoreValue(15, 4);
	CHECK(legacy.GetValue(15) == 4);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP, true);
	CHECK(legacy.GetValue(15) == -7);
}

TEST_CASE("Industry - specification price widths and saturation")
{
	IndustrySpec spec{};
	spec.life_type = {IndustryLifeType::Organic};
	Backup<uint8_t> setting(_settings_game.construction.raw_industry_construction, 1);
	for (Money price : {Money(INT64_MIN), Money(-12345), Money(0), Money(12345), Money(INT64_MAX)}) {
		Backup<Money> raw(_price[PR_BUILD_INDUSTRY_RAW], price), clear(_price[PR_CLEAR_INDUSTRY], price);
		for (uint8_t multiplier : {uint8_t(0), uint8_t(1), uint8_t(255)}) {
			spec.cost_multiplier = multiplier;
			CHECK(GetConstructionCost(&spec) == ((price * multiplier) >> 8));
		}
		for (uint32_t multiplier : {0U, 1U, 0x7FFFFFFFU, 0x80000000U, UINT32_MAX}) {
			CHECK(openttd_test_industry_removal_cost(multiplier) == ((price * multiplier) >> 8).base());
		}
	}
}
