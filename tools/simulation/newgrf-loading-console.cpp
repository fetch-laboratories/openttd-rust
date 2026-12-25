/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf-loading-console.cpp Production loading from deterministic on-disk GRFs. */
#include "stdafx.h"
#include "vehicle-record-fixture.hpp"
#include "industry-pool-fixture.hpp"
#include "engine-record-fixture.hpp"
#include "console_internal.h"
#ifndef WITH_RUST
#include "newgrf/newgrf_act2.cpp"
#endif
#include "newgrf_text.cpp"
#ifdef WITH_RUST
#include "rust/byte_span_ffi.h"
#else
struct OpenTTDByteSpan { const uint8_t *data; size_t size; };
#endif
#include "language.h"
#include "house.h"
#include "house-spec-fixture.hpp"
#include "override-manager-fixture.hpp"
#include "change-info-fixture.hpp"
#include "newgrf_airport.h"
#include "newgrf_airporttiles.h"
#include "airport-spec-fixture.hpp"
#include "newgrf_badge.h"
#include "newgrf_canal.h"
#include "newgrf_generic.h"
#include "newgrf_object.h"
#include "newgrf_roadstop.h"
#include "road.h"
#include "rail.h"
#include "newgrf_station.h"
#include "station-spec-fixture.hpp"
#include "station_cmd.h"
#include "landscape.h"
#include "timer/timer_game_calendar.h"
#ifdef WITH_RUST
#include "tests/world_generation_probe.hpp"
#include "rust/services_ffi.h"
#endif
#include "tile_map.h"
#include "vehicle_base.h"
#include "industry_cmd.h"
#include "newgrf_industries.h"
#include "newgrf_industrytiles.h"
#include "industry_map.h"
#include "industrytype.h"
#include "rail_type.h"
#include "command_func.h"
#include "core/backup_type.hpp"
#include "core/random_func.hpp"
#include "depot-sign-fixture.hpp"
#include "depot_map.h"
#include "engine_base.h"
#include "engine_func.h"
#include "newgrf.h"
#include "newgrf_config.h"
#include "newgrf_engine.h"
#include "newgrf/newgrf_internal.h"
#include "settings_type.h"
#include "saveload/saveload.h"
#include "vehicle_cmd.h"
#include "newgrf_townname.h"
#include "strings_func.h"
#include "town.h"
#include "town_cmd.h"
#include "townname_func.h"
#include "table/strings.h"
/* Actions 1, 5, 0A, 0B, 11 and 12. */
#include "fontcache/spritefontcache.h"
#include "newgrf_sound.h"
#include "spritecache.h"
#include "spriteloader/sprite_file_type.hpp"
#include "table/sprites.h"
/* Action 0's badge, bridge, canal, cargo, global variable, object and sound features. */
#include "bridge.h"
#include "cargotype.h"
#include "currency.h"
#include "economy_func.h"
#include "grf-file-fixture.hpp"
#include "object-spec-fixture.hpp"
#include "grf-config-fixture.hpp"

static uint32_t ID(const char *text)
{
	return uint32_t(uint8_t(text[0])) | uint32_t(uint8_t(text[1])) << 8 | uint32_t(uint8_t(text[2])) << 16 | uint32_t(uint8_t(text[3])) << 24;
}
static void Require(bool value, const char *name)
{
	fmt::print(stderr, "LOADING case {} {}\n", name, value);
	if (!value) std::abort();
}
static std::string Hex(std::string_view text)
{
	std::string result;
	for (char c : text) result += fmt::format("{:02X}", uint8_t(c));
	return result;
}
#ifdef WITH_RUST
extern "C" uint8_t openttd_test_grf_text_dump(const void *, void (*)(const void *, uint32_t, uint32_t, uint8_t, StringID, StringID, OpenTTDByteSpan) noexcept);
#endif
/** Saves omit translated bytes, defaults, language selection and table StringIDs. */
static void GrfStrings(const char *phase)
{
	auto emit = [](const void *context, uint32_t grfid, uint32_t stringid, uint8_t language, StringID fallback, StringID returned, OpenTTDByteSpan text) noexcept {
		Require(GetGRFStringID(grfid, GRFStringID{stringid}) == returned, "text-id");
		fmt::print(stderr, "LOADING text {} row {:08X} {:X} {:X} {} {} {}\n", static_cast<const char *>(context), grfid, stringid, language, fallback, returned, text.size == 0 ? "-" : Hex({reinterpret_cast<const char *>(text.data), text.size}));
	};
#ifdef WITH_RUST
	uint8_t saved = openttd_test_grf_text_dump(phase, emit);
#else
	uint8_t saved = _current_lang_id;
	for (uint32_t index = 0; index < _grf_text.size(); index++) {
		const auto &entry = _grf_text[StringIndexInTab{index}];
		for (const auto &text : entry.textholder) emit(phase, entry.grfid, entry.stringid.base(), text.langid, entry.def_string, MakeStringID(TEXT_TAB_NEWGRF_START, StringIndexInTab{index}), {reinterpret_cast<const uint8_t *>(text.text.data()), text.text.size()});
	}
#endif
	for (uint8_t language : {0, 1, 2, 7, 96, 127}) {
		SetCurrentGrfLangID(language);
#ifdef WITH_RUST
		uint8_t current = openttd_test_grf_text_dump(nullptr, [](const void *, uint32_t, uint32_t, uint8_t, StringID, StringID, OpenTTDByteSpan) noexcept {});
#else
		uint8_t current = _current_lang_id;
#endif
		uint32_t old = 0;
		for (uint8_t mask = 0; mask < 32; mask++) if (CheckGrfLangID(mask, 6)) old |= 1U << mask;
		StringID id = GetGRFStringID(ID("TX52"), GRFStringID{0xD000});
		fmt::print(stderr, "LOADING text {} language {} {} {} {} {} {}\n", phase, language, current, old, CheckGrfLangID(language, 7), CheckGrfLangID(0x7F, 7), id == STR_UNDEFINED ? "-" : Hex(GetStringPtr(id)));
	}
	SetCurrentGrfLangID(saved);
	fmt::print(stderr, "LOADING text {} byte80 {}\n", phase, Hex(TranslateTTDPatchCodes(0, 1, false, "\x80", static_cast<StringControlCode>('!'))));
	if (GetGRFConfig(ID("TX52")) != nullptr) {
		const GRFConfig *before = GetGRFConfig(ID("TB52"));
		const GRFConfig *bounds = GetGRFConfig(ID("TE52"));
		Require(before->status == GCS_DISABLED && before->errors.size() == 1 && before->errors.front().message == STR_NEWGRF_ERROR_LOAD_AFTER && FixtureView(before->errors.front().data) == GetString(STR_NEWGRF_ERROR_AFTER_TRANSLATED_FILE), "text-load-after");
		Require(bounds->status == GCS_DISABLED && bounds->errors.size() == 1 && bounds->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, "text-read-bounds");
		Require(GetGRFStringID(ID("TX52"), GRFStringID{0xD00A}) == STR_UNDEFINED && GetGRFStringID(ID("TX52"), GRFStringID{0xD00B}) != STR_UNDEFINED && GetGRFStringID(ID("TX52"), GRFStringID{0xFFFF}) == STR_UNDEFINED, "text-empty-and-wrapped");
		/* Each text of the text stack's codes, in the language that has them; see STACK_TEXTS in newgrf_loading.py. */
		static const std::array<int32_t, 8> REGISTERS[] = {
			{0x1234D801, 0x00050003, 0x00070006, 0x01020304, 0x05060708, 1, 2, 3},
			{0, 1, 0x10000, 0, 0, 0, 0, 0},
			{-2, INT32_MIN, INT32_MAX, -1, -100000, -1, -1, -1},
		};
		SetCurrentGrfLangID(7);
		for (uint32_t local = 0xD010; local < 0xD070; local++) {
			if (GetGRFStringID(ID("TX52"), GRFStringID{local}) == STR_UNDEFINED) continue;
			for (size_t i = 0; i < std::size(REGISTERS); i++) {
				if (local >= 0xD060 && i == 2) continue; // A date of four bytes is not negative.
				fmt::print(stderr, "LOADING text {} stack {:X} {} {}\n", phase, local, i, Hex(GetGRFStringWithTextStack(GetFileByGRFID(ID("TX52")), GRFStringID{local}, REGISTERS[i])));
			}
		}
		SetCurrentGrfLangID(saved);
	}
}

/** Normalize deterministic fixture groups by their terminal callback result. */
static int BindingResult(const SpriteGroup *group)
{
	if (group == nullptr) return -1;
	if (const auto *callback = FixtureAs<CallbackResultSpriteGroup>(group)) return callback->result;
	const auto *deterministic = FixtureAs<DeterministicSpriteGroup>(group);
	Require(deterministic != nullptr && !deterministic->default_result.calculated_result, "binding-group-kind");
	return BindingResult(deterministic->default_result.group);
}
/** Binding roots, feature flags and override order do not persist in saves. */
static void GrfBindings(const char *phase)
{
	const GRFFile *file = GetFileByGRFID(ID("BD52"));
	if (file == nullptr) return;
	const CargoType passengers = GetCargoTypeByLabel(CT_PASSENGERS);
	std::array<uint32_t, 4> rng{_random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]};
	auto standard = [&](uint8_t feature, const auto *spec) {
		const auto &p = spec->grf_prop;
		int def = BindingResult(p.GetSpriteGroup(StandardSpriteGroup::Default)), purchase = BindingResult(p.GetSpriteGroup(StandardSpriteGroup::Purchase));
		Require(p.grfid == file->grfid && p.local_id == 0 && def == 145 && purchase == 146, "binding-standard");
		fmt::print(stderr, "LOADING binding {} standard {} {:08X} {} {} {}\n", phase, feature, p.grfid, p.local_id, def, purchase);
	};
	standard(7, GetHouseSpec(FixtureOverrideGetID(_house_mngr, 0, file->grfid)));
	standard(9, GetIndustryTileSpec(FixtureOverrideGetID(_industile_mngr, 0, file->grfid)));
	standard(10, GetIndustrySpec(FixtureOverrideGetID(_industry_mngr, 0, file->grfid)));
	standard(13, GetAirportSpec(static_cast<uint8_t>(FixtureOverrideGetID(_airport_mngr, 0, file->grfid))));
	standard(15, GetObjectSpec(FixtureOverrideGetID(_object_mngr, 0, file->grfid)));
	standard(17, GetAirportTileSpec(FixtureOverrideGetID(_airporttile_mngr, 0, file->grfid)));
	auto cargo_groups = [&](uint8_t feature, const auto *spec) {
		const auto &p = spec->grf_prop;
		int def = BindingResult(FixtureGetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT)), purchase = BindingResult(FixtureGetSpriteGroup(*spec, CargoGRFFileProps::SG_PURCHASE));
		int na = BindingResult(FixtureGetSpriteGroup(*spec, CargoGRFFileProps::SG_DEFAULT_NA));
		Require(p.grfid == file->grfid && def == 145 && purchase == 146 && na == 146, "binding-station-first");
		fmt::print(stderr, "LOADING binding {} station {} {:08X} {} {} {} {}\n", phase, feature, p.grfid, BindingResult(FixtureGetSpriteGroup(*spec, passengers)), def, purchase, na);
	};
	cargo_groups(4, &*file->stations[0]); cargo_groups(20, &*file->roadstops[0]);
	for (uint16_t local : {0, 1, 2, 3, 27}) {
		const Engine *engine = Engine::Get(GetNewEngineID(file, VEH_TRAIN, local));
		const auto &p = EngineBindings(engine).grf_prop;
		fmt::print(stderr, "LOADING binding {} engine {} {} {:08X} {} {} {}\n", phase, local, engine->index, p.grfid, BindingResult(FixtureEngineSprite(engine, passengers)), BindingResult(FixtureEngineSprite(engine, CargoGRFFileProps::SG_DEFAULT)), BindingResult(FixtureEngineSprite(engine, CargoGRFFileProps::SG_PURCHASE)));
		for (uint i = 0; i < EngineBindings(engine).overrides.size(); i++) {
			const auto &override = EngineBindings(engine).overrides[i];
			std::string ids;
			for (EngineID id : override.engines) ids += fmt::format("{},", id.base());
			fmt::print(stderr, "LOADING binding {} override {} {} {} {} {}\n", phase, local, i, override.cargo, BindingResult(override.group), ids);
		}
	}
	EngineID wagon = GetNewEngineID(file, VEH_TRAIN, 27);
	for (uint16_t local : {0, 1, 2, 3}) {
		int result = BindingResult(GetWagonOverrideSpriteSet(wagon, local == 1 ? CargoGRFFileProps::SG_PURCHASE : passengers, GetNewEngineID(file, VEH_TRAIN, local)));
		Require(result == (local < 2 ? 146 : local == 2 ? 148 : 150), "binding-wagon-order");
		fmt::print(stderr, "LOADING binding {} selected {} {}\n", phase, local, result);
	}
	auto leaf = [&](uint8_t feature, const GRFFile *owner, const SpriteGroup *group) {
		Require(owner == file, "binding-leaf-owner");
		fmt::print(stderr, "LOADING binding {} leaf {} {:08X} {}\n", phase, feature, owner->grfid, BindingResult(group));
	};
	leaf(5, _water_feature[0].grffile, _water_feature[0].group);
	leaf(11, CargoSpec::Get(0)->grffile, CargoSpec::Get(0)->group);
	const RailTypeInfo *rail = GetRailTypeInfo(file->railtype_map[0]);
	leaf(16, rail->grffile[0], rail->group[0]);
	for (uint8_t feature : {18, 19}) {
		const RoadTypeInfo *road = GetRoadTypeInfo(feature == 18 ? file->roadtype_map[0] : file->tramtype_map[0]);
		leaf(feature, road->grffile[0], road->group[0]);
	}
	const Badge &badge = *GetBadge(FixtureBadgeMap(*file, 0).value());
	Require(badge.grf_prop.grfid == file->grfid && BindingResult(FixtureBadgeSpriteGroup(badge, GSF_TRAINS)) == 146 && BindingResult(FixtureBadgeSpriteGroup(badge, GSF_DEFAULT)) == 145, "binding-badge");
	fmt::print(stderr, "LOADING binding {} badge {} {}\n", phase, BindingResult(FixtureBadgeSpriteGroup(badge, GSF_TRAINS)), BindingResult(FixtureBadgeSpriteGroup(badge, GSF_DEFAULT)));
	auto generic = GetAiPurchaseCallbackResult(GSF_ROADVEHICLES, passengers, 0, IT_AI_UNKNOWN, IT_AI_TOWN, 1, AICE_ROAD_CHECK_ENGINE, 1, 1);
	Require(generic.first != nullptr && generic.first->grfid == ID("BH52") && generic.second == 152, "binding-generic-order");
	fmt::print(stderr, "LOADING binding {} generic {:08X} {}\n", phase, generic.first->grfid, generic.second);
	for (const char *id : {"BE52", "BD52", "BG52", "BH52", "BP52", "BO52", "BQ52", "BR52"}) {
		const GRFConfig *config = GetGRFConfig(ID(id));
		const GRFFile *grf = GetFileByGRFID(ID(id));
		Require(grf != nullptr && ((std::string_view(id) != "BG52" && std::string_view(id) != "BH52") || grf->grf_features.base() == 0), "binding-flags");
		fmt::print(stderr, "LOADING binding {} flags {} {} {:X}\n", phase, id, config->status, grf->grf_features.base());
	}
	Require(rng == std::array<uint32_t, 4>{_random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]}, "binding-observer-rng");
	fmt::print(stderr, "LOADING binding {} rng {} {} {} {}\n", phase, rng[0], rng[1], rng[2], rng[3]);
}

/** Native style lookup, display and loader state; parsing and name bytes moved to newgrf_townname::evidence_tests. */
/**
 * The sprite-group pool after a load, while no fixture group lives: its item count and extent,
 * and the indices of the main file's engine root group and of the first group its graph
 * allocated, the randomized set the root's range of value 1 names.
 */
static void GrfPool(const char *phase)
{
	EngineID id = GetNewEngineID(GetFileByGRFID(ID("R471")), VEH_ROAD, 0);
	const auto *root = FixtureAs<DeterministicSpriteGroup>(FixtureEngineSprite(Engine::Get(id), CargoGRFFileProps::SG_DEFAULT));
	Require(root != nullptr, "pool-graph");
	auto range = std::ranges::find_if(root->ranges, [](const auto &r) { return r.low <= 1 && 1 <= r.high; });
	Require(range != std::end(root->ranges) && FixtureAs<RandomizedSpriteGroup>(range->result.group) != nullptr, "pool-graph-first");
	fmt::print(stderr, "LOADING pool {} {} {} {} {}\n", phase, FixtureGroupCount(), FixtureGroupPoolSize(), FixtureGroupIndex(FixtureBase(root)), FixtureGroupIndex(range->result.group));
}
static void GrfTownStyles(const char *phase, bool loaded)
{
	auto names = GetGRFTownNameList();
	auto params = [](uint16_t gen) { return TownNameParams(static_cast<uint8_t>(BUILTIN_TOWNNAME_GENERATOR_COUNT + gen)); };
	fmt::print(stderr, "LOADING townname {} styles {}\n", phase, names.size());
	for (uint gen = 0; gen <= names.size(); gen++) {
		TownNameParams par = params(gen);
		StringID name = GetGRFTownNameName(gen);
		fmt::print(stderr, "LOADING townname {} style {} {:08X} {} {} {}\n", phase, gen, par.grfid, par.type, gen < names.size() && name == names[gen], Hex(GetString(name)));
	}
	if (!loaded) return;
	Require(params(4).grfid == 0 && params(4).type == SPECSTR_TOWNNAME_START && GetGRFTownNameName(4) == STR_UNDEFINED, "townname-fallback");
	GRFConfig *truncated = GetGRFConfig(ID("TNS5"));
	Require(truncated->status == GCS_DISABLED && truncated->errors.size() == 1 && truncated->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, "townname-partial-read");
}
/** Found one town per NewGRF style through the production name generator. */
static void GrfTownNameTowns()
{
	AutoRestoreBackup company(_current_company, OWNER_DEITY);
	auto names = GetGRFTownNameList();
	for (uint gen = 0; gen < names.size(); gen++) {
		AutoRestoreBackup style(_settings_game.game_creation.town_name, static_cast<uint8_t>(BUILTIN_TOWNNAME_GENERATOR_COUNT + gen));
		uint32_t parts = 0;
		bool generated = GenerateTownName(_random, &parts);
		TownID id = TownID::Invalid();
		for (uint32_t n = 1 + 997 * gen; n < Map::Size() && id == TownID::Invalid(); n += 31) {
			TileIndex tile(n);
			if (!IsTileType(tile, MP_CLEAR) || GetTileSlope(tile) != SLOPE_FLAT) continue;
			id = std::get<TownID>(Command<CMD_FOUND_TOWN>::Do(DoCommandFlag::Execute, tile, TSZ_SMALL, false, TL_ORIGINAL, false, parts, {}));
		}
		Require(generated && id != TownID::Invalid(), "townname-found");
		const Town *t = Towns().Get(id.base());
		fmt::print(stderr, "LOADING townname town {} {} {:08X} {} {:08X} {}\n", gen, id.base(), t->townnamegrfid, t->townnametype, t->townnameparts, Hex(GetTownName(t)));
	}
}
static void Inspect(bool reload)
{
	Require(_cur_gps.file == nullptr && _cur_gps.grffile == nullptr && _cur_gps.grfconfig == nullptr && _cur_gps.nfo_line == 0 && _cur_gps.skip_sprites == 0 && std::ranges::all_of(_cur_gps.spritegroups, [](const auto *group) { return group == nullptr; }), "execution-restored");
	GRFConfig *main = GetGRFConfig(ID("R471"));
	GRFFile *file = GetFileByGRFID(ID("R471"));
	Require(main != nullptr && file != nullptr && main->status == GCS_ACTIVATED, "active");
	Require(FixtureGetParam(*file, 0) == 77 && FixtureGetParam(*file, 1) == 123 && FixtureGetParam(*file, 2) == 2, "d6-jumps");
	Require(FixtureGetParam(*file, 31) == 66 && FixtureGetParam(*file, 32) == 55 && FixtureGetParam(*file, 35) == 0x201, "patch-flags-stages");
	Require(FixtureGetParam(*file, 40) == 1 && FixtureGetParam(*file, 41) == 0xC0000000 && FixtureGetParam(*file, 42) == 0xFFFFFFFC && FixtureGetParam(*file, 43) == 17, "arithmetic");
	fmt::print(stderr, "LOADING patch-map {}\n", FixtureGetParam(*file, 30));
	Require(FixtureGetParam(*file, 22) == 0xFFFFFFFE, "action6-carry-reuse");
	Require(FixtureGetParam(*file, 3) != 0 && FixtureGetParam(*file, 4) == UINT32_MAX, "grm");
	GRFConfig *broken = GetGRFConfig(ID("B471"));
	Require(broken != nullptr && broken->status == GCS_DISABLED && broken->errors.size() == 1 && broken->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, "bounds");
	const GRFFile *partial = GetFileByGRFID(ID("B471"));
	Require(partial != nullptr && FixtureGetParam(*partial, 0) == 21, "partial-parameter");
	EngineID id = GetNewEngineID(file, VEH_ROAD, 0);
	Require(id != EngineID::Invalid() && Engine::Get(id)->VehInfo<RoadVehicleInfo>().max_speed == 124 && Engine::Get(id)->VehInfo<RoadVehicleInfo>().capacity == 33, "engine");
	EngineID partial_id = GetNewEngineID(partial, VEH_ROAD, 1);
	Require(partial_id != EngineID::Invalid() && Engine::Get(partial_id)->VehInfo<RoadVehicleInfo>().max_speed == 88, "partial-native-parser");
	Require(GetGRFConfig(ID("V471"))->status == GCS_DISABLED, "inhibition");
	GRFConfig *fatal = GetGRFConfig(ID("F471"));
	Require(fatal->status == GCS_DISABLED && fatal->errors.size() == 1 && fatal->errors.front().message == STR_NEWGRF_ERROR_GRM_FAILED, "fatal-grm");
	Require(GetGRFConfig(ID("Z471"))->status == GCS_DISABLED && GetGRFConfig(ID("Z471"))->errors.empty(), "skip-before-action8");
	Require(GetGRFConfig(ID("E471"))->status == GCS_ACTIVATED && GetFileByGRFID(ID("E471"))->param.empty(), "skip-after-action8");
	GRFConfig *graph_broken = GetGRFConfig(ID("B485"));
	Require(graph_broken != nullptr && graph_broken->status == GCS_DISABLED && graph_broken->errors.size() == 1 && graph_broken->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, "action2-file-truncated");
	/* B485's truncated deterministic node keeps its one adjust and no ranges, and the callback
	 * result its range read allocated stays pooled right after it (#156). */
	bool partial_pooled = false;
	for (size_t index = 0; index < FixtureGroupPoolSize(); index++) {
		const SpriteGroup *group = FixtureGetGroup(index);
		const auto *partial = FixtureAs<DeterministicSpriteGroup>(group);
		if (partial == nullptr || !partial->ranges.empty() || partial->adjusts.size() != 1 || partial->adjusts[0].variable != 0x0C || partial->adjusts[0].and_mask != 255) continue;
		const auto *cached = FixtureAs<CallbackResultSpriteGroup>(FixtureGetGroup(FixtureGroupIndex(group) + 1));
		partial_pooled |= cached != nullptr && cached->result == 4;
	}
	Require(partial_pooled, "action2-partial-pooled");
	const auto *graph = FixtureAs<DeterministicSpriteGroup>(FixtureEngineSprite(Engine::Get(id), CargoGRFFileProps::SG_DEFAULT));
	Require(graph != nullptr && std::ranges::any_of(graph->ranges, [](const auto &r) { return r.low == 21 && r.high == 32 && FixtureAs<DeterministicSpriteGroup>(r.result.group) != nullptr; }), "action2-file-graph");
	const auto &range = *std::ranges::find_if(graph->ranges, [](const auto &r) { return r.low == 21; });
	const auto *subroutine = FixtureAs<DeterministicSpriteGroup>(range.result.group);
	const auto *calculated = FixtureAs<DeterministicSpriteGroup>(subroutine->adjusts[0].subroutine);
	const auto *real = FixtureAs<RealSpriteGroup>(subroutine->ranges[0].result.group);
	const auto *random = FixtureAs<RandomizedSpriteGroup>(graph->ranges[1].result.group);
	Require(graph->size == DSG_SIZE_DWORD && subroutine->adjusts[0].divmod_val == 1 && calculated->size == DSG_SIZE_WORD && calculated->ranges.empty() && calculated->default_result.calculated_result && real != nullptr && real->loaded.size() == 2 && real->loading.size() == 1 && calculated->error_group == real->loading[0] && subroutine->default_result.group == real->loading[0] && graph->default_result.group == nullptr && random != nullptr && random->groups.size() == 3 && random->triggers == 2, "action2-normalized-graph");
	Require(Engine::Get(id)->DetermineCapacity(nullptr) == 55, "action2-file-capacity");
	IndustryGfx gfx = FixtureOverrideGetID(_industile_mngr, 0, file->grfid);
	Industry *context = *Industries().Iterate().begin();
	IndustryTileResolverObject tile_resolver(gfx, context->location.tile, context);
	const auto *layout = tile_resolver.Resolve<TileLayoutSpriteGroup>();
	Require(layout != nullptr && layout->dts.seq.size() == 1 && layout->dts.registers.size() == 2, "action2-layout-parsed");
	uint8_t stage = 3;
	auto processed = FixtureProcessRegisters(layout, tile_resolver, &stage);
	Require(stage == 0 && processed.GetLayout().GetSequence().size() == 1 && processed.GetLayout().ground.sprite == 1, "action2-layout-consumer");
	for (uint8_t variant = 0; variant < 3; variant++) {
		const auto *spec = GetIndustrySpec(FixtureOverrideGetID(_industry_mngr, variant, file->grfid));
		const auto *wrapper = FixtureAs<DeterministicSpriteGroup>(spec->grf_prop.GetSpriteGroup(true));
		const auto *production = FixtureAs<IndustryProductionSpriteGroup>(wrapper->ranges[0].result.group);
		Require(production != nullptr && production->version == variant && (variant != 0 || (production->subtract_input[0] == -2 && production->add_output[0] == 7)), "action2-production-parsed");
		if (reload) {
			bool found = false;
			for (const Industry *industry : Industries().Iterate()) found |= industry->type == FixtureOverrideGetID(_industry_mngr, variant, file->grfid) && industry->produced[0].waiting >= 7;
			Require(found, "action2-industry-reload");
		}
	}
	if (!reload) Require(GetGRFConfig(ID("MISS"))->status == GCS_NOT_FOUND, "missing");
	fmt::print(stderr, "LOADING state {} {} {} {} {}\n", id.base(), partial_id.base(), FixtureGetParam(*file, 3), broken->errors.front().nfo_line, broken->errors.front().param_value[0]);
	fmt::print(stderr, "LOADING {} true\n", reload ? "reload" : "complete");
}
static std::string HexOrDash(std::string_view text)
{
	return text.empty() ? "-" : Hex(text);
}
/** Actions 1, 5, 0A, 0B, 0C, 11 and 12: loaded features, sprites, sets, sounds, glyphs and errors, which saves omit. */
static void GrfSpriteActions(const char *phase)
{
	if (GetGRFConfig(ID("SP52")) == nullptr) return;
	fmt::print(stderr, "LOADING features {} {} {}\n", phase, to_underlying(_loaded_newgrf_features.shore), to_underlying(_loaded_newgrf_features.tram));
	auto sprite = [&](SpriteID id) {
		const SpriteFile *file = GetOriginFile(id);
		fmt::print(stderr, "LOADING sprite {} {} {} {}\n", phase, id, file == nullptr ? std::string{"-"} : file->GetSimplifiedFilename(), GetSpriteLocalID(id));
	};
	for (SpriteID id = SPR_SHORE_BASE; id < SPR_SHORE_BASE + SHORE_SPRITE_COUNT; id++) sprite(id);
	for (SpriteID id = 0; id < 6; id++) { sprite(SPR_TRAMWAY_DEPOT_WITH_TRACK + id); sprite(SPR_TRAMWAY_DEPOT_NO_TRACK + id); }
	for (SpriteID id = 0; id <= GetMaxSpriteID(); id++) {
		const SpriteFile *file = GetOriginFile(id);
		if (file != nullptr && file->GetSimplifiedFilename().starts_with("sprites-")) sprite(id);
	}
	for (uint8_t feature : {5, 6}) {
		const auto *result = FixtureAs<ResultSpriteGroup>(_water_feature[feature].group);
		Require(result != nullptr && _water_feature[feature].grffile == GetFileByGRFID(ID("SP52")), "sprite-set-binding");
		fmt::print(stderr, "LOADING sprite-set {} {} {} {}\n", phase, feature, result->sprite, result->num_sprites);
	}
	/* GetBadgeSprite over BZ52's badges, for an engine feature, another feature and the default,
	 * with no introduction date and with one on either side of the variational Action 2's. */
	if (GetGRFConfig(ID("BZ52")) != nullptr) {
		static constexpr int32_t BADGE_DATE = 700000;
		using Date = std::optional<TimerGameCalendar::Date>;
		for (const char *label : {"sprite/a", "sprite/b", "sprite/c", "sprite/d"}) {
			const Badge *badge = FixtureGetBadgeByLabel(label);
			Require(badge != nullptr, "badge-sprite-badge");
			for (GrfSpecFeature feature : {GSF_TRAINS, GSF_ROADVEHICLES, GSF_DEFAULT}) {
				for (Date date : {Date{}, Date{TimerGameCalendar::Date{BADGE_DATE - 1}}, Date{TimerGameCalendar::Date{BADGE_DATE}}}) {
					PalSpriteID ps = GetBadgeSprite(*badge, feature, date, 0x1234);
					fmt::print(stderr, "LOADING badge-sprite {} {} {} {} {} {}\n", phase, label, to_underlying(feature), date.has_value() ? date->base() : -1, ps.sprite, ps.pal);
				}
			}
		}
	}
	fmt::print(stderr, "LOADING sound {} count {}\n", phase, GetNumSounds());
	for (const char *id : {"SA52", "SB52"}) {
		const GRFFile *file = GetFileByGRFID(ID(id));
		Require(file != nullptr, "sound-file");
		fmt::print(stderr, "LOADING sound {} file {} {} {}\n", phase, id, file->sound_offset, file->num_sounds);
		for (uint i = 0; i < file->num_sounds; i++) {
			const SoundEntry *sound = GetSound(file->sound_offset + i);
			const auto *source = static_cast<const SpriteFile *>(sound->file);
			fmt::print(stderr, "LOADING sound {} entry {} {} {} {} {} {} {} {}\n", phase, id, i, sound->volume, sound->priority, source == nullptr ? std::string{"-"} : source->GetSimplifiedFilename(), sound->file_offset, to_underlying(sound->source), sound->grf_container_ver);
		}
	}
	SpriteFontCache normal(FS_NORMAL), small(FS_SMALL);
	for (char32_t key : {char32_t{0x2600}, char32_t{0x2601}, char32_t{0x2602}}) {
		fmt::print(stderr, "LOADING glyph {} {:X} {} {}\n", phase, static_cast<uint32_t>(key), normal.MapCharToGlyph(key), small.MapCharToGlyph(key));
	}
	for (const char *id : {"SP52", "ER52", "EF52", "EV52", "EL52", "SA52", "SB52", "XG52", "XE52", "XA52"}) {
		const GRFConfig *config = GetGRFConfig(ID(id));
		Require(config != nullptr, "error-config");
		fmt::print(stderr, "LOADING error {} config {} {} {} {}\n", phase, id, config->status, config->flags.Test(GRFConfigFlag::Unsafe), config->errors.size());
		for (const GRFError &error : config->errors) {
			fmt::print(stderr, "LOADING error {} entry {} {} {} {} {} {} {} {} {} {}\n", phase, id, error.nfo_line, error.severity, error.message, HexOrDash(FixtureView(error.custom_message)), HexOrDash(FixtureView(error.data)), error.param_value[0], error.param_value[1], error.severity == STR_NEWGRF_ERROR_MSG_FATAL, error.message == STR_NEWGRF_ERROR_READ_BOUNDS);
		}
	}
}
/** Action 0's dispatch: each file's status, error and features. */
static void ChangeInfoCases(const char *phase)
{
	struct Case { const char *id; GRFStatus status; StringID message; uint32_t param; uint32_t features; };
	static const Case cases[] = {
		{"A0U5", GCS_DISABLED, STR_NEWGRF_ERROR_UNKNOWN_PROPERTY, 0x7F, 1U << GSF_SHIPS},
		{"A0I5", GCS_DISABLED, STR_NEWGRF_ERROR_INVALID_ID, 0, 1U << GSF_AIRPORTS},
		{"A0E5", GCS_ACTIVATED, STR_NULL, 0, 1U << GSF_CANALS},
		{"A0S5", GCS_ACTIVATED, STR_NULL, 0, 1U << GSF_CANALS},
		{"A0C5", GCS_ACTIVATED, STR_NULL, 0, 0},
		{"A0N5", GCS_ACTIVATED, STR_NULL, 0, 1U << GSF_CANALS},
		{"A0B5", GCS_DISABLED, STR_NEWGRF_ERROR_READ_BOUNDS, 0, 1U << GSF_CANALS},
	};
	for (const Case &expected : cases) {
		const GRFConfig *config = GetGRFConfig(ID(expected.id));
		const GRFFile *file = GetFileByGRFID(ID(expected.id));
		Require(config != nullptr && file != nullptr && config->errors.size() == (expected.message == STR_NULL ? 0U : 1U), fmt::format("change-info-{}-errors", expected.id).c_str());
		StringID message = config->errors.empty() ? STR_NULL : config->errors.front().message;
		uint32_t param = config->errors.empty() ? 0 : config->errors.front().param_value[1];
		fmt::print(stderr, "LOADING change-info {} {} {} {} {:X} {:X}\n", phase, expected.id, config->status, message, param, file->grf_features.base());
		Require(config->status == expected.status && message == expected.message && param == expected.param && file->grf_features.base() == expected.features, fmt::format("change-info-{}", expected.id).c_str());
	}
}
/** The Action 0 fixture files, in loading order. */
static const std::array<const char *, 26> ACT0_FILES = {
	"act0-badges", "act0-badge-undefined", "act0-badge-unknown", "act0-badge-last", "act0-badge-truncated", "act0-badge-table-start",
	"act0-bridges", "act0-bridge-last", "act0-bridge-truncated",
	"act0-canals", "act0-canal-last", "act0-canal-truncated",
	"act0-cargo", "act0-cargo-table", "act0-cargo-last", "act0-cargo-truncated",
	"act0-override-target", "act0-global", "act0-global-table-start", "act0-global-truncated",
	"act0-objects", "act0-object-unknown", "act0-object-last",
	"act0-sound-none", "act0-sound-last", "act0-sound-truncated",
};
static const std::array<const char *, 26> ACT0_IDS = {
	"A0BD", "A0BU", "A0BK", "A0BL", "A0BT", "A0BW", "A0BR", "A0BX", "A0BY", "A0CA", "A0CL", "A0CT", "A0CR",
	"A0CB", "A0CX", "A0CZ", "A0OT", "A0GL", "A0GS", "A0GT", "A0OJ", "A0OU", "A0OL", "A0SN", "A0SL", "A0ST",
};
template <typename R>
static std::string BadgeIDs(const R &badges)
{
	std::string result = "[";
	for (BadgeID badge : badges) result += fmt::format(" {}", badge.base());
	return result + " ]";
}
template <typename R>
static std::string Labels(const R &labels)
{
	using T = typename R::value_type;
	std::string result = "[";
	for (const T &label : labels) {
		if constexpr (std::is_integral_v<T>) {
			result += fmt::format(" {:08X}", label);
		} else {
			result += fmt::format(" {:08X}", label.base());
		}
	}
	return result + " ]";
}
/** FinalisePriceBaseMultipliers' fixture files (newgrf_loading.py's PRICE_FILES), in loading order, and their GRF IDs. */
static const std::array<const char *, 22> PRICE_FILES = {
	"price-1-target", "price-1-source", "price-2-source", "price-2-target", "price-3-orphan", "price-3-self",
	"price-4-a", "price-4-b", "price-4-c", "price-4-d", "price-4-e", "price-4-f",
	"price-5-a", "price-5-b", "price-5-c", "price-5-g", "price-5-h", "price-5-j",
	"price-6-v7", "price-6-v8", "price-7-global", "price-none",
};
static const std::array<const char *, 22> PRICE_IDS = {
	"PT11", "PS11", "PS22", "PT22", "PS33", "PF33", "P4A4", "P4B4", "P4C4", "P4D4", "P4E4", "P4F4",
	"P5A5", "P5B5", "P5C5", "P5G5", "P5H5", "P5J5", "P6V7", "P6V8", "P7G7", "PZN0",
};
/** Each price file's features and multipliers, every price, and the constructor's defaults of a file that sets nothing. */
static void PriceRecords(const char *phase)
{
	for (const char *id : PRICE_IDS) {
		const GRFFile *file = GetFileByGRFID(ID(id));
		Require(file != nullptr, "price-file");
		std::string multipliers;
		for (int8_t multiplier : file->price_base_multipliers) multipliers += fmt::format(" {}", multiplier);
		fmt::print(stderr, "LOADING price {} file {} {:X}{}\n", phase, id, file->grf_features.base(), multipliers);
	}
	std::string prices;
	for (Price p = PR_BEGIN; p < PR_END; p++) prices += fmt::format(" {}", static_cast<int64_t>(_price[p]));
	fmt::print(stderr, "LOADING price {} prices{}\n", phase, prices);
	const GRFFile *none = GetFileByGRFID(ID("PZN0"));
	std::string maps;
	for (RailType rt : none->railtype_map) maps += fmt::format(" {}", to_underlying(rt));
	maps += " |";
	for (RoadType rt : none->roadtype_map) maps += fmt::format(" {}", to_underlying(rt));
	maps += " |";
	for (RoadType rt : none->tramtype_map) maps += fmt::format(" {}", to_underlying(rt));
	fmt::print(stderr, "LOADING price {} defaults {} {}{}\n", phase, none->traininfo_vehicle_pitch, none->traininfo_vehicle_width, maps);
}
/** Every bridge specification: the defaults, and what Action 0 changes in them until ResetBridges. */
static void BridgeRecords(const char *phase)
{
	for (uint i = 0; i < MAX_BRIDGES; i++) {
		const BridgeSpec &b = _bridge[i];
		std::string pillars;
		for (const auto &piece : b.pillar_flags) pillars += fmt::format(" {}/{}", piece[AXIS_X].base(), piece[AXIS_Y].base());
		std::string tables;
		for (const auto &piece : b.sprite_table) {
			uint64_t digest = piece.size();
			for (const PalSpriteID &sprite : piece) digest = digest * 1000003 + sprite.sprite * 65537 + sprite.pal;
			tables += fmt::format(" {}:{:X}", piece.size(), digest);
		}
		fmt::print(stderr, "LOADING act0 {} bridge {} {} {} {} {} {} {} {} {} {} {} gui {} {} pillars{} tables{}\n", phase, i, b.avail_year, b.min_length, b.max_length, b.price, b.speed, b.material, b.transport_name[0], b.transport_name[1], b.flags, b.ctrl_flags.base(), b.sprite, b.pal, pillars, tables);
	}
}
/** Action 0's records, which saves omit or which outlive a disabled file: each file's status and error, its own tables, and the bridges, cargoes, currencies, objects, badges and sounds the fixtures write. */
static void Action0Records(const char *phase)
{
	for (const char *id : ACT0_IDS) {
		const GRFConfig *config = GetGRFConfig(ID(id));
		const GRFFile *file = GetFileByGRFID(ID(id));
		Require(config != nullptr && file != nullptr, "act0-file");
		const GRFError *error = config->errors.empty() ? nullptr : &config->errors.front();
		fmt::print(stderr, "LOADING act0 {} config {} {} {} {} {:X}\n", phase, id, config->status, config->errors.size(), error == nullptr ? STR_NULL : error->message, error == nullptr ? 0 : error->param_value[1]);
		std::string canals;
		for (const CanalProperties &cp : file->canal_local_properties) canals += fmt::format(" {}:{}", cp.callback_mask.base(), cp.flags);
		std::string languages;
		for (uint8_t lang = 0; lang < MAX_LANG; lang++) {
			const LanguageMap *lm = FixtureLanguageMap(*file, lang);
			if (lm == nullptr) continue;
			languages += fmt::format(" {}:{}", lang, lm->plural_form);
			for (const auto &map : lm->gender_map) languages += fmt::format(" g{}/{}", map.newgrf_id, map.openttd_id);
			for (const auto &map : lm->case_map) languages += fmt::format(" c{}/{}", map.newgrf_id, map.openttd_id);
		}
		std::string badge_map;
		for (uint16_t tag = 0; tag < 8; tag++) {
			auto badge = FixtureBadgeMap(*file, tag);
			if (badge.has_value()) badge_map += fmt::format(" {}:{}", tag, badge->base());
		}
		fmt::print(stderr, "LOADING act0 {} file {} {} {} {} {} {} {} {} {} {} canals{} languages{} badges{}\n", phase, id, file->price_base_multipliers[70], BadgeIDs(file->badge_list), Labels(file->cargo_list), file->cargo_list_is_fallback, Labels(file->railtype_list), Labels(file->roadtype_list), Labels(file->tramtype_list), file->sound_offset, file->num_sounds, canals, languages, badge_map);
	}
	BridgeRecords(phase);
	for (uint i = 58; i < NUM_CARGO; i++) {
		const CargoSpec *cs = CargoSpec::Get(i);
		fmt::print(stderr, "LOADING act0 {} cargo {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {:08X} {} {} {} {} {} {} {} {}\n", phase, i, cs->bitnum, cs->name, cs->name_single, cs->units_volume, cs->quantifier, cs->abbrev, cs->sprite, cs->weight, cs->transit_periods[0], cs->transit_periods[1], cs->initial_payment, cs->rating_colour.p, cs->legend_colour.p, cs->is_freight, cs->classes.base(), cs->label.base(), cs->town_acceptance_effect, cs->callback_mask.base(), cs->multiplier, cs->town_production_effect, cs->town_production_multiplier, cs->grffile == nullptr ? 0 : cs->grffile->grfid, HasBit(_cargo_mask, i), cs->IsValid());
	}
	for (uint i : {12, 20}) {
		const CurrencySpec &c = _currency_specs[i];
		fmt::print(stderr, "LOADING act0 {} currency {} {} {} {} {} {} {} {} {}\n", phase, i, c.rate, HexOrDash(FixtureView(c.separator)), c.to_euro, HexOrDash(FixtureView(c.prefix)), HexOrDash(FixtureView(c.suffix)), HexOrDash(FixtureView(c.code)), c.symbol_pos, c.name);
	}
	for (uint16_t local = 0; local < 2; local++) {
		const ObjectSpec *spec = nullptr;
		for (ObjectType type = 0; type < NUM_OBJECTS; type++) {
			const ObjectSpec *candidate = GetObjectSpec(type);
			if (candidate->grf_prop.grfid == ID("A0OJ") && candidate->grf_prop.local_id == local && candidate->grf_prop.HasGrfFile()) spec = candidate;
		}
		Require(spec != nullptr, "act0-object-published");
		fmt::print(stderr, "LOADING act0 {} object {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n", phase, local, ObjectClass::Get(spec->class_index)->global_id, ObjectClass::Get(spec->class_index)->name, spec->name, spec->climate.base(), spec->size, spec->build_cost_multiplier, spec->clear_cost_multiplier, spec->introduction_date, spec->end_of_life_date, spec->flags.base(), spec->animation.frames, to_underlying(spec->animation.status), spec->animation.speed, spec->animation.triggers.base(), spec->callback_mask.base(), spec->height, spec->views, spec->generate_amount, BadgeIDs(spec->badges), FixtureHas2CC());
	}
	for (const char *label : {"t/a", "t/b", "t/c", "t/d", "t/e"}) {
		const Badge *badge = FixtureGetBadgeByLabel(label);
		fmt::print(stderr, "LOADING act0 {} badge {} {} {} {}\n", phase, label, badge == nullptr ? -1 : static_cast<int>(badge->index.base()), badge == nullptr ? 0 : badge->flags.base(), badge == nullptr ? 0 : badge->features.base());
	}
	/* Every badge in GetBadges() order, after FinaliseBadges: label, index, class index, flags,
	 * features, whether it has a name, and its sprite information's GRF ID and local ID; then
	 * the class badges in class order. */
	for (const Badge &badge : GetBadges()) {
		fmt::print(stderr, "LOADING badge-table {} {} {} {} {} {} {} {:08X} {}\n", phase, FixtureBadgeLabel(badge), badge.index.base(), badge.class_index.base(), badge.flags.base(), badge.features.base(), badge.name != STR_NULL, badge.grf_prop.grfid, badge.grf_prop.local_id);
	}
	std::string classes;
	for (BadgeID index : GetClassBadges()) classes += fmt::format(" {}", index.base());
	fmt::print(stderr, "LOADING badge-classes {}{}\n", phase, classes);
	/* FinaliseBadges over the bindings files: the badges of each C++ spec of BD52, which has
	 * a file badge, and its train engine 0, and of BN52, which has none; then BD52's file
	 * badge. */
	if (GetGRFConfig(ID("BD52")) != nullptr) {
		for (const char *id : {"BD52", "BN52"}) {
			const GRFFile *file = GetFileByGRFID(ID(id));
			Require(file != nullptr, "badge-spec-file");
			auto print = [&](const char *kind, const auto &specs) {
				for (size_t i = 0; i < std::size(specs); i++) {
					if (specs[i] != nullptr) fmt::print(stderr, "LOADING badge-spec {} {} {} {} {}\n", phase, id, kind, i, BadgeIDs(specs[i]->badges));
				}
			};
			print("station", file->stations);
			print("roadstop", file->roadstops);
			/* The file's object, airport and airport tile specs are published, and their vectors emptied, after loading. */
			for (ObjectType type = 0; type < NUM_OBJECTS; type++) {
				const ObjectSpec *spec = GetObjectSpec(type);
				if (spec->grf_prop.grfid == file->grfid && spec->grf_prop.local_id == 0 && spec->grf_prop.HasGrfFile()) fmt::print(stderr, "LOADING badge-spec {} {} object 0 {}\n", phase, id, BadgeIDs(spec->badges));
			}
			if (std::string_view{id} == "BD52") {
				fmt::print(stderr, "LOADING badge-spec {} {} airport 0 {}\n", phase, id, BadgeIDs(GetAirportSpec(static_cast<uint8_t>(FixtureOverrideGetID(_airport_mngr, 0, file->grfid)))->badges));
				fmt::print(stderr, "LOADING badge-spec {} {} airtile 0 {}\n", phase, id, BadgeIDs(GetAirportTileSpec(FixtureOverrideGetID(_airporttile_mngr, 0, file->grfid))->badges));
				const Engine *engine = Engine::Get(GetNewEngineID(file, VEH_TRAIN, 0));
				fmt::print(stderr, "LOADING badge-spec {} {} engine 0 {}\n", phase, id, BadgeIDs(EngineBindings(engine).badges));
			}
		}
		const Badge *file_badge = FixtureGetBadgeByLabel("newgrf/42443532");
		Require(file_badge != nullptr, "badge-file");
		fmt::print(stderr, "LOADING badge-file {} {} {}\n", phase, file_badge->index.base(), file_badge->features.base());
	}
	/* A file that defines no object leaves its multiplier of an object price to every file. */
	fmt::print(stderr, "LOADING act0 {} price {}\n", phase, static_cast<int64_t>(_price[static_cast<Price>(PR_END - 1)]));
	/* A0CA's canal features 2 and 3, published by FinaliseCanals. */
	for (uint i : {2, 3}) {
		const WaterFeature &feature = _water_feature[i];
		fmt::print(stderr, "LOADING act0 {} water {} {:08X} {} {}\n", phase, i, feature.grffile == nullptr ? 0 : feature.grffile->grfid, feature.callback_mask.base(), feature.flags);
	}
	/* A0ST's two sounds after its truncated read disabled it. */
	const GRFFile *truncated = GetFileByGRFID(ID("A0ST"));
	for (uint i = 0; i < truncated->num_sounds; i++) {
		const SoundEntry *entry = GetSound(truncated->sound_offset + i);
		fmt::print(stderr, "LOADING act0 {} sound-entry {} {} {}\n", phase, i, entry->volume, entry->priority);
	}
	const SoundEntry *original = GetSound(5);
	fmt::print(stderr, "LOADING act0 {} sound 5 {} {} {} {} {}\n", phase, original->volume, original->priority, original->file_offset, to_underlying(original->source), original->grf_container_ver);
}
/** The skip bodies' reads past the end in the safety scan of static files that are not loaded. */
static void BoundsScans(std::string_view folder)
{
	for (const char *name : {"bounds-act1", "bounds-act5", "bounds-acta", "bounds-act11", "bounds-act12"}) {
		auto owned = FixtureMakeGRFConfig(fmt::format("{}/{}.grf", folder, name));
		GRFConfig &config = *owned;
		bool filled = FillGRFDetails(config, true, NO_DIRECTORY);
		fmt::print(stderr, "LOADING bounds {} {} {} {} {} {}\n", name, filled, config.status, config.flags.Test(GRFConfigFlag::Unsafe), config.errors.size(), !config.errors.empty() && config.errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS);
	}
}
/** The base set's own shore and tram replacement, before any fixture loads. */
static void BaseSetShore()
{
	ClearGRFConfigList(_grfconfig);
	ReloadNewGRFData();
	fmt::print(stderr, "LOADING features base {} {}\n", to_underlying(_loaded_newgrf_features.shore), to_underlying(_loaded_newgrf_features.tram));
	for (SpriteID id = SPR_SHORE_BASE; id < SPR_SHORE_BASE + SHORE_SPRITE_COUNT; id++) {
		const SpriteFile *file = GetOriginFile(id);
		fmt::print(stderr, "LOADING sprite base {} {} {}\n", id, file == nullptr ? std::string{"-"} : file->GetSimplifiedFilename(), GetSpriteLocalID(id));
	}
}
/** SafeChangeInfo through the static scan of three files that are not loaded. */
static void SafetyScans(std::string_view folder)
{
	for (auto [name, safe] : {std::pair{"safety-bridge", true}, std::pair{"safety-source", false}, std::pair{"safety-property", false}, std::pair{"sounds-a", false}}) {
		auto owned = FixtureMakeGRFConfig(fmt::format("{}/{}.grf", folder, name));
		GRFConfig &config = *owned;
		bool filled = FillGRFDetails(config, true, NO_DIRECTORY);
		bool unsafe = config.flags.Test(GRFConfigFlag::Unsafe);
		fmt::print(stderr, "LOADING safety {} {} {}\n", name, filled, unsafe);
		Require(filled == safe && unsafe != safe, fmt::format("safety-scan-{}", name).c_str());
	}
}
/** Every text of a list, in order, with its language: what saves omit of Action 8 and 0x14. */
static std::string GrfTexts(const GRFTextList *list)
{
	if (list == nullptr) return "-";
	std::string out = "=";
	for (const GRFText &text : *list) format_append(out, "{:02X}:{},", text.langid, Hex(FixtureView(text.text)));
	return out;
}
/** Action 0x14's static information files, each scanned as the file scan does. */
static constexpr std::array<const char *, 8> INFO_FILES{"info-a", "info-b", "info-c", "info-para", "info-stop", "info-cut", "info-npar", "info-mask"};
/** Action 0x14's writes, which saves omit: the config's members, texts and parameter information after FillGRFDetails, and the parameters SetParameterDefaults gives. */
static void StaticInfo(std::string_view folder)
{
	for (const char *name : INFO_FILES) {
		auto owned = FixtureMakeGRFConfig(fmt::format("{}/{}.grf", folder, name));
		GRFConfig &c = *owned;
		bool filled = FillGRFDetails(c, false, NO_DIRECTORY);
		auto desc = FixtureDescription(c);
		auto url = FixtureURL(c);
		fmt::print(stderr, "LOADING info {} {} {:08X} {} {} {} {:02X} {} {} {} {} {} {}\n", name, filled, std::byteswap(c.ident.grfid), c.status, c.version, c.min_loadable_version, c.palette, c.num_valid_params, c.has_param_defaults, c.errors.size(), Hex(FixtureName(c)), desc.has_value() ? Hex(*desc) : "-", url.has_value() ? Hex(*url) : "-");
		fmt::print(stderr, "LOADING info-text {} {} {} {}\n", name, GrfTexts(FixtureTextList(c.name)), GrfTexts(FixtureTextList(c.info)), GrfTexts(FixtureTextList(c.url)));
		for (size_t i = 0; i < c.param_info.size(); i++) {
			const GRFParameterInfo *info = FixtureParamInfo(c, i);
			if (info == nullptr) {
				fmt::print(stderr, "LOADING info-param {} {} absent\n", name, i);
				continue;
			}
			std::string names;
			for (const auto &value_name : info->value_names) format_append(names, "{}{};", value_name.first, GrfTexts(&value_name.second));
			fmt::print(stderr, "LOADING info-param {} {} {} {} {} {} {} {} {} {} {} {} {}\n", name, i, info->min_value, info->max_value, info->def_value, static_cast<int>(info->type), info->param_nr, info->first_bit, info->num_bit, info->complete_labels, GrfTexts(&info->name), GrfTexts(&info->desc), names);
		}
		FixtureSetParameterDefaults(c);
		std::string params;
		for (uint32_t value : c.param) format_append(params, "{},", value);
		fmt::print(stderr, "LOADING info-defaults {} {}\n", name, params);
	}
}
/** The scanned and the current configs in order, which show the scan's duplicate test and sort, the MD5 sums and the configs a load or reload keeps. */
static void ConfigLists(const char *phase)
{
	for (size_t i = 0; i < _all_grfs.size(); i++) {
		const GRFConfig *c = &*_all_grfs[i];
		fmt::print(stderr, "LOADING all-grfs {} {} {:08X} {} {} {} {:02X}\n", phase, i, std::byteswap(c->ident.grfid), FormatArrayAsHex(c->ident.md5sum), FixtureView(c->filename), c->version, c->flags.base());
	}
	for (size_t i = 0; i < _grfconfig.size(); i++) {
		const GRFConfig *c = &*_grfconfig[i];
		std::string params;
		for (uint32_t value : c->param) format_append(params, "{},", value);
		fmt::print(stderr, "LOADING grfconfig {} {} {:08X} {} {} {} {} {:02X} {} {}\n", phase, i, std::byteswap(c->ident.grfid), FixtureView(c->filename), FormatArrayAsHex(c->ident.md5sum), FormatArrayAsHex(c->original_md5sum), c->version, c->flags.base(), c->status, params);
	}
}
static void Action2Consumers()
{
	const GRFFile *file = GetFileByGRFID(ID("R471"));
	AutoRestoreBackup company(_current_company, CompanyID(0));
	const StationSpec *station = &*file->stations[0];
	Require(GetStationCallback(CBID_STATION_AVAILABILITY, 0, 0, station, nullptr, INVALID_TILE) == 1, "action2-station-availability");
	bool station_built = false;
	for (uint32_t n = 1; n < Map::Size() && !station_built; ++n) {
		TileIndex tile(n);
		if (!IsTileType(tile, MP_CLEAR) || GetTileSlope(tile) != SLOPE_FLAT || TileHeight(tile) == 0) continue;
		auto cost = Command<CMD_BUILD_RAIL_STATION>::Do({DoCommandFlag::Execute, DoCommandFlag::Auto}, tile, RAILTYPE_RAIL, AXIS_X, 1, 1, station->class_index, station->index, NEW_STATION, true);
		station_built = cost.Succeeded();
	}
	Require(station_built, "action2-station-command");
	AutoRestoreBackup founder(_current_company, OWNER_DEITY);
	AutoRestoreBackup multiple(_settings_game.economy.multiple_industry_per_town, true);
	for (uint8_t variant = 0; variant < 3; variant++) {
		IndustryType type = FixtureOverrideGetID(_industry_mngr, variant, file->grfid);
		bool built = false;
		for (uint32_t n = 1; n < Map::Size() && !built; n += 17) {
			TileIndex tile(n);
			if (!IsTileType(tile, MP_CLEAR) || GetTileSlope(tile) != SLOPE_FLAT || TileHeight(tile) == 0) continue;
			auto cost = Command<CMD_BUILD_INDUSTRY>::Do(DoCommandFlag::Execute, tile, type, 0, true, 485 + variant);
			if (!cost.Succeeded()) continue;
			for (Industry *industry : Industries().Iterate()) {
				if (industry->type != type) continue;
				auto before = industry->produced[0].waiting;
				IndustryProductionCallback(industry, 1);
				Require(industry->produced[0].waiting == before + 7, fmt::format("action2-production-v{}", variant).c_str());
				fmt::print(stderr, "LOADING production {} {} {} {}\n", variant, type, industry->produced[0].waiting, industry->random);
				built = true;
				break;
			}
		}
		Require(built, "action2-industry-command");
	}
}
static uint8_t SeasonalHighest()
{
#ifdef WITH_RUST
	return openttd_test_snow_line_highest(&GetRustSharedServices());
#else
	return HighestSnowLine();
#endif
}
static void SeasonalSnow(const char *phase, bool loaded)
{
	AutoRestoreBackup date(TimerGameCalendar::date, TimerGameCalendar::date);
	auto *file = GetFileByGRFID(ID("SN17"));
	Require(IsSnowLineSet() == loaded, "seasonal-state");
	for (int year : {1999, 2000, 2001, 2100}) {
		auto first = TimerGameCalendar::ConvertYMDToDate(TimerGameCalendar::Year{year}, 0, 1);
		auto end = TimerGameCalendar::ConvertYMDToDate(TimerGameCalendar::Year{year + 1}, 0, 1);
		for (auto date = first; date < end; ++date) {
			TimerGameCalendar::date = date;
			auto ymd = TimerGameCalendar::ConvertDateToYMD(date);
			fmt::print(stderr, "LOADING snow {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n", phase, year, ymd.month, ymd.day, IsSnowLineSet(), GetSnowLine(), SeasonalHighest(), LowestSnowLine(), file == nullptr ? 0 : file->grf_version, _settings_game.construction.map_height_limit, _settings_game.game_creation.snow_line_height, _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
		}
	}
}
/**
 * A live sample through the sound pool's growth and through property 0A's copy of an entry, which no scenario loads: a
 * std::vector moves it and SoundEntry's assignment shares it. The caller keeps the returned owner past the pool's clear.
 */
static std::shared_ptr<std::vector<std::byte>> SoundPoolSample()
{
	GRFFile *file = GetFileByGRFID(ID("SA52"));
	Require(file != nullptr, "sound-pool-file");
	const SoundID id = file->sound_offset + 1;
	const std::vector<std::byte> bytes{std::byte{0x12}, std::byte{0x34}, std::byte{0x56}};
	auto sample = std::make_shared<std::vector<std::byte>>(bytes);
	const SoundEntry *before = GetSound(id);
	GetSound(id)->data = sample;
	AllocateSound(GetNumSounds() * 4);
	Require(GetSound(id) != before && GetSound(id)->data == sample && *sample == bytes && sample.use_count() == 2, "sound-pool-growth");
	AutoRestoreBackup current(_cur_gps.grffile, file);
	const uint8_t target = 5;
	auto result = ChangeInfoFixture<GSF_SOUNDFX>(GLS_ACTIVATION, 74, 75, 0x0A, {&target, 1});
	Require(result.result == CIR_SUCCESS && GetSound(target)->data == sample && sample.use_count() == 3, "sound-pool-assign");
	return sample;
}
static bool LoadingScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	if (args[1] == "inspect") {
		/* Interactive RNG is unsaved; observe it from a deterministic reload command seed. */
		_interactive_random.SetSeed(0x61700001);
		if (GetGRFConfig(ID("TX52")) != nullptr) { Require(ReadLanguagePack(GetLanguage(7)), "text-language-pack"); ReloadNewGRFData(); }
		ConfigLists("inspect"); Inspect(true); GrfTownStyles("inspect", false); GrfStrings("inspect"); GrfBindings("inspect"); GrfPool("inspect"); GrfSpriteActions("inspect"); Action0Records("inspect"); PriceRecords("inspect"); SeasonalSnow("inspect", true); return true;
	}
	if (args.size() < 3) return false;
	ConfigLists("start");
	BaseSetShore();
	SetRandomSeed(0x47100001);
	ClearGRFConfigList(_grfconfig);
	bool strings = std::filesystem::exists(std::filesystem::path(args[2]) / "text-modern.grf");
	if (strings) Require(ReadLanguagePack(GetLanguage(7)), "text-language-pack");
	std::vector<const char *> files{"main", "graph-broken", "broken", "victim", "fatal", "before", "after", "names-a", "names-bad", "names-b", "names-short", "snow", "snow-duplicate", "change-unknown", "change-invalid-id", "change-past-end", "change-signals", "change-cargo", "change-short", "change-bounds"};
	if (strings) files.insert(files.end(), {"translation-before", "text-modern", "text-old", "text-translate", "text-translate7", "translation-bounds"});
	if (strings) { files.insert(files.begin(), "bindings-empty"); files.insert(files.end(), {"bindings-main", "bindings-no-file-badge", "bindings-partial-ids", "bindings-after-ids", "bindings-partial-group", "bindings-after-group", "bindings-generic-a", "bindings-generic-b"}); }
	bool fallback = std::filesystem::exists(std::filesystem::path(args[2]) / "sprites-fallback.grf");
	files.insert(files.end(), {fallback ? "sprites-fallback" : "sprites-precedence", "errors", "error-fatal", "error-fatal-valid", "error-fatal-late", "sounds-a", "sounds-b", "bounds-graphics", "bounds-error", "bounds-sound", "badge-sprites"});
	files.insert(files.end(), ACT0_FILES.begin(), ACT0_FILES.end());
	files.insert(files.end(), PRICE_FILES.begin(), PRICE_FILES.end());
	if (std::filesystem::exists(std::filesystem::path(args[2]) / "compat-same.grf")) files.insert(files.end(), {"compat-same", "compat-new", "compat-minv", "compat-gone"});
	for (const char *name : files) {
		auto c = FixtureMakeGRFConfig(std::string(args[2]) + "/" + name + ".grf");
		Require(FillGRFDetails(*c, false, NO_DIRECTORY), "file-scan");
		c->flags.Reset(GRFConfigFlag::InitOnly);
		FixtureAppend(_grfconfig, std::move(c));
	}
	auto missing = FixtureMakeGRFConfig(std::string(args[2]) + "/absent.grf");
	missing->ident.grfid = ID("MISS");
	FixtureAppend(_grfconfig, std::move(missing));
	/* The non-static source of a safety scan is a config of the list. */
	SafetyScans(args[2]);
	BoundsScans(args[2]);
	StaticInfo(args[2]);
	_settings_game.vehicle.dynamic_engines = false;
	ReloadNewGRFData();
	if (strings) Require(GetGRFConfig(ID("BE52"))->status == GCS_ACTIVATED, "binding-empty-predecessor");
	SeasonalSnow("first", true);
	ResetNewGRFData();
	SeasonalSnow("reset", false);
	BridgeRecords("reset");
	ReloadNewGRFData();
	SeasonalSnow("reconstructed", true);
	Inspect(false);
	ConfigLists("first");
	ChangeInfoCases("first");
	GrfTownStyles("first", true);
	GrfStrings("first");
	GrfBindings("first");
	GrfPool("first");
	GrfSpriteActions("first");
	Action0Records("first");
	PriceRecords("first");
	auto sample = SoundPoolSample();
	ReloadNewGRFData();
	Require(sample.use_count() == 1, "sound-pool-clear");
	Inspect(false);
	ConfigLists("reload");
	ChangeInfoCases("reload");
	GrfTownStyles("reload", true);
	GrfStrings("reload");
	GrfBindings("reload");
	GrfPool("reload");
	GrfSpriteActions("reload");
	Action0Records("reload");
	PriceRecords("reload");
	SeasonalSnow("reload", true);
	GrfTownNameTowns();
	EngineID id = GetNewEngineID(GetFileByGRFID(ID("R471")), VEH_ROAD, 0);
	bool built = false;
	for (const Depot *depot : FixtureDepots()) {
		if (GetDepotVehicleType(depot->xy) != VEH_ROAD) continue;
		AutoRestoreBackup company(_current_company, GetTileOwner(depot->xy));
		auto [cost, vehicle, capacity, mail, cargo] = Command<CMD_BUILD_VEHICLE>::Do(DoCommandFlag::Execute, depot->xy, id, false, INVALID_CARGO, INVALID_CLIENT_ID);
		if (!cost.Succeeded()) continue;
		fmt::print(stderr, "LOADING build {} {} {}\n", cost.Succeeded(), vehicle.base(), capacity);
		Require(capacity == 55 && FIXTURE_FIELD(Vehicle::Get(vehicle), cargo_cap) == 55, "action2-build-capacity");
		auto [refit, refit_capacity, refit_mail, refit_cargos] = Command<CMD_REFIT_VEHICLE>::Do(DoCommandFlag::Execute, vehicle, FIXTURE_FIELD(Vehicle::Get(vehicle), cargo_type), 1, false, true, 1);
		Require(refit.Succeeded() && refit_capacity == 55, "action2-refit-capacity");
		TriggerVehicleRandomisation(Vehicle::Get(vehicle), VehicleRandomTrigger::Depot);
		Require(!FIXTURE_GET(Vehicle::Get(vehicle), WaitingRandomTriggers, waiting_random_triggers).Test(VehicleRandomTrigger::Depot), "action2-random-trigger");
		fmt::print(stderr, "LOADING randomized {} {} {} {}\n", FIXTURE_FIELD(Vehicle::Get(vehicle), random_bits), FIXTURE_GET(Vehicle::Get(vehicle), WaitingRandomTriggers, waiting_random_triggers).base(), _random.state[0], _random.state[1]);
		built = true;
		break;
	}
	Require(built, "usable-definition");
	Action2Consumers();
	fmt::print(stderr, "LOADING rng {} {} {} {}\n", _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
	FixtureEraseGRFConfigs(_grfconfig, [](const GRFConfig *c) { return c->status == GCS_NOT_FOUND; });
	if (args.size() > 3) Require(SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, "save");
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("loading_scenario", LoadingScenario);
}
