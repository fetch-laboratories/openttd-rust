/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * The station API: every query of ApiStation, ApiBaseStation, ApiWaypoint and ApiAirport, the
 * station, waypoint, depot and tile lists, and in the two company roles the commands on the
 * stations vehicles.nut built. */

/* Values of a station or waypoint type: each bit, several at once, none and unlisted ones. */
STATION_TYPES <- [-1, 0, 1, 2, 3, 4, 8, 16, 24, 31, 32, 128, 256];
/* The airport types and both sides of them. */
AIRPORT_TYPES <- [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 127, 128, 254, 255, 256];

/* Each item of a list with its value. */
function ValueText(list) {
	local text = list.Count() + ":";
	foreach (item, value in list) text += " " + item + "=" + value;
	return text;
}

/* The count and a digest of a tile list, which can hold hundreds of tiles. */
function TileListText(list) {
	list.Sort(ApiList.SORT_BY_ITEM, true);
	local digest = 0;
	foreach (tile, value in list) digest = (digest * 31 + tile) % 1000003;
	return list.Count() + ":" + digest;
}

/* The queries of one station or waypoint ID; the AI API leaves the owner out. */
function StationText(st) {
	return "" + Num(ApiBaseStation.IsValidBaseStation(st)) + Num(ApiStation.IsValidStation(st)) + Num(ApiWaypoint.IsValidWaypoint(st)) +
		" name=" + Num(ApiBaseStation.GetName(st)) +
		" owner=" + ("GetOwner" in ApiBaseStation ? ApiBaseStation.GetOwner(st) : "none") +
		" at=" + ApiBaseStation.GetLocation(st) + " built=" + ApiBaseStation.GetConstructionDate(st) +
		" radius=" + ApiStation.GetStationCoverageRadius(st) + " town=" + ApiStation.GetNearestTown(st) +
		" closed=" + Num(ApiStation.IsAirportClosed(st)) +
		" types=" + EngineSweep(STATION_TYPES, function(t) : (st) { return ApiStation.HasStationType(st, t); }) +
		" waypoints=" + EngineSweep(STATION_TYPES, function(t) : (st) { return ApiWaypoint.HasWaypointType(st, t); }) +
		" roads=" + EngineSweep([-1, 0, 1, 2, 63, 64], function(t) : (st) { return ApiStation.HasRoadType(st, t); }) +
		" towns=" + EngineSweep([-1, 0, 1, 2, 3], function(t) : (st) { return ApiStation.IsWithinTownInfluence(st, t); }) +
		" distance=" + EngineSweep(BoundaryTiles(), function(t) : (st) { return ApiStation.GetDistanceManhattanToTile(st, t) + "/" + ApiStation.GetDistanceSquareToTile(st, t); }) +
		" " + ApiError.GetLastErrorString();
}

/* The cargo queries of one station, with each origin and next hop. */
function StationCargoText(st) {
	local text = "";
	foreach (c in [-1, 0, 1, 2, 5, 63, 64]) {
		text += " " + c + "=" + Num(ApiStation.HasCargoRating(st, c)) + ":" + ApiStation.GetCargoRating(st, c) +
			":" + ApiStation.GetCargoWaiting(st, c) + ":" + ApiStation.GetCargoPlanned(st, c);
		foreach (other in [ApiStation.STATION_INVALID, 0, 1, 2, 24]) {
			text += "," + ApiStation.GetCargoWaitingFrom(st, other, c) + "/" + ApiStation.GetCargoWaitingVia(st, other, c) +
				"/" + ApiStation.GetCargoWaitingFromVia(st, other, st, c) + "/" + ApiStation.GetCargoWaitingFromVia(st, st, other, c) +
				"/" + ApiStation.GetCargoPlannedFrom(st, other, c) + "/" + ApiStation.GetCargoPlannedVia(st, other, c) +
				"/" + ApiStation.GetCargoPlannedFromVia(st, other, st, c) + "/" + ApiStation.GetCargoPlannedFromVia(st, st, other, c);
		}
	}
	return text;
}

/* The cargo lists of one station and cargo: each mode and selector, and the named classes. */
function StationCargoLists(st, c, other) {
	local text = "";
	foreach (mode in [ApiStationList_Cargo.CM_WAITING, ApiStationList_Cargo.CM_PLANNED]) {
		foreach (selector in [ApiStationList_Cargo.CS_BY_FROM, ApiStationList_Cargo.CS_VIA_BY_FROM, ApiStationList_Cargo.CS_BY_VIA, ApiStationList_Cargo.CS_FROM_BY_VIA]) {
			text += " | " + ValueText(ApiStationList_Cargo(mode, selector, st, c, other));
		}
	}
	foreach (list in [
		ApiStationList_CargoWaiting(ApiStationList_Cargo.CS_BY_VIA, st, c, other), ApiStationList_CargoPlanned(ApiStationList_Cargo.CS_BY_VIA, st, c, other),
		ApiStationList_CargoWaitingByFrom(st, c), ApiStationList_CargoWaitingViaByFrom(st, c, other),
		ApiStationList_CargoWaitingByVia(st, c), ApiStationList_CargoWaitingFromByVia(st, c, other),
		ApiStationList_CargoPlannedByFrom(st, c), ApiStationList_CargoPlannedViaByFrom(st, c, other),
		ApiStationList_CargoPlannedByVia(st, c), ApiStationList_CargoPlannedFromByVia(st, c, other)]) {
		text += " | " + ValueText(list);
	}
	return text;
}

/* The airport types' figures, and the noise and town of each at open tiles, the map's edges and
 * off the map. */
function ProbeAirportTypes(who) {
	local size = ApiMap.GetMapSizeX();
	local tiles = BoundaryTiles();
	foreach (xy in [[1, 1], [20, 30], [40, 12], [size - 2, size - 2], [size - 6, 20], [20, size - 6], [size - 5, 20], [20, size - 4]]) tiles.append(ApiMap.GetTileIndex(xy[0], xy[1]));
	foreach (type in AIRPORT_TYPES) {
		Record(who, "airport.type " + type, "" + Num(ApiAirport.IsValidAirportType(type)) + Num(ApiAirport.IsAirportInformationAvailable(type)) +
			" " + ApiAirport.GetPrice(type) + " " + ApiAirport.GetAirportWidth(type) + "x" + ApiAirport.GetAirportHeight(type) +
			" radius=" + ApiAirport.GetAirportCoverageRadius(type) + " helipads=" + ApiAirport.GetAirportNumHelipads(type) +
			" maintenance=" + ApiAirport.GetMaintenanceCostFactor(type) + ":" + ApiAirport.GetMonthlyMaintenanceCost(type) +
			" sites=" + EngineSweep(tiles, function(t) : (type) { return ApiAirport.GetNoiseLevelIncrease(t, type) + "/" + ApiAirport.GetNearestTown(t, type); }));
	}
}

/* The tile queries at every station tile and both ends of the map. The original reads the
 * station of a tile without a check for its hangars, so a waypoint's tile is left out there. */
function ProbeStationTiles(who) {
	local text = "";
	local tiles = BoundaryTiles();
	for (local t = 0; t < ApiMap.GetMapSize(); t++) if (ApiTile.IsStationTile(t)) tiles.append(t);
	foreach (t in tiles) {
		text += " " + t + "=" + ApiStation.GetStationID(t) + ":" + ApiWaypoint.GetWaypointID(t) + ":" + Num(ApiAirport.IsHangarTile(t)) + Num(ApiAirport.IsAirportTile(t)) + ":" + ApiAirport.GetAirportType(t);
		if (ApiWaypoint.GetWaypointID(t) == ApiStation.STATION_INVALID) text += ":" + ApiAirport.GetNumHangars(t) + ":" + ApiAirport.GetHangarOfAirport(t);
	}
	Record(who, "station.tiles", text + " " + ApiError.GetLastErrorString());
}

function ProbeStations(who) {
	Record(who, "station.coverage", EngineSweep(STATION_TYPES, function(t) { return ApiStation.GetCoverageRadius(t); }));
	for (local st = -1; st <= 24; st++) {
		Record(who, "station " + st, StationText(st));
		if (st > 0 && !ApiStation.IsValidStation(st)) continue;
		Record(who, "station.cargo " + st, StationCargoText(st));
		local text = "";
		foreach (c in [0, 2, 63]) text += " " + c + "=" + StationCargoLists(st, c, 0);
		Record(who, "station.cargo-lists " + st, text);
		text = "";
		foreach (type in STATION_TYPES) text += " " + type + "=" + TileListText(ApiTileList_StationType(st, type));
		Record(who, "station.tile-lists " + st, text + " coverage=" + TileListText(ApiTileList_StationCoverage(st)));
	}
	ProbeStationTiles(who);
	ProbeAirportTypes(who);

	local text = "";
	foreach (type in STATION_TYPES) text += " " + type + "=" + ListText(ApiStationList(type)) + "/" + ListText(ApiWaypointList(type));
	Record(who, "station.list type", text + " " + ApiError.GetLastErrorString());
	text = "";
	for (local v = -1; v <= VEHICLE_SWEEP; v++) text += " " + v + "=" + ListText(ApiStationList_Vehicle(v)) + "/" + ListText(ApiWaypointList_Vehicle(v));
	Record(who, "station.list vehicle", text);
	text = "";
	foreach (type in [-1, 0, 1, 2, 3, 4, 255]) text += " " + type + "=" + ListText(ApiDepotList(type));
	Record(who, "station.list depot", text + " " + ApiError.GetLastErrorString());

	local industries = [-1, 0xFFFF];
	foreach (industry, value in ApiIndustryList()) industries.append(industry);
	foreach (industry in industries) {
		text = "";
		foreach (radius in [-1, 0, 1, 10]) text += " " + radius + "=" + TileListText(ApiTileList_IndustryAccepting(industry, radius)) + "/" + TileListText(ApiTileList_IndustryProducing(industry, radius));
		Record(who, "station.industry " + industry, text);
	}
}

/* Each command with invalid arguments; st is a station without an airport, or invalid. */
function ProbeStationRefusals(who, st) {
	local none = 0xFFF0;
	local size = ApiMap.GetMapSize();
	/* A town's centre is a road: no airport stands there, and the command itself refuses one. */
	local open = ApiTown.GetLocation(0);
	Command(who, "station-close-none", function() : (none) { return ApiStation.OpenCloseAirport(none); });
	Command(who, "station-close-road", function() : (st) { return ApiStation.OpenCloseAirport(st); });
	Command(who, "station-name-none", function() : (none) { return ApiBaseStation.SetName(none, "name"); });
	Command(who, "station-name-null", function() : (st) { return ApiBaseStation.SetName(st, null); });
	Command(who, "station-name-empty", function() : (st) { return ApiBaseStation.SetName(st, ""); });
	Command(who, "station-name-long", function() : (st) { return ApiBaseStation.SetName(st, "A name of thirty-two characters."); });
	Command(who, "station-airport-off-map", function() : (size) { return ApiAirport.BuildAirport(size, ApiAirport.AT_SMALL, ApiStation.STATION_NEW); });
	foreach (type in [-1, 9, 10, 128, 254]) {
		Command(who, "station-airport-type " + type, function() : (open, type) { return ApiAirport.BuildAirport(open, type, ApiStation.STATION_NEW); });
	}
	Command(who, "station-airport-join-none", function() : (open, none) { return ApiAirport.BuildAirport(open, ApiAirport.AT_SMALL, none); });
	Command(who, "station-airport-join", function() : (open, st) { return ApiAirport.BuildAirport(open, ApiAirport.AT_SMALL, st); });
	Command(who, "station-airport-adjacent", function() : (open) { return ApiAirport.BuildAirport(open, ApiAirport.AT_SMALL, ApiStation.STATION_JOIN_ADJACENT); });
	Command(who, "station-remove-off-map", function() : (size) { return ApiAirport.RemoveAirport(size); });
	Command(who, "station-remove-road", function() : (open) { return ApiAirport.RemoveAirport(open); });
}

/* A name of 31 characters, the longest a station takes, that ends in letter. */
function LongName(who, letter) {
	local name = who + " ";
	while (name.len() < 31) name += letter;
	return name;
}

/* The company's airport closed and opened, and a station and a waypoint renamed. A name of 31
 * characters does not fit in the 32 bytes a command's arguments have in place. */
function ProbeStationCommands(who) {
	local airport = ApiStationList(ApiStation.STATION_AIRPORT).Begin();
	local waypoint = ApiWaypointList(ApiWaypoint.WAYPOINT_RAIL).Begin();
	local stops = ApiStationList(ApiStation.STATION_BUS_STOP | ApiStation.STATION_TRUCK_STOP);
	Record(who, "station.sites", airport + " " + waypoint + " " + stops.Begin());
	Command(who, "station-close", function() : (airport) { return ApiStation.OpenCloseAirport(airport); });
	Record(who, "station.closed", StationText(airport));
	Command(who, "station-open", function() : (airport) { return ApiStation.OpenCloseAirport(airport); });
	Record(who, "station.opened", StationText(airport));
	foreach (pair in [["station", airport], ["waypoint", waypoint]]) {
		local kind = pair[0], st = pair[1];
		/* Without a byte order mark the game reads a script a byte at a time: this letter's two
		 * bytes are two characters, each two bytes long in the name. */
		local wide = "";
		for (local i = 0; i < 15; i++) wide += "é";
		wide += kind == "station" ? "s" : "w";
		foreach (named in [["short", kind + " " + who], ["wide", wide], ["long", LongName(who, kind == "station" ? "s" : "w")]]) {
			local length = named[0], name = named[1];
			Command(who, "station-name-" + kind + "-" + length, function() : (st, name) { return ApiBaseStation.SetName(st, name); });
			Record(who, "station.named " + kind + " " + length, Num(ApiBaseStation.GetName(st)) + " first=" + Num(ApiBaseStation.GetName(0)));
		}
	}
	Command(who, "station-name-taken", function() : (stops, who) { return ApiBaseStation.SetName(stops.Begin(), LongName(who, "s")); });
	ProbeStationRefusals(who, stops.Begin());
	Record(who, "station.commands-done", ApiController.GetTick());
}
