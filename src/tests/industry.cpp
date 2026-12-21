/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry.cpp Canonical industry slot/history and native ABI checks. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../industry.h"
#include "abi_layout.hpp"
#include "fixture_map.hpp"
#include "../rust/industry_generation_adapter.hpp"
#include "../rust/industry_shell_services.h"
#include "../rust/industry_resolver_ffi.h"
#include "../rust/industry_lifecycle_table.h"
#include "../rust/industry_table.h"
#include "../rust/override_manager_ffi.h"
#include "../rust/industry_definition_ffi.h"
#include "../newgrf/newgrf_internal.h"
#include "../rust/newgrf_loading_ffi.h"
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
#include <thread>
extern "C" int64_t openttd_test_industry_removal_cost(uint32_t);
static_assert(sizeof(CargoArray::value_type) == sizeof(uint32_t) && sizeof(CargoTypes) == sizeof(uint64_t));
static_assert(std::is_trivially_destructible_v<TileArea>);
static_assert(sizeof(TileArea) == sizeof(OpenTTDIndustryLocation));
static_assert(alignof(TileArea) == alignof(OpenTTDIndustryMetadata));
static_assert(offsetof(TileArea, tile) == offsetof(OpenTTDIndustryMetadata, tile));
static_assert(offsetof(TileArea, w) == offsetof(OpenTTDIndustryMetadata, width));
static_assert(offsetof(TileArea, h) == offsetof(OpenTTDIndustryMetadata, height));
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
	REQUIRE(sizeof(Industry::ProducedHistory) == 4);
	REQUIRE(sizeof(Industry::AcceptedHistory) == 4);
	REQUIRE(sizeof(TimerGameEconomy::Year) == sizeof(int32_t));
	REQUIRE(sizeof(TimerGameEconomy::Date) == sizeof(int32_t));
	REQUIRE(sizeof(IndustryControlFlags) == sizeof(uint8_t));
	REQUIRE(sizeof(IndustryTypeBuildData) == sizeof(OpenTTDIndustryBuildFields));
}
class TestOverrideManager : public OverrideManagerBase {
public:
	using OverrideManagerBase::OverrideManagerBase;
	bool CheckValidNewID(uint16_t id) override { return id != 3; }
	uint16_t GetID(uint16_t local, uint32_t grfid) const override { return local == 42 ? 1 : OverrideManagerBase::GetID(local, grfid); }
	uint16_t Requested(uint16_t id) const { return this->entity_overrides[id]; }
};
TEST_CASE("NewGRF - canonical manager virtual dispatch and reset lifetimes")
{
	TestOverrideManager manager(2, 6, 99);
	CHECK(manager.AddEntityID(5, 17, 1) == 2);
	CHECK(manager.AddEntityID(6, 17, 0) == 4);
	CHECK(manager.AddEntityID(5, 17, 0) == 2);
	CHECK(manager.AddEntityID(42, 17, 0) == 1);
	CHECK(manager.GetGRFID(2) == 17);
	CHECK(manager.GetSubstituteID(2) == 1);
	TestOverrideManager copied = manager;
	copied.ResetMapping();
	CHECK(copied.GetID(5, 17) == 99);
	CHECK(manager.GetID(5, 17) == 2);
	copied = manager;
	CHECK(copied.GetID(5, 17) == 2);
	manager.Add(5, 17, 0);
	manager.Add(6, 18, 0);
	CHECK(manager.Requested(0) == 5);
	manager.ResetOverride();
	CHECK(manager.Requested(0) == 99);
	CHECK(manager.GetID(5, 17) == 2);
	manager.Add(5, 17, 0);
	manager.ResetMapping();
	CHECK(manager.GetID(5, 17) == 99);
	CHECK(manager.Requested(0) == 5);
}
class TestIndustryTileOverrideManager : public IndustryTileOverrideManager {
public:
	using IndustryTileOverrideManager::IndustryTileOverrideManager;
	bool CheckValidNewID(uint16_t id) override { return id != 3 && IndustryTileOverrideManager::CheckValidNewID(id); }
	uint16_t GetID(uint16_t local, uint32_t grfid) const override { return local == 42 ? 1 : IndustryTileOverrideManager::GetID(local, grfid); }
};
TEST_CASE("NewGRF - industry tile manager retains virtual allocation")
{
	TestIndustryTileOverrideManager manager(2, 6, 99);
	CHECK(manager.AddEntityID(5, 17, 1) == 2);
	CHECK(manager.AddEntityID(6, 17, 0) == 4);
	CHECK(manager.AddEntityID(42, 17, 0) == 1);
	IndustryTileOverrideManager water(254, 257, 512);
	CHECK(water.AddEntityID(1, 17, 0) == 254);
	CHECK(water.AddEntityID(2, 17, 0) == 256);
}
static uint32_t IndustryMappingCount(uint8_t local, bool &available)
{
	RustIndustryOwner owner{openttd_rust_industry_new(), openttd_rust_industry_destroy};
	RustIndustryBuilderOwner builder{openttd_rust_industry_builder_new(), openttd_rust_industry_builder_destroy};
	openttd_rust_industry_registry_insert(builder.get(), NUM_INDUSTRYTYPES - 1, 0);
	const OpenTTDIndustryResolverContext context{.owner = owner.get(), .industry = nullptr, .town = nullptr, .tile = INVALID_TILE.base(), .random_bits = 0, .id = 0, .type = 0};
	ResolverObject resolver(nullptr);
	const auto saved = openttd_rust_storage_temp_get(0x100);
	openttd_rust_storage_temp_store(0x100, 0x475475);
	/* Var 67 counts the current industry but excludes it from the closest-distance search. */
	const auto result = openttd_rust_industry_variable(&context, resolver.CommonState(), 0x67, local, &available, builder.get(), &GetIndustryResolverServices());
	openttd_rust_storage_temp_store(0x100, saved);
	return result;
}
TEST_CASE("NewGRF - temporary managers preserve canonical industry owner")
{
	const auto saved = _industry_mngr.mappings[NUM_INDUSTRYTYPES - 1];
	_industry_mngr.mappings[NUM_INDUSTRYTYPES - 1] = {0x475475, 126, 0};
	auto check_owner = [] {
		bool available = true;
		CHECK(IndustryMappingCount(126, available) == 0x1FFFF);
		CHECK(available);
		CHECK(_industry_mngr.GetID(126, 0x475475) == NUM_INDUSTRYTYPES - 1);
	};
	{
		IndustryOverrideManager temporary(2, 6, 99);
		temporary.mappings[3] = {0x475475, 126, 0};
		check_owner();
		IndustryOverrideManager copy = temporary;
		check_owner();
		copy = _industry_mngr;
		CHECK(copy.GetID(126, 0x475475) == NUM_INDUSTRYTYPES - 1);
		copy.mappings[NUM_INDUSTRYTYPES - 1] = {};
		copy.mappings[3] = {0x475475, 126, 0};
		check_owner();
	}
	check_owner();
	_industry_mngr.mappings[NUM_INDUSTRYTYPES - 1] = saved;
}
TEST_CASE("NewGRF - temporary managers preserve canonical tile owner")
{
	std::vector<EntityIDMapping> saved(_industile_mngr.mappings.begin(), _industile_mngr.mappings.end());
	_industile_mngr.ResetMapping();
	/* Static: Rust keys per-file specs by the file's address, which must not alias a later test's file. */
	static GRFFile file;
	file.grfid = 0x475475;
	file.grf_version = 8;
	const uint8_t substitute = 0;
	auto define = [&](uint32_t id) {
		AutoRestoreBackup current(_cur_gps.grffile, &file);
		ChangeInfoResult result{};
		size_t left = 0;
		CHECK(openttd_rust_grf_change_info_activation(&GetRustGrfLoadingServices(), GSF_INDUSTRYTILES, id, id + 1, 8, &substitute, 1, &result, &left) != 0);
		CHECK(result == CIR_SUCCESS);
		CHECK(_industile_mngr.GetID(id, file.grfid) == NEW_INDUSTRYTILEOFFSET + id);
	};
	{
		IndustryTileOverrideManager temporary(2, 6, 99);
		define(0);
	}
	define(1);
	std::copy(saved.begin(), saved.end(), _industile_mngr.mappings.begin());
}
TEST_CASE("NewGRF - industry mapping is shared across serialized threads")
{
	const auto saved = _industry_mngr.mappings[NUM_INDUSTRYTYPES - 1];
	_industry_mngr.mappings[NUM_INDUSTRYTYPES - 1] = {0x475475, 126, 0};
	uint32_t result = 0;
	uint16_t native_result = IT_INVALID;
	bool available = true;
	std::thread worker([&] {
		result = IndustryMappingCount(126, available);
		native_result = _industry_mngr.GetID(126, 0x475475);
	});
	worker.join();
	_industry_mngr.mappings[NUM_INDUSTRYTYPES - 1] = saved;
	CHECK(result == 0x1FFFF);
	CHECK(available);
	CHECK(native_result == NUM_INDUSTRYTYPES - 1);
}
TEST_CASE("Industry - canonical allocation and history lifetime")
{
	RustIndustryOwner owner(openttd_rust_industry_new(), openttd_rust_industry_destroy);
	RustIndustryVector<Industry::AcceptedCargo, false> accepted(owner.get());
	RustIndustryVector<Industry::ProducedCargo, true> produced(owner.get());
	accepted.emplace_back().waiting = 65535;
	auto &history = accepted[0].GetOrCreateHistory();
	history[THIS_MONTH].accepted = 65535;
	auto *allocation = accepted[0].history.get();
	accepted.reserve(256);
	CHECK(accepted[0].history.get() == allocation);
	CHECK(accepted[0].waiting == 65535);
	CHECK(accepted[0].GetOrCreateHistory()[THIS_MONTH].accepted == 65535);
	accepted.emplace_back().cargo = INVALID_CARGO;
	produced.emplace_back().cargo = 3;
	produced.emplace_back().cargo = INVALID_CARGO;
	openttd_rust_industry_trim(owner.get());
	CHECK(accepted.size() == 1);
	CHECK(produced.size() == 1);
	CHECK(accepted[0].history.get() == allocation);
	accepted.clear();
	CHECK(accepted.empty());
	CHECK(accepted.emplace_back().history == nullptr);
}
TEST_CASE("Industry - construction owner and ascending type registry")
{
	RustIndustryOwner owner{openttd_rust_industry_new(), openttd_rust_industry_destroy};
	auto *metadata = openttd_rust_industry_metadata(owner.get());
	CHECK(metadata->tile == INVALID_TILE.base());
	CHECK(metadata->width == 0);
	CHECK(metadata->owner == INVALID_OWNER);
	CHECK(metadata->founder == INVALID_OWNER);
	CHECK(metadata->exclusive_supplier == INVALID_OWNER);
	CHECK(metadata->exclusive_consumer == INVALID_OWNER);
	std::construct_at(reinterpret_cast<TileArea *>(&metadata->tile), TileIndex(456), 7, 9);
	CHECK(metadata->tile == 456);
	CHECK(metadata->width == 7);
	CHECK(metadata->height == 9);
	const uint8_t text[] = {0, 0xFF, 0x1E, 'a'};
	openttd_rust_industry_set_text(owner.get(), text, sizeof(text));
	auto text_view = openttd_rust_industry_text(owner.get());
	CHECK(text_view.size == sizeof(text));
	CHECK(std::equal(std::begin(text), std::end(text), text_view.data));
	openttd_rust_industry_set_text(owner.get(), nullptr, 0);
	CHECK(openttd_rust_industry_text(owner.get()).size == 0);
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
	static inline uint32_t draws, created, increases, sets;
	static inline int cancel_set, cancel_increase;
	static inline Industry *shell;
	static inline OpenTTDIndustry *owner;

	static OpenTTDIndustryServices World()
	{
		auto world = GetIndustryRustServices();
		static const OpenTTDEnvironmentServices env{
			.editor = []() noexcept -> bool { return false; },
			.freeform_edges = []() noexcept -> bool { return true; },
		};
		static const OpenTTDIndustryConstructionServices cons{
			.set_town = [](void *, const OpenTTDTownHandle *) noexcept {},
		};
		static const OpenTTDIndustryTransactionServices tx{
			.can_allocate = []() noexcept -> bool { return true; },
			.allocate = [](uint32_t) noexcept -> OpenTTDIndustryAllocation {
				return {shell, owner, static_cast<uint16_t>(++created)};
			},
		};
		static auto shared = GetRustSharedServices();
		shared.random = [](void *) noexcept -> uint32_t { ++draws; return 0; };
		shared.town_index = [](uint32_t) noexcept -> uint16_t { return 0; };
		shared.town_by_id = [](uint32_t) noexcept -> OpenTTDTownHandle * {
			return reinterpret_cast<OpenTTDTownHandle *>(shell);
		};
		world.environment = &env;
		world.construction = &cons;
		world.transaction = &tx;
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
	RustIndustryOwner owner{openttd_rust_industry_new(), openttd_rust_industry_destroy};
	Industry shell(owner.get());
	shell.index = IndustryID::Invalid();
	F::owner = owner.get();
	F::shell = &shell;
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
		F::draws = F::created = F::increases = F::sets = 0;
		F::cancel_set = cancel_set;
		F::cancel_increase = cancel_increase;
		auto *builder = openttd_rust_industry_builder_new();
		auto *fields = openttd_rust_industry_builder_fields(builder);
		fields->wanted_inds = 123;
		const bool complete = openttd_rust_industry_generate(builder, nullptr, &world, &generation);
		CHECK(complete == (cancel_set == -1 && cancel_increase == -1));
		CHECK(F::company == 9);
		CHECK(F::draws == draws + 5U * created);
		CHECK(F::created == created);
		CHECK(F::increases == increases);
		CHECK(F::sets == sets);
		CHECK(fields->wanted_inds == (complete ? created << 16 : 123U));
		openttd_rust_industry_builder_destroy(builder);
	}
	std::copy(saved.begin(), saved.end(), openttd_rust_industry_specs());
}

namespace IndustryTemporaryFixture {
static std::vector<uint8_t> trace;
static uint16_t result;
static uint8_t slope, version;
static GRFFile tile_file;
static OpenTTDIndustry *active_owner;
static Industry *active_shell;
/** GetRelativePosition of tile 456 from the shell's tile 123, in the game's map coordinates. */
static uint32_t RelativePosition()
{
	const TileIndex tile{456}, base{123};
	const uint8_t x = static_cast<uint8_t>(TileX(tile) - TileX(base)), y = static_cast<uint8_t>(TileY(tile) - TileY(base));
	return (y & 0xFU) << 20 | (x & 0xFU) << 16 | uint32_t{y} << 8 | x;
}
/**
 * The end of both chains: the frame's own shell, which must be the one the temporary_shell
 * double holds, with the checks on it; the inputs the chain stored, on every path; and the
 * case's result.
 */
struct ObserveGroup final : FixtureNativeSpriteGroup {
	ResolverResult Resolve(ResolverObject &object) const override
	{
		/* The self scope is the industries scope of the location check and the tile scope of the shape check. */
		const auto *scope = static_cast<const OpenTTDIndustryResolverContext *>(object.CommonState()->scopes.self_scope.data);
		Industry *shell = scope->industry;
		CHECK(shell == active_shell);
		CHECK(shell->production_owner.get() == active_owner);
		CHECK(shell->index == IndustryID::Invalid());
		CHECK(shell->location.tile == TileIndex(123));
		CHECK(shell->location.w == 0);
		CHECK(shell->type == 7);
		CHECK(shell->random == 0xABCD);
		CHECK(shell->founder == Owner(2));
		CHECK(shell->accepted.empty());
		CHECK(shell->produced.empty());
		if (object.callback == CBID_INDUSTRY_LOCATION) {
			CHECK(shell->selected_layout == 2);
			CHECK(object.GetRegister(0x100) == 123); CHECK(static_cast<uint32_t>(object.GetRegister(0x101)) == 0x12345678); CHECK(object.GetRegister(0x102) == 2);
			CHECK(object.GetRegister(0x104) == 2); CHECK(object.GetRegister(0x105) == 2);
		} else {
			CHECK(object.callback == CBID_INDTILE_SHAPE_CHECK);
			CHECK(shell->selected_layout == 0);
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
TEST_CASE("Industry - borrowed stack resolver shell and callback policy")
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
	OpenTTDIndustryCommandServices commands{};
	OpenTTDIndustryCostServices costs{};
	OpenTTDIndustryTransactionServices transaction{};
	/* Industry type 7's groups and the stored tile spec of graphics 8 read what the old
	 * resolver doubles checked: the location's tile (80), seed (8F), layout (86), founder (A7)
	 * and creation type (18); the shape's parameter (18), the offset of tile 456 from the
	 * shell's tile 123 (43) and, through the parent scope, the founder (A7). */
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
	commands.owner = RustIndustryCanonicalOwner<Industry *>;
	construction.set_town = [](void *shell, const OpenTTDTownHandle *town) noexcept { CHECK(town == nullptr); static_cast<Industry *>(shell)->town = nullptr; };
	/* Tile 123 is the map's only clear tile, so ClosestTownFromTile counts the towns once
	 * there; a lookup of any other tile takes the house branch, which the fixture refuses. */
	const OpenTTDFixtureMap map{Map::LogX(), Map::Size()};
	for (uint32_t t = 0; t < map.size; t++) map.base[t].type = MP_HOUSE << 4;
	map.base[123].type = MP_CLEAR << 4;
	shared.map = &map.statics;
	shared.town_index = [](uint32_t) noexcept -> uint16_t { CHECK(false); return 0; };
	static const OpenTTDMovementServices movement{};
	shared.movement = &movement;
	shared.town_count = []() noexcept -> size_t { CHECK(openttd_rust_industry_metadata(active_owner)->tile == 123); CHECK(openttd_rust_industry_metadata(active_owner)->random == 0); trace.push_back(2); return 0; };
	transaction.temporary_shell = [](OpenTTDIndustry *owner, void *context, OpenTTDIndustryTemporaryVisit visit) noexcept {
		active_owner = owner;
		trace.push_back(1);
		{ Industry shell(owner); shell.index = IndustryID::Invalid(); active_shell = &shell; visit(context, &shell); }
		trace.push_back(5);
		/* The owner still lives after the actual native destructor returns. */
		CHECK(openttd_rust_industry_metadata(owner)->width == 0);
		active_owner = nullptr; active_shell = nullptr;
	};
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
		.commands = &commands, .command_checks = nullptr, .costs = &costs,
		.transaction = &transaction,
	};
	const auto pool_count = Industry::GetNumItems();
	for (uint16_t callback : {uint16_t{0}, uint16_t{1}, uint16_t{0xFFFF}}) {
		result = callback; trace.clear(); CommandCost cost;
		openttd_rust_industry_location_check(&cost, 123, 7, 258, 0x12345678, 0xABCD, 2, 2, &context);
		CHECK(cost.Succeeded());
		CHECK(cost.GetCost() == (callback == 0xFFFF ? 0 : 789));
		CHECK(trace == (callback == 0xFFFF ? std::vector<uint8_t>{1, 2, 3, 5} : std::vector<uint8_t>{1, 2, 3, 4, 5}));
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
			if (callback == 0xFFFF) { CHECK(cost.GetErrorMessage() == (slope == 0 ? INVALID_STRING_ID : STR_ERROR_SITE_UNSUITABLE)); CHECK(trace == (std::vector<uint8_t>{1, 3, 5})); }
			else if (version < 7) { CHECK(trace == (std::vector<uint8_t>{1, 3, 5})); }
			else { CHECK(trace == (std::vector<uint8_t>{1, 3, 4, 5})); }
		}
		shared.map = &map.statics;
	}
	CHECK(Industry::GetNumItems() == pool_count);
	tile_backup.Restore(); spec_backup.Restore();
	FixtureDelete(shape); FixtureDelete(parent); FixtureDelete(location); delete observe;
}

#include "../newgrf_storage.h"
TEST_CASE("NewGRF storage canonical aliases and complete transaction lifetime", "[industry][storage]")
{
	using Modern = PersistentStorageArray<int32_t, 256>;
	OldPersistentStorage legacy;
	Modern modern;
	CHECK(modern.storage.data() == RustStorageData(modern.rust_storage));
	CHECK(legacy.storage.data() == RustStorageData(legacy.rust_storage));
	ABI_LAYOUT_CHECK;
#include "abi-layout-storage.inc"
#include "abi-layout-spritegroup.inc"
	legacy.storage[15] = -7;
	std::copy(legacy.storage.begin(), legacy.storage.end(), modern.storage.begin());
	CHECK(modern.GetValue(15) == -7);
	CHECK(modern.GetValue(16) == 0);
	modern.StoreValue(15, -8);
	modern.StoreValue(15, -9);
	modern.StoreValue(256, 99);
	legacy.StoreValue(15, 4);
	BasePersistentStorageArray::SwitchMode(PSM_ENTER_GAMELOOP);
	CHECK(modern.GetValue(15) == -7);
	CHECK(legacy.GetValue(15) == -7);
	modern.StoreValue(255, INT32_MIN);
	BasePersistentStorageArray::SwitchMode(PSM_ENTER_COMMAND);
	modern.StoreValue(1, INT32_MAX);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_COMMAND);
	BasePersistentStorageArray::SwitchMode(PSM_ENTER_TESTMODE);
	modern.StoreValue(255, 7);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_TESTMODE);
	CHECK(modern.GetValue(255) == INT32_MIN);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP);
	modern.StoreValue(1, -3);
	modern.ClearChanges(); // Same operation the PSAC saver uses.
	CHECK(modern.GetValue(1) == INT32_MAX);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP, true);
	{ auto pending = std::make_unique<Modern>(); pending->StoreValue(0, 1); }
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP, true);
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
