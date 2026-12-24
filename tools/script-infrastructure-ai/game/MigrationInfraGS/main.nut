/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiAccounting <- GSAccounting;
ApiAirport <- GSAirport;
ApiBase <- GSBase;
ApiBaseStation <- GSBaseStation;
ApiBridge <- GSBridge;
ApiBridgeList <- GSBridgeList;
ApiBridgeList_Length <- GSBridgeList_Length;
ApiCargo <- GSCargo;
ApiCargoList <- GSCargoList;
ApiCargoList_IndustryAccepting <- GSCargoList_IndustryAccepting;
ApiCargoList_IndustryProducing <- GSCargoList_IndustryProducing;
ApiCargoList_StationAccepting <- GSCargoList_StationAccepting;
ApiCargoMonitor <- GSCargoMonitor;
ApiCompany <- GSCompany;
ApiCompanyMode <- GSCompanyMode;
ApiController <- GSController;
ApiDate <- GSDate;
ApiDepotList <- GSDepotList;
ApiEngine <- GSEngine;
ApiEngineList <- GSEngineList;
ApiError <- GSError;
ApiGameSettings <- GSGameSettings;
ApiGroup <- GSGroup;
ApiIndustry <- GSIndustry;
ApiIndustryList <- GSIndustryList;
ApiIndustryList_CargoAccepting <- GSIndustryList_CargoAccepting;
ApiIndustryList_CargoProducing <- GSIndustryList_CargoProducing;
ApiIndustryType <- GSIndustryType;
ApiIndustryTypeList <- GSIndustryTypeList;
ApiInfrastructure <- GSInfrastructure;
ApiList <- GSList;
ApiMap <- GSMap;
ApiMarine <- GSMarine;
ApiNewGRF <- GSNewGRF;
ApiNewGRFList <- GSNewGRFList;
ApiObjectType <- GSObjectType;
ApiObjectTypeList <- GSObjectTypeList;
ApiOrder <- GSOrder;
ApiRail <- GSRail;
ApiRailTypeList <- GSRailTypeList;
ApiRoad <- GSRoad;
ApiRoadTypeList <- GSRoadTypeList;
ApiStation <- GSStation;
ApiStationList <- GSStationList;
ApiStationList_Cargo <- GSStationList_Cargo;
ApiStationList_CargoPlanned <- GSStationList_CargoPlanned;
ApiStationList_CargoPlannedByFrom <- GSStationList_CargoPlannedByFrom;
ApiStationList_CargoPlannedByVia <- GSStationList_CargoPlannedByVia;
ApiStationList_CargoPlannedFromByVia <- GSStationList_CargoPlannedFromByVia;
ApiStationList_CargoPlannedViaByFrom <- GSStationList_CargoPlannedViaByFrom;
ApiStationList_CargoWaiting <- GSStationList_CargoWaiting;
ApiStationList_CargoWaitingByFrom <- GSStationList_CargoWaitingByFrom;
ApiStationList_CargoWaitingByVia <- GSStationList_CargoWaitingByVia;
ApiStationList_CargoWaitingFromByVia <- GSStationList_CargoWaitingFromByVia;
ApiStationList_CargoWaitingViaByFrom <- GSStationList_CargoWaitingViaByFrom;
ApiStationList_Vehicle <- GSStationList_Vehicle;
ApiSubsidy <- GSSubsidy;
ApiSubsidyList <- GSSubsidyList;
ApiTestMode <- GSTestMode;
ApiTile <- GSTile;
ApiTileList <- GSTileList;
ApiTileList_IndustryAccepting <- GSTileList_IndustryAccepting;
ApiTileList_IndustryProducing <- GSTileList_IndustryProducing;
ApiTileList_StationCoverage <- GSTileList_StationCoverage;
ApiTileList_StationType <- GSTileList_StationType;
ApiTown <- GSTown;
ApiTownEffectList <- GSTownEffectList;
ApiTownList <- GSTownList;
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
ApiWaypointList <- GSWaypointList;
ApiWaypointList_Vehicle <- GSWaypointList_Vehicle;
require("probe.nut");
require("engines.nut");
require("companies.nut");
require("vehicles.nut");
require("orders.nut");
require("towns.nut");
require("industries.nut");
require("stations.nut");

/* The town, industry and subsidy commands in the current mode. */
function RunCommands(who) {
	TownCommands(who);
	IndustryCommands(who);
}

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
		ProbeOrders("gs.deity.end");
		/* The AI makes only refused town commands, so the towns and their open sites are this script's. */
		GSCompany.ChangeBankBalance(0, 100000000, GSCompany.EXPENSES_OTHER, -1);
		RunCommands("gs.deity.exec");
		company = GSCompanyMode(0);
		RunCommands("gs.company.exec");
		company = null;
		company = GSCompanyMode(14);
		RunCommands("gs.invalid.exec");
		company = null;
		while (true) this.Sleep(100);
	}
}
