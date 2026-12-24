/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiAccounting <- GSAccounting;
ApiAirport <- GSAirport;
ApiBaseStation <- GSBaseStation;
ApiBridge <- GSBridge;
ApiBridgeList <- GSBridgeList;
ApiBridgeList_Length <- GSBridgeList_Length;
ApiCompany <- GSCompany;
ApiCompanyMode <- GSCompanyMode;
ApiController <- GSController;
ApiEngine <- GSEngine;
ApiEngineList <- GSEngineList;
ApiError <- GSError;
ApiGameSettings <- GSGameSettings;
ApiGroup <- GSGroup;
ApiInfrastructure <- GSInfrastructure;
ApiList <- GSList;
ApiMap <- GSMap;
ApiMarine <- GSMarine;
ApiOrder <- GSOrder;
ApiRail <- GSRail;
ApiRailTypeList <- GSRailTypeList;
ApiRoad <- GSRoad;
ApiRoadTypeList <- GSRoadTypeList;
ApiStation <- GSStation;
ApiTestMode <- GSTestMode;
ApiTile <- GSTile;
ApiTileList <- GSTileList;
ApiTown <- GSTown;
ApiTunnel <- GSTunnel;
ApiVehicle <- GSVehicle;
ApiVehicleList <- GSVehicleList;
ApiVehicleList_DefaultGroup <- GSVehicleList_DefaultGroup;
ApiVehicleList_Depot <- GSVehicleList_Depot;
ApiVehicleList_Group <- GSVehicleList_Group;
ApiVehicleList_SharedOrders <- GSVehicleList_SharedOrders;
ApiVehicleList_Station <- GSVehicleList_Station;
ApiVehicleList_Waypoint <- GSVehicleList_Waypoint;
ApiWaypoint <- GSWaypoint;
require("probe.nut");
require("engines.nut");
require("vehicles.nut");

class MigrationInfraGS extends GSController {
	function Start() {
		/* Let the AI company build its road before company-mode probes. */
		this.Sleep(500);
		local free = Free();
		ProbeAll("gs.deity", free);
		/* The AI has spent its loan, and the company role builds as much again. */
		GSCompany.ChangeBankBalance(0, 1000000, GSCompany.EXPENSES_OTHER, GSMap.TILE_INVALID);
		local company = GSCompanyMode(0);
		ProbeAll("gs.company", free);
		/* Release the previous mode first; its destructor restores deity. */
		company = null;
		company = GSCompanyMode(14);
		ProbeAll("gs.invalid", free);
		company = null;
		/* The deity sees every company's vehicles, which exist by now. */
		ProbeVehicles("gs.deity.end");
		while (true) this.Sleep(100);
	}
}
