/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry-definitions-console.hpp Real GRF definitions, funding and reload evidence. */
#include "newgrf_config.h"
#include "newgrf_badge.h"
#include "newgrf/newgrf_internal.h"
#include "command_func.h"
#include "industry_cmd.h"
#include "saveload/saveload.h"
#include "table/strings.h"
#ifdef WITH_RUST
#include "rust/industry_definition_ffi.h"
#endif
#include "command-fixture.hpp"
#include "grf-file-fixture.hpp"
#include "override-manager-fixture.hpp"
#include "grf-config-fixture.hpp"
#include "vehicle-record-fixture.hpp"

static uint32_t DefinitionGRFID(const char *text)
{
	return uint32_t(uint8_t(text[0])) | uint32_t(uint8_t(text[1])) << 8 | uint32_t(uint8_t(text[2])) << 16 | uint32_t(uint8_t(text[3])) << 24;
}
static void DefinitionRequire(bool value, const char *name)
{
	fmt::print(stderr, "INDUSTRY-DEFINITIONS case {} {}\n", name, value);
	if (!value) std::abort();
}
static void DefinitionInspect(bool reused)
{
	const uint32_t main = DefinitionGRFID("I475");
	const auto *file = GetFileByGRFID(main);
	DefinitionRequire(file != nullptr && GetGRFConfig(main)->status == GCS_ACTIVATED, "main-active");
#ifdef WITH_RUST
	/* Rust stages per-file specs; the badge hook finds none once finalisation drops them. */
	DefinitionRequire(openttd_rust_industry_file_badge_abi(file, false, 0) == 0 && openttd_rust_industry_file_badge_abi(file, true, 0) == 0, "staging-cleared");
#else
	DefinitionRequire(file->industryspec.empty() && file->indtspec.empty(), "staging-cleared");
#endif
	DefinitionRequire(FixtureOverrideGetID(_industry_mngr, 17, main) == 0, "first-industry-override");
	uint16_t type = FixtureOverrideGetID(_industry_mngr, 18, main);
	DefinitionRequire(type < NEW_INDUSTRYOFFSET && type != 0, "disabled-original-slot");
	const IndustrySpec *spec = GetIndustrySpec(0);
	DefinitionRequire(spec->enabled && spec->grf_prop.grfid == main && spec->grf_prop.local_id == 17 && spec->grf_prop.subst_id == 0, "industry-identity");
	DefinitionRequire(spec->layouts.size() == 2 && spec->layouts[0].size() == 1 && spec->layouts[0][0].gfx == NEW_INDUSTRYTILEOFFSET && spec->layouts[1].size() > 1, "custom-invalid-imported-layouts");
	DefinitionRequire(spec->cost_multiplier == 1 && spec->minimal_cargo == 0 && spec->map_colour.p == 77 && spec->behaviour.None() && spec->prospecting_chance == 0xFEDCBA98 && spec->removal_cost_multiplier == 12345 && spec->station_name == STR_NULL, "scalars");
	DefinitionRequire(spec->produced_cargo[0] == 1 && spec->produced_cargo[1] == INVALID_CARGO && spec->accepts_cargo[0] == INVALID_CARGO && spec->production_rate[0] == 80 && spec->production_rate[1] == 0 && spec->input_cargo_multiplier[0][0] == 256 && spec->input_cargo_multiplier[0][1] == 512 && spec->input_cargo_multiplier[1][0] == 768 && spec->input_cargo_multiplier[1][1] == 1024 && spec->input_cargo_multiplier[2][0] == 0, "cargo-multipliers");
	const IndustrySpec *water = GetIndustrySpec(type);
	DefinitionRequire(water->layouts.size() == 1 && water->layouts[0][0].ti.x == -1 && water->layouts[0][0].ti.y == 2 && water->layouts[0][0].gfx == GFX_WATERTILE_SPECIALCHECK && std::ranges::equal(water->random_sounds, std::vector<uint8_t>({3, 4})), "pre-v8-water-offset");
	IndustryGfx gfx = FixtureOverrideGetID(_industile_mngr, 0, main);
	DefinitionRequire(gfx == NEW_INDUSTRYTILEOFFSET && (*GetIndustryTileSpec(0)).grf_prop.override_id == gfx && !(*GetIndustryTileSpec(0)).enabled, "first-tile-override");
	const auto &tile = (*GetIndustryTileSpec(gfx));
	DefinitionRequire(tile.animation.frames == 3 && tile.animation.speed == 4 && tile.accepts_cargo[0] == 1 && tile.acceptance[0] == 8 && tile.accepts_cargo[1] == 0 && tile.acceptance[1] == -4 && tile.accepts_cargo[2] == INVALID_CARGO, "tile-properties");
	DefinitionRequire(FixtureOverrideGetID(_industile_mngr, 79, main) == 254 && FixtureOverrideGetID(_industile_mngr, 80, main) == 256 && FixtureOverrideGetID(_industile_mngr, 81, main) == 257, "water-marker-slot-excluded");
	uint16_t conflict = FixtureOverrideGetID(_industry_mngr, 17, DefinitionGRFID("C475"));
	DefinitionRequire(conflict < NUM_INDUSTRYTYPES && conflict != 0 && GetIndustrySpec(conflict)->grf_prop.override_id == (reused ? 0 : IT_INVALID), "industry-override-conflict");
	DefinitionRequire(tile.badges.size() == 1 && std::ranges::equal(spec->badges, tile.badges), "badge-publication");
	for (const char *name : {"P475", "B475", "Q475", "X475"}) {
		const auto *config = GetGRFConfig(DefinitionGRFID(name));
		DefinitionRequire(config != nullptr && config->status == GCS_DISABLED && config->errors.size() == 1, "disabled-file");
		DefinitionRequire(config->errors.front().message == (name[0] == 'X' ? STR_NEWGRF_ERROR_INVALID_ID : STR_NEWGRF_ERROR_READ_BOUNDS), "native-error");
	}
	uint16_t partial_tile = FixtureOverrideGetID(_industile_mngr, 0, DefinitionGRFID("P475"));
	DefinitionRequire(partial_tile < NUM_INDUSTRYTILES && (*GetIndustryTileSpec(partial_tile)).animation.frames == 7, "incremental-animation-failure");
	const auto *badge_file = GetFileByGRFID(DefinitionGRFID("Q475"));
	uint16_t badge_tile = FixtureOverrideGetID(_industile_mngr, 0, DefinitionGRFID("Q475"));
	DefinitionRequire(badge_file != nullptr && badge_file->badge_list.size() == 2 && std::ranges::equal((*GetIndustryTileSpec(badge_tile)).badges, std::vector<BadgeID>{badge_file->badge_list[1]}) && GetBadge(badge_file->badge_list[0])->features.Test(GSF_INDUSTRYTILES), "partial-badge-effects");
	uint16_t partial_industry = FixtureOverrideGetID(_industry_mngr, 19, DefinitionGRFID("B475"));
	DefinitionRequire(partial_industry < NUM_INDUSTRYTYPES && GetIndustrySpec(partial_industry)->cost_multiplier == 93, "incremental-industry-failure");
	for (uint16_t id : {uint16_t(0), type, conflict, partial_industry}) {
		const auto *value = GetIndustrySpec(id);
		fmt::print(stderr, "INDUSTRY-DEFINITIONS industry {} {} {} {} {} {}\n", id, value->grf_prop.grfid, value->grf_prop.local_id, value->grf_prop.subst_id, value->grf_prop.override_id, value->layouts.size());
		for (const auto &layout : value->layouts) for (const auto &part : layout) fmt::print(stderr, "INDUSTRY-DEFINITIONS layout {} {} {}\n", part.ti.x, part.ti.y, part.gfx);
	}
	for (uint16_t id = 0; id < NUM_INDUSTRYTILES; ++id) {
		const auto &mapping = _industile_mngr.mappings[id];
		if (mapping.grfid != 0) fmt::print(stderr, "INDUSTRY-DEFINITIONS mapping {} {} {} {}\n", id, mapping.grfid, mapping.entity_id, mapping.substitute_id);
	}
	fmt::print(stderr, "INDUSTRY-DEFINITIONS rng {} {} {} {}\n", _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
}
static void DefinitionClimateReset()
{
	SavedRandomSeeds before, after;
	SaveRandomSeeds(&before);
	const auto defaults = std::pair{GetIndustrySpec(0)->enabled, GetIndustrySpec(27)->enabled};
	Backup<LandscapeType> climate(_settings_game.game_creation.landscape);
	_industry_mngr.mappings[NUM_INDUSTRYTYPES - 1] = {0x475475, 127, 0};
	FixtureOverrideAdd(_industry_mngr, 126, 0x475475, 0);
	_settings_game.game_creation.landscape = LandscapeType::Toyland;
	ResetNewGRFData();
	DefinitionRequire(!GetIndustrySpec(0)->enabled && GetIndustrySpec(27)->enabled && FixtureOverrideGetID(_industry_mngr, 127, 0x475475) == NUM_INDUSTRYTYPES - 1 && FixtureOverrideGetID(_industry_mngr, 126, 0x475475) == IT_INVALID, "climate-and-reset-lifetimes");
	_settings_game.game_creation.landscape = LandscapeType::Arctic;
	ResetNewGRFData();
	DefinitionRequire(GetIndustrySpec(0)->enabled && !GetIndustrySpec(27)->enabled, "arctic-reset");
	FixtureOverrideResetMapping(_industry_mngr);
	climate.Restore();
	ResetNewGRFData();
	DefinitionRequire(GetIndustrySpec(0)->enabled == defaults.first && GetIndustrySpec(27)->enabled == defaults.second, "restored-climate-defaults");
	SaveRandomSeeds(&after);
	DefinitionRequire(before.random.state[0] == after.random.state[0] && before.random.state[1] == after.random.state[1] && before.interactive_random.state[0] == after.interactive_random.state[0] && before.interactive_random.state[1] == after.interactive_random.state[1], "climate-reset-rng");
}
static bool IndustryDefinitionsScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	if (args[1] == "inspect") { _interactive_random.SetSeed(0x47500002); ReloadNewGRFData(); DefinitionInspect(true); fmt::print(stderr, "INDUSTRY-DEFINITIONS complete true\n"); return true; }
	if (args.size() < 3) return false;
	DefinitionClimateReset();
	SetRandomSeed(0x47500001);
	ClearGRFConfigList(_grfconfig);
	for (const char *name : {"main", "conflict", "partial", "broken", "badges", "invalid"}) {
		auto config = FixtureMakeGRFConfig(std::string(args[2]) + "/" + name + ".grf");
		DefinitionRequire(FillGRFDetails(*config, false, NO_DIRECTORY), "real-file-scan");
		config->flags.Reset(GRFConfigFlag::InitOnly);
		FixtureAppend(_grfconfig, std::move(config));
	}
	ReloadNewGRFData();
	DefinitionInspect(false);
	ReloadNewGRFData();
	DefinitionInspect(true);
	_settings_game.construction.raw_industry_construction = 1;
	_settings_game.economy.multiple_industry_per_town = true;
	bool funded = false;
	for (const Industry *source : Industries().Iterate()) {
		if (source->type != 0) continue;
		for (const Station *station : FixtureStationsNear(source)) {
			AutoRestoreBackup company(_current_company, FIXTURE_FIELD(station, owner));
			for (TileIndex at{0}; at < Map::Size(); ++at) {
				if (!station->TileIsInCatchment(at) || !IsTileType(at, MP_CLEAR) || CommandProc<CMD_BUILD_INDUSTRY>::Run({}, at, 0, 0, true, 0x475).Failed()) continue;
				CommandCost result = Command<CMD_BUILD_INDUSTRY>::Do(DoCommandFlag::Execute, at, IndustryType{0}, 0, true, 0x475);
				if (result.Failed()) continue;
				const Industry *built = GetIndustryByTile(at);
				DefinitionRequire(built != nullptr && built->type == 0 && built->location.w == 1 && built->location.h == 1, "funded-custom-layout");
				fmt::print(stderr, "INDUSTRY-DEFINITIONS funded {} {} {} {}\n", built->index.base(), at.base(), station->index.base(), result.GetCost());
				funded = true; break;
			}
			if (funded) break;
		}
		if (funded) break;
	}
	DefinitionRequire(funded, "funding");
	if (args.size() > 3) DefinitionRequire(SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, "save-identities");
	fmt::print(stderr, "INDUSTRY-DEFINITIONS complete true\n");
	return true;
}
