/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * The vehicle API: every ApiVehicle query over the pool's first IDs and both sides of them,
 * the vehicle lists, and in the two company roles the commands on vehicles they build. */

/* The pool IDs the getters sweep: more than the probe's vehicles take. */
VEHICLE_SWEEP <- 40;

/* Every getter of one vehicle ID; the AI API leaves the owner out. */
function VehicleText(v) {
	local cargoes = [-1, 0, 1, 2, 5, 11, 63, 64];
	local n = ApiVehicle.GetNumWagons(v);
	local wagons = "";
	foreach (w in [-1, 0, n - 1, n]) wagons += " " + w + ":" + ApiVehicle.GetWagonEngineType(v, w) + ":" + ApiVehicle.GetWagonAge(v, w);
	return "" + Num(ApiVehicle.IsValidVehicle(v)) + Num(ApiVehicle.IsPrimaryVehicle(v)) +
		Num(ApiVehicle.IsInDepot(v)) + Num(ApiVehicle.IsStoppedInDepot(v)) +
		Num(ApiVehicle.IsArticulated(v)) + Num(ApiVehicle.HasSharedOrders(v)) +
		" name=" + Num(ApiVehicle.GetName(v)) +
		" owner=" + ("GetOwner" in ApiVehicle ? ApiVehicle.GetOwner(v) : "none") +
		" at=" + ApiVehicle.GetLocation(v) +
		" engine=" + ApiVehicle.GetEngineType(v) + ":" + ApiVehicle.GetVehicleType(v) + ":" + ApiVehicle.GetRoadType(v) +
		" unit=" + ApiVehicle.GetUnitNumber(v) + ":" + ApiVehicle.GetGroupID(v) +
		" age=" + ApiVehicle.GetAge(v) + ":" + ApiVehicle.GetMaxAge(v) + ":" + ApiVehicle.GetAgeLeft(v) +
		" speed=" + ApiVehicle.GetCurrentSpeed(v) + " state=" + ApiVehicle.GetState(v) +
		" money=" + ApiVehicle.GetRunningCost(v) + ":" + ApiVehicle.GetProfitThisYear(v) + ":" + ApiVehicle.GetProfitLastYear(v) + ":" + ApiVehicle.GetCurrentValue(v) +
		" reliability=" + ApiVehicle.GetReliability(v) +
		" distance=" + ApiVehicle.GetMaximumOrderDistance(v) +
		" length=" + ApiVehicle.GetLength(v) + ":" + n +
		" wagons=" + wagons +
		" capacity=" + EngineSweep(cargoes, function(c) : (v) { return ApiVehicle.GetCapacity(v, c); }) +
		" load=" + EngineSweep(cargoes, function(c) : (v) { return ApiVehicle.GetCargoLoad(v, c); }) +
		" refit=" + EngineSweep(cargoes, function(c) : (v) { return ApiVehicle.GetRefitCapacity(v, c); }) +
		" " + ApiError.GetLastErrorString();
}

/* The station list's text, or what its constructor throws. */
function StationListText(station, type) {
	try {
		return ListText(ApiVehicleList_Station(station, type));
	} catch (error) {
		return "throws " + error;
	}
}

/* The getters, the seven lists over the IDs the lists take, and the disabled types. */
function ProbeVehicles(who) {
	for (local v = -1; v <= VEHICLE_SWEEP; v++) Record(who, "vehicle " + v, VehicleText(v));
	local text = "";
	foreach (type in [-1, 0, 1, 2, 3, 4, 255]) text += " " + type + ":" + Num(ApiGameSettings.IsDisabledVehicleType(type));
	Record(who, "vehicle.disabled", text);
	Record(who, "vehicle.list all", ListText(ApiVehicleList()) + " " + ApiError.GetLastErrorString());
	for (local st = -1; st <= 24; st++) {
		text = Num(ApiBaseStation.IsValidBaseStation(st)) + "" + Num(ApiWaypoint.IsValidWaypoint(st)) + " " + ListText(ApiVehicleList_Station(st));
		foreach (type in [-1, 0, 1, 2, 3, 4, 255, "text"]) text += " | " + StationListText(st, type);
		Record(who, "vehicle.list station " + st, text + " | " + ListText(ApiVehicleList_Waypoint(st)) + " " + ApiError.GetLastErrorString());
	}
	local depots = "";
	foreach (t in BoundaryTiles()) depots += " " + t + "=" + ListText(ApiVehicleList_Depot(t));
	for (local t = 0; t < ApiMap.GetMapSize(); t++) {
		local list = ApiVehicleList_Depot(t);
		if (list.Count() != 0 || ApiRail.IsRailDepotTile(t) || ApiRoad.IsRoadDepotTile(t) || ApiMarine.IsWaterDepotTile(t)) depots += " " + t + "=" + ListText(list);
	}
	Record(who, "vehicle.list depot", depots + " " + ApiError.GetLastErrorString());
	text = "";
	for (local v = -1; v <= VEHICLE_SWEEP; v++) text += " " + v + "=" + ListText(ApiVehicleList_SharedOrders(v));
	Record(who, "vehicle.list shared", text);
	text = "";
	foreach (group in [-1, 0, 1, 2, 3, ApiGroup.GROUP_ALL, ApiGroup.GROUP_DEFAULT, ApiGroup.GROUP_INVALID]) {
		text += " " + group + "=" + Num(ApiGroup.IsValidGroup(group)) + ":" + ListText(ApiVehicleList_Group(group));
	}
	Record(who, "vehicle.list group", text + " " + ApiError.GetLastErrorString());
	text = "";
	foreach (type in [-1, 0, 1, 2, 3, 4, 255]) text += " " + type + "=" + ListText(ApiVehicleList_DefaultGroup(type));
	Record(who, "vehicle.list default", text + " " + ApiError.GetLastErrorString());
}

/* Each command with an invalid vehicle, wagon, engine and cargo; v and train are valid in the
 * company roles, and depot is a depot tile there. */
function ProbeVehicleRefusals(who, v, train, depot, engine) {
	local none = 0xFFFFF;
	Command(who, "vehicle-build-engine", function() : (depot) { return ApiVehicle.BuildVehicle(depot, 0xFFFF) != ApiVehicle.VEHICLE_INVALID; });
	Command(who, "vehicle-build-off-map", function() : (engine) { return ApiVehicle.BuildVehicle(ApiMap.GetMapSize(), engine) != ApiVehicle.VEHICLE_INVALID; });
	Command(who, "vehicle-build-refit-cargo", function() : (depot, engine) { return ApiVehicle.BuildVehicleWithRefit(depot, engine, 63) != ApiVehicle.VEHICLE_INVALID; });
	Command(who, "vehicle-build-refit-engine", function() : (depot) { return ApiVehicle.BuildVehicleWithRefit(depot, 0xFFFF, 0) != ApiVehicle.VEHICLE_INVALID; });
	Command(who, "vehicle-clone-none", function() : (depot, none) { return ApiVehicle.CloneVehicle(depot, none, true) != ApiVehicle.VEHICLE_INVALID; });
	Command(who, "vehicle-move-none", function() : (none) { return ApiVehicle.MoveWagon(none, 0, -1, 0); });
	Command(who, "vehicle-move-road", function() : (v) { return ApiVehicle.MoveWagon(v, 0, -1, 0); });
	Command(who, "vehicle-move-past", function() : (train) { return ApiVehicle.MoveWagon(train, 100, -1, 0); });
	Command(who, "vehicle-move-dest-none", function() : (train) { return ApiVehicle.MoveWagonChain(train, 0, -2, 0); });
	Command(who, "vehicle-move-dest-road", function() : (train, v) { return ApiVehicle.MoveWagonChain(train, 0, v, 0); });
	Command(who, "vehicle-move-dest-past", function() : (train) { return ApiVehicle.MoveWagonChain(train, 0, train, 100); });
	Command(who, "vehicle-refit-none", function() : (none) { return ApiVehicle.RefitVehicle(none, 0); });
	Command(who, "vehicle-refit-cargo", function() : (v) { return ApiVehicle.RefitVehicle(v, 63); });
	Command(who, "vehicle-sell-none", function() : (none) { return ApiVehicle.SellVehicle(none); });
	Command(who, "vehicle-sell-wagon-none", function() : (none) { return ApiVehicle.SellWagon(none, 0); });
	Command(who, "vehicle-sell-wagon-road", function() : (v) { return ApiVehicle.SellWagon(v, 0); });
	Command(who, "vehicle-sell-wagon-past", function() : (train) { return ApiVehicle.SellWagonChain(train, 100); });
	Command(who, "vehicle-depot-none", function() : (none) { return ApiVehicle.SendVehicleToDepot(none); });
	Command(who, "vehicle-service-none", function() : (none) { return ApiVehicle.SendVehicleToDepotForServicing(none); });
	Command(who, "vehicle-start-none", function() : (none) { return ApiVehicle.StartStopVehicle(none); });
	Command(who, "vehicle-reverse-none", function() : (none) { return ApiVehicle.ReverseVehicle(none); });
	Command(who, "vehicle-name-none", function() : (none) { return ApiVehicle.SetName(none, "name"); });
	Command(who, "vehicle-name-null", function() : (v) { return ApiVehicle.SetName(v, null); });
	Command(who, "vehicle-name-empty", function() : (v) { return ApiVehicle.SetName(v, ""); });
	Command(who, "vehicle-name-long", function() : (v) { return ApiVehicle.SetName(v, "A name of thirty-two characters."); });
	/* A command its own checks refuse leaves the capacity's -1 in an unsigned number. */
	Record(who, "vehicle.build-capacity engine", ApiVehicle.GetBuildWithRefitCapacity(depot, 0xFFFF, 0));
	Record(who, "vehicle.build-capacity cargo", ApiVehicle.GetBuildWithRefitCapacity(depot, engine, 63));
	Record(who, "vehicle.build-capacity no-depot", ApiVehicle.GetBuildWithRefitCapacity(ApiMap.GetTileIndex(1, 1), engine, ApiEngine.GetCargoType(engine)));
	Record(who, "vehicle.build-capacity off-map", ApiVehicle.GetBuildWithRefitCapacity(ApiMap.GetMapSize(), engine, ApiEngine.GetCargoType(engine)));
	Record(who, "vehicle.build-capacity depot", EngineSweep([0, 1, 2, 5, 11], function(c) : (depot, engine) { return ApiVehicle.GetBuildWithRefitCapacity(depot, engine, c); }));
}

/* The first engine of the type, by ID in the order asked for, that the company may build and
 * accept takes, or an invalid one. */
function FirstEngine(type, ascending, accept) {
	local list = ApiEngineList(type);
	list.Sort(ApiList.SORT_BY_ITEM, ascending);
	foreach (e, value in list) {
		if (ApiEngine.IsBuildable(e) && accept(e)) return e;
	}
	return 0xFFFF;
}

/* Whether the 4x3 tiles of a small airport at tile are flat and equally high. */
function IsAirportFlat(tile) {
	for (local i = 0; i < 12; i++) {
		local t = tile + i % 4 + i / 4 * ApiMap.GetMapSizeX();
		if (ApiTile.GetSlope(t) != ApiTile.SLOPE_FLAT || ApiTile.GetMinHeight(t) != ApiTile.GetMinHeight(tile)) return false;
	}
	return true;
}

/* A flat site for a small airport outside every town's authority, levelled where one attempt
 * is enough, or -1. */
function AirportSite(who) {
	for (local tile = ApiMap.GetTileIndex(1, 1); tile < ApiMap.GetMapSize(); tile++) {
		if (!ApiTile.IsBuildableRectangle(tile, 5, 4) || ApiTown.IsValidTown(ApiTile.GetTownAuthority(tile))) continue;
		if (!IsAirportFlat(tile)) Command(who, "vehicle-airport-level", function() : (tile) { return ApiTile.LevelTiles(tile, tile + 4 + 3 * ApiMap.GetMapSizeX()); });
		if (IsAirportFlat(tile)) return tile;
	}
	return -1;
}

/* Build a vehicle and keep its ID in the table under name. */
function BuildProbeVehicle(who, ids, name, depot, engine) {
	Command(who, "vehicle-build-" + name, function() : (ids, name, depot, engine) {
		ids[name] <- ApiVehicle.BuildVehicle(depot, engine);
		return ApiVehicle.IsValidVehicle(ids[name]);
	});
}

/* The company's own depots and stops on open columns, vehicles in them, and each command. */
function ProbeVehicleCommands(who) {
	local sx = ApiMap.GetMapSizeX();
	local start = ApiMap.GetTileIndex(1, 1);
	local ids = {};
	ApiRoad.SetCurrentRoadType(0);
	ApiRail.SetCurrentRailType(0);

	/* The last road vehicle: ProbeEngineControl disables the first, which must have no vehicle. */
	local bus = FirstEngine(ApiVehicle.VT_ROAD, false, function(e) { return ApiEngine.CanRunOnRoad(e, 0); });
	local stop = ApiRoad.GetRoadVehicleTypeForCargo(ApiEngine.GetCargoType(bus));
	local road = OpenColumn(start, 5);
	Command(who, "vehicle-road", function() : (road, sx) { return ApiRoad.BuildRoad(road + sx, road + 4 * sx); });
	Command(who, "vehicle-road-depot", function() : (road, sx) { return ApiRoad.BuildRoadDepot(road, road + sx); });
	Command(who, "vehicle-road-stop", function() : (road, sx, stop) { return ApiRoad.BuildDriveThroughRoadStation(road + 3 * sx, road + 4 * sx, stop, ApiStation.STATION_NEW); });
	local rail = OpenColumn(start, 4);
	Command(who, "vehicle-rail", function() : (rail, sx) { return ApiRail.BuildRail(rail, rail + sx, rail + 4 * sx); });
	Command(who, "vehicle-rail-depot", function() : (rail, sx) { return ApiRail.BuildRailDepot(rail, rail + sx); });
	Command(who, "vehicle-rail-waypoint", function() : (rail, sx) { return ApiRail.BuildRailWaypoint(rail + 2 * sx); });
	Command(who, "vehicle-rail-remove", function() : (rail, sx) { return ApiRail.RemoveRailTrack(rail + 3 * sx, ApiRail.RAILTRACK_NW_SE); });
	Command(who, "vehicle-rail-station", function() : (rail, sx) { return ApiRail.BuildRailStation(rail + 3 * sx, ApiRail.RAILTRACK_NW_SE, 1, 1, ApiStation.STATION_NEW); });
	local water = OpenColumn(start, 3);
	foreach (i in [0, 1, 2]) {
		Command(who, "vehicle-canal-" + i, function() : (water, sx, i) { return ApiMarine.BuildCanal(water + i * sx); });
	}
	Command(who, "vehicle-water-depot", function() : (water, sx) { return ApiMarine.BuildWaterDepot(water, water + sx); });

	local loco = FirstEngine(ApiVehicle.VT_RAIL, true, function(e) { return !ApiEngine.IsWagon(e) && ApiEngine.CanRunOnRail(e, 0); });
	local wagon = FirstEngine(ApiVehicle.VT_RAIL, true, function(e) { return ApiEngine.IsWagon(e) && ApiEngine.CanRunOnRail(e, 0); });
	local ship = FirstEngine(ApiVehicle.VT_WATER, true, function(e) { return true; });
	Record(who, "vehicle.sites", road + " " + rail + " " + water + " engines " + bus + " " + loco + " " + wagon + " " + ship);
	{
		local mode = ApiTestMode();
		Command(who, "vehicle-build-estimate", function() : (road, bus) { return ApiVehicle.BuildVehicle(road, bus) == 0; });
		mode = null;
	}

	BuildProbeVehicle(who, ids, "bus", road, bus);
	Command(who, "vehicle-order-stop", function() : (ids, road, sx) { return ApiOrder.AppendOrder(ids.bus, road + 3 * sx, ApiOrder.OF_NONE); });
	Command(who, "vehicle-order-depot", function() : (ids, road) { return ApiOrder.AppendOrder(ids.bus, road, ApiOrder.OF_NONE); });
	Command(who, "vehicle-clone-shared", function() : (ids, road) {
		ids.shared <- ApiVehicle.CloneVehicle(road, ids.bus, true);
		return ApiVehicle.IsValidVehicle(ids.shared);
	});
	Command(who, "vehicle-clone", function() : (ids, road) {
		ids.copy <- ApiVehicle.CloneVehicle(road, ids.bus, false);
		return ApiVehicle.IsValidVehicle(ids.copy);
	});
	Command(who, "vehicle-group", function() : (ids) {
		ids.group <- ApiGroup.CreateGroup(ApiVehicle.VT_ROAD, ApiGroup.GROUP_INVALID);
		return ApiGroup.IsValidGroup(ids.group);
	});
	Command(who, "vehicle-group-move", function() : (ids) { return ApiGroup.MoveVehicle(ids.group, ids.bus); });
	Command(who, "vehicle-build-refit", function() : (ids, road, bus) {
		ids.refit <- ApiVehicle.BuildVehicleWithRefit(road, bus, ApiEngine.GetCargoType(bus));
		return ApiVehicle.IsValidVehicle(ids.refit);
	});
	Command(who, "vehicle-refit", function() : (ids, bus) { return ApiVehicle.RefitVehicle(ids.refit, ApiEngine.GetCargoType(bus)); });
	Command(who, "vehicle-sell", function() : (ids) { return ApiVehicle.SellVehicle(ids.refit); });

	/* Five wagons join one free chain; their first is the chain's vehicle. */
	BuildProbeVehicle(who, ids, "train", rail, loco);
	BuildProbeVehicle(who, ids, "wagon", rail, wagon);
	for (local i = 1; i < 5; i++) {
		Command(who, "vehicle-build-wagon-" + i, function() : (rail, wagon) { return ApiVehicle.BuildVehicle(rail, wagon) != ApiVehicle.VEHICLE_INVALID; });
	}
	local chain = function() : (ids) { return ApiVehicle.GetNumWagons(ids.train) + " " + ApiVehicle.GetNumWagons(ids.wagon); };
	Record(who, "vehicle.chain built", chain());
	Command(who, "vehicle-move-wagon", function() : (ids) { return ApiVehicle.MoveWagon(ids.wagon, 1, ids.train, 0); });
	Record(who, "vehicle.chain moved", chain());
	Command(who, "vehicle-move-chain", function() : (ids) { return ApiVehicle.MoveWagonChain(ids.wagon, 2, ids.train, 1); });
	Record(who, "vehicle.chain chained", chain());
	Command(who, "vehicle-sell-wagon", function() : (ids) { return ApiVehicle.SellWagon(ids.train, 1); });
	Record(who, "vehicle.chain sold", chain());
	Command(who, "vehicle-sell-wagon-chain", function() : (ids) { return ApiVehicle.SellWagonChain(ids.train, 2); });
	Record(who, "vehicle.chain ended", chain());
	/* A negative wagon is the first unit. */
	Command(who, "vehicle-move-negative", function() : (ids) { return ApiVehicle.MoveWagon(ids.wagon, -5, ids.train, -7); });
	Record(who, "vehicle.chain negative", chain());
	Command(who, "vehicle-order-station", function() : (ids, rail, sx) { return ApiOrder.AppendOrder(ids.train, rail + 3 * sx, ApiOrder.OF_NONE); });
	Command(who, "vehicle-order-waypoint", function() : (ids, rail, sx) { return ApiOrder.AppendOrder(ids.train, rail + 2 * sx, ApiOrder.OF_NONE); });
	Command(who, "vehicle-order-rail-depot", function() : (ids, rail) { return ApiOrder.AppendOrder(ids.train, rail, ApiOrder.OF_NONE); });
	BuildProbeVehicle(who, ids, "ship", water, ship);
	Command(who, "vehicle-order-water-depot", function() : (ids, water) { return ApiOrder.AppendOrder(ids.ship, water, ApiOrder.OF_NONE); });

	/* An airport's hangar is a depot whose order names the station. */
	local site = AirportSite(who);
	Command(who, "vehicle-airport", function() : (site) { return ApiAirport.BuildAirport(site, ApiAirport.AT_SMALL, ApiStation.STATION_NEW); });
	local hangar = ApiAirport.GetHangarOfAirport(site);
	local plane = FirstEngine(ApiVehicle.VT_AIR, true, function(e) { return ApiEngine.GetPlaneType(e) == ApiAirport.PT_SMALL_PLANE; });
	Record(who, "vehicle.airport", site + " " + hangar + " " + plane);
	BuildProbeVehicle(who, ids, "plane", hangar, plane);
	Command(who, "vehicle-order-hangar", function() : (ids, hangar) { return ApiOrder.AppendOrder(ids.plane, hangar, ApiOrder.OF_NONE); });
	Record(who, "vehicle.list hangar", ListText(ApiVehicleList_Depot(hangar)) + " | " + ListText(ApiVehicleList_Depot(site)));

	ProbeVehicleRefusals(who, ids.bus, ids.train, road, bus);
	Command(who, "vehicle-reverse-ship", function() : (ids) { return ApiVehicle.ReverseVehicle(ids.ship); });
	Command(who, "vehicle-start-free-wagon", function() : (rail, wagon, ids) {
		ids.free <- ApiVehicle.BuildVehicle(rail, wagon);
		return ApiVehicle.StartStopVehicle(ids.free);
	});
	Command(who, "vehicle-name", function() : (ids, who) { return ApiVehicle.SetName(ids.bus, "Bus of " + who); });
	Command(who, "vehicle-name-taken", function() : (ids, who) { return ApiVehicle.SetName(ids.train, "Bus of " + who); });
	Command(who, "vehicle-start-bus", function() : (ids) { return ApiVehicle.StartStopVehicle(ids.bus); });
	Command(who, "vehicle-start-train", function() : (ids) { return ApiVehicle.StartStopVehicle(ids.train); });
	Command(who, "vehicle-start-ship", function() : (ids) { return ApiVehicle.StartStopVehicle(ids.ship); });
	foreach (tick in [10, 30, 60]) {
		ApiController.Sleep(tick);
		foreach (name in ["bus", "train", "ship"]) Record(who, "vehicle.moving " + name + " " + tick, VehicleText(ids[name]));
	}
	Command(who, "vehicle-reverse-bus", function() : (ids) { return ApiVehicle.ReverseVehicle(ids.bus); });
	Command(who, "vehicle-reverse-train", function() : (ids) { return ApiVehicle.ReverseVehicle(ids.train); });
	Command(who, "vehicle-service", function() : (ids) { return ApiVehicle.SendVehicleToDepotForServicing(ids.bus); });
	Command(who, "vehicle-depot", function() : (ids) { return ApiVehicle.SendVehicleToDepot(ids.ship); });
	Record(who, "vehicle.commands-done", ApiController.GetTick());
}
