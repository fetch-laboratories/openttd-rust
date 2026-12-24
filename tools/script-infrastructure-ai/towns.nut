/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * Town records of the infrastructure probe: ProbeTowns runs in every role inside ProbeAll,
 * TownRefusals in the AI, and TownCommands in each mode of the GameScript after its last
 * ProbeAll. */

/* The items of a list, then the index after its largest and an index no pool reaches. */
function ProbedIds(list) {
	local ids = [];
	local next = 0;
	foreach (id, _ in list) {
		ids.push(id);
		if (id >= next) next = id + 1;
	}
	ids.sort();
	ids.push(next);
	ids.push(-1);
	return ids;
}

/* The fields the commands change, and every other scalar of one town. */
function TownState(who, town) {
	local text = ApiTown.GetName(town) + " |" + Num(ApiTown.IsValidTown(town)) + " " + ApiTown.GetPopulation(town) + " " +
		ApiTown.GetHouseCount(town) + " " + ApiTown.GetLocation(town) + " " + ApiTown.GetGrowthRate(town) + " " +
		Num(ApiTown.IsCity(town)) + " " + ApiTown.GetRoadReworkDuration(town) + " " + ApiTown.GetFundBuildingsDuration(town) + " " +
		ApiTown.GetExclusiveRightsDuration(town) + " " + ApiTown.GetAllowedNoise(town) + " " + ApiTown.GetRoadLayout(town);
	text += " goals";
	foreach (effect in [-1, 0, 1, 2, 3, 4, 5, 6, 255, 256]) text += " " + ApiTown.GetCargoGoal(town, effect) + "/" + ApiTown.GetLastMonthReceived(town, effect);
	text += " ratings";
	foreach (company in [ApiCompany.COMPANY_SELF, ApiCompany.COMPANY_INVALID, 0, 1, 14]) {
		text += " " + ApiTown.GetRating(town, company);
		if (who != "ai") text += "/" + ApiTown.GetDetailedRating(town, company);
	}
	text += " company " + Num(ApiTown.HasStatue(town)) + " " + ApiTown.GetExclusiveRightsCompany(town);
	text += " actions ";
	foreach (action in [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 99, 256]) text += Num(ApiTown.IsActionAvailable(town, action));
	return text + " " + ApiError.GetLastErrorString();
}

function ProbeTowns(who) {
	Record(who, "town.count", ApiTown.GetTownCount() + " " + ListText(ApiTownList()));
	Record(who, "list.town-effect", ListText(ApiTownEffectList()));
	foreach (town in ProbedIds(ApiTownList())) {
		Record(who, "town.state " + town, TownState(who.slice(0, 2), town));
		local text = "";
		for (local cargo = -1; cargo <= 64; cargo++) {
			text += " " + ApiTown.GetLastMonthProduction(town, cargo) + "/" + ApiTown.GetLastMonthSupplied(town, cargo) + "/" + ApiTown.GetLastMonthTransportedPercentage(town, cargo);
		}
		Record(who, "town.cargo " + town, text);
		text = "";
		local centre = ApiTown.IsValidTown(town) ? ApiTown.GetLocation(town) : ApiMap.GetTileIndex(32, 32);
		local tiles = BoundaryTiles();
		for (local i = -14; i <= 14; i += 2) tiles.push(centre + i);
		foreach (tile in tiles) {
			text += " " + ApiTown.GetDistanceManhattanToTile(town, tile) + "/" + ApiTown.GetDistanceSquareToTile(town, tile) + "/" + Num(ApiTown.IsWithinTownInfluence(town, tile));
		}
		Record(who, "town.distance " + town, text);
	}
}

/* What a company may call and the checks refuse before anything changes. */
function TownRefusals(who) {
	local town = ApiTownList().Begin();
	local centre = ApiTown.GetLocation(town);
	local size = ApiMap.GetMapSize();
	Command(who, "town-action-invalid", function() { return ApiTown.PerformTownAction(-1, ApiTown.TOWN_ACTION_ADVERTISE_SMALL); });
	Command(who, "town-action-unknown", function() : (town) { return ApiTown.PerformTownAction(town, 99); });
	Command(who, "town-found-invalid-tile", function() : (size) { return ApiTown.FoundTown(size, ApiTown.TOWN_SIZE_SMALL, false, ApiTown.ROAD_LAYOUT_ORIGINAL, null); });
	Command(who, "town-found-bad-size", function() { return ApiTown.FoundTown(70, 3, false, ApiTown.ROAD_LAYOUT_ORIGINAL, null); });
	Command(who, "town-found-no-size", function() { return ApiTown.FoundTown(70, ApiTown.TOWN_SIZE_INVALID, false, ApiTown.ROAD_LAYOUT_ORIGINAL, null); });
	/* The next checks depend on the mode and on the founding setting. */
	Command(who, "town-found-large-close", function() : (centre) { return ApiTown.FoundTown(centre, ApiTown.TOWN_SIZE_LARGE, false, ApiTown.ROAD_LAYOUT_ORIGINAL, null); });
	foreach (layout in [-1, 5, 4]) {
		Command(who, "town-found-layout-" + layout, function() : (centre, layout) { return ApiTown.FoundTown(centre, ApiTown.TOWN_SIZE_SMALL, false, layout, null); });
	}
	Command(who, "town-found-long-name", function() : (centre) { return ApiTown.FoundTown(centre, ApiTown.TOWN_SIZE_SMALL, false, ApiTown.ROAD_LAYOUT_ORIGINAL, "A town name of thirty-two charact"); });
	Command(who, "town-found-named-close", function() : (centre) { return ApiTown.FoundTown(centre, ApiTown.TOWN_SIZE_SMALL, false, ApiTown.ROAD_LAYOUT_ORIGINAL, "Probe Founded"); });
}

/* The first tile an estimate founds a small town on, or -1. */
function TownSite() {
	local mode = ApiTestMode();
	for (local tile = 0; tile < ApiMap.GetMapSize(); tile++) {
		if (!ApiTile.IsBuildable(tile)) continue;
		if (ApiTown.FoundTown(tile, ApiTown.TOWN_SIZE_SMALL, false, ApiTown.ROAD_LAYOUT_ORIGINAL, null)) return tile;
	}
	return -1;
}

/* A town command, then the state of its town. */
function TownCommand(who, name, town, attempt) {
	Command(who, name, attempt);
	Record(who, "after." + name, TownState("gs", town));
}

/* Every town command of the GameScript. The deity's change the town; in the other modes the
 * same calls show their refusals, and a company performs the town's actions. */
function TownCommands(who) {
	local ids = ProbedIds(ApiTownList());
	local town = ids[0];
	local free = ids[ids.len() - 2];
	Command(who, "town-name-invalid", function() : (free) { return ApiTown.SetName(free, "Nowhere"); });
	Command(who, "town-name-long", function() : (town) { return ApiTown.SetName(town, "A town name of thirty-two charact"); });
	TownCommand(who, "town-name", town, function() : (town) { return ApiTown.SetName(town, "Probe Town"); });
	Command(who, "town-name-taken", function() : (town) { return ApiTown.SetName(town, "Probe Town"); });
	TownCommand(who, "town-name-reset", town, function() : (town) { return ApiTown.SetName(town, null); });
	Command(who, "town-name-empty", function() : (town) { return ApiTown.SetName(town, ""); });
	Command(who, "town-text-invalid", function() : (free) { return ApiTown.SetText(free, "text"); });
	Command(who, "town-text", function() : (town) { return ApiTown.SetText(town, "A text of the probe that does not fit the plan's bytes"); });
	if (ids.len() > 3) Command(who, "town-text-null", function() : (ids) { return ApiTown.SetText(ids[1], null); });
	Command(who, "town-goal-invalid", function() : (free) { return ApiTown.SetCargoGoal(free, 1, 5); });
	Command(who, "town-goal-effect-low", function() : (town) { return ApiTown.SetCargoGoal(town, -1, 5); });
	Command(who, "town-goal-effect-high", function() : (town) { return ApiTown.SetCargoGoal(town, 6, 5); });
	foreach (i, goal in [-5, 1234, 0x100000005]) {
		TownCommand(who, "town-goal-" + goal, town, function() : (town, i, goal) { return ApiTown.SetCargoGoal(town, 1 + i, goal); });
	}
	Command(who, "town-growth-invalid", function() : (free) { return ApiTown.SetGrowthRate(free, 5); });
	foreach (days in [-1, 0, 1, 880, 881, 100000, ApiTown.TOWN_GROWTH_NONE, 5, ApiTown.TOWN_GROWTH_NORMAL]) {
		TownCommand(who, "town-growth-" + days, town, function() : (town, days) { return ApiTown.SetGrowthRate(town, days); });
	}
	Command(who, "town-rating-invalid", function() : (free) { return ApiTown.ChangeRating(free, 0, 5); });
	Command(who, "town-rating-company", function() : (town) { return ApiTown.ChangeRating(town, 14, 5); });
	foreach (delta in [100, 0, -0x10000000000, 0x7FFFFFFF, 650, 0x10000000000, 5000, -5000]) {
		TownCommand(who, "town-rating-" + delta, town, function() : (town, delta) { return ApiTown.ChangeRating(town, 0, delta); });
	}
	Command(who, "town-expand-invalid", function() : (free) { return ApiTown.ExpandTown(free, 1); });
	Command(who, "town-expand-none", function() : (town) { return ApiTown.ExpandTown(town, 0); });
	Command(who, "town-expand-negative", function() : (town) { return ApiTown.ExpandTown(town, -1); });
	TownCommand(who, "town-expand", town, function() : (town) { return ApiTown.ExpandTown(town, 1); });
	TownRefusals(who);
	foreach (action in [ApiTown.TOWN_ACTION_ADVERTISE_SMALL, ApiTown.TOWN_ACTION_ADVERTISE_LARGE, ApiTown.TOWN_ACTION_ROAD_REBUILD,
			ApiTown.TOWN_ACTION_BUILD_STATUE, ApiTown.TOWN_ACTION_FUND_BUILDINGS, ApiTown.TOWN_ACTION_BUY_RIGHTS, ApiTown.TOWN_ACTION_BRIBE]) {
		TownCommand(who, "town-action-" + action, town, function() : (town, action) { return ApiTown.PerformTownAction(town, action); });
	}
	local site = TownSite();
	Record(who, "town-site", site);
	if (site >= 0) {
		/* The deity names its town; a company's takes the name generated for it. */
		local name = who == "gs.deity.exec" ? "Probe Founded" : null;
		TownCommand(who, "town-found", free, function() : (site, name) { return ApiTown.FoundTown(site, ApiTown.TOWN_SIZE_SMALL, true, ApiTown.ROAD_LAYOUT_3x3, name); });
	}
	Record(who, "town.commands-done", ApiTown.GetTownCount());
}
