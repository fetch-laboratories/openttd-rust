/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * The engine API: every ApiEngine query over the original engine IDs and both sides of them,
 * the four engine lists, and the Game Script's control of a company's engines. */

/* Calls query for each value and joins the results. */
function EngineSweep(values, query) {
	local text = "";
	foreach (value in values) text += Num(query(value)) + ",";
	return text;
}

function ProbeEngines(who) {
	local cargoes = [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 63, 64, 255];
	local rails = [-1, 0, 1, 2, 3, 63, 64, 256];
	local roads = [-1, 0, 1, 2, 62, 63, 64, 256];
	for (local id = -1; id <= 256; id++) {
		local e = id;
		local all = ApiEngine.GetAllRailTypes(e);
		local types = "null";
		if (all != null) {
			types = "" + all.Count();
			for (local rt = all.Begin(); !all.IsEnd(); rt = all.Next()) types += "/" + rt;
		}
		Record(who, "engine " + e, "" + Num(ApiEngine.IsValidEngine(e)) + Num(ApiEngine.IsBuildable(e)) +
			Num(ApiEngine.IsWagon(e)) + Num(ApiEngine.IsArticulated(e)) +
			" name=" + Num(ApiEngine.GetName(e)) +
			" type=" + ApiEngine.GetVehicleType(e) +
			" cargo=" + ApiEngine.GetCargoType(e) + ":" + ApiEngine.GetCapacity(e) +
			" reliability=" + ApiEngine.GetReliability(e) +
			" speed=" + ApiEngine.GetMaxSpeed(e) +
			" price=" + ApiEngine.GetPrice(e) + ":" + ApiEngine.GetRunningCost(e) +
			" age=" + ApiEngine.GetMaxAge(e) + ":" + ApiEngine.GetDesignDate(e) +
			" power=" + ApiEngine.GetPower(e) + ":" + ApiEngine.GetWeight(e) + ":" + ApiEngine.GetMaxTractiveEffort(e) +
			" types=" + ApiEngine.GetRailType(e) + ":" + types + ":" + ApiEngine.GetRoadType(e) + ":" + ApiEngine.GetPlaneType(e) +
			" distance=" + ApiEngine.GetMaximumOrderDistance(e) +
			" refit=" + EngineSweep(cargoes, function(c) : (e) { return ApiEngine.CanRefitCargo(e, c); }) +
			" pull=" + EngineSweep(cargoes, function(c) : (e) { return ApiEngine.CanPullCargo(e, c); }) +
			" rail=" + EngineSweep(rails, function(rt) : (e) { return ApiEngine.CanRunOnRail(e, rt); }) +
			EngineSweep(rails, function(rt) : (e) { return ApiEngine.HasPowerOnRail(e, rt); }) +
			" road=" + EngineSweep(roads, function(rt) : (e) { return ApiEngine.CanRunOnRoad(e, rt); }) +
			EngineSweep(roads, function(rt) : (e) { return ApiEngine.HasPowerOnRoad(e, rt); }) +
			" " + ApiError.GetLastErrorString());
	}
	foreach (type in [ApiVehicle.VT_RAIL, ApiVehicle.VT_ROAD, ApiVehicle.VT_WATER, ApiVehicle.VT_AIR, ApiVehicle.VT_INVALID]) {
		local list = ApiEngineList(type);
		list.Sort(ApiList.SORT_BY_ITEM, true);
		local text = "" + list.Count();
		for (local e = list.Begin(); !list.IsEnd(); e = list.Next()) text += " " + e + "=" + list.GetValue(e);
		Record(who, "engine.list " + type, text);
	}
}

/* What company 0 sees of the engine, whichever mode the role is in. */
function EngineSeen(who, name, engine) {
	local mode = ApiCompanyMode(0);
	Record(who, "engine-seen." + name, "" + Num(ApiEngine.IsBuildable(engine)) + Num(ApiEngine.IsValidEngine(engine)) + " " + ApiEngineList(ApiVehicle.VT_ROAD).Count());
	mode = null;
}

/* Only a deity may forbid and allow an engine; the AI has no such call. Company 0 loses a road
 * vehicle engine it may build and gets it back. */
function ProbeEngineControl(who) {
	local engine = 116;
	{
		local mode = ApiCompanyMode(0);
		for (local e = 116; e < 204; e++) {
			if (ApiEngine.IsBuildable(e)) {
				engine = e;
				break;
			}
		}
		mode = null;
	}
	local self = ApiCompany.COMPANY_SELF, none = ApiCompany.COMPANY_INVALID;
	EngineSeen(who, "before " + engine, engine);
	Command(who, "engine-disable", function() : (engine) { return ApiEngine.DisableForCompany(engine, 0); });
	EngineSeen(who, "disabled", engine);
	Command(who, "engine-enable", function() : (engine) { return ApiEngine.EnableForCompany(engine, 0); });
	EngineSeen(who, "enabled", engine);
	Command(who, "engine-disable-invalid", function() { return ApiEngine.DisableForCompany(256, 0); });
	Command(who, "engine-enable-invalid", function() { return ApiEngine.EnableForCompany(256, 0); });
	foreach (company in [none, 14, self]) {
		local c = company;
		Command(who, "engine-disable-company " + c, function() : (engine, c) { return ApiEngine.DisableForCompany(engine, c); });
		Command(who, "engine-enable-company " + c, function() : (engine, c) { return ApiEngine.EnableForCompany(engine, c); });
	}
	EngineSeen(who, "after", engine);
}
