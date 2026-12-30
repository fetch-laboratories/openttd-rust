/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 *
 * Builds one of everything the climate offers, on land of its own, and keeps using it: a
 * line for each rail type, a road and a tram route across them, an airport of each type.
 * Then it goes on as a player does: orders, groups, replacements, town favours, conversions.
 *
 * Each piece is a `Work`: it reports `WORLD <name> ok` or why it failed, and a failure
 * stops nothing else. The world's promises name the works that must succeed. */
class WorldTycoon extends AIController {
	static YARD = 29;  ///< Tiles of a rail line, both stations included.
	static ROW = 4;    ///< Rows of a rail line: the depot, track a, the bends' own row and track b.

	origin = null;     ///< North corner of the levelled site.
	rows = 0;          ///< Rail lines on the site.
	crossed = 0;       ///< How many lines, from the first, let a road cross.
	towns = [];      ///< The towns founded at the west and the east end.
	trains = [];
	road = [];       ///< Vehicles of the road and tram routes.
	road_depots = {}; ///< Road/tram VehicleID -> its depot tile.
	road_route = null;
	tram_route = null;
	depoted = -1;
	converted = false;
	has_jppo = false;
	start_year = 0;
	planes = [];
	airports = [];
	passengers = -1;
	mail = -1;

	function Work(name, body) {
		try {
			body(); // Not `body.call(this)`: a script cannot wait for a command inside a native call.
			print("WORLD " + name + " ok");
			return true;
		} catch (error) {
			print("WORLD " + name + " failed: " + error + " (" + AIError.GetLastErrorString() + ")");
			return false;
		}
	}

	function Must(what, ok) {
		if (!ok) throw what;
		return ok;
	}

	/* The first row of a line. The street ends before the lines that it may not cross. */
	function Top(line) { return line * this.ROW + (line >= this.crossed ? 2 : 0); }

	function At(x, y) { return this.origin + AIMap.GetTileIndex(x, y); }

	/** The best buildable engine: the one with the highest value, the lowest ID first. */
	function Best(type, usable, value) {
		local best = -1, high = -1;
		foreach (engine, unused in AIEngineList(type)) {
			if (!AIEngine.IsBuildable(engine) || !usable(engine)) continue;
			local worth = value(engine);
			if (worth > high || (worth == high && engine < best)) { best = engine; high = worth; }
		}
		return best;
	}

	function Start() {
		this.start_year = AIDate.GetYear(AIDate.GetCurrentDate());
		this.passengers = this.TownCargo(AICargo.TE_PASSENGERS);
		this.mail = this.TownCargo(AICargo.TE_MAIL);
		for (local id = 0; id < 256; id++) {
			if (AIObjectType.IsValidObjectType(AIObjectType.ResolveNewGRFID(0x4A50504F, id))) {
				this.has_jppo = true;
				break;
			}
		}
		this.Work("company", this.Company);
		/* The director of the world gives each company money right after startup. */
		for (local step = 0; step < 180 && AICompany.GetBankBalance(AICompany.COMPANY_SELF) < 100000000; step++) this.Sleep(25);
		if (!this.Work("site", this.Site)) return;
		/* Tracks before the towns, whose streets would take their land, and before the
		 * roads; trains last, which would be in the way of the roads. */
		local types = [];
		local closed = [];
		foreach (type, unused in AIRailTypeList()) (this.Crossable(type) ? types : closed).append(type);
		this.crossed = min(types.len(), this.rows);
		types.extend(closed);
		types = types.slice(0, this.rows);
		foreach (line, type in types) this.Work("rail-" + AIRail.GetName(type), function() : (line, type) { this.Rail(line, type); });
		this.Work("road", function() { this.Road(false); });
		this.Work("tram", function() { this.Road(true); });
		this.Work("towns", this.FoundTowns);
		foreach (line, type in types) this.Work("trains-" + AIRail.GetName(type), function() : (line, type) { this.Trains(line, type); });
		this.Work("articulated", this.Articulated);
		foreach (type in [AIAirport.AT_SMALL, AIAirport.AT_LARGE, AIAirport.AT_HELIPORT, AIAirport.AT_METROPOLITAN,
				AIAirport.AT_INTERNATIONAL, AIAirport.AT_COMMUTER, AIAirport.AT_HELIDEPOT, AIAirport.AT_INTERCON, AIAirport.AT_HELISTATION]) {
			if (AIAirport.IsAirportInformationAvailable(type)) this.Work("airport-" + type, function() : (type) { this.Airport(type); });
		}
		this.Work("plane", function() { this.Plane(AIAirport.PT_BIG_PLANE); });
		this.Work("small-plane", function() { this.Plane(AIAirport.PT_SMALL_PLANE); });
		this.Work("helicopter", function() { this.Plane(AIAirport.PT_HELICOPTER); });
		this.Work("groups", this.Groups);
		this.Work("town-favours", this.Favours);
		print("WORLD built ok");
		local fast_turns = this.has_jppo ? 6 : 5;
		for (local turn = 0; true; turn++) {
			this.Sleep(turn < fast_turns ? 74 * 3 : 74 * 10);
			while (AIEventController.IsEventWaiting()) {
				print("WORLD event-" + AIEventController.GetNextEvent().GetEventType() + " ok");
			}
			this.Turn(turn);
		}
	}

	function TownCargo(effect) {
		foreach (cargo, unused in AICargoList()) if (AICargo.GetTownEffect(cargo) == effect) return cargo;
		/* A climate may give no cargo that effect; what every town house makes still travels. */
		return AICargoList().Begin();
	}

	function Company() {
		AIController.SetCommandDelay(1);
		this.Must("loan", AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount()));
		this.Must("name", AICompany.SetName("One of Everything"));
		this.Must("president", AICompany.SetPresidentName("A. Tester"));
		this.Must("colour", AICompany.SetPrimaryLiveryColour(AICompany.LS_DEFAULT, AICompany.COLOUR_PINK));
		this.Must("renewal", AICompany.SetAutoRenewStatus(true) && AICompany.SetAutoRenewMonths(-6) && AICompany.SetAutoRenewMoney(100000));
	}

	/* A flat rectangle, levelled to the height of its corner, with room for the towns. */
	function Site() {
		this.rows = min(AIRailTypeList().Count(), 5);
		if (!this.FindSite(true) && !this.FindSite(false)) throw "no site";
	}

	function FindSite(towns) {
		local width = this.YARD + 4, height = this.rows * this.ROW + 10;
		for (local y = 24; y + height + 24 < AIMap.GetMapSizeY(); y += 4) {
			for (local x = 24; x + width + 24 < AIMap.GetMapSizeX(); x += 4) {
				local tile = AIMap.GetTileIndex(x, y);
				if (AITile.GetMinHeight(tile) < 1 || AITile.GetMaxHeight(tile) > 6) continue;
				if (!AITile.IsBuildableRectangle(tile, width, height)) continue;
				this.origin = tile + AIMap.GetTileIndex(1, 4);
				if (towns && !this.CouldFoundTowns()) continue;
				if (this.Level(tile, width, height)) return true;
			}
		}
		return false;
	}

	function CouldFoundTowns() {
		local test = AITestMode();
		return this.FoundTown(-6) && this.FoundTown(this.YARD + 6);
	}

	/* Whether the rectangle is flat and free of trees afterwards. */
	function Level(tile, width, height) {
		AITile.LevelTiles(tile, tile + AIMap.GetTileIndex(width, height));
		for (local y = 0; y < height; y++) for (local x = 0; x < width; x++) {
			local at = tile + AIMap.GetTileIndex(x, y);
			if (AITile.GetSlope(at) != AITile.SLOPE_FLAT || AITile.GetMinHeight(at) != AITile.GetMinHeight(tile)) return false;
			if (AITile.HasTreeOnTile(at)) AITile.DemolishTile(at);
		}
		return true;
	}

	/* A town beyond each end of the lines, so that their stations have passengers. */
	function FoundTowns() {
		local mid = (this.crossed > 0 ? this.crossed : this.rows) * this.ROW / 2;
		foreach (x in [-6, this.YARD + 6]) {
			this.Must("town at " + x, this.FoundTown(x));
			this.towns.append(AITile.GetClosestTown(this.At(x, mid)));
		}
	}

	function FoundTown(x) {
		local mid = (this.crossed > 0 ? this.crossed : this.rows) * this.ROW / 2;
		for (local shift = 0; shift < 12; shift++) {
			local tile = this.At(x, mid + (shift % 2 == 0 ? shift / 2 : -shift / 2));
			if (AITown.FoundTown(tile, AITown.TOWN_SIZE_MEDIUM, true, AITown.ROAD_LAYOUT_3x3, "")) return true;
		}
		return false;
	}

	/* Whether a road may cross this rail type; a metro or a fast line may forbid it. */
	function Crossable(type) {
		local tile = this.At(3, 1), y = AIMap.GetTileIndex(0, 1);
		AIRail.SetCurrentRailType(type);
		AIRoad.SetCurrentRoadType(AIRoadTypeList(AIRoad.ROADTRAMTYPES_ROAD).Begin());
		if (!AIRail.BuildRailTrack(tile, AIRail.RAILTRACK_NE_SW)) return false;
		local crosses = this.CouldBuildRoad(tile - y, tile + y);
		AITile.DemolishTile(tile);
		return crosses;
	}

	/* The test mode ends with the function: a block would keep it on the stack. */
	function CouldBuildRoad(from, to) {
		local test = AITestMode();
		return AIRoad.BuildRoad(from, to);
	}

	/* A one-way circuit: east on track a, back west on track b, through a station at each
	 * end. With path signals that only open one way, trains can queue but never face each
	 * other. The road routes cross both tracks. */
	function Rail(line, type) {
		AIRail.SetCurrentRailType(type);
		local top = this.Top(line), a = top + 1, b = top + 3, last = this.YARD - 1;
		local X = AIRail.RAILTRACK_NE_SW, new = AIStation.STATION_NEW;
		this.Must("station a", AIRail.BuildRailStation(this.At(1, a), X, 3, 5, new));
		this.Must("station b", AIRail.BuildRailStation(this.At(last - 5, a), X, 3, 5, new));
		this.Must("track a", AIRail.BuildRail(this.At(5, a), this.At(6, a), this.At(last - 5, a)));
		this.Must("track b", AIRail.BuildRail(this.At(5, b), this.At(6, b), this.At(15, b)));
		local bridges = AIBridgeList_Length(3);
		this.Must("bridge", AIBridge.BuildBridge(AIVehicle.VT_RAIL, bridges.Begin(), this.At(15, b), this.At(17, b)));
		this.Must("track after the bridge", AIRail.BuildRail(this.At(17, b), this.At(18, b), this.At(last - 5, b)));
		/* A tile between the bends: a turn of 90 degrees is not allowed. */
		foreach (x in [0, last]) this.Must("turn", AIRail.BuildRailTrack(this.At(x, a + 1), AIRail.RAILTRACK_NW_SE));
		this.Must("east turn", AIRail.BuildRailTrack(this.At(last, a), AIRail.RAILTRACK_NE_SE) && AIRail.BuildRailTrack(this.At(last, b), AIRail.RAILTRACK_NW_NE));
		this.Must("west turn", AIRail.BuildRailTrack(this.At(0, b), AIRail.RAILTRACK_NW_SW) && AIRail.BuildRailTrack(this.At(0, a), AIRail.RAILTRACK_SW_SE));
		/* The second tile is where a train stands that sees the signal. */
		foreach (x in [6, 11, 20]) {
			this.Must("signal a", AIRail.BuildSignal(this.At(x, a), this.At(x - 1, a), AIRail.SIGNALTYPE_PBS_ONEWAY));
			this.Must("signal b", AIRail.BuildSignal(this.At(x + 1, b), this.At(x + 2, b), AIRail.SIGNALTYPE_PBS_ONEWAY));
		}
		this.Must("depot", AIRail.BuildRailDepot(this.At(8, top), this.At(8, a)));
		this.Must("depot track", AIRail.BuildRailTrack(this.At(8, a), AIRail.RAILTRACK_NW_NE) && AIRail.BuildRailTrack(this.At(8, a), AIRail.RAILTRACK_NW_SW));
		this.Must("waypoint", AIRail.BuildRailWaypoint(this.At(16, a)));
	}

	/* Two trains per line that share their orders. */
	function Trains(line, type) {
		local top = this.Top(line);
		AIRail.SetCurrentRailType(type);
		local cargo = this.passengers;
		local engine = this.Best(AIVehicle.VT_RAIL,
				function(e) : (type, cargo) { return !AIEngine.IsWagon(e) && AIEngine.CanRunOnRail(e, type) && AIEngine.HasPowerOnRail(e, type) && AIEngine.CanPullCargo(e, cargo); },
				function(e) { return AIEngine.GetPower(e); });
		local wagon = this.Best(AIVehicle.VT_RAIL,
				function(e) : (type, cargo) { return AIEngine.IsWagon(e) && AIEngine.CanRunOnRail(e, type) && AIEngine.CanRefitCargo(e, cargo); },
				function(e) { return AIEngine.GetCapacity(e); });
		this.Must("engine", engine != -1);
		local first = -1;
		for (local count = 0; count < 2; count++) {
			local train = AIVehicle.BuildVehicle(this.At(8, top), engine);
			this.Must("train", AIVehicle.IsValidVehicle(train));
			for (local cars = 0; wagon != -1 && cars < 2 && AIVehicle.GetLength(train) <= 64; cars++) {
				local car = AIVehicle.BuildVehicleWithRefit(this.At(8, top), wagon, cars == 1 && AIEngine.CanRefitCargo(wagon, this.mail) ? this.mail : cargo);
				/* A wagon joins the last free chain by itself; put it behind this train. */
				if (AIVehicle.IsValidVehicle(car)) AIVehicle.MoveWagon(car, 0, train, 0);
			}
			if (first == -1) {
				this.TrainOrders(train, line);
				first = train;
			} else {
				this.Must("shared orders", AIOrder.ShareOrders(train, first));
			}
			this.Must("first order", AIOrder.SkipToOrder(train, 1));
			this.Must("start", AIVehicle.StartStopVehicle(train));
			this.trains.append(train);
			this.Sleep(37);
		}
	}

	function TrainOrders(train, line) {
		local top = this.Top(line), a = top + 1;
		local west = this.At(1, a), east = this.At(this.YARD - 2, a);
		this.Must("order a", AIOrder.AppendOrder(train, west, line == 0 ? AIOrder.OF_FULL_LOAD_ANY : AIOrder.OF_NONE));
		this.Must("order waypoint", AIOrder.AppendOrder(train, this.At(16, a), AIOrder.OF_NONE));
		this.Must("order b", AIOrder.AppendOrder(train, east, AIOrder.OF_NONE));
		/* Skip the depot visit while the train is less than half full. */
		this.Must("order jump", AIOrder.AppendConditionalOrder(train, 0));
		this.Must("condition", AIOrder.SetOrderCondition(train, 3, AIOrder.OC_LOAD_PERCENTAGE)
				&& AIOrder.SetOrderCompareFunction(train, 3, AIOrder.CF_LESS_THAN) && AIOrder.SetOrderCompareValue(train, 3, 50));
		this.Must("order depot", AIOrder.AppendOrder(train, this.At(8, top), AIOrder.OF_SERVICE_IF_NEEDED));
		this.Must("stop", AIOrder.SetStopLocation(train, 0, AIOrder.STOPLOCATION_NEAR));
		/* Only wagons that a NewGRF marks for it refit at a station. */
		if (line == 1) AIOrder.SetOrderRefit(train, 2, this.mail);
	}

	/* One road or tram route connecting the west and east towns across every crossable rail line. */
	function Road(tram) {
		local kind = -1;
		foreach (type, unused in AIRoadTypeList(tram ? AIRoad.ROADTRAMTYPES_TRAM : AIRoad.ROADTRAMTYPES_ROAD)) {
			if (AIRoad.IsRoadTypeAvailable(type)) { kind = type; break; }
		}
		this.Must("road type", kind != -1);
		AIRoad.SetCurrentRoadType(kind);
		local mid = this.crossed * this.ROW / 2, bottom = this.crossed * this.ROW + 1;
		local stop_a, stop_b, depot;
		if (!tram) {
			/* West town (-1, mid-2) -> north (-1, -1) -> across rails (14) -> south (bottom) -> east town (30, mid+1). */
			this.Must("west leg", AIRoad.BuildRoadFull(this.At(-1, mid - 1), this.At(-1, -1)));
			this.Must("north leg", AIRoad.BuildRoadFull(this.At(-1, -1), this.At(14, -1)));
			this.Must("cross leg", AIRoad.BuildRoadFull(this.At(14, -1), this.At(14, bottom)));
			this.Must("south leg", AIRoad.BuildRoadFull(this.At(14, bottom), this.At(30, bottom)));
			this.Must("east leg", AIRoad.BuildRoadFull(this.At(30, bottom), this.At(30, mid)));
			stop_a = this.At(-1, mid - 2);
			stop_b = this.At(30, mid + 1);
			this.Must("stop a", AIRoad.BuildDriveThroughRoadStation(stop_a, this.At(-1, mid - 3), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW));
			this.Must("stop b", AIRoad.BuildDriveThroughRoadStation(stop_b, this.At(30, mid + 2), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW));
			depot = this.At(31, bottom);
			this.Must("depot", AIRoad.BuildRoadDepot(depot, this.At(30, bottom)));
			if (!AIRoad.AreRoadTilesConnected(depot, this.At(30, bottom))) this.Must("depot road", AIRoad.BuildRoad(depot, this.At(30, bottom)));
			this.road_route = { depot = depot, type = kind, stop_a = stop_a, stop_b = stop_b, front_a = this.At(-1, mid - 3), front_b = this.At(30, mid + 2) };
		} else {
			/* West town (-1, mid+2) -> south (bottom-1) -> across rails (13) -> north (0) -> east town (29, mid-1).
			 * Use BuildRoad on the dead-end legs so tram turnaround loops form at (-1, mid+1) and (29, mid). */
			this.Must("west leg", AIRoad.BuildRoad(this.At(-1, mid + 1), this.At(-1, bottom - 1)));
			this.Must("south leg", AIRoad.BuildRoadFull(this.At(-1, bottom - 1), this.At(13, bottom - 1)));
			this.Must("cross leg", AIRoad.BuildRoadFull(this.At(13, bottom - 1), this.At(13, 0)));
			this.Must("north leg", AIRoad.BuildRoadFull(this.At(13, 0), this.At(29, 0)));
			this.Must("east leg", AIRoad.BuildRoad(this.At(29, 0), this.At(29, mid)));
			stop_a = this.At(-1, mid + 2);
			stop_b = this.At(29, mid - 1);
			this.Must("stop a", AIRoad.BuildDriveThroughRoadStation(stop_a, this.At(-1, mid + 3), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW));
			this.Must("stop b", AIRoad.BuildDriveThroughRoadStation(stop_b, this.At(29, mid - 2), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW));
			depot = this.At(29, -1);
			this.Must("depot", AIRoad.BuildRoadDepot(depot, this.At(29, 0)));
			if (!AIRoad.AreRoadTilesConnected(depot, this.At(29, 0))) this.Must("depot road", AIRoad.BuildRoad(depot, this.At(29, 0)));
			this.tram_route = { depot = depot, type = kind, stop_a = stop_a, stop_b = stop_b, front_a = this.At(-1, mid + 3), front_b = this.At(29, mid - 2) };
		}
		local cargo = this.passengers;
		local engine = this.Best(AIVehicle.VT_ROAD,
				function(e) : (cargo, kind) { return AIEngine.HasPowerOnRoad(e, kind) && AIEngine.CanRefitCargo(e, cargo) && !AIEngine.IsArticulated(e); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		if (engine == -1) engine = this.Best(AIVehicle.VT_ROAD,
				function(e) : (cargo, kind) { return AIEngine.HasPowerOnRoad(e, kind) && AIEngine.CanRefitCargo(e, cargo); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		this.Must("engine", engine != -1);
		/* Keep road/tram fleet lean under uncached desync=3 YAPF while keeping both normal and transfer vehicles. */
		this.Drive(tram ? this.tram_route : this.road_route, engine, cargo, tram ? 1 : 2);
	}

	function Drive(route, engine, cargo, count) {
		for (local i = 0; i < count; i++) {
			local bus = AIVehicle.BuildVehicleWithRefit(route.depot, engine, cargo);
			this.Must("vehicle", AIVehicle.IsValidVehicle(bus));
			this.Must("orders", AIOrder.AppendOrder(bus, route.stop_a, AIOrder.OF_NONE)
					&& AIOrder.AppendOrder(bus, route.stop_b, i % 2 == 0 ? AIOrder.OF_NONE : AIOrder.OF_TRANSFER | AIOrder.OF_NO_LOAD));
			this.Must("start", AIVehicle.StartStopVehicle(bus));
			this.road.append(bus);
			this.road_depots[bus] <- route.depot;
			this.Sleep(20);
		}
	}

	/* One articulated vehicle on the road and one on the tram track. Where a set has none for
	 * passengers, as Road Hog has only trucks, it carries mail between truck stops. */
	function Articulated() {
		foreach (route in [this.road_route, this.tram_route]) {
			this.Must("route", route != null);
			if (this.HasArticulated(route)) continue;
			local engine = this.ArticulatedEngine(route.depot, this.passengers);
			if (engine != -1) {
				this.Drive(route, engine, this.passengers, 1);
				continue;
			}
			engine = this.ArticulatedEngine(route.depot, this.mail);
			this.Must("articulated engine", engine != -1);
			this.Drive(this.TruckRoute(route), engine, this.mail, 1);
		}
	}

	function HasArticulated(route) {
		foreach (v in this.road) {
			if (this.road_depots[v] == route.depot && AIVehicle.IsValidVehicle(v) && AIEngine.IsArticulated(AIVehicle.GetEngineType(v))) return true;
		}
		return false;
	}

	function ArticulatedEngine(depot, cargo) {
		return this.Best(AIVehicle.VT_ROAD, function(e) : (depot, cargo) {
			local test = AITestMode();
			return AIEngine.IsArticulated(e) && AIEngine.CanRefitCargo(e, cargo) && AIVehicle.BuildVehicle(depot, e) != AIVehicle.VEHICLE_INVALID;
		}, function(e) { return AIEngine.GetCapacity(e); });
	}

	/* The same route with a truck stop beyond each bus stop, as part of its station. */
	function TruckRoute(route) {
		AIRoad.SetCurrentRoadType(route.type);
		local stops = [];
		foreach (pair in [[route.stop_a, route.front_a], [route.stop_b, route.front_b]]) {
			local stop = pair[1], front = 2 * pair[1] - pair[0];
			this.Must("truck stop", AIRoad.BuildDriveThroughRoadStation(stop, front, AIRoad.ROADVEHTYPE_TRUCK, AIStation.STATION_JOIN_ADJACENT));
			stops.append(stop);
		}
		return { depot = route.depot, stop_a = stops[0], stop_b = stops[1] };
	}

	function Airport(type) {
		local width = AIAirport.GetAirportWidth(type), height = AIAirport.GetAirportHeight(type), step = AIMap.GetMapSizeX() / 16;
		for (local y = 8; y + height + 8 < AIMap.GetMapSizeY(); y += step) for (local x = 8; x + width + 8 < AIMap.GetMapSizeX(); x += step) {
			local tile = AIMap.GetTileIndex(x, y);
			if (AIMap.DistanceManhattan(tile, this.origin) < 48 || !AITile.IsBuildableRectangle(tile, width, height)) continue;
			local far = true;
			foreach (other in this.airports) far = far && AIMap.DistanceManhattan(tile, other) > 40;
			if (!far || AITile.GetMinHeight(tile) < 1 || !this.Level(tile, width, height)) continue;
			if (AIAirport.BuildAirport(tile, type, AIStation.STATION_NEW)) {
				this.airports.append(tile);
				return;
			}
		}
		throw "no place";
	}

	/* A tour of every airport, whatever the size: a jet on a short runway may crash. */
	function Plane(kind) {
		local hangar = -1, cargo = this.passengers;
		foreach (tile in this.airports) {
			local type = AIAirport.GetAirportType(tile);
			if (type != AIAirport.AT_HELIPORT && type != AIAirport.AT_HELISTATION && type != AIAirport.AT_HELIDEPOT) { hangar = AIAirport.GetHangarOfAirport(tile); break; }
		}
		this.Must("hangar", AIMap.IsValidTile(hangar));
		local engine = this.Best(AIVehicle.VT_AIR, function(e) : (cargo, kind) { return AIEngine.GetPlaneType(e) == kind && AIEngine.CanRefitCargo(e, cargo); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		this.Must("engine", engine != -1);
		for (local i = 0; i < 2; i++) {
			local plane = AIVehicle.BuildVehicle(hangar, engine);
			this.Must("aircraft", AIVehicle.IsValidVehicle(plane));
			foreach (tile in this.airports) {
				local type = AIAirport.GetAirportType(tile);
				local pads = type == AIAirport.AT_HELIPORT || type == AIAirport.AT_HELISTATION || type == AIAirport.AT_HELIDEPOT;
				/* AT_HELISTATION's north corner is its hangar, which would append a depot order instead of a station order. */
				local target = AIAirport.IsHangarTile(tile) ? tile + AIMap.GetTileIndex(1, 0) : tile;
				if (!pads || kind == AIAirport.PT_HELICOPTER) AIOrder.AppendOrder(plane, target, AIOrder.OF_NONE);
			}
			this.Must("destinations", AIOrder.GetOrderCount(plane) >= 2);
			if (i == 1) AIOrder.SkipToOrder(plane, AIOrder.GetOrderCount(plane) - 1);
			this.Must("start", AIVehicle.StartStopVehicle(plane));
			this.planes.append(plane);
		}
	}

	function Groups() {
		local all = AIGroup.CreateGroup(AIVehicle.VT_RAIL, AIGroup.GROUP_INVALID), sub = AIGroup.CreateGroup(AIVehicle.VT_RAIL, all);
		this.Must("groups", AIGroup.IsValidGroup(all) && AIGroup.IsValidGroup(sub));
		this.Must("name", AIGroup.SetName(all, "Everything on rails"));
		foreach (i, train in this.trains) this.Must("member", AIGroup.MoveVehicle(i % 2 == 0 ? all : sub, train));
		this.Must("wagon removal", AIGroup.EnableWagonRemoval(true));
		this.Must("colour", AIGroup.SetPrimaryColour(sub, AICompany.COLOUR_CREAM));
	}

	/* Everything a town council can be asked for, the bribe last: it can ruin the rating. */
	function Favours() {
		local town = AITownList().Begin();
		if (this.towns.len() > 0) town = this.towns[0];
		foreach (action in [AITown.TOWN_ACTION_ADVERTISE_SMALL, AITown.TOWN_ACTION_ADVERTISE_MEDIUM, AITown.TOWN_ACTION_ADVERTISE_LARGE,
				AITown.TOWN_ACTION_ROAD_REBUILD, AITown.TOWN_ACTION_BUILD_STATUE, AITown.TOWN_ACTION_FUND_BUILDINGS,
				AITown.TOWN_ACTION_BUY_RIGHTS, AITown.TOWN_ACTION_BRIBE]) {
			this.Work("town-action-" + action, function() : (town, action) {
				this.Must("available", AITown.IsActionAvailable(town, action));
				this.Must("done", AITown.PerformTownAction(town, action));
			});
		}
	}

	function LiveTrains() {
		local found = [];
		foreach (v, unused in AIVehicleList()) {
			if (AIVehicle.GetVehicleType(v) == AIVehicle.VT_RAIL && AIVehicle.IsValidVehicle(v)) found.append(v);
		}
		this.trains = found;
		return found;
	}

	/* Cache-sensitive works run first so they execute inside checked_months. */
	function Turn(turn) {
		local live = this.LiveTrains();
		local train = live.len() > 0 ? live[turn % live.len()] : -1;
		local works = [
			["crossing", this.Crossing],
			["depot", this.Depot],
			["replace", this.Replace],
			["restart", this.Restart],
			["convert", this.Convert],
			["close-airport", function() { this.Must("close", AIStation.OpenCloseAirport(AIStation.GetStationID(this.airports[0]))); }],
			["reopen-airport", function() { this.Must("open", AIStation.OpenCloseAirport(AIStation.GetStationID(this.airports[0]))); }],
			["reverse", function() : (turn) { this.Reverse(turn); }],
			["unshare", function() : (turn) { this.Unshare(turn); }],
			["trees", this.Trees],
			["advertise", this.Advertise],
			["repay", this.Repay],
			["sign", function() : (turn) { this.Must("sign", AISign.IsValidSign(AISign.BuildSign(this.At(0, -3), "Turn " + turn))); }],
		];
		if (this.has_jppo) works.insert(1, ["object", this.Object]);
		local work = works[turn % works.len()];
		if (work[0] == "convert" && this.converted) return;
		this.Work(work[0], work[1]);
	}

	/* Build objects of the object set beside the lines, and take each away again. Other add-ons
	 * bring objects too, so the set is asked for by its ID ("JPPO"). */
	function Object() {
		local tile = this.At(27, -3), built = 0;
		for (local id = 0; id < 256 && built < 5; id++) {
			local type = AIObjectType.ResolveNewGRFID(0x4A50504F, id);
			if (!AIObjectType.IsValidObjectType(type)) continue;
			if (!AIObjectType.BuildObject(type, AIObjectType.GetViews(type) - 1, tile)) continue;
			this.Must("object away", AITile.DemolishTile(tile));
			built++;
		}
		this.Must("object", built > 0);
	}

	/* Lay a level crossing beside the lines and take its road, then its track, away again. */
	function Crossing() {
		local tile = this.At(24, -3), y = AIMap.GetTileIndex(0, 1);
		AIRail.SetCurrentRailType(AIRail.GetRailType(this.At(10, this.Top(0) + 1)));
		AIRoad.SetCurrentRoadType(AIRoadTypeList(AIRoad.ROADTRAMTYPES_ROAD).Begin());
		this.Must("track", AIRail.BuildRailTrack(tile, AIRail.RAILTRACK_NE_SW));
		this.Must("road", AIRoad.BuildRoadFull(tile - y, tile + y) && AIRail.IsLevelCrossingTile(tile));
		this.Must("road away", AIRoad.RemoveRoadFull(tile - y, tile + y) && !AIRail.IsLevelCrossingTile(tile));
		this.Must("track away", AITile.DemolishTile(tile));
	}

	/* Send the closest live road vehicle to its depot so `Restart` can genuinely restart it. */
	function Depot() {
		local best = -1, near = 1000000;
		foreach (v in this.road) {
			if (!AIVehicle.IsValidVehicle(v) || AIVehicle.GetState(v) != AIVehicle.VS_RUNNING) continue;
			local dist = (v in this.road_depots) ? AIMap.DistanceManhattan(AIVehicle.GetLocation(v), this.road_depots[v]) : 0;
			if (dist < near) { best = v; near = dist; }
		}
		this.Must("road vehicle", best != -1);
		this.Must("depot", AIVehicle.SendVehicleToDepot(best));
		this.depoted = best;
	}

	/* Wait for a depoted road vehicle to stop in depot, then restart it. */
	function Restart() {
		local v = this.depoted;
		if (!AIVehicle.IsValidVehicle(v) || AIVehicle.GetState(v) == AIVehicle.VS_CRASHED) {
			this.Depot();
			v = this.depoted;
		}
		for (local step = 0; step < 180 && !AIVehicle.IsStoppedInDepot(v); step++) {
			if (!AIVehicle.IsValidVehicle(v) || AIVehicle.GetState(v) == AIVehicle.VS_CRASHED) break;
			this.Sleep(25);
		}
		local restarted = 0;
		foreach (veh in this.road) {
			if (AIVehicle.IsValidVehicle(veh) && AIVehicle.IsStoppedInDepot(veh)) {
				this.Must("restart", AIVehicle.StartStopVehicle(veh));
				restarted++;
			}
		}
		this.Must("restarted", restarted > 0);
	}

	/* Reverse a live running train, avoiding trains currently stopped in depot or loading. */
	function Reverse(turn) {
		local live = this.LiveTrains();
		for (local i = 0; i < live.len(); i++) {
			local train = live[(turn + i) % live.len()];
			if (AIVehicle.GetState(train) == AIVehicle.VS_RUNNING && AIVehicle.ReverseVehicle(train)) return;
		}
		throw "no running train reversed";
	}

	/* Exercise UnshareOrders without stranding the train orderless: unshare from a peer, then re-share. */
	function Unshare(turn) {
		local live = this.LiveTrains();
		for (local i = 0; i < live.len(); i++) {
			local train = live[(turn + i) % live.len()];
			local peer = -1;
			foreach (other, unused in AIVehicleList_SharedOrders(train)) {
				if (other != train) { peer = other; break; }
			}
			if (peer == -1) continue;
			this.Must("unshare", AIOrder.UnshareOrders(train));
			this.Must("reshare", AIOrder.ShareOrders(train, peer));
			return;
		}
		throw "no shared train";
	}

	/* Advertise in a founded town whose council allows it (bribe in Favours can ban towns[0] for 6 months). */
	function Advertise() {
		foreach (town in this.towns) {
			if (AITown.IsActionAvailable(town, AITown.TOWN_ACTION_ADVERTISE_LARGE)) {
				this.Must("advertise", AITown.PerformTownAction(town, AITown.TOWN_ACTION_ADVERTISE_LARGE));
				return;
			}
		}
		throw "no town accepts advertising";
	}

	/* Plant trees inside the leveled area so they never land on water or foreign tiles. */
	function Trees() {
		local corner = this.At(1, -4);
		if (AITile.HasTreeOnTile(corner)) AITile.DemolishTile(corner);
		this.Must("trees", AITile.PlantTreeRectangle(corner, 6, 2));
	}

	/* Repay an interval when in debt, or borrow one back if loan is already zero. */
	function Repay() {
		local interval = AICompany.GetLoanInterval();
		local loan = AICompany.GetLoanAmount();
		local target = loan >= interval ? loan - interval : loan + interval;
		this.Must("repay", AICompany.SetLoanAmount(target));
	}

	function CountEngine(engine) {
		local count = 0;
		foreach (v, unused in AIVehicleList()) {
			if (AIVehicle.GetVehicleType(v) == AIVehicle.VT_RAIL && AIVehicle.GetEngineType(v) == engine) count++;
		}
		return count;
	}

	/* Replace the engines of a non-full-load line's train by a same-class runner-up and verify the swap. */
	function Replace() {
		local live = this.LiveTrains(), train = -1, old = -1, other = -1, cargo = this.passengers;
		foreach (t in live) {
			local state = AIVehicle.GetState(t);
			if (state == AIVehicle.VS_IN_DEPOT || state == AIVehicle.VS_CRASHED || state == AIVehicle.VS_STOPPED) continue;
			if (AIOrder.GetOrderFlags(t, 0) != AIOrder.OF_NONE) continue;
			local cur = AIVehicle.GetEngineType(t);
			local depot = AIOrder.GetOrderDestination(t, 4);
			if (!AIRail.IsRailDepotTile(depot)) continue;
			local type = AIRail.GetRailType(depot), has_cap = AIEngine.GetCapacity(cur) > 0, cur_cargo = AIEngine.GetCargoType(cur);
			local cand = this.Best(AIVehicle.VT_RAIL,
					function(e) : (type, cargo, cur, has_cap, cur_cargo) {
						return e != cur && !AIEngine.IsWagon(e) && AIEngine.CanRunOnRail(e, type) && AIEngine.HasPowerOnRail(e, type)
								&& (AIEngine.GetCapacity(e) > 0) == has_cap
								&& (!has_cap || AIEngine.GetCargoType(e) == cur_cargo)
								&& AIEngine.CanPullCargo(e, cargo);
					},
					function(e) { return AIEngine.GetPower(e); });
			if (cand != -1) { train = t; old = cur; other = cand; break; }
		}
		this.Must("other engine", other != -1);
		local before = this.CountEngine(other);
		AIGroup.StopAutoReplace(AIGroup.GROUP_ALL, other);
		this.Must("replacement", AIGroup.SetAutoReplace(AIGroup.GROUP_ALL, old, other));
		AIVehicle.SendVehicleToDepotForServicing(train);
		/* Autoreplace assigns a fresh VehicleID, so track the live fleet's count of `other`. */
		for (local step = 0; step < 180 && this.CountEngine(other) <= before; step++) this.Sleep(25);
		this.LiveTrains();
		this.Must("replaced", this.CountEngine(other) > before);
	}

	/* Rebuild a line, trains and all, in another type its trains can use. */
	function Convert() {
		/* Wait past March 1 of the opening year so month-003 observes trains on the unconverted rail type. */
		local after_march = AIDate.GetDate(this.start_year, 3, 2);
		while (AIDate.GetCurrentDate() < after_march) this.Sleep(74);
		for (local line = 0; line < this.rows; line++) {
			local top = this.Top(line), from = AIRail.GetRailType(this.At(10, top + 1));
			foreach (to, unused in AIRailTypeList()) {
				if (to == from || !AIRail.TrainHasPowerOnRail(from, to)) continue;
				this.Must("convert", AIRail.ConvertRailType(this.At(0, top), this.At(this.YARD - 1, top + 3), to));
				this.converted = true;
				return;
			}
		}
		throw "no compatible type";
	}

	function Save() { return {}; }
	function Load(version, data) {}
}
