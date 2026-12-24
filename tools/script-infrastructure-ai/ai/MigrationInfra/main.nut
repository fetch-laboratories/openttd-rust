/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiAccounting <- AIAccounting;
ApiAirport <- AIAirport;
ApiBase <- AIBase;
ApiBaseStation <- AIBaseStation;
ApiBridge <- AIBridge;
ApiBridgeList <- AIBridgeList;
ApiBridgeList_Length <- AIBridgeList_Length;
ApiCompany <- AICompany;
ApiController <- AIController;
ApiDate <- AIDate;
ApiDepotList <- AIDepotList;
ApiEngine <- AIEngine;
ApiEngineList <- AIEngineList;
ApiError <- AIError;
ApiGameSettings <- AIGameSettings;
ApiGroup <- AIGroup;
ApiIndustry <- AIIndustry;
ApiIndustryList <- AIIndustryList;
ApiIndustryList_CargoAccepting <- AIIndustryList_CargoAccepting;
ApiIndustryList_CargoProducing <- AIIndustryList_CargoProducing;
ApiIndustryType <- AIIndustryType;
ApiIndustryTypeList <- AIIndustryTypeList;
ApiInfrastructure <- AIInfrastructure;
ApiList <- AIList;
ApiMap <- AIMap;
ApiMarine <- AIMarine;
ApiNewGRF <- AINewGRF;
ApiNewGRFList <- AINewGRFList;
ApiOrder <- AIOrder;
ApiRail <- AIRail;
ApiRailTypeList <- AIRailTypeList;
ApiRoad <- AIRoad;
ApiRoadTypeList <- AIRoadTypeList;
ApiStation <- AIStation;
ApiStationList <- AIStationList;
ApiStationList_Cargo <- AIStationList_Cargo;
ApiStationList_CargoPlanned <- AIStationList_CargoPlanned;
ApiStationList_CargoPlannedByFrom <- AIStationList_CargoPlannedByFrom;
ApiStationList_CargoPlannedByVia <- AIStationList_CargoPlannedByVia;
ApiStationList_CargoPlannedFromByVia <- AIStationList_CargoPlannedFromByVia;
ApiStationList_CargoPlannedViaByFrom <- AIStationList_CargoPlannedViaByFrom;
ApiStationList_CargoWaiting <- AIStationList_CargoWaiting;
ApiStationList_CargoWaitingByFrom <- AIStationList_CargoWaitingByFrom;
ApiStationList_CargoWaitingByVia <- AIStationList_CargoWaitingByVia;
ApiStationList_CargoWaitingFromByVia <- AIStationList_CargoWaitingFromByVia;
ApiStationList_CargoWaitingViaByFrom <- AIStationList_CargoWaitingViaByFrom;
ApiStationList_Vehicle <- AIStationList_Vehicle;
ApiSubsidy <- AISubsidy;
ApiSubsidyList <- AISubsidyList;
ApiTestMode <- AITestMode;
ApiTile <- AITile;
ApiTileList <- AITileList;
ApiTileList_IndustryAccepting <- AITileList_IndustryAccepting;
ApiTileList_IndustryProducing <- AITileList_IndustryProducing;
ApiTileList_StationCoverage <- AITileList_StationCoverage;
ApiTileList_StationType <- AITileList_StationType;
ApiTown <- AITown;
ApiTownEffectList <- AITownEffectList;
ApiTownList <- AITownList;
ApiTunnel <- AITunnel;
ApiVehicle <- AIVehicle;
ApiVehicleList <- AIVehicleList;
ApiVehicleList_DefaultGroup <- AIVehicleList_DefaultGroup;
ApiVehicleList_Depot <- AIVehicleList_Depot;
ApiVehicleList_Group <- AIVehicleList_Group;
ApiVehicleList_SharedOrders <- AIVehicleList_SharedOrders;
ApiVehicleList_Station <- AIVehicleList_Station;
ApiVehicleList_Waypoint <- AIVehicleList_Waypoint;
ApiWaypoint <- AIWaypoint;
ApiWaypointList <- AIWaypointList;
ApiWaypointList_Vehicle <- AIWaypointList_Vehicle;
require("probe.nut");
require("engines.nut");
require("vehicles.nut");
require("orders.nut");
require("towns.nut");
require("industries.nut");
require("stations.nut");

class MigrationInfra extends AIController {
	function Start() {
		/* One full tile-loop cycle settles snow and desert ground first. */
		this.Sleep(300);
		/* Levelling and building in every climate needs the full loan. */
		AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
		local free = Free();
		/* Company-owned single-bit road pieces and a company road owner. */
		AIRoad.SetCurrentRoadType(AIRoadTypeList(AIRoad.ROADTRAMTYPES_ROAD).Begin());
		Record("ai", "road", Num(AIRoad.BuildRoad(free + 6, free + 7)) + " " + AIError.GetLastErrorString());
		ProbeAll("ai", free);
		TownRefusals("ai.exec");
		IndustryRefusals("ai.exec");
		while (true) this.Sleep(100);
	}
}
