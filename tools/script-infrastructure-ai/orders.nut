/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * The order API: every ApiOrder query of each vehicle's orders, the order commands on the
 * vehicles of vehicles.nut in the two company roles, and the date, random and NewGRF calls. */

/* Every getter of one order. GetOrderRefit reads a null order at ORDER_CURRENT of a vehicle
 * without orders, which ends the original game. */
function OrderText(v, p) {
	local bare = p == ApiOrder.ORDER_CURRENT && ApiOrder.GetOrderCount(v) == 0;
	return "" + Num(ApiOrder.IsValidVehicleOrder(v, p)) + Num(ApiOrder.IsGotoStationOrder(v, p)) +
		Num(ApiOrder.IsGotoDepotOrder(v, p)) + Num(ApiOrder.IsGotoWaypointOrder(v, p)) +
		Num(ApiOrder.IsConditionalOrder(v, p)) + Num(ApiOrder.IsVoidOrder(v, p)) + Num(ApiOrder.IsRefitOrder(v, p)) +
		" at=" + ApiOrder.ResolveOrderPosition(v, p) + ":" + ApiOrder.GetOrderDestination(v, p) +
		" flags=" + ApiOrder.GetOrderFlags(v, p) +
		" jump=" + ApiOrder.GetOrderJumpTo(v, p) + ":" + ApiOrder.GetOrderCondition(v, p) + ":" + ApiOrder.GetOrderCompareFunction(v, p) + ":" + ApiOrder.GetOrderCompareValue(v, p) +
		" stop=" + ApiOrder.GetStopLocation(v, p) +
		" refit=" + (bare ? "none" : ApiOrder.GetOrderRefit(v, p));
}

/* The orders of one vehicle, each position from -1 to one past the last and the current one. */
function RecordOrders(who, name, v) {
	local count = ApiOrder.GetOrderCount(v);
	Record(who, name, count + " " + Num(ApiOrder.IsCurrentOrderPartOfOrderList(v)));
	for (local p = -1; p <= count; p++) Record(who, name + " " + p, OrderText(v, p));
	Record(who, name + " current", OrderText(v, ApiOrder.ORDER_CURRENT) + " " + ApiError.GetLastErrorString());
}

/* The position of the vehicle's first order that is accepts, or -1. */
function FindOrder(v, is) {
	for (local p = 0; p < ApiOrder.GetOrderCount(v); p++) {
		if (is(v, p)) return p;
	}
	return -1;
}

/* The primary vehicles of a type that have orders, the last built first. */
function OrderedVehicles(type) {
	local found = [];
	local list = ApiVehicleList();
	list.Sort(ApiList.SORT_BY_ITEM, false);
	foreach (v, value in list) {
		if (ApiVehicle.GetVehicleType(v) == type && ApiVehicle.IsPrimaryVehicle(v) && ApiOrder.GetOrderCount(v) > 0) found.push(v);
	}
	return found;
}

/* The destination of the first order that is accepts among the vehicles of a type, or -1. */
function OrderTile(type, is) {
	foreach (v in OrderedVehicles(type)) {
		local p = FindOrder(v, is);
		if (p != -1) return ApiOrder.GetOrderDestination(v, p);
	}
	return -1;
}

/* A tile of the hangar's airport that is not the hangar, or -1. */
function AirportTile(hangar) {
	if (hangar == -1) return -1;
	foreach (step in [1, -1, ApiMap.GetMapSizeX(), -ApiMap.GetMapSizeX()]) {
		if (ApiAirport.IsAirportTile(hangar + step) && !ApiAirport.IsHangarTile(hangar + step)) return hangar + step;
	}
	return -1;
}

/* The order rules and distances over each kind of tile. */
function ProbeOrderRules(who) {
	local conditions = "";
	for (local condition = -1; condition <= 8; condition++) {
		conditions += " ";
		for (local compare = -1; compare <= 8; compare++) conditions += Num(ApiOrder.IsValidConditionalOrder(condition, compare));
	}
	Record(who, "order.conditions", conditions);

	local hangar = OrderTile(ApiVehicle.VT_AIR, ApiOrder.IsGotoDepotOrder);
	local tiles = [
		["none", -1],
		["open", ApiMap.GetTileIndex(5, 5)],
		["stop", OrderTile(ApiVehicle.VT_ROAD, ApiOrder.IsGotoStationOrder)],
		["depot", OrderTile(ApiVehicle.VT_RAIL, ApiOrder.IsGotoDepotOrder)],
		["waypoint", OrderTile(ApiVehicle.VT_RAIL, ApiOrder.IsGotoWaypointOrder)],
		["hangar", hangar],
		["airport", AirportTile(hangar)],
	];
	foreach (from in tiles) {
		local flags = "";
		foreach (f in [0, 1, 2, 3, 4, 8, 12, 16, 32, 64, 96, 128, 144, 192, 256, 260, 268, 512, 0xFFFF, -1]) flags += Num(ApiOrder.AreOrderFlagsValid(from[1], f));
		local distances = "";
		foreach (type in [-1, 0, 1, 2, 3, 255]) {
			distances += " " + type + ":";
			foreach (to in tiles) distances += ApiOrder.GetOrderDistance(type, from[1], to[1]) + ",";
		}
		Record(who, "order.tile " + from[0], from[1] + " " + flags + distances);
	}
}

/* The dates on both sides of each bound, in a leap year and at the end of time; the AI API
 * leaves the system time out. */
function ProbeDates(who) {
	local last = ApiDate.GetDate(5000000, 12, 31);
	foreach (date in [-2, -1, 0, 58, 59, 60, 365, 366, 730, 36524, 36525, 146096, 146097, ApiDate.GetDate(1952, 2, 29), last, last + 1, 0x7FFFFFFF]) {
		Record(who, "date " + date, Num(ApiDate.IsValidDate(date)) + " " + ApiDate.GetYear(date) + "-" + ApiDate.GetMonth(date) + "-" + ApiDate.GetDayOfMonth(date));
	}
	local text = "";
	foreach (ymd in [[0, 1, 1], [-1, 12, 31], [1950, 0, 1], [1950, 13, 1], [1950, 1, 0], [1950, 1, 32], [1951, 2, 29], [1952, 2, 29],
			[5000000, 12, 31], [5000001, 1, 1], [0x100000000, 1, 1], [-0x100000000, 1, 1], [1950, 0x101, 1], [1950, 1, 0x101]]) {
		text += " " + ymd[0] + "-" + ymd[1] + "-" + ymd[2] + "=" + ApiDate.GetDate(ymd[0], ymd[1], ymd[2]);
	}
	Record(who, "date.compose", text);
	Record(who, "date.now", ApiDate.GetCurrentDate() + " " + ("GetSystemTime" in ApiDate ? Num(ApiDate.GetSystemTime() > 1500000000) : "none"));
}

/* The random calls, whose draws and clamps show in their results, and the NewGRF queries of a
 * file that is not loaded: newgrf-sets-arctic has loaded ones. */
function ProbeRandom(who) {
	local text = ApiBase.Rand() + " " + ApiBase.RandItem(7);
	foreach (max in [-5, 0, 1, 2, 1000, 0xFFFFFFFF, 0x100000000, 0x7FFFFFFFFFFFFFFF]) text += " " + max + "=" + ApiBase.RandRange(max) + "," + ApiBase.RandRangeItem(7, max);
	Record(who, "random.range", text);
	text = "";
	foreach (odds in [[0, 0], [0, 10], [10, 10], [-5, 1], [3, 7], [50, 100], [0x1FFFFFFFF, 0x100000000], [0x7FFFFFFF, 0xFFFFFFFF]]) {
		text += " " + odds[0] + "/" + odds[1] + "=";
		for (local i = 0; i < 8; i++) text += Num(ApiBase.Chance(odds[0], odds[1])) + "" + Num(ApiBase.ChanceItem(7, odds[0], odds[1]));
	}
	Record(who, "random.chance", text);
	Record(who, "random.refused", Num(ApiBase.Chance(2, 1)) + " " + ApiError.GetLastErrorString() + " " + ApiBase.Rand());
	text = ListText(ApiNewGRFList());
	foreach (id in [-1, 0, 0x4F472B31, 0x14F472B31]) text += " " + id + "=" + Num(ApiNewGRF.IsLoaded(id)) + ":" + ApiNewGRF.GetVersion(id) + ":" + Num(ApiNewGRF.GetName(id));
	Record(who, "newgrf", text);
}

/* The queries of every role. */
function ProbeOrders(who) {
	for (local v = -1; v <= VEHICLE_SWEEP; v++) RecordOrders(who, "order " + v, v);
	ProbeOrderRules(who);
	ProbeDates(who);
	ProbeRandom(who);
}

/* Each command with an invalid vehicle, position, flag set and value; v is a vehicle with
 * orders in the company roles, the first of them to a station, and cond its conditional order. */
function ProbeOrderRefusals(who, v, cond, tile) {
	local none = 0xFFFFF;
	local current = ApiOrder.ORDER_CURRENT;
	foreach (at in [["none", none, 0], ["low", v, -1], ["high", v, 200], ["station", v, 0], ["current", v, current]]) {
		local id = at[1];
		local p = at[2];
		if (at[0] != "station") {
			Command(who, "order-flags-" + at[0], function() : (id, p) { return ApiOrder.SetOrderFlags(id, p, 0x24); });
			Command(who, "order-stop-location-" + at[0], function() : (id, p) { return ApiOrder.SetStopLocation(id, p, 0); });
			Command(who, "order-refit-" + at[0], function() : (id, p) { return ApiOrder.SetOrderRefit(id, p, 63); });
		}
		Command(who, "order-jump-" + at[0], function() : (id, p) { return ApiOrder.SetOrderJumpTo(id, p, 0); });
		Command(who, "order-condition-" + at[0], function() : (id, p) { return ApiOrder.SetOrderCondition(id, p, 0); });
		Command(who, "order-compare-" + at[0], function() : (id, p) { return ApiOrder.SetOrderCompareFunction(id, p, 0); });
		Command(who, "order-value-" + at[0], function() : (id, p) { return ApiOrder.SetOrderCompareValue(id, p, 0); });
	}
	foreach (at in [["none", none, 0], ["low", v, -1], ["high", v, 200]]) {
		local id = at[1];
		local p = at[2];
		Command(who, "order-insert-" + at[0], function() : (id, p, tile) { return ApiOrder.InsertOrder(id, p, tile, 0); });
		Command(who, "order-insert-conditional-" + at[0], function() : (id, p) { return ApiOrder.InsertConditionalOrder(id, p, 0); });
		Command(who, "order-append-conditional-" + at[0], function() : (id, p) { return ApiOrder.AppendConditionalOrder(id, p); });
		Command(who, "order-remove-" + at[0], function() : (id, p) { return ApiOrder.RemoveOrder(id, p); });
		Command(who, "order-skip-" + at[0], function() : (id, p) { return ApiOrder.SkipToOrder(id, p); });
		Command(who, "order-move-from-" + at[0], function() : (id, p) { return ApiOrder.MoveOrder(id, p, 0); });
		Command(who, "order-move-to-" + at[0], function() : (id, p) { return ApiOrder.MoveOrder(id, 0, p); });
	}
	Command(who, "order-insert-none-current", function() : (none, tile) { return ApiOrder.InsertOrder(none, ApiOrder.ORDER_CURRENT, tile, 0); });
	Command(who, "order-append-none", function() : (none, tile) { return ApiOrder.AppendOrder(none, tile, 0); });
	Command(who, "order-append-tile", function() : (v) { return ApiOrder.AppendOrder(v, -1, 0); });
	Command(who, "order-append-flags", function() : (v, tile) { return ApiOrder.AppendOrder(v, tile, 0x0C); });
	Command(who, "order-insert-flags", function() : (v, tile) { return ApiOrder.InsertOrder(v, 0, tile, 0x200); });
	Command(who, "order-insert-jump-current", function() : (v) { return ApiOrder.InsertConditionalOrder(v, 0, ApiOrder.ORDER_CURRENT); });
	Command(who, "order-append-jump-current", function() : (v) { return ApiOrder.AppendConditionalOrder(v, ApiOrder.ORDER_CURRENT); });
	Command(who, "order-move-same", function() : (v) { return ApiOrder.MoveOrder(v, 0, 0); });
	Command(who, "order-flags-invalid", function() : (v) { return ApiOrder.SetOrderFlags(v, 0, 0x90); });
	Command(who, "order-flags-nearest", function() : (v) { return ApiOrder.SetOrderFlags(v, 0, ApiOrder.OF_GOTO_NEAREST_DEPOT); });
	Command(who, "order-refit-invalid", function() : (v) { return ApiOrder.SetOrderRefit(v, 0, 63); });
	Command(who, "order-jump-to-high", function() : (v, cond) { return ApiOrder.SetOrderJumpTo(v, cond, 200); });
	Command(who, "order-jump-to-current", function() : (v, cond) { return ApiOrder.SetOrderJumpTo(v, cond, ApiOrder.ORDER_CURRENT); });
	foreach (value in [-1, 7, 8]) Command(who, "order-condition-value " + value, function() : (v, cond, value) { return ApiOrder.SetOrderCondition(v, cond, value); });
	foreach (value in [-1, 8]) Command(who, "order-compare-value " + value, function() : (v, cond, value) { return ApiOrder.SetOrderCompareFunction(v, cond, value); });
	foreach (value in [-1, 2048, 0x100000000]) Command(who, "order-value-value " + value, function() : (v, cond, value) { return ApiOrder.SetOrderCompareValue(v, cond, value); });
	Command(who, "order-copy-none", function() : (none, v) { return ApiOrder.CopyOrders(none, v); });
	Command(who, "order-copy-from-none", function() : (none, v) { return ApiOrder.CopyOrders(v, none); });
	Command(who, "order-share-none", function() : (none, v) { return ApiOrder.ShareOrders(none, v); });
	Command(who, "order-share-from-none", function() : (none, v) { return ApiOrder.ShareOrders(v, none); });
	Command(who, "order-share-same", function() : (v) { return ApiOrder.ShareOrders(v, v); });
	Command(who, "order-unshare-none", function() : (none) { return ApiOrder.UnshareOrders(none); });
}

/* One command on the orders of v, and its orders after it. */
function OrderCommand(who, name, v, attempt) {
	Command(who, "order-" + name, attempt);
	RecordOrders(who, "orders " + name, v);
}

/* The conditional order at the end of the road vehicle's list, and each part of it. */
function ProbeConditionalOrder(who, v) {
	OrderCommand(who, "append-conditional", v, function() : (v) { return ApiOrder.AppendConditionalOrder(v, 0); });
	local p = ApiOrder.GetOrderCount(v) - 1;
	/* Each condition, with a comparator and a value it may refuse. */
	for (local condition = 0; condition <= 6; condition++) {
		OrderCommand(who, "condition-" + condition, v, function() : (v, p, condition) { return ApiOrder.SetOrderCondition(v, p, condition); });
		foreach (compare in [5, 7]) Command(who, "order-compare-" + condition + "-" + compare, function() : (v, p, compare) { return ApiOrder.SetOrderCompareFunction(v, p, compare); });
		foreach (value in [33, 2047]) OrderCommand(who, "value-" + condition + "-" + value, v, function() : (v, p, value) { return ApiOrder.SetOrderCompareValue(v, p, value); });
	}
	/* The maximum speed is kept in another unit. */
	Command(who, "order-condition-speed", function() : (v, p) { return ApiOrder.SetOrderCondition(v, p, ApiOrder.OC_MAX_SPEED); });
	foreach (value in [0, 1, 160, 161]) OrderCommand(who, "speed-" + value, v, function() : (v, p, value) { return ApiOrder.SetOrderCompareValue(v, p, value); });
	OrderCommand(who, "jump", v, function() : (v, p) { return ApiOrder.SetOrderJumpTo(v, p, 1); });
	return p;
}

/* Each step of the flags changes one or more parts of an order, one command for each part. */
function ProbeOrderFlags(who, v, p, kind, steps) {
	foreach (flags in steps) OrderCommand(who, "flags-" + kind + "-" + flags, v, function() : (v, p, flags) { return ApiOrder.SetOrderFlags(v, p, flags); });
}

/* The commands on a road vehicle whose list is its own, and on a second one. */
function ProbeRoadOrders(who, v, other) {
	local current = ApiOrder.ORDER_CURRENT;
	local stop = ApiOrder.GetOrderDestination(v, FindOrder(v, ApiOrder.IsGotoStationOrder));
	local depot = ApiOrder.GetOrderDestination(v, FindOrder(v, ApiOrder.IsGotoDepotOrder));
	RecordOrders(who, "orders before", v);
	{
		/* An estimate runs one round only. */
		local mode = ApiTestMode();
		Command(who, "order-flags-estimate", function() : (v) { return ApiOrder.SetOrderFlags(v, 0, ApiOrder.OF_NON_STOP_INTERMEDIATE | ApiOrder.OF_UNLOAD | ApiOrder.OF_FULL_LOAD_ANY); });
		Command(who, "order-insert-estimate", function() : (v, stop) { return ApiOrder.InsertOrder(v, 0, stop, 0); });
		mode = null;
	}
	/* Insertions at the front, before the current order and at the end. */
	OrderCommand(who, "insert-front", v, function() : (v, stop) { return ApiOrder.InsertOrder(v, 0, stop, ApiOrder.OF_NON_STOP_INTERMEDIATE | ApiOrder.OF_TRANSFER | ApiOrder.OF_NO_LOAD); });
	OrderCommand(who, "insert-current", v, function() : (v, depot, current) { return ApiOrder.InsertOrder(v, current, depot, ApiOrder.OF_SERVICE_IF_NEEDED); });
	OrderCommand(who, "append-halt", v, function() : (v, depot) { return ApiOrder.AppendOrder(v, depot, ApiOrder.OF_NON_STOP_INTERMEDIATE | ApiOrder.OF_STOP_IN_DEPOT); });
	OrderCommand(who, "append-nearest", v, function() : (v) { return ApiOrder.AppendOrder(v, -1, ApiOrder.OF_GOTO_NEAREST_DEPOT | ApiOrder.OF_SERVICE_IF_NEEDED); });
	OrderCommand(who, "insert-conditional", v, function() : (v) { return ApiOrder.InsertConditionalOrder(v, 1, 0); });
	OrderCommand(who, "insert-conditional-current", v, function() : (v, current) { return ApiOrder.InsertConditionalOrder(v, current, 2); });
	local cond = ProbeConditionalOrder(who, v);
	ProbeOrderRefusals(who, v, cond, stop);

	/* 0x01 non-stop, 0x02 via, 0x04 to 0x10 unload, 0x40 to 0x80 load. */
	ProbeOrderFlags(who, v, 0, "station", [0x00, 0x65, 0x65, 0x89, 0x50, 0x02, 0x01, 0x45]);
	ProbeOrderFlags(who, v, 0, "via", [0x46]);
	ProbeOrderFlags(who, v, 0, "station-again", [0x00]);
	/* 0x04 service, 0x08 stop. */
	local nearest = FindOrder(v, function(v, p) { return ApiOrder.IsGotoDepotOrder(v, p) && (ApiOrder.GetOrderFlags(v, p) & ApiOrder.OF_GOTO_NEAREST_DEPOT) != 0; });
	local own = FindOrder(v, function(v, p) { return ApiOrder.IsGotoDepotOrder(v, p) && (ApiOrder.GetOrderFlags(v, p) & ApiOrder.OF_GOTO_NEAREST_DEPOT) == 0; });
	ProbeOrderFlags(who, v, own, "depot", [0x00, 0x05, 0x0A, 0x04]);
	ProbeOrderFlags(who, v, nearest, "nearest", [0x109, 0x104, 0x100, 0x000]);
	OrderCommand(who, "flags-conditional", v, function() : (v, cond) { return ApiOrder.SetOrderFlags(v, cond, 0); });

	OrderCommand(who, "refit-station", v, function() : (v) { return ApiOrder.SetOrderRefit(v, 0, ApiVehicle.GetCapacity(v, 0) >= 0 ? 0xFD : 0xFE); });
	OrderCommand(who, "refit-depot-auto", v, function() : (v, own) { return ApiOrder.SetOrderRefit(v, own, 0xFD); });
	OrderCommand(who, "refit-depot", v, function() : (v, own) { return ApiOrder.SetOrderRefit(v, own, 0); });
	OrderCommand(who, "refit-none", v, function() : (v, own) { return ApiOrder.SetOrderRefit(v, own, 0xFE); });

	local last = ApiOrder.GetOrderCount(v) - 1;
	OrderCommand(who, "move-down", v, function() : (v, last) { return ApiOrder.MoveOrder(v, 0, last); });
	OrderCommand(who, "move-up", v, function() : (v, last) { return ApiOrder.MoveOrder(v, last, 0); });
	OrderCommand(who, "skip", v, function() : (v) { return ApiOrder.SkipToOrder(v, 2); });
	OrderCommand(who, "skip-first", v, function() : (v) { return ApiOrder.SkipToOrder(v, 0); });
	OrderCommand(who, "move-current", v, function() : (v, current) { return ApiOrder.MoveOrder(v, current, 3); });
	OrderCommand(who, "skip-current", v, function() : (v, current) { return ApiOrder.SkipToOrder(v, current); });

	/* An order to a depot that goes away becomes a void order. */
	local sx = ApiMap.GetMapSizeX();
	local site = OpenColumn(ApiMap.GetTileIndex(1, 1), 2);
	Command(who, "order-void-depot", function() : (site, sx) { return ApiRoad.BuildRoadDepot(site, site + sx); });
	OrderCommand(who, "void-append", v, function() : (v, site) { return ApiOrder.AppendOrder(v, site, 0); });
	OrderCommand(who, "void", v, function() : (site) { return ApiRoad.RemoveRoadDepot(site); });
	OrderCommand(who, "void-flags", v, function() : (v) { return ApiOrder.SetOrderFlags(v, ApiOrder.GetOrderCount(v) - 1, 0); });
	OrderCommand(who, "void-remove", v, function() : (v) { return ApiOrder.RemoveOrder(v, ApiOrder.GetOrderCount(v) - 1); });
	OrderCommand(who, "remove-current", v, function() : (v, current) { return ApiOrder.RemoveOrder(v, current); });

	/* The second vehicle ends with a copy of the orders. */
	OrderCommand(who, "unshare", other, function() : (other) { return ApiOrder.UnshareOrders(other); });
	OrderCommand(who, "conditional-empty", other, function() : (other) { return ApiOrder.AppendConditionalOrder(other, 0); });
	OrderCommand(who, "insert-empty-current", other, function() : (other, stop, current) { return ApiOrder.InsertOrder(other, current, stop, 0); });
	OrderCommand(who, "share", other, function() : (v, other) { return ApiOrder.ShareOrders(other, v); });
	Command(who, "order-share-again", function() : (v, other) { return ApiOrder.ShareOrders(other, v); });
	OrderCommand(who, "unshare-again", other, function() : (other) { return ApiOrder.UnshareOrders(other); });
	OrderCommand(who, "copy", other, function() : (v, other) { return ApiOrder.CopyOrders(other, v); });
}

/* A bus sent to a depot by a command: its current order is not in its list, but the commands
 * change the order of the list it is at. */
function ProbeCurrentOrder(who, bus) {
	local current = ApiOrder.ORDER_CURRENT;
	OrderCommand(who, "sent", bus, function() : (bus) { return ApiVehicle.SendVehicleToDepot(bus); });
	OrderCommand(who, "sent-refit", bus, function() : (bus, current) { return ApiOrder.SetOrderRefit(bus, current, 0); });
	OrderCommand(who, "sent-flags", bus, function() : (bus, current) { return ApiOrder.SetOrderFlags(bus, current, ApiOrder.OF_NON_STOP_INTERMEDIATE); });
	OrderCommand(who, "sent-service", bus, function() : (bus) { return ApiVehicle.SendVehicleToDepotForServicing(bus); });
}

/* The first running vehicle of the list, or its last one. */
function RunningVehicle(vehicles) {
	foreach (v in vehicles) {
		if (ApiVehicle.GetState(v) == ApiVehicle.VS_RUNNING) return v;
	}
	return vehicles.top();
}

/* The train's stop locations and waypoint, and what the ship and the aircraft refuse. */
function ProbeOtherOrders(who, train, ship, plane, road) {
	local current = ApiOrder.ORDER_CURRENT;
	local station = FindOrder(train, ApiOrder.IsGotoStationOrder);
	local waypoint = FindOrder(train, ApiOrder.IsGotoWaypointOrder);
	foreach (location in [0, 1, 2, 3, -1]) {
		OrderCommand(who, "location-" + location, train, function() : (train, station, location) { return ApiOrder.SetStopLocation(train, station, location); });
	}
	Command(who, "order-location-road", function() : (road) { return ApiOrder.SetStopLocation(road, 0, 0); });
	Command(who, "order-location-waypoint", function() : (train, waypoint) { return ApiOrder.SetStopLocation(train, waypoint, 0); });
	ProbeOrderFlags(who, train, waypoint, "waypoint", [0x01, 0x03, 0x00, 0x04]);
	OrderCommand(who, "flags-train-current", train, function() : (train, current) { return ApiOrder.SetOrderFlags(train, current, ApiOrder.OF_NON_STOP_INTERMEDIATE); });
	local tile = ApiOrder.GetOrderDestination(train, waypoint);
	OrderCommand(who, "waypoint", train, function() : (train, tile) { return ApiOrder.InsertOrder(train, 0, tile, ApiOrder.OF_NON_STOP_INTERMEDIATE | ApiOrder.OF_NON_STOP_DESTINATION); });
	Command(who, "order-waypoint-road", function() : (road, tile) { return ApiOrder.AppendOrder(road, tile, 0); });

	local hangar = ApiOrder.GetOrderDestination(plane, FindOrder(plane, ApiOrder.IsGotoDepotOrder));
	local airport = AirportTile(hangar);
	local depot = ApiOrder.GetOrderDestination(road, FindOrder(road, ApiOrder.IsGotoDepotOrder));
	OrderCommand(who, "ship-nearest", ship, function() : (ship) { return ApiOrder.AppendOrder(ship, -1, ApiOrder.OF_GOTO_NEAREST_DEPOT | ApiOrder.OF_STOP_IN_DEPOT); });
	OrderCommand(who, "ship-non-stop", ship, function() : (ship) { return ApiOrder.SetOrderFlags(ship, 0, ApiOrder.OF_NON_STOP_INTERMEDIATE); });
	OrderCommand(who, "ship-service", ship, function() : (ship) { return ApiOrder.SetOrderFlags(ship, 0, ApiOrder.OF_SERVICE_IF_NEEDED); });
	/* Neither of these sets an error. */
	Command(who, "order-ship-hangar", function() : (ship, hangar) { return ApiOrder.AppendOrder(ship, hangar, 0); });
	Command(who, "order-plane-depot", function() : (plane, depot) { return ApiOrder.AppendOrder(plane, depot, 0); });
	OrderCommand(who, "plane-airport", plane, function() : (plane, airport) { return ApiOrder.AppendOrder(plane, airport, ApiOrder.OF_FULL_LOAD); });
	OrderCommand(who, "plane-hangar", plane, function() : (plane, hangar) { return ApiOrder.InsertOrder(plane, 0, hangar, ApiOrder.OF_STOP_IN_DEPOT); });
	ProbeOrderFlags(who, plane, 0, "plane", [0x04, 0x00]);
	OrderCommand(who, "plane-refit", plane, function() : (plane) { return ApiOrder.SetOrderRefit(plane, 0, 0); });
}

/* The commands on the vehicles ProbeVehicleCommands built, each of which keeps orders. */
function ProbeOrderCommands(who) {
	local roads = OrderedVehicles(ApiVehicle.VT_ROAD);
	local train = OrderedVehicles(ApiVehicle.VT_RAIL)[0];
	local ship = OrderedVehicles(ApiVehicle.VT_WATER)[0];
	local plane = OrderedVehicles(ApiVehicle.VT_AIR)[0];
	Record(who, "order.vehicles", roads[0] + " " + roads[1] + " " + train + " " + ship + " " + plane);
	/* First, because a flood may take the train and the aircraft. */
	ProbeOtherOrders(who, train, ship, plane, roads[0]);
	ProbeCurrentOrder(who, RunningVehicle(roads));
	ProbeRoadOrders(who, roads[0], roads[1]);
	Record(who, "order.commands-done", ApiController.GetTick());
}
