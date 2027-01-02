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
	/** The cargo that the stations of each line but the first are asked for. */
	static STATION_CARGOES = ["COAL", "GOOD", "FRUT", "LVST"];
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
	restarted = false; // Whether `Restart` ever restarted one.
	converted = false;
	has_jppo = false;
	start_year = 0;
	airports = [];
	passengers = -1;
	mail = -1;
	special = -1;    ///< The line with a tunnel and pre-signals; the one that is converted later.
	yard = null;     ///< North corner of the land for the waterway and the road tunnel.
	ship = -1;
	types = null;    ///< The rail type of each line, once the site is ready.
	step = 0;        ///< How many pieces of the building have begun.
	turn = 0;        ///< The turn to play next, or the one being played.
	playing = false; ///< Whether that turn has begun.
	freighted = false;
	tram_dead_end = false;
	reserve_convert = false;

	function Work(name, body) {
		try {
			/* Not `body.call(this)`: a script cannot wait for a command inside a native call.
			 * Work that found nothing to do returns "skipped", which keeps no promise. */
			local done = body();
			print("WORLD " + name + (done == "skipped" ? " skipped" : " ok"));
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

	/* A save can fall between any two commands, and the game that is loaded from it starts here
	 * again. A turn that it interrupted is played once more. A piece of the building is not: what
	 * stands of it would be in its own way. */
	function Start() {
		AIController.SetCommandDelay(1); // No save holds it.
		if (this.types == null && !this.Prepare()) return;
		this.Build();
		local fast_turns = this.has_jppo || AIController.GetSetting("landscape") ? 6 : 5;
		while (true) {
			if (!this.playing) this.Sleep(this.turn < fast_turns ? 74 * 3 : 74 * 10);
			this.playing = true;
			while (AIEventController.IsEventWaiting()) {
				print("WORLD event-" + AIEventController.GetNextEvent().GetEventType() + " ok");
			}
			this.Turn(this.turn);
			/* After the months that are played with every cache checked, where it would cost most. */
			if (this.turn >= fast_turns && !this.freighted && AIController.GetSetting("freight") >= 0) {
				this.freighted = true;
				this.Work("freight", function() { this.Freight(AIController.GetSetting("freight")); });
			}
			if (this.turn >= fast_turns && !this.tram_dead_end && AIController.GetSetting("landscape")) {
				this.tram_dead_end = true;
				this.Work("tram-dead-end", this.TramDeadEnd);
			}
			if (this.turn >= fast_turns && !this.reserve_convert && AIController.GetSetting("landscape")) {
				this.reserve_convert = true;
				this.Work("reserve-convert", this.ReserveConvert);
			}
			this.playing = false;
			this.turn++;
		}
	}

	/* Money, land and the choice of what goes where. */
	function Prepare() {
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
		if (!this.Work("site", this.Site)) return false;
		local types = [];
		local closed = [];
		foreach (type, unused in AIRailTypeList()) (this.Crossable(type) ? types : closed).append(type);
		this.crossed = min(types.len(), this.rows);
		types.extend(closed);
		types = types.slice(0, this.rows);
		if (AIController.GetSetting("landscape")) this.special = this.ConvertibleLine(types);
		this.types = types;
		return true;
	}

	/* Every piece that has not begun yet. */
	function Build() {
		/* Tracks before the towns, whose streets would take their land, and before the
		 * roads; trains last, which would be in the way of the roads. */
		local pieces = [];
		foreach (line, type in this.types) pieces.append(["rail-" + AIRail.GetName(type), function() : (line, type) { this.Rail(line, type); }]);
		pieces.append(["road", function() { this.Road(false); }]);
		pieces.append(["tram", function() { this.Road(true); }]);
		pieces.append(["towns", this.FoundTowns]);
		foreach (line, type in this.types) pieces.append(["trains-" + AIRail.GetName(type), function() : (line, type) { this.Trains(line, type); }]);
		pieces.append(["articulated", this.Articulated]);
		foreach (type in [AIAirport.AT_SMALL, AIAirport.AT_LARGE, AIAirport.AT_HELIPORT, AIAirport.AT_METROPOLITAN,
				AIAirport.AT_INTERNATIONAL, AIAirport.AT_COMMUTER, AIAirport.AT_HELIDEPOT, AIAirport.AT_INTERCON, AIAirport.AT_HELISTATION]) {
			if (AIAirport.IsAirportInformationAvailable(type)) pieces.append(["airport-" + type, function() : (type) { this.Airport(type); }]);
		}
		pieces.append(["plane", function() { this.Plane(AIAirport.PT_BIG_PLANE); }]);
		pieces.append(["small-plane", function() { this.Plane(AIAirport.PT_SMALL_PLANE); }]);
		pieces.append(["helicopter", function() { this.Plane(AIAirport.PT_HELICOPTER); }]);
		if (AIController.GetSetting("landscape")) {
			pieces.append(["yard", this.Yard]);
			pieces.append(["waterway", this.Waterway]);
			pieces.append(["ship", this.Ship]);
			pieces.append(["road-tunnel", this.RoadTunnel]);
		}
		pieces.append(["groups", this.Groups]);
		pieces.append(["town-favours", this.Favours]);
		if (this.step >= pieces.len()) return;
		while (this.step < pieces.len()) {
			local piece = pieces[this.step];
			this.step++;
			this.Work(piece[0], piece[1]);
		}
		print("WORLD built ok");
	}

	function TownCargo(effect) {
		foreach (cargo, unused in AICargoList()) if (AICargo.GetTownEffect(cargo) == effect) return cargo;
		/* A climate may give no cargo that effect; what every town house makes still travels. */
		return AICargoList().Begin();
	}

	function Company() {
		this.Must("loan", AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount()));
		/* The game refuses a name that is taken, even by this company itself. */
		local own = AICompany.COMPANY_SELF, name = "One of Everything", president = "A. Tester";
		this.Must("name", AICompany.GetName(own) == name || AICompany.SetName(name));
		this.Must("president", AICompany.GetPresidentName(own) == president || AICompany.SetPresidentName(president));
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
		this.Must("station a", this.RailStation(line, this.At(1, a), true));
		this.Must("station b", this.RailStation(line, this.At(last - 5, a), false));
		this.Must("track a", AIRail.BuildRail(this.At(5, a), this.At(6, a), this.At(last - 5, a)));
		this.Must("track b", AIRail.BuildRail(this.At(5, b), this.At(6, b), this.At(15, b)));
		local bridges = AIBridgeList_Length(3);
		this.Must("bridge", AIBridge.BuildBridge(AIVehicle.VT_RAIL, bridges.Begin(), this.At(15, b), this.At(17, b)));
		local west = 18;
		if (line == this.special) {
			/* Track b dives under a ridge, so every round of this line's trains does. */
			this.Must("ridge", this.Raise(this.At(19, b), 2));
			this.Must("tunnel", AITunnel.BuildTunnel(AIVehicle.VT_RAIL, this.At(18, b)));
			west = 21;
		}
		this.Must("track after the bridge", AIRail.BuildRail(this.At(west - 1, b), this.At(west, b), this.At(last - 5, b)));
		/* A tile between the bends: a turn of 90 degrees is not allowed. */
		foreach (x in [0, last]) this.Must("turn", AIRail.BuildRailTrack(this.At(x, a + 1), AIRail.RAILTRACK_NW_SE));
		this.Must("east turn", AIRail.BuildRailTrack(this.At(last, a), AIRail.RAILTRACK_NE_SE) && AIRail.BuildRailTrack(this.At(last, b), AIRail.RAILTRACK_NW_NE));
		this.Must("west turn", AIRail.BuildRailTrack(this.At(0, b), AIRail.RAILTRACK_NW_SW) && AIRail.BuildRailTrack(this.At(0, a), AIRail.RAILTRACK_SW_SE));
		/* The second tile is where a train stands that sees the signal. */
		foreach (x in [6, 11, 20]) {
			local kind = AIRail.SIGNALTYPE_PBS_ONEWAY;
			/* The special line guards the way to its east station with pre-signals: a train waits at
			 * the entry while another is in the station or on the way. The ring goes on beyond
			 * the station, and its two trains can never wait for each other. */
			if (line == this.special && x > 6) kind = x == 11 ? AIRail.SIGNALTYPE_ENTRY : AIRail.SIGNALTYPE_EXIT;
			this.Must("signal a", AIRail.BuildSignal(this.At(x, a), this.At(x - 1, a), kind));
			this.Must("signal b", AIRail.BuildSignal(this.At(x + 1, b), this.At(x + 2, b), AIRail.SIGNALTYPE_PBS_ONEWAY));
		}
		if (line == this.special) this.Must("combo", AIRail.BuildSignal(this.At(17, a), this.At(16, a), AIRail.SIGNALTYPE_COMBO));
		this.Must("depot", AIRail.BuildRailDepot(this.At(8, top), this.At(8, a)));
		this.Must("depot track", AIRail.BuildRailTrack(this.At(8, a), AIRail.RAILTRACK_NW_NE) && AIRail.BuildRailTrack(this.At(8, a), AIRail.RAILTRACK_NW_SW));
		this.Must("waypoint", AIRail.BuildRailWaypoint(this.At(16, a)));
	}

	/* Three platforms at one end of a line. The first line has ordinary stations; for each other one
	 * the add-ons are asked for the station of a cargo between the industries that make and take it.
	 * Where none has an answer, the call builds an ordinary station and does not say so. */
	function RailStation(line, tile, source) {
		local X = AIRail.RAILTRACK_NE_SW, new = AIStation.STATION_NEW, town = AIIndustryType.INDUSTRYTYPE_TOWN;
		if (line == 0) return AIRail.BuildRailStation(tile, X, 3, 5, new);
		local cargo = this.passengers, from = town, to = town;
		foreach (other, unused in AICargoList()) if (AICargo.GetCargoLabel(other) == this.STATION_CARGOES[line - 1]) cargo = other;
		foreach (type, unused in AIIndustryTypeList()) {
			if (from == town && AIIndustryType.GetProducedCargo(type).HasItem(cargo)) from = type;
			if (to == town && AIIndustryType.GetAcceptedCargo(type).HasItem(cargo)) to = type;
		}
		return AIRail.BuildNewGRFRailStation(tile, X, 3, 5, new, cargo, from, to, this.YARD, source);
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
		/* Keep road/tram fleet lean under uncached desync=3 YAPF while keeping both normal and transfer vehicles. */
		this.Drive(tram ? this.tram_route : this.road_route, this.BusEngine(kind), this.passengers, tram ? 1 : 2);
	}

	/* The fastest bus or tram for this road type, an articulated one only if there is no other. */
	function BusEngine(kind) {
		local cargo = this.passengers;
		local engine = this.Best(AIVehicle.VT_ROAD,
				function(e) : (cargo, kind) { return AIEngine.HasPowerOnRoad(e, kind) && AIEngine.CanRefitCargo(e, cargo) && !AIEngine.IsArticulated(e); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		if (engine == -1) engine = this.Best(AIVehicle.VT_ROAD,
				function(e) : (cargo, kind) { return AIEngine.HasPowerOnRoad(e, kind) && AIEngine.CanRefitCargo(e, cargo); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		this.Must("engine", engine != -1);
		return engine;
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
		}
	}

	/* Raise a strip of land one tile wide and `length` corners long by one level. */
	function Raise(tile, length) {
		return AITile.RaiseTile(tile, AITile.SLOPE_N) && (length == 1 || AITile.LevelTiles(tile, tile + AIMap.GetTileIndex(length - 1, 0)))
				&& AITile.LevelTiles(tile, tile + AIMap.GetTileIndex(length - 1, 1));
	}

	function InYard(x, y) { return this.yard + AIMap.GetTileIndex(x, y); }

	/* Flat land away from the lines, the towns and the airports. */
	function Yard() {
		local width = 27, height = 11;
		for (local y = 8; y + height + 8 < AIMap.GetMapSizeY(); y += 4) for (local x = 8; x + width + 8 < AIMap.GetMapSizeX(); x += 4) {
			local tile = AIMap.GetTileIndex(x, y);
			if (AITile.GetMinHeight(tile) < 1 || AITile.GetMaxHeight(tile) > 6 || !AITile.IsBuildableRectangle(tile, width, height)) continue;
			if (!this.Level(tile, width, height)) continue;
			this.yard = tile;
			return;
		}
		throw "no place";
	}

	/* From dock to dock along one row, with no other way round:
	 *
	 *   dock  canal  lock     canal  aqueduct  canal  lock     canal  dock
	 *   1-2   3-4    5-6-7    8-9    10-16     17     18-19-20 21-22  23-24
	 *
	 * The land between the locks is raised, but for a gap under the aqueduct. A ship depot
	 * joins the canal at 4 and another the one at 21. */
	function Waterway() {
		foreach (strip in [[1, 1], [7, 4], [17, 3], [25, 1]]) this.Must("land at " + strip[0], this.Raise(this.InYard(strip[0], 2), strip[1]));
		this.OpenLock(6);
		this.OpenLock(19);
		foreach (x in [2, 3, 4, 8, 9, 17, 21, 22, 23]) this.Must("canal " + x, AIMarine.BuildCanal(this.InYard(x, 2)));
		local bridges = AIBridgeList_Length(7);
		this.Must("aqueduct", AIBridge.BuildBridge(AIVehicle.VT_WATER, bridges.Begin(), this.InYard(10, 2), this.InYard(16, 2)));
		foreach (x in [1, 24]) this.Must("dock " + x, AIMarine.BuildDock(this.InYard(x, 2), AIStation.STATION_NEW));
		foreach (x in [4, 21]) this.OpenShipDepot(x);
	}

	function OpenLock(x) { this.Must("lock " + x, AIMarine.BuildLock(this.InYard(x, 2))); }

	function OpenShipDepot(x) {
		foreach (y in [3, 4]) this.Must("canal of depot " + x, AIMarine.IsCanalTile(this.InYard(x, y)) || AIMarine.BuildCanal(this.InYard(x, y)));
		this.Must("ship depot " + x, AIMarine.BuildWaterDepot(this.InYard(x, 3), this.InYard(x, 2)));
	}

	/* One ship, sold once before it sails. It starts in the west and calls in the east first, so
	 * each call it makes has it pass both locks and the aqueduct. */
	function Ship() {
		local depot = this.InYard(4, 3), cargo = this.passengers;
		local engine = this.Best(AIVehicle.VT_WATER, function(e) : (cargo) { return AIEngine.CanRefitCargo(e, cargo); }, function(e) { return AIEngine.GetMaxSpeed(e); });
		this.Must("engine", engine != -1);
		local sold = AIVehicle.BuildVehicle(depot, engine);
		this.Must("ship to sell", AIVehicle.IsValidVehicle(sold) && AIVehicle.SellVehicle(sold));
		local ship = AIVehicle.BuildVehicleWithRefit(depot, engine, cargo);
		this.Must("ship", AIVehicle.IsValidVehicle(ship));
		this.Must("orders", AIOrder.AppendOrder(ship, this.InYard(24, 2), AIOrder.OF_NONE) && AIOrder.AppendOrder(ship, this.InYard(1, 2), AIOrder.OF_NONE));
		this.Must("start", AIVehicle.StartStopVehicle(ship));
		this.ship = ship;
	}

	/* A road under a ridge, so long that the bus is inside for much of its way and saves find it there. */
	function RoadTunnel() {
		AIRoad.SetCurrentRoadType(this.road_route.type);
		local y = 8;
		this.Must("ridge", this.Raise(this.InYard(5, y), 12));
		this.Must("tunnel", AITunnel.BuildTunnel(AIVehicle.VT_ROAD, this.InYard(4, y)));
		this.Must("west road", AIRoad.BuildRoadFull(this.InYard(1, y), this.InYard(3, y)));
		this.Must("east road", AIRoad.BuildRoadFull(this.InYard(17, y), this.InYard(19, y)));
		foreach (x in [2, 18]) this.Must("stop " + x, AIRoad.BuildDriveThroughRoadStation(this.InYard(x, y), this.InYard(x + 1, y), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW));
		local depot = this.InYard(3, y + 1), front = this.InYard(3, y);
		this.Must("depot", AIRoad.BuildRoadDepot(depot, front));
		if (!AIRoad.AreRoadTilesConnected(depot, front)) this.Must("depot road", AIRoad.BuildRoad(depot, front));
		local bus = AIVehicle.BuildVehicleWithRefit(depot, this.BusEngine(this.road_route.type), this.passengers);
		this.Must("bus", AIVehicle.IsValidVehicle(bus));
		this.Must("orders", AIOrder.AppendOrder(bus, this.InYard(18, y), AIOrder.OF_NONE) && AIOrder.AppendOrder(bus, this.InYard(2, y), AIOrder.OF_NONE));
		this.Must("start", AIVehicle.StartStopVehicle(bus));
	}

	/* Full-tile tram dead end on flat yard row 5: clear land ahead lets `CanBuildTramTrackOnTile`
	 * succeed so the tram stalls at the end, then a canal ahead refuses it under `NoWater` so the
	 * tram turns short on its own tile. */
	function TramDeadEnd() {
		AIRoad.SetCurrentRoadType(this.tram_route.type);
		local depot = this.InYard(1, 5), front = this.InYard(2, 5), back = this.InYard(3, 5);
		local end = this.InYard(4, 5), next = this.InYard(5, 5);
		this.Must("depot", AIRoad.BuildRoadDepot(depot, front));
		if (!AIRoad.AreRoadTilesConnected(depot, front)) this.Must("depot road", AIRoad.BuildRoad(depot, front));
		this.Must("track", AIRoad.BuildRoadFull(front, end));
		local tram = AIVehicle.BuildVehicleWithRefit(depot, this.BusEngine(this.tram_route.type), this.passengers);
		this.Must("tram", AIVehicle.IsValidVehicle(tram));
		this.Must("start", AIVehicle.StartStopVehicle(tram));
		for (local step = 0; step < 200 && !(AIVehicle.GetLocation(tram) == end && AIVehicle.GetCurrentSpeed(tram) == 0); step++) this.Sleep(2);
		this.Must("wait", AIVehicle.GetLocation(tram) == end && AIVehicle.GetCurrentSpeed(tram) == 0);
		this.Must("canal", AIMarine.BuildCanal(next));
		for (local step = 0; step < 200 && AIVehicle.GetLocation(tram) != back; step++) this.Sleep(2);
		this.Must("turn", AIVehicle.GetLocation(tram) == back);
		if (!AIVehicle.IsStoppedInDepot(tram) && !this.HeadsForDepot(tram, true)) this.Must("to depot", AIVehicle.SendVehicleToDepot(tram));
		for (local step = 0; step < 200 && !AIVehicle.IsStoppedInDepot(tram); step++) this.Sleep(2);
		this.Must("in depot", AIVehicle.IsStoppedInDepot(tram));
		this.Must("sell", AIVehicle.SellVehicle(tram));
	}

	/* Convert unoccupied PBS-reserved track ahead of an approaching train to an incompatible rail
	 * type so `CmdConvertRail` frees the reservation and reroutes the train back to its depot. */
	function ReserveConvert() {
		local from = this.types[0], to = -1;
		foreach (rt, unused in AIRailTypeList()) {
			if (rt != from && !AIRail.TrainHasPowerOnRail(from, rt)) { to = rt; break; }
		}
		this.Must("incompatible type", to != -1);
		AIRail.SetCurrentRailType(from);
		local depot = this.InYard(1, 6), front = this.InYard(2, 6), sig = this.InYard(3, 6);
		local mid = this.InYard(5, 6), end = this.InYard(11, 6);
		this.Must("depot", AIRail.BuildRailDepot(depot, front));
		this.Must("station", AIRail.BuildRailStation(end, AIRail.RAILTRACK_NE_SW, 1, 1, AIStation.STATION_NEW));
		this.Must("track", AIRail.BuildRail(depot, front, end));
		this.Must("signal", AIRail.BuildSignal(sig, this.InYard(4, 6), AIRail.SIGNALTYPE_PBS));
		local engine = this.Best(AIVehicle.VT_RAIL,
				function(e) : (from) { return !AIEngine.IsWagon(e) && AIEngine.CanRunOnRail(e, from) && AIEngine.HasPowerOnRail(e, from); },
				function(e) { return AIEngine.GetMaxSpeed(e); });
		this.Must("engine", engine != -1);
		local train = AIVehicle.BuildVehicle(depot, engine);
		this.Must("train", AIVehicle.IsValidVehicle(train));
		this.Must("order", AIOrder.AppendOrder(train, end, AIOrder.OF_NONE));
		this.Must("start", AIVehicle.StartStopVehicle(train));
		for (local step = 0; step < 200 && AIVehicle.GetLocation(train) != sig && AIVehicle.GetLocation(train) != this.InYard(4, 6); step++) this.Sleep(1);
		this.Must("approaching", AIVehicle.GetLocation(train) == sig || AIVehicle.GetLocation(train) == this.InYard(4, 6));
		this.Must("convert reserved", AIRail.ConvertRailType(this.InYard(8, 6), this.InYard(10, 6), to));
		local turned = false;
		for (local step = 0; step < 250; step++) {
			local loc = AIVehicle.GetLocation(train);
			this.Must("no incompatible entry", loc != this.InYard(8, 6));
			if (loc == this.InYard(7, 6) || loc == this.InYard(6, 6)) turned = true;
			if (turned && loc == mid) break;
			this.Sleep(1);
		}
		this.Must("rerouted", turned && AIVehicle.GetLocation(train) == mid);
		if (!AIVehicle.IsStoppedInDepot(train) && !this.HeadsForDepot(train, true)) this.Must("to depot", AIVehicle.SendVehicleToDepot(train));
		for (local step = 0; step < 200 && !AIVehicle.IsStoppedInDepot(train); step++) this.Sleep(2);
		this.Must("in depot", AIVehicle.IsStoppedInDepot(train));
		this.Must("sell", AIVehicle.SellVehicle(train));
	}

	/* Whether a vehicle is on its way to stop in a depot, or to be serviced there. The same command
	 * a second time would call it off. */
	function HeadsForDepot(v, stop) {
		local now = AIOrder.ORDER_CURRENT;
		return AIOrder.IsGotoDepotOrder(v, now) && ((AIOrder.GetOrderFlags(v, now) & AIOrder.OF_STOP_IN_DEPOT) != 0) == stop;
	}

	function ShipToDepot() {
		if (AIVehicle.IsStoppedInDepot(this.ship)) return;
		if (!this.HeadsForDepot(this.ship, true)) this.Must("to depot", AIVehicle.SendVehicleToDepot(this.ship));
		for (local step = 0; step < 90 && !AIVehicle.IsStoppedInDepot(this.ship); step++) this.Sleep(25);
		this.Must("in depot", AIVehicle.IsStoppedInDepot(this.ship));
	}

	/* Call the ship into a depot, and take a lock, a canal and the other depot away. The ship is
	 * let go into the closed waterway, looks for a way and is lost. */
	function CloseWaterway() {
		this.ShipToDepot();
		local at = AIVehicle.GetLocation(this.ship) == this.InYard(4, 3) ? 4 : 21;
		local lock = this.InYard(6, 2), canal = this.InYard(9, 2), depot = this.InYard(25 - at, 3);
		if (AIMarine.IsLockTile(lock)) this.Must("lock away", AIMarine.RemoveLock(lock));
		if (AIMarine.IsCanalTile(canal)) this.Must("canal away", AIMarine.RemoveCanal(canal));
		if (AIMarine.IsWaterDepotTile(depot)) this.Must("depot away", AIMarine.RemoveWaterDepot(depot));
		this.Must("start", AIVehicle.StartStopVehicle(this.ship));
	}

	/* Put back what `CloseWaterway` took. */
	function OpenWaterway() {
		this.ShipToDepot(); // Out of the way of the lock.
		if (!AIMarine.IsCanalTile(this.InYard(9, 2))) this.Must("canal", AIMarine.BuildCanal(this.InYard(9, 2)));
		if (!AIMarine.IsLockTile(this.InYard(6, 2))) this.OpenLock(6);
		foreach (x in [4, 21]) if (!AIMarine.IsWaterDepotTile(this.InYard(x, 3))) this.OpenShipDepot(x);
		this.Must("start", AIVehicle.StartStopVehicle(this.ship));
	}

	/* Fund a processing industry beside one that makes `cargo` from nothing, and carry it over by
	 * truck. The land between them is one flat rectangle with the road along its first row. */
	function Freight(cargo) {
		local kinds = AIIndustryTypeList();
		local list = AIIndustryList();
		list.Sort(AIList.SORT_BY_ITEM, true);
		kinds.Sort(AIList.SORT_BY_ITEM, true);
		foreach (mine, unused in list) {
			if (!AIIndustryType.IsRawIndustry(AIIndustry.GetIndustryType(mine)) || AIIndustry.GetLastMonthProduction(mine, cargo) <= 0) continue;
			foreach (kind, unused in kinds) {
				if (!AIIndustryType.IsProcessingIndustry(kind) || !AIIndustryType.CanBuildIndustry(kind) || !AIIndustryType.GetAcceptedCargo(kind).HasItem(cargo)) continue;
				local land = this.FreightLand(mine, kind);
				if (land != -1) return this.Haul(land, cargo);
			}
		}
		throw "no pair of industries";
	}

	/* Land by the mine where the industry could be funded, after funding it; or -1. Some may not
	 * stand within 14 tiles of the mine, which this distance just allows. */
	function FreightLand(mine, kind) {
		local reached = AITileList_IndustryProducing(mine, AIStation.GetCoverageRadius(AIStation.STATION_TRUCK_STOP));
		reached.Sort(AIList.SORT_BY_ITEM, true);
		foreach (stop, unused in reached) {
			local land = stop - AIMap.GetTileIndex(1, 0);
			if (!AIMap.IsValidTile(land) || !AITile.IsBuildableRectangle(land, 18, 9) || AITile.GetMinHeight(land) < 1) continue;
			if (!this.Level(land, 18, 9)) continue;
			if (AIIndustryType.BuildIndustry(kind, land + AIMap.GetTileIndex(10, 1))) return land;
		}
		return -1;
	}

	function Haul(land, cargo) {
		local tile = function(x, y) : (land) { return land + AIMap.GetTileIndex(x, y); };
		AIRoad.SetCurrentRoadType(this.road_route.type);
		this.Must("road", AIRoad.BuildRoadFull(tile(0, 0), tile(13, 0)));
		foreach (x in [1, 12]) this.Must("stop " + x, AIRoad.BuildDriveThroughRoadStation(tile(x, 0), tile(x + 1, 0), AIRoad.ROADVEHTYPE_TRUCK, AIStation.STATION_NEW));
		this.Must("accepted", AITile.GetCargoAcceptance(tile(12, 0), cargo, 1, 1, AIStation.GetCoverageRadius(AIStation.STATION_TRUCK_STOP)) >= 8);
		this.Must("depot", AIRoad.BuildRoadDepot(tile(5, 1), tile(5, 0)));
		if (!AIRoad.AreRoadTilesConnected(tile(5, 1), tile(5, 0))) this.Must("depot road", AIRoad.BuildRoad(tile(5, 1), tile(5, 0)));
		local kind = this.road_route.type;
		local engine = this.Best(AIVehicle.VT_ROAD, function(e) : (cargo, kind) { return AIEngine.HasPowerOnRoad(e, kind) && AIEngine.CanRefitCargo(e, cargo); },
				function(e) { return AIEngine.GetCapacity(e); });
		this.Must("engine", engine != -1);
		local truck = AIVehicle.BuildVehicleWithRefit(tile(5, 1), engine, cargo);
		this.Must("truck", AIVehicle.IsValidVehicle(truck));
		this.Must("orders", AIOrder.AppendOrder(truck, tile(1, 0), AIOrder.OF_NONE) && AIOrder.AppendOrder(truck, tile(12, 0), AIOrder.OF_NONE));
		this.Must("start", AIVehicle.StartStopVehicle(truck));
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
			["full-load", this.FullLoad],
			["close-airport", function() { this.SwitchAirport(true); }],
			["reopen-airport", function() { this.SwitchAirport(false); }],
			["reverse", function() : (turn) { this.Reverse(turn); }],
			["unshare", function() : (turn) { this.Unshare(turn); }],
			["trees", this.Trees],
			["advertise", this.Advertise],
			["repay", this.Repay],
			["sign", function() : (turn) { this.Must("sign", AISign.IsValidSign(AISign.BuildSign(this.At(0, -3), "Turn " + turn))); }],
		];
		if (AIController.GetSetting("landscape")) {
			works.insert(4, ["close-waterway", this.CloseWaterway]); // Before `convert`, so that
			works.insert(6, ["open-waterway", this.OpenWaterway]);   // a save finds it closed.
		}
		if (this.has_jppo) works.insert(1, ["object", this.Object]);
		local work = works[turn % works.len()];
		if (work[0] == "convert" && this.converted) return;
		this.Work(work[0], work[1]);
	}

	function SwitchAirport(close) {
		local station = AIStation.GetStationID(this.airports[0]);
		if (AIStation.IsAirportClosed(station) != close) this.Must("switch", AIStation.OpenCloseAirport(station));
	}

	/* Build objects of the object set beside the lines, and take each away again. Other add-ons
	 * bring objects too, so the set is asked for by its ID ("JPPO"). */
	function Object() {
		local tile = this.At(27, -3), built = 0;
		if (!AITile.IsBuildable(tile)) this.Must("object left", AITile.DemolishTile(tile));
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
		if (!AITile.IsBuildable(tile)) {
			AIRoad.RemoveRoadFull(tile - y, tile + y);
			this.Must("crossing left", AITile.DemolishTile(tile));
		}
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
		if (!this.HeadsForDepot(best, true)) this.Must("depot", AIVehicle.SendVehicleToDepot(best));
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
		/* In ten years one can be late for its depot. The next turn restarts it. */
		this.restarted = this.restarted || restarted > 0;
		this.Must("restarted", this.restarted);
		if (restarted == 0) return "skipped";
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

	/* Let the trains of the first line go when they have waited for a full load, which its small
	 * station may not have for years, and have them wait again the next time. */
	function FullLoad() {
		foreach (train in this.LiveTrains()) {
			if (AIOrder.GetOrderDestination(train, 0) != this.At(1, this.Top(0) + 1)) continue;
			local waits = AIOrder.GetOrderFlags(train, 0) == AIOrder.OF_FULL_LOAD_ANY;
			this.Must("flags", AIOrder.SetOrderFlags(train, 0, waits ? AIOrder.OF_NONE : AIOrder.OF_FULL_LOAD_ANY));
			return;
		}
		throw "no train on the first line";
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
		if (!this.HeadsForDepot(train, false)) AIVehicle.SendVehicleToDepotForServicing(train);
		/* Autoreplace assigns a fresh VehicleID, so track the live fleet's count of `other`. A train
		 * that was already on its way when a save was made may have been replaced before the count. */
		for (local step = 0; step < 180 && this.CountEngine(other) <= before && AIVehicle.IsValidVehicle(train); step++) this.Sleep(25);
		this.LiveTrains();
		this.Must("replaced", this.CountEngine(other) > (AIVehicle.IsValidVehicle(train) ? before : 0));
	}

	/* Rebuild a line, trains and all, in another type its trains can use. */
	function Convert() {
		/* Wait past March 1 of the opening year so month-003 observes trains on the unconverted rail type. */
		local after_march = AIDate.GetDate(this.start_year, 3, 2);
		while (AIDate.GetCurrentDate() < after_march) this.Sleep(74);
		local types = [];
		for (local line = 0; line < this.rows; line++) types.append(AIRail.GetRailType(this.At(10, this.Top(line) + 1)));
		local line = this.ConvertibleLine(types);
		this.Must("compatible type", line != -1);
		local top = this.Top(line), to = this.OtherType(types[line]);
		this.Must("convert", AIRail.ConvertRailType(this.At(0, top), this.At(this.YARD - 1, top + 3), to));
		this.converted = true;
	}

	/* The first line whose trains can use another rail type, or -1. */
	function ConvertibleLine(types) {
		foreach (line, type in types) if (this.OtherType(type) != -1) return line;
		return -1;
	}

	function OtherType(from) {
		foreach (to, unused in AIRailTypeList()) if (to != from && AIRail.TrainHasPowerOnRail(from, to)) return to;
		return -1;
	}

	function Save() {
		return { origin = this.origin, rows = this.rows, crossed = this.crossed, towns = this.towns, trains = this.trains,
			road = this.road, road_depots = this.road_depots, road_route = this.road_route, tram_route = this.tram_route,
			depoted = this.depoted, restarted = this.restarted, converted = this.converted, has_jppo = this.has_jppo, start_year = this.start_year,
			airports = this.airports, passengers = this.passengers, mail = this.mail, special = this.special,
			yard = this.yard, ship = this.ship, types = this.types, step = this.step, turn = this.turn, playing = this.playing, freighted = this.freighted, tram_dead_end = this.tram_dead_end, reserve_convert = this.reserve_convert };
	}

	function Load(version, data) {
		foreach (key, value in data) this[key] = value;
		print("WORLD loaded ok");
	}
}
