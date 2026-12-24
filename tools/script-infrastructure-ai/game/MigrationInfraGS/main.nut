/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiAccounting <- GSAccounting;
ApiBridge <- GSBridge;
ApiBridgeList <- GSBridgeList;
ApiBridgeList_Length <- GSBridgeList_Length;
ApiCompany <- GSCompany;
ApiCompanyMode <- GSCompanyMode;
ApiController <- GSController;
ApiEngine <- GSEngine;
ApiEngineList <- GSEngineList;
ApiError <- GSError;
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
ApiRail <- GSRail;
ApiRailTypeList <- GSRailTypeList;
ApiRoad <- GSRoad;
ApiRoadTypeList <- GSRoadTypeList;
ApiStation <- GSStation;
ApiSubsidy <- GSSubsidy;
ApiSubsidyList <- GSSubsidyList;
ApiTestMode <- GSTestMode;
ApiTile <- GSTile;
ApiTileList <- GSTileList;
ApiTown <- GSTown;
ApiTownEffectList <- GSTownEffectList;
ApiTownList <- GSTownList;
ApiTunnel <- GSTunnel;
ApiVehicle <- GSVehicle;
require("probe.nut");
require("engines.nut");
require("towns.nut");
require("industries.nut");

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
		local company = GSCompanyMode(0);
		ProbeAll("gs.company", free);
		/* Release the previous mode first; its destructor restores deity. */
		company = null;
		company = GSCompanyMode(14);
		ProbeAll("gs.invalid", free);
		company = null;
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
