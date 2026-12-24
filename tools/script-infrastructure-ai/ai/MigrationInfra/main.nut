/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiAccounting <- AIAccounting;
ApiAirport <- AIAirport;
ApiBaseStation <- AIBaseStation;
ApiBridge <- AIBridge;
ApiBridgeList <- AIBridgeList;
ApiBridgeList_Length <- AIBridgeList_Length;
ApiCargo <- AICargo;
ApiCargoList <- AICargoList;
ApiCargoList_IndustryAccepting <- AICargoList_IndustryAccepting;
ApiCargoList_IndustryProducing <- AICargoList_IndustryProducing;
ApiCargoList_StationAccepting <- AICargoList_StationAccepting;
ApiCompany <- AICompany;
ApiController <- AIController;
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
ApiObjectType <- AIObjectType;
ApiObjectTypeList <- AIObjectTypeList;
ApiOrder <- AIOrder;
ApiRail <- AIRail;
ApiRailTypeList <- AIRailTypeList;
ApiRoad <- AIRoad;
ApiRoadTypeList <- AIRoadTypeList;
ApiStation <- AIStation;
ApiSubsidy <- AISubsidy;
ApiSubsidyList <- AISubsidyList;
ApiTestMode <- AITestMode;
ApiTile <- AITile;
ApiTileList <- AITileList;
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
require("probe.nut");
require("engines.nut");
require("companies.nut");
require("vehicles.nut");
require("towns.nut");
require("industries.nut");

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
