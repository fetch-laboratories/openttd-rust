/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file towns-console.cpp Identical founding/house commands and otherwise unreachable name/cancellation inputs. */
#include "stdafx.h"
#ifdef WITH_RUST
#include "tests/station_spatial_fixture.hpp"
#endif
#include "console_internal.h"
#include "company_base.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "core/random_func.hpp"
#include "town.h"
#include "vehicle-record-fixture.hpp"
#include "fios.h"
#include "heightmap.h"
#include <fstream>
#include "town_cmd.h"
#include "townname_func.h"
#include "house.h"
#include "command-fixture.hpp"
#include "house-spec-fixture.hpp"
#include "override-manager-fixture.hpp"
#include "sprite-group-fixture.hpp"
#include "tile_cmd.h"
#include "genworld.h"
#include "strings_func.h"
#include "error.h"
#include "table/strings.h"
#include "saveload/saveload.h"
#include "command_func.h"
#include "landscape_cmd.h"
#include "terraform_cmd.h"
#include "economy_func.h"
#include "town_map.h"
#include "newgrf_spritegroup.h"
#include "newgrf_house.h"
#include "newgrf_cargo.h"
#include "newgrf_config.h"
#include "newgrf_badge.h"
#include "animated_tile_func.h"
#include "station_base.h"
#include "station_kdtree.h"
#include "waypoint_base.h"
#include "depot-sign-fixture.hpp"
#include "object.h"
#include "object_base.h"
#include "object-spec-fixture.hpp"
#include "cargo-pool-fixture.hpp"
#include "clear_map.h"
#include "bridge_map.h"
#include "industry_cmd.h"
#include "industry-pool-fixture.hpp"
#include "subsidy_base.h"
#include "newgrf_storage.h"
#include "industry_map.h"
#include "water_map.h"
#include "road_map.h"
#include "road_cmd.h"
#include "road.h"
#include "object_map.h"
#include "tunnelbridge_cmd.h"
#include <map>
#include <set>
extern Company *DoStartupNewCompany(bool, CompanyID);
extern bool _ignore_industry_restrictions;
void BuildOilRig(TileIndex);
static void Cost(const char *label, const CommandCost &cost, Money money = 0, TownID id = TownID::Invalid())
{
	fmt::print(stderr, "TOWN cost {} {} {} {} {} {}\n", label, cost.Succeeded(), cost.GetCost(), cost.GetErrorMessage(), money, id.base());
}
static void Cost(const char *label, const std::tuple<CommandCost, Money, TownID> &result) { const auto &[cost, money, id] = result; Cost(label, cost, money, id); }

/** Move every corner in [x0, x1] x [y0, y1] to height through the original terraform command, so neighbouring slopes stay valid. */
static void LevelCorners(uint x0, uint x1, uint y0, uint y1, uint height, const char *label)
{
	for (uint y = y0; y <= y1; ++y) for (uint x = x0; x <= x1; ++x) {
		TileIndex corner = TileXY(x, y);
		while (TileHeight(corner) != height) {
			CommandCost cost = std::get<0>(Command<CMD_TERRAFORM_LAND>::Do(DoCommandFlag::Execute, corner, SLOPE_N, TileHeight(corner) < height));
			if (cost.Failed()) { Cost(label, cost); std::abort(); }
		}
	}
}
/* Observe the real presentation request, then forward it unchanged. The null
 * driver cannot establish rendered errors. */
static int town_data_errors = -1;
extern "C" void __real__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(EncodedString &&, EncodedString &&, WarningLevel, int, int, EncodedString &&, CompanyID);
extern "C" void __wrap__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(EncodedString &&summary, EncodedString &&detail, WarningLevel level, int x, int y, EncodedString &&extra, CompanyID company)
{
	if (town_data_errors >= 0) {
		++town_data_errors;
		fmt::print(stderr, "TOWN data-error {} {} / {}\n", level, summary.GetDecodedString(), detail.empty() ? std::string{} : detail.GetDecodedString());
	}
	__real__Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE(std::move(summary), std::move(detail), level, x, y, std::move(extra), company);
}
static TileIndex Site()
{
	for (TileIndex tile{}; tile < Map::Size(); ++tile) {
		auto [cost, money, id] = CommandProc<CMD_FOUND_TOWN>::Run({}, tile, TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Site test");
		if (cost.Succeeded()) return tile;
	}
	std::abort();
}
/* Real CmdPlaceHouse and animation bodies in both games, with controlled spec
 * overrides. The save corpus has no external NewGRF providing callback 0x1C.
 * Restore specs before returning so ordinary simulation and saves stay valid. */
static void HouseOverridePlacement(TileIndex tile, HouseID house)
{
	using Place = Command<CMD_PLACE_HOUSE>;
	const auto flags = GetHouseSpec(house)->building_flags;
	std::vector<TileIndex> parts{tile};
	if (flags.Any(BUILDING_2_TILES_Y)) parts.push_back(TileAddXY(tile, 0, 1));
	if (flags.Any(BUILDING_2_TILES_X)) parts.push_back(TileAddXY(tile, 1, 0));
	if (flags.Any(BUILDING_HAS_4_TILES)) parts.push_back(TileAddXY(tile, 1, 1));
	const HouseID override = static_cast<HouseID>(GetHouseSpecs().size());
	assert(override >= NEW_HOUSE_OFFSET);
	ResizeHouseSpecs(override + parts.size());
	FixtureStack<CallbackResultSpriteGroup> frame(7);
	for (uint mask : {0U, 5U, 15U}) {
		CommandCost clear = Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, tile);
		Cost("house-override-clear", clear);
		if (clear.Failed()) std::abort();
		for (size_t i = 0; i < parts.size(); ++i) {
			auto *source = GetHouseSpec(house + i);
			auto *target = GetHouseSpec(override + i);
			CopyHouseSpec(target, source);
			target->callback_mask.Reset();
			if ((mask & (1U << i)) != 0) target->callback_mask.Set(HouseCallbackMask::AnimationTriggerConstructionStageChanged);
			target->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(&frame));
			source->grf_prop.override_id = override + i;
		}
		Randomizer trace = _random;
		CommandCost placed = Place::Do(DoCommandFlag::Execute, tile, house, false, false);
		Cost("house-override-place", placed);
		if (placed.Failed()) std::abort();
		/* Emit every actual draw by replaying the pre-command generator up to
		 * its post-command state. Both missing and extra draws change the log. */
		fmt::print(stderr, "TOWN house-override {} {} {}", house, parts.size(), mask);
		uint draws = 0;
		while (trace.state[0] != _random.state[0] || trace.state[1] != _random.state[1]) {
			if (++draws > 16) std::abort();
			fmt::print(stderr, " rng={}", trace.Next());
		}
		for (TileIndex part : parts) {
			fmt::print(stderr, " part={}/{}/{}", GetCleanHouseType(part), GetHouseType(part), GetAnimationFrame(part));
			DeleteAnimatedTile(part, true);
		}
		fmt::print(stderr, "\n");
		for (size_t i = 0; i < parts.size(); ++i) {
			GetHouseSpec(house + i)->grf_prop.override_id = INVALID_HOUSE_ID;
		}
	}
	ResizeHouseSpecs(override);
}
#include "house-resolver-console.inc"
/* Every original house through CmdPlaceHouse, replacement, protection,
 * autoslope and company clearance; aged houses then reach the rebuild path. */
static bool HousesScenario(std::span<std::string_view> args)
{
	using Place = Command<CMD_PLACE_HOUSE>;
	using Clear = Command<CMD_LANDSCAPE_CLEAR>;
	Company *company = Company::GetNumItems() == 0 ? DoStartupNewCompany(false, CompanyID::Invalid()) : *Company::Iterate().begin();
	Backup<CompanyID> owner(_current_company, OWNER_DEITY);
	if (args.size() > 2 && args[2] == "recession") _economy.fluct = -1;
	Backup<PlaceHouses> place(_settings_game.economy.place_houses, PH_FORBIDDEN);
	Cost("house-forbidden", Place::Do(DoCommandFlag::Execute, TileIndex{}, 0, false, false));
	place.Change(PH_ALLOWED);
	Cost("house-invalid", Place::Do(DoCommandFlag::Execute, TileIndex{}, static_cast<HouseID>(GetHouseSpecs().size()), false, false));
	TileIndex centre{};
	while (centre < Map::Size() && !IsTileType(centre, MP_HOUSE)) ++centre;
	std::vector<TileIndex> window;
	for (int dy = -12; dy <= 12; ++dy) for (int dx = -12; dx <= 12; ++dx) if (TileIndex tile = TileAddWrap(centre, dx, dy); tile != INVALID_TILE) window.push_back(tile);
	std::vector<std::pair<TileIndex, HouseID>> sites;
	for (const HouseSpec &spec : GetHouseSpecs()) {
		HouseID house = GetHouseIndex(&spec);
		if (house >= NEW_HOUSE_OFFSET) break;
		if (!spec.enabled) { Cost("house-disabled", Place::Do(DoCommandFlag::Execute, centre, house, false, false)); continue; }
		if (!spec.building_flags.Any(BUILDING_HAS_1_TILE)) continue;
		place.Change(house % 2 == 0 ? PH_ALLOWED_CONSTRUCTED : PH_ALLOWED);
		std::map<StringID, uint> errors;
		for (TileIndex tile : window) {
			CommandCost test = Place::Do({}, tile, house, house % 3 == 0, false);
			if (test.Failed()) { errors[test.GetErrorMessage()]++; continue; }
			Cost("house-place", Place::Do(DoCommandFlag::Execute, tile, house, house % 3 == 0, false));
			sites.emplace_back(tile, house);
			break;
		}
		for (const auto &[message, count] : errors) fmt::print(stderr, "TOWN house-errors {} {} {}\n", house, message, count);
	}
	fmt::print(stderr, "TOWN house-sites {}\n", sites.size());
	HouseResolverScenario(sites);
	BuildingFlags covered;
	for (const auto &[tile, house] : sites) {
		const auto size = GetHouseSpec(house)->building_flags & BUILDING_HAS_1_TILE;
		if (house < 96 && !IsHouseProtected(tile) && !covered.Any(size)) { HouseOverridePlacement(tile, house); covered |= size; }
	}
	auto single = std::ranges::find_if(sites, [](const auto &site) { return GetHouseSpec(site.second)->building_flags.Test(BuildingFlag::Size1x1); });
	if (single != sites.end()) {
		HouseID other = single == sites.begin() ? sites.back().second : sites.front().second;
		Cost("house-occupied", Place::Do(DoCommandFlag::Execute, single->first, other, false, false));
		Cost("house-replace", Place::Do(DoCommandFlag::Execute, single->first, single->second, false, true));
	}
	for (const auto &[tile, house] : sites) Cost("house-protected", Clear::Do({}, tile));
	/* Autoslope applies to companies only; funding sets the growth flag the rebuild path needs. */
	owner.Change(company->index);
#ifdef WITH_RUST
	Backup<Money> money(company->Finances().money, 1000000000000LL);
#else
	Backup<Money> money(company->money, 1000000000000LL);
#endif
	Cost("house-fund", Command<CMD_DO_TOWN_ACTION>::Do(DoCommandFlag::Execute, ClosestTownFromTile(centre, UINT_MAX)->index, TownAction::FundBuildings));
	bool terraformed = false;
	for (const auto &[tile, house] : sites) {
		CommandCost lower = std::get<0>(Command<CMD_TERRAFORM_LAND>::Do({}, tile, SLOPE_N, false));
		Cost("house-terraform", lower);
		if (lower.Succeeded() && !terraformed) {
			terraformed = true;
			Cost("house-terraform-execute", std::get<0>(Command<CMD_TERRAFORM_LAND>::Do(DoCommandFlag::Execute, tile, SLOPE_N, false)));
		}
	}
	uint cleared = 0;
	for (TileIndex tile : window) {
		if (cleared == 24 || !IsTileType(tile, MP_HOUSE)) continue;
		Cost("house-clear-test", Clear::Do({}, tile));
		Cost("house-clear-auto", Clear::Do({DoCommandFlag::Execute, DoCommandFlag::Auto}, tile));
		CommandCost clear = Clear::Do(DoCommandFlag::Execute, tile);
		Cost("house-clear", clear);
		cleared += clear.Succeeded();
	}
	for (TileIndex tile{}; tile < Map::Size(); ++tile) {
		if (IsTileType(tile, MP_HOUSE)) for (int age = 0; age < 255; ++age) IncrementHouseAge(tile);
	}
	money.Restore(); place.Restore(); owner.Restore();
	fmt::print(stderr, "TOWN house-done {}\n", cleared);
	if (args.size() == 4) SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	return true;
}
/* Commands use the unchanged native bodies in the reference. The explicit pool
 * associations below cover editor/lifetime inputs absent from ordinary games. */
static bool CommandsScenario(std::span<std::string_view> args)
{
	Company *company = Company::GetNumItems() == 0 ? DoStartupNewCompany(false, CompanyID::Invalid()) : *Company::Iterate().begin();
	Company *other = DoStartupNewCompany(false, CompanyID::Invalid());
	Town *town = *Towns().Iterate().begin(); TownID id = town->index;
	Backup<CompanyID> owner(_current_company, company->index);
	Backup<GameMode> mode(_game_mode, GM_EDITOR);
	Backup<bool> roads(_settings_game.economy.fund_roads, true), buildings(_settings_game.economy.fund_buildings, true), rights(_settings_game.economy.exclusive_rights, true), bribes(_settings_game.economy.bribe, true);
#ifdef WITH_RUST
	Backup<Money> money(company->Finances().money, 1000000000000LL), other_money(other->Finances().money, 1000000000000LL);
#else
	Backup<Money> money(company->money, 1000000000000LL), other_money(other->money, 1000000000000LL);
#endif
	owner.Change(company->index);
	if (!Station::CanAllocateItem()) std::abort();
	Station *station = new Station(town->xy);
#ifdef WITH_RUST
	openttd_test_station_insert(&GetRustSharedServices(), &station->Record());
#else
	_station_kdtree.Insert(station->index);
#endif
	FIXTURE_FIELD(station, town) = town; FIXTURE_FIELD(station, owner) = company->index;
	fmt::print(stderr, "TOWN action-mask {} {}\n", GetMaskOfTownActions(company->index, town).base(), GetMaskOfTownActions(COMPANY_SPECTATOR, town).base());
	for (TownAction action{}; action < TownAction::Bribe; ++action) {
		Cost("action-test", CommandProc<CMD_DO_TOWN_ACTION>::Run({}, id, action)); Cost("action-exec", CommandProc<CMD_DO_TOWN_ACTION>::Run(DoCommandFlag::Execute, id, action));
	}
	/* The reloaded game counts both this and the bought rights down. */
	town->unwanted[company->index] = 6;
	delete station;
	/* Real founded town and real command-built map contents; explicit shells cover later veto phases. */
	owner.Change(OWNER_DEITY);
	auto [founded, unused, removed] = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, Site(), TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Deleted town");
	Cost("delete-found", founded, unused, removed); if (founded.Failed()) std::abort();
	Town *target = Towns().Get(removed.base());
	/* Build an oil rig through the original industry command, then require the
	 * original station clearer's refusal before testing later veto phases. */
	Backup<bool> restrictions(_ignore_industry_restrictions, true);
	for (uint y = 6; y < 23; ++y) for (uint x = 6; x < 23; ++x) {
		TileIndex sea = TileXY(x, y); CommandCost cleared = Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, sea);
		if (cleared.Failed()) { Cost("fixture-sea", cleared); std::abort(); }
	}
	/* Level corners 6..23 through CMD_TERRAFORM_LAND, which also adjusts and clears the neighbouring tiles. */
	LevelCorners(6, 23, 6, 23, 0, "fixture-sea-level");
	for (uint y = 6; y < 23; ++y) for (uint x = 6; x < 23; ++x) {
		TileIndex sea = TileXY(x, y);
		if (!IsTileType(sea, MP_CLEAR) || GetTileSlope(sea) != SLOPE_FLAT || TileHeight(sea) != 0) std::abort();
		MakeSea(sea);
	}
	IndustryID oilrig = IndustryID::Invalid();
	std::set<IndustryID> original_industries; for (const Industry *i : Industries().Iterate()) original_industries.insert(i->index);
	for (TileIndex at{}; at < Map::Size(); ++at) {
		if (!IsTileType(at, MP_WATER) || CommandProc<CMD_BUILD_INDUSTRY>::Run({}, at, IndustryType{5}, 0, true, 123).Failed()) continue;
		CommandCost built = CommandProc<CMD_BUILD_INDUSTRY>::Run(DoCommandFlag::Execute, at, IndustryType{5}, 0, true, 123); Cost("delete-oilrig-build", built);
		if (built.Failed()) std::abort();
		Industry *industry = nullptr; for (Industry *i : Industries().Iterate()) if (!original_industries.contains(i->index)) industry = i;
		if (industry == nullptr) std::abort();
		industry->town = target; oilrig = industry->index;
		for (TileIndex part : industry->location) if (IsTileType(part, MP_INDUSTRY) && GetIndustryGfx(part) == GFX_OILRIG_1 && IsTileType(part + TileDiffXY(0, 1), MP_INDUSTRY)) { BuildOilRig(part); break; }
		for (Station *st : Station::Iterate()) if (FIXTURE_FIELD(st, industry) == industry) FIXTURE_FIELD(st, town) = target;
		break;
	}
	restrictions.Restore();
	if (oilrig == IndustryID::Invalid()) { Cost("fixture-oilrig", CommandProc<CMD_BUILD_INDUSTRY>::Run({}, TileXY(8, 8), IndustryType{5}, 0, true, 123)); std::abort(); }
	CommandCost oilrig_refusal = CommandProc<CMD_DELETE_TOWN>::Run(DoCommandFlag::Execute, removed); Cost("delete-oilrig-refusal", oilrig_refusal);
	fmt::print(stderr, "TOWN oilrig-refusal {} {}\n", oilrig_refusal.Failed(), Industries().IsValidID(oilrig.base()));
	for (TileIndex part : Industries().Get(oilrig.base())->location) if (IsTileType(part, MP_INDUSTRY)) { Cost("delete-oilrig-remove", Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, part)); break; }
	if (!Station::CanAllocateItem()) std::abort();
	Station *veto = new Station(target->xy);
#ifdef WITH_RUST
	openttd_test_station_insert(&GetRustSharedServices(), &veto->Record());
#else
	_station_kdtree.Insert(veto->index);
#endif
	FIXTURE_FIELD(veto, town) = target; FIXTURE_FIELD(veto, owner) = company->index;
	Cost("delete-station-veto", CommandProc<CMD_DELETE_TOWN>::Run(DoCommandFlag::Execute, removed));
	delete veto;
	if (!Waypoint::CanAllocateItem()) std::abort();
	Waypoint *waypoint = new Waypoint(target->xy); FIXTURE_FIELD(waypoint, town) = target; FIXTURE_FIELD(waypoint, owner) = company->index;
	Cost("delete-waypoint-veto", CommandProc<CMD_DELETE_TOWN>::Run({}, removed)); delete waypoint;
	Depot *depot = FixtureNewDepot(target->xy); depot->town = target;
	Cost("delete-depot-veto", CommandProc<CMD_DELETE_TOWN>::Run({}, removed)); DeleteDepot(depot);
	bool industry_built = false;
	for (TileIndex at{}; at < Map::Size(); ++at) {
		if (!IsTileType(at, MP_CLEAR) || CommandProc<CMD_BUILD_INDUSTRY>::Run({}, at, IndustryType{0}, 0, true, 321).Failed()) continue;
		CommandCost built = CommandProc<CMD_BUILD_INDUSTRY>::Run(DoCommandFlag::Execute, at, IndustryType{0}, 0, true, 321); Cost("delete-industry-build", built);
		if (built.Failed()) std::abort();
		GetIndustryByTile(at)->town = target; industry_built = true; break;
	}
	if (!industry_built) std::abort();
	for (uint y = 40; y <= 44; ++y) for (uint x = 40; x <= 50; ++x) {
		TileIndex at = TileXY(x, y); CommandCost clear = Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, at);
		if (clear.Failed()) { Cost("fixture-bridge-clear", clear); std::abort(); }
	}
	LevelCorners(40, 51, 40, 45, 1, "fixture-bridge-level");
	for (uint y = 40; y <= 44; ++y) for (uint x = 40; x <= 50; ++x) MakeClear(TileXY(x, y), CLEAR_GRASS, 3);
	bool bridge_built = false;
	owner.Change(OWNER_TOWN);
	for (TileIndex at = TileXY(5, 5); at < Map::Size() - Map::SizeX() * 5; ++at) {
		bool free = TileX(at) > 3 && TileX(at) < Map::MaxX() - 5;
		for (int x = -1; x <= 4 && free; ++x) free &= IsTileType(at + x, MP_CLEAR) && GetTileSlope(at + x) == SLOPE_FLAT && !IsBridgeAbove(at + x);
		if (!free || CommandProc<CMD_BUILD_BRIDGE>::Run({}, at + 3, at, TRANSPORT_ROAD, BridgeType{0}, ROADTYPE_ROAD).Failed()) continue;
		CommandCost built = CommandProc<CMD_BUILD_BRIDGE>::Run(DoCommandFlag::Execute, at + 3, at, TRANSPORT_ROAD, BridgeType{0}, ROADTYPE_ROAD); Cost("delete-bridge-build", built);
		if (built.Failed()) std::abort();
		MakeRoadNormal(at - 1, ROAD_X, ROADTYPE_ROAD, INVALID_ROADTYPE, removed, OWNER_TOWN, OWNER_NONE); bridge_built = true; break;
	}
	owner.Change(OWNER_DEITY);
	if (!bridge_built) { Cost("fixture-bridge", CommandProc<CMD_BUILD_BRIDGE>::Run({}, TileXY(45, 42), TileXY(42, 42), TRANSPORT_ROAD, BridgeType{0}, ROADTYPE_ROAD)); std::abort(); }
	if (!FixtureCanAllocateObject()) std::abort();
	Object *detached = nullptr;
	for (TileIndex at{}; at < Map::Size(); ++at) if (IsTileType(at, MP_CLEAR) && GetTileSlope(at) == SLOPE_FLAT && !IsBridgeAbove(at)) { BuildObject(OBJECT_TRANSMITTER, at, OWNER_NONE, target); detached = GetObjectByTile(at); break; }
	if (detached == nullptr) std::abort();
	if (!FixtureCanAllocatePackets() || !FixtureCanAllocateSubsidy()) std::abort();
	auto *packet = FixtureNewPacket(StationID::Invalid(), 7, {removed, SourceType::Town});
	auto *subsidy = FixtureNewSubsidy(CargoType{0}, {removed, SourceType::Town}, {id, SourceType::Town}, 12); auto subsidy_id = subsidy->index;
	Cost("delete-test", CommandProc<CMD_DELETE_TOWN>::Run({}, removed));
	CommandCost deleted = CommandProc<CMD_DELETE_TOWN>::Run(DoCommandFlag::Execute, removed); Cost("delete-exec", deleted);
	fmt::print(stderr, "TOWN deleted-dependencies {} {}\n", !Subsidies().IsValidID(subsidy_id.base()), !FixturePacketSource(packet).IsValid()); FixtureDeletePacket(packet);
	fmt::print(stderr, "TOWN deletion {} {} {}\n", deleted.Succeeded(), !Towns().IsValidID(removed.base()), detached->town != nullptr && detached->town != target);
	/* Reuse the released ID through the actual founding command. */
	auto [reused, extra, reused_id] = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, Site(), TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Reused town");
	Cost("delete-reuse", reused, extra, reused_id); fmt::print(stderr, "TOWN deletion-reuse {}\n", reused.Succeeded() && reused_id == removed);
	mode.Restore(); money.Restore(); other_money.Restore(); owner.Restore(); roads.Restore(); buildings.Restore(); rights.Restore(); bribes.Restore();
	SetGeneratingWorldProgress(GWP_GAME_START, 1);
	if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	else {
		Backup<GameMode> cleanup_mode(_game_mode, GM_EDITOR); Backup<CompanyID> cleanup_owner(_current_company, OWNER_DEITY);
		while (Towns().GetNumItems() != 0) {
			TownID last = (*Towns().Iterate().begin())->index;
			CommandCost cost = CommandProc<CMD_DELETE_TOWN>::Run(DoCommandFlag::Execute, last); Cost("delete-final", cost); if (cost.Failed()) std::abort();
		}
		fmt::print(stderr, "TOWN final-town {} {}\n", Towns().GetNumItems(), FixtureObjectCount());
		/* Keep the simulation valid after the final-town input. */
		auto recovery = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, Site(), TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Recovery town");
		Cost("delete-final-recover", recovery); if (std::get<0>(recovery).Failed()) std::abort();
		cleanup_owner.Restore(); cleanup_mode.Restore();
	}
	return true;
}
#include "storage-console.inc"
#include "grf-config-fixture.hpp"
/* File-loaded house definitions exercise production parsing, publication and growth. */
static constexpr uint32_t HOUSE_DEFINITION_GRF = 0x37373448; // H477 in file byte order.
static void HouseDefinitionNeed(bool value, const char *name)
{
	fmt::print(stderr, "TOWN definition {} {}\n", name, value);
	if (!value) std::abort();
}
static const HouseSpec *DefinitionSpec(uint16_t local, uint32_t grfid = HOUSE_DEFINITION_GRF)
{
	HouseID id = FixtureOverrideGetID(_house_mngr, local, grfid);
	HouseDefinitionNeed(id != INVALID_HOUSE_ID, "mapped");
	return GetHouseSpec(id);
}
static void InspectHouseDefinitions()
{
	const auto *north = DefinitionSpec(0), *part = DefinitionSpec(1), *properties = DefinitionSpec(2);
	HouseDefinitionNeed(north->enabled && part->enabled && GetHouseIndex(north) + 1 == GetHouseIndex(part) && north->building_flags == BuildingFlags{BuildingFlag::Size1x2}, "multitile");
	HouseDefinitionNeed(north->population == 41 && part->population == 0 && part->building_availability.None(), "population-parts");
	HouseDefinitionNeed(north->grf_prop.subst_id == 7 && north->min_year == CalendarTime::MIN_YEAR && north->max_year == CalendarTime::MAX_YEAR, "substitute-early");
	HouseDefinitionNeed(GetHouseSpec(7)->grf_prop.override_id == GetHouseIndex(north) && GetHouseSpec(0)->grf_prop.override_id == INVALID_HOUSE_ID, "override-first");
	for (uint16_t local : {3, 5, 7, 9}) HouseDefinitionNeed(FixtureOverrideGetID(_house_mngr, local, HOUSE_DEFINITION_GRF) == INVALID_HOUSE_ID, "invalid-local");
	HouseDefinitionNeed(!DefinitionSpec(12)->enabled && DefinitionSpec(12)->building_flags.None() && DefinitionSpec(13)->enabled, "global-gap-flags");
	HouseDefinitionNeed(DefinitionSpec(10)->cargo_acceptance[2] == 0 && DefinitionSpec(10)->accepts_cargo[2] == INVALID_CARGO && DefinitionSpec(10)->min_year == CalendarTime::MAX_YEAR && DefinitionSpec(10)->max_year == TimerGameCalendar::Year{2070}, "signed-cargo-years");
	HouseDefinitionNeed(properties->population == 73 && properties->mail_generation == 29 && properties->callback_mask.base() == 0x1234 && properties->processing_time == 63 && properties->animation.speed == 2, "properties");
	HouseDefinitionNeed(properties->min_year == 2345 && properties->max_year == CalendarTime::MAX_YEAR && properties->watched_cargoes == (CargoTypes{1} << GetCargoTypeByLabel(CT_PASSENGERS) | CargoTypes{1} << GetCargoTypeByLabel(CT_MAIL)), "year-watch");
	HouseDefinitionNeed(GetString(properties->building_name) == "Definition house", "building-name");
	HouseDefinitionNeed(properties->cargo_acceptance[0] == 7 && properties->accepts_cargo[0] == GetCargoTypeByLabel(CT_PASSENGERS) && properties->cargo_acceptance[1] == 9 && properties->accepts_cargo[2] == INVALID_CARGO && properties->cargo_acceptance[2] == 0, "variable-cargo");
	for (auto [grfid, name] : {std::pair{0x37373442U, "partial-colours"}, std::pair{0x37373443U, "partial-cargo"}}) {
		const auto *config = GetGRFConfig(grfid);
		HouseDefinitionNeed(config != nullptr && config->status == GCS_DISABLED && config->errors.size() == 1 && config->errors.front().message == STR_NEWGRF_ERROR_READ_BOUNDS, "read-error");
		const auto *spec = DefinitionSpec(0, grfid);
		if (grfid == 0x37373442U) HouseDefinitionNeed(spec->population == 77 && spec->random_colour[0] == COLOUR_PALE_GREEN && spec->random_colour[1] == COLOUR_PINK && spec->random_colour[2] == COLOUR_ORANGE && spec->random_colour[3] == COLOUR_GREEN, name);
		else HouseDefinitionNeed(spec->accepts_cargo[0] == GetCargoTypeByLabel(CT_MAIL) && spec->cargo_acceptance[0] == 8 && spec->accepts_cargo_label[0] == CT_PASSENGERS, name);
	}
	const auto *badge_spec = DefinitionSpec(0, 0x37373444U);
	const auto *partial = FixtureGetBadgeByLabel("house/partial"), *keep = FixtureGetBadgeByLabel("house/keep");
	HouseDefinitionNeed(GetGRFConfig(0x37373444U)->status == GCS_DISABLED && badge_spec->badges.size() == 1 && badge_spec->badges[0] == keep->index && partial->features.Test(GSF_HOUSES), "partial-badge-seen");
	const auto *file_badge = FixtureGetBadgeByLabel("newgrf/48343737");
	HouseDefinitionNeed(file_badge != nullptr && file_badge->features.Test(GSF_HOUSES) && north->badges.size() == 1 && north->badges[0] == file_badge->index && properties->badges.size() == 1 && properties->badges[0] == file_badge->index, "file-badge");
	const auto *oversized = GetGRFConfig(0x3737344cU);
	HouseDefinitionNeed(oversized->status == GCS_DISABLED && oversized->errors.front().message == STR_NEWGRF_ERROR_LIST_PROPERTY_TOO_LONG && oversized->errors.front().param_value[1] == 0x23 && DefinitionSpec(0, 0x3737344cU)->population == 53, "list-limit");
	const auto *invalid_id = GetGRFConfig(0x37373449U);
	HouseDefinitionNeed(invalid_id->status == GCS_DISABLED && invalid_id->errors.size() == 1 && invalid_id->errors.front().message == STR_NEWGRF_ERROR_INVALID_ID && DefinitionSpec(0, 0x37373449U)->population == 54, "invalid-id");
	for (HouseID id = 0; id < GetHouseSpecs().size(); ++id) {
		const auto *spec = GetHouseSpec(id);
		fmt::print(stderr, "TOWN definition-state {} {} {} {} {} {} {} {} {}\n", id, spec->enabled, spec->building_flags.base(), spec->building_availability.base(), spec->population, spec->min_year.base(), spec->max_year.base(), spec->grf_prop.override_id, spec->watched_cargoes);
		for (uint i = 0; i < HOUSE_NUM_ACCEPTS; ++i) fmt::print(stderr, "TOWN definition-cargo {} {} {} {}\n", id, i, spec->accepts_cargo[i], spec->cargo_acceptance[i]);
	}
}
static size_t OccupiedDefinitionTiles()
{
	size_t count = 0;
	for (TileIndex tile{}; tile < Map::Size(); ++tile) {
		if (!IsTileType(tile, MP_HOUSE)) continue;
		HouseID id = GetHouseType(tile);
		if (id != FixtureOverrideGetID(_house_mngr, 0, HOUSE_DEFINITION_GRF) && id != FixtureOverrideGetID(_house_mngr, 1, HOUSE_DEFINITION_GRF)) continue;
		++count;
		if (count == 1) {
			auto check_mapping = [&] {
				HouseResolverObject resolver(id, tile, GetTownByTile(tile));
				bool available = true;
				HouseDefinitionNeed(resolver.house_scope.GetVariable(0x67, 0, available) == HOUSE_DEFINITION_GRF && available, "resolver-grfid");
				const uint32_t count = resolver.house_scope.GetVariable(0x61, GetHouseSpec(id)->grf_prop.local_id, available);
				HouseDefinitionNeed((count & 0xFF) == std::min<uint>(255, GetTownByTile(tile)->cache.building_counts.id_count[id]) && (count & 0xFF) > 0 && available, "resolver-local-id");
			};
			check_mapping();
		}
		CargoArray accepted{}, produced{}; CargoTypes always = 0;
		AddAcceptedCargo(tile, accepted, &always); AddProducedCargo(tile, produced);
		for (CargoType cargo = 0; cargo < NUM_CARGO; ++cargo) {
			if (accepted[cargo] != 0 || produced[cargo] != 0) fmt::print(stderr, "TOWN definition-tile-cargo {} {} {} {} {}\n", tile.base(), cargo, accepted[cargo], produced[cargo], always);
		}
		fmt::print(stderr, "TOWN definition-tile {} {} {} {}\n", tile.base(), id, GetTownIndex(tile).base(), GetHouseBuildingStage(tile));
	}
	return count;
}
/* R477 houses 0 and 1 differ only in their AllowConstruction answer (0 and 1). */
static constexpr uint32_t HOUSE_ALLOW_GRF = 0x37373452; // R477 in file byte order.
static std::pair<uint, uint> AllowConstructionTiles()
{
	const HouseID rejected = FixtureOverrideGetID(_house_mngr, 0, HOUSE_ALLOW_GRF), allowed = FixtureOverrideGetID(_house_mngr, 1, HOUSE_ALLOW_GRF);
	std::pair<uint, uint> counts{};
	for (TileIndex tile{}; tile < Map::Size(); ++tile) {
		if (!IsTileType(tile, MP_HOUSE)) continue;
		counts.first += GetHouseType(tile) == rejected;
		counts.second += GetHouseType(tile) == allowed;
	}
	return counts;
}
static bool HouseDefinitionsScenario(std::span<std::string_view> args)
{
	if (args[1] == "definitions-inspect") {
		InspectHouseDefinitions();
		HouseDefinitionNeed(OccupiedDefinitionTiles() > 0, "occupied-reload");
		fmt::print(stderr, "TOWN definition-reloaded true\n");
		return true;
	}
	if (args.size() < 4) return false;
	SetRandomSeed(0x47700001);
	ClearGRFConfigList(_grfconfig);
	for (const char *name : {"houses", "conflict", "colours", "cargo", "badges", "oversized", "invalid-id", "reject"}) {
		auto config = FixtureMakeGRFConfig(std::string(args[2]) + "/" + name + ".grf");
		HouseDefinitionNeed(FillGRFDetails(*config, false, NO_DIRECTORY), "file-scan");
		config->flags.Reset(GRFConfigFlag::InitOnly);
		FixtureAppend(_grfconfig, std::move(config));
	}
	_house_mngr.mappings[124] = {.grfid = HOUSE_DEFINITION_GRF, .entity_id = 12, .substitute_id = 7};
	_house_mngr.mappings[126] = {.grfid = HOUSE_DEFINITION_GRF, .entity_id = 13, .substitute_id = 8};
	ReloadNewGRFData();
	InspectHouseDefinitions();
	for (uint16_t local : {0, 1}) {
		const auto *spec = DefinitionSpec(local, HOUSE_ALLOW_GRF);
		HouseDefinitionNeed(spec->enabled && spec->callback_mask.Test(HouseCallbackMask::AllowConstruction) && spec->min_year == CalendarTime::MIN_YEAR, "allow-construction-spec");
	}
	Backup<GameMode> mode(_game_mode, GM_EDITOR);
	Backup<CompanyID> owner(_current_company, OWNER_DEITY);
	Backup<bool> roads(_settings_game.economy.allow_town_roads, true);
	auto [cost, unused, town_id] = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, Site(), TSZ_LARGE, true, TL_2X2_GRID, false, 0, "Definition town");
	HouseDefinitionNeed(cost.Succeeded(), "founding");
	HouseDefinitionNeed(OccupiedDefinitionTiles() > 0, "natural-placement");
	const auto founded = AllowConstructionTiles();
	fmt::print(stderr, "TOWN definition-allow-construction founding {} {}\n", founded.first, founded.second);
	HouseDefinitionNeed(founded.first == 0 && founded.second > 0, "allow-construction-founding");
	Town *town = Towns().Get(town_id.base());
	uint population = town->cache.population;
	HouseDefinitionNeed(CommandProc<CMD_EXPAND_TOWN>::Run(DoCommandFlag::Execute, town_id, 128, {TownExpandMode::Buildings, TownExpandMode::Roads}).Succeeded(), "expand-command");
	HouseDefinitionNeed(town->cache.population > population, "growth");
	const auto expanded = AllowConstructionTiles();
	fmt::print(stderr, "TOWN definition-allow-construction expansion {} {}\n", expanded.first, expanded.second);
	HouseDefinitionNeed(expanded.first == 0 && expanded.second > founded.second, "allow-construction-expansion");
	fmt::print(stderr, "TOWN definition-population {} {}\n", population, town->cache.population);
	HouseID before = FixtureOverrideGetID(_house_mngr, 0, HOUSE_DEFINITION_GRF);
	ResetNewGRFData();
	HouseDefinitionNeed(FixtureOverrideGetID(_house_mngr, 0, HOUSE_DEFINITION_GRF) == before && GetHouseSpecs().size() == NEW_HOUSE_OFFSET, "reset-keeps-hids");
	ReloadNewGRFData();
	InspectHouseDefinitions();
	HouseDefinitionNeed(FixtureOverrideGetID(_house_mngr, 0, HOUSE_DEFINITION_GRF) == before && OccupiedDefinitionTiles() > 0, "reload-keeps-hids");
	mode.Restore(); owner.Restore(); roads.Restore();
	fmt::print(stderr, "TOWN definition-rng {} {} {} {}\n", _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
	HouseDefinitionNeed(SaveOrLoad(std::string(args[3]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, "save");
	std::vector<std::pair<TileIndex, HouseID>> substitutes;
	for (TileIndex tile{}; tile < Map::Size(); ++tile) {
		if (!IsTileType(tile, MP_HOUSE)) continue;
		HouseID id = GetCleanHouseType(tile);
		if (FixtureOverrideGetGRFID(_house_mngr, id) == HOUSE_DEFINITION_GRF) substitutes.emplace_back(tile, FixtureOverrideGetSubstituteID(_house_mngr, id));
	}
	FixtureEraseGRFConfigs(_grfconfig, [](const GRFConfig *config) { return config->ident.grfid == HOUSE_DEFINITION_GRF; });
	ReloadNewGRFData();
	HouseDefinitionNeed(!substitutes.empty() && FixtureOverrideGetID(_house_mngr, 0, HOUSE_DEFINITION_GRF) == before, "missing-keeps-hids");
	/* GetHouseType applies any remaining GRF override to the stored substitute. */
	for (auto [tile, substitute] : substitutes) HouseDefinitionNeed(IsTileType(tile, MP_HOUSE) && GetCleanHouseType(tile) == substitute, "missing-substitute");
	fmt::print(stderr, "TOWN definition-missing-rng {} {} {} {}\n", _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
	fmt::print(stderr, "TOWN definition-complete true\n");
	return true;
}
/* Real JSON inputs listed by towns.py, imported in editor mode with alternating rotation. */
static bool TownDataScenario(std::span<std::string_view> args)
{
	AutoRestoreBackup<Randomizer> interactive_seed(_interactive_random, _interactive_random);
	_interactive_random.SetSeed(12345);
	Backup<GameMode> mode(_game_mode, GM_EDITOR);
	Backup<CompanyID> owner(_current_company, OWNER_NONE);
	Backup<uint8_t> rotation(_settings_game.game_creation.heightmap_rotation, HM_COUNTER_CLOCKWISE);
	std::string home = std::getenv("HOME");
	std::ifstream list(home + "/town-data-inputs.txt");
	for (std::string name; std::getline(list, name); ) {
		_settings_game.game_creation.heightmap_rotation = name.ends_with("-cw.json") ? HM_CLOCKWISE : HM_COUNTER_CLOCKWISE;
		_file_to_saveload.name = home + "/town-data/" + name;
		uint towns = Towns().GetNumItems(), signs = FixtureSignCount();
		std::vector<TownID> before; for (const Town *t : Towns().Iterate()) before.push_back(t->index);
		town_data_errors = 0;
		LoadTownData();
		fmt::print(stderr, "TOWN data {} {} {} {} {} {} {} {}\n", name, Towns().GetNumItems() - towns, FixtureSignCount() - signs, town_data_errors, _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
		for (const Town *t : Towns().Iterate()) {
			if (std::ranges::find(before, t->index) != before.end()) continue;
			fmt::print(stderr, "TOWN data-town {} {} {} {} {} {}\n", name, GetTownCachedName(t), t->xy.base(), t->larger_town, t->cache.num_houses, t->cache.population);
		}
		town_data_errors = -1;
	}
	mode.Restore(); owner.Restore(); rotation.Restore();
	if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	return true;
}
static bool TownsScenario(std::span<std::string_view> args)
{
	if (args.size() >= 2 && args[1] == "data") return TownDataScenario(args);
	if (args.size() >= 2 && args[1] == "data-inspect") {
		uint imported = 0; for (const Town *t : Towns().Iterate()) imported += GetTownCachedName(t).starts_with("Import ");
		fmt::print(stderr, "TOWN data-reloaded {} {}\n", imported, FixtureSignCount()); return true;
	}
	if (args.size() < 2) return false;
	if (args[1].starts_with("definitions")) return HouseDefinitionsScenario(args);
	if (args[1].starts_with("storage")) return StorageScenario(args);
	if (args[1] == "authority") return CommandsScenario(args);
	if (args[1] == "inspect") {
		bool found = false;
		for (const Town *town : Towns().Iterate()) found |= GetTownCachedName(town) == "Migration renamed";
		fmt::print(stderr, "TOWN reloaded {}\n", found); return true;
	}
	if (args[1] == "houses") return HousesScenario(args);
	Company *company = Company::GetNumItems() == 0 ? DoStartupNewCompany(false, CompanyID::Invalid()) : *Company::Iterate().begin();
	Backup<CompanyID> owner(_current_company, OWNER_DEITY);
	Backup<TownFounding> setting(_settings_game.economy.found_town, TF_CUSTOM_LAYOUT);
	TileIndex site = Site();
	Town *initial = *Towns().Iterate().begin(); TownNameParams initial_params(initial); std::string generated_name = GetTownName(initial);
	bool generated_duplicate = !VerifyTownName(initial->townnameparts, &initial_params);
	Cost("custom-generated", CommandProc<CMD_FOUND_TOWN>::Run({}, site, TSZ_SMALL, false, TL_ORIGINAL, false, 0, generated_name));
	Cost("custom-initial", CommandProc<CMD_RENAME_TOWN>::Run(DoCommandFlag::Execute, initial->index, generated_name));
	fmt::print(stderr, "TOWN automatic {} {}\n", generated_duplicate, !VerifyTownName(initial->townnameparts, &initial_params));
	owner.Change(company->index);
#ifdef WITH_RUST
	Backup<Money> money(company->Finances().money, 1000000000000LL);
#else
	Backup<Money> money(company->money, 1000000000000LL);
#endif
	Cost("test", CommandProc<CMD_FOUND_TOWN>::Run({}, site, TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Migration town"));
	auto [cost, unused, id] = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, site, TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Migration town");
	Cost("found", cost, unused, id); if (cost.Failed()) std::abort();
	Town *town = Towns().Get(id.base());
	Cost("duplicate", CommandProc<CMD_FOUND_TOWN>::Run({}, Site(), TSZ_SMALL, false, TL_ORIGINAL, false, 0, "Migration town"));
	Cost("rename-duplicate", CommandProc<CMD_RENAME_TOWN>::Run(DoCommandFlag::Execute, id, "Migration town"));
	/* The cached name is the town's own custom name while it has one, and its separate cache otherwise. */
#ifdef WITH_RUST
	auto name = [town] { return RustBytesView(town->name); };
#else
	auto name = [town] { return std::string_view(town->name); };
#endif
	auto custom = [town, name] { return GetTownCachedName(town).data() == name().data(); };
	Cost("reset", CommandProc<CMD_RENAME_TOWN>::Run(DoCommandFlag::Execute, id, {}));
	bool reset = name().empty() && !custom();
	Cost("rename", CommandProc<CMD_RENAME_TOWN>::Run(DoCommandFlag::Execute, id, "Migration renamed"));
	fmt::print(stderr, "TOWN lifetime {} {}\n", reset, name() == "Migration renamed" && custom());
	Cost("long", CommandProc<CMD_RENAME_TOWN>::Run(DoCommandFlag::Execute, id, std::string(32, 'x')));
	owner.Change(OWNER_DEITY);
	Cost("deity", CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, Site(), TSZ_LARGE, true, TL_2X2_GRID, false, 0, "Deity city"));
	owner.Change(company->index);
	Backup<GameMode> mode(_game_mode, GM_EDITOR);
	const uint expected_id = Towns().GetNumItems();
	auto [editor, editor_money, editor_id] = CommandProc<CMD_FOUND_TOWN>::Run(DoCommandFlag::Execute, TileIndex{}, TSZ_SMALL, false, TL_3X3_GRID, true, 0, "Editor town");
	Cost("editor", editor, editor_money, editor_id); fmt::print(stderr, "TOWN reuse {}\n", editor.Succeeded() && editor_id.base() == expected_id);
	fmt::print(stderr, "TOWN generate {}\n", GenerateTowns(TL_RANDOM, 30));
	Randomizer names = _random; uint32_t parts = 0; const bool named = GenerateTownName(names, &parts);
	fmt::print(stderr, "TOWN name-generated {} {} {} {}\n", named, parts, names.state[0], names.state[1]);
	{
		Backup<uint8_t> density(_settings_game.difficulty.number_towns, 0); Backup<uint16_t> custom(_settings_newgame.game_creation.custom_town_number, 65535);
		for (uint8_t d = 0; d < 5; ++d) { density.Change(d); fmt::print(stderr, "TOWN default {} {}\n", d, GetDefaultTownsForMapSize()); } density.Restore(); custom.Restore();
	}
	mode.Restore(); money.Restore(); owner.Restore(); setting.Restore(); SetGeneratingWorldProgress(GWP_GAME_START, 1);
	if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv() { __real__Z22IConsoleStdLibRegisterv(); IConsole::CmdRegister("towns_scenario", TownsScenario); }
