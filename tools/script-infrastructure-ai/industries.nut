/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * Industry, industry type and subsidy records of the infrastructure probe: ProbeIndustries runs
 * in every role inside ProbeAll, IndustryRefusals in the AI, and IndustryCommands in each mode of
 * the GameScript after its last ProbeAll. */

/* The scalars of one industry; a GameScript reads its production and rights too. */
function IndustryState(who, industry) {
	local text = ApiIndustry.GetName(industry) + " |" + Num(ApiIndustry.IsValidIndustry(industry)) + " " + ApiIndustry.GetLocation(industry) + " " +
		ApiIndustry.GetAmountOfStationsAround(industry) + " " + Num(ApiIndustry.IsBuiltOnWater(industry)) + " " +
		Num(ApiIndustry.HasHeliport(industry)) + " " + ApiIndustry.GetHeliportLocation(industry) + " " +
		Num(ApiIndustry.HasDock(industry)) + " " + ApiIndustry.GetDockLocation(industry) + " " + ApiIndustry.GetIndustryType(industry);
	if (who != "ai") {
		text += " " + ApiIndustry.GetConstructionDate(industry) + " " + ApiIndustry.GetLastProductionYear(industry) + " " +
			ApiIndustry.GetControlFlags(industry) + " " + ApiIndustry.GetExclusiveSupplier(industry) + " " +
			ApiIndustry.GetExclusiveConsumer(industry) + " " + ApiIndustry.GetProductionLevel(industry);
	}
	return text;
}

function SubsidyText() {
	local text = ApiSubsidyList().Count() + ":";
	foreach (subsidy in ProbedIds(ApiSubsidyList())) {
		text += " [" + subsidy + " " + Num(ApiSubsidy.IsValidSubsidy(subsidy)) + " " + Num(ApiSubsidy.IsAwarded(subsidy)) + " " +
			ApiSubsidy.GetAwardedTo(subsidy) + " " + ApiSubsidy.GetExpireDate(subsidy) + " " + ApiSubsidy.GetCargoType(subsidy) + " " +
			ApiSubsidy.GetSourceType(subsidy) + ":" + ApiSubsidy.GetSourceIndex(subsidy) + " " +
			ApiSubsidy.GetDestinationType(subsidy) + ":" + ApiSubsidy.GetDestinationIndex(subsidy) + "]";
	}
	return text;
}

function ProbeIndustryTypes(who) {
	Record(who, "list.industrytype", ListText(ApiIndustryTypeList()));
	local types = [-1, 239, 240, 255, 256];
	for (local type = 0; type <= 40; type++) types.push(type);
	foreach (type in types) {
		local text = Num(ApiIndustryType.IsValidIndustryType(type)) + " " + Num(ApiIndustryType.IsRawIndustry(type)) + " " +
			Num(ApiIndustryType.IsProcessingIndustry(type)) + " " + Num(ApiIndustryType.ProductionCanIncrease(type)) + " " +
			ApiIndustryType.GetConstructionCost(type) + " " + Num(ApiIndustryType.CanBuildIndustry(type)) + " " +
			Num(ApiIndustryType.CanProspectIndustry(type)) + " " + Num(ApiIndustryType.IsBuiltOnWater(type)) + " " +
			Num(ApiIndustryType.HasHeliport(type)) + " " + Num(ApiIndustryType.HasDock(type)) + " " + ApiIndustryType.GetName(type);
		local produced = ApiIndustryType.GetProducedCargo(type);
		local accepted = ApiIndustryType.GetAcceptedCargo(type);
		text += " produces " + (produced == null ? "null" : ListText(produced)) + " accepts " + (accepted == null ? "null" : ListText(accepted));
		Record(who, "industrytype " + type, text);
	}
	local text = "";
	foreach (args in [[0, 0], [0, 127], [0, 128], [0, -1], [0, 256], [-1, 5], [0x12345678, 1], [0x100000000, 2]]) {
		text += " " + ApiIndustryType.ResolveNewGRFID(args[0], args[1]) + ":" + ApiError.GetLastErrorString();
	}
	Record(who, "industrytype.resolve", text);
}

function ProbeIndustries(who) {
	local size = ApiMap.GetMapSize();
	Record(who, "industry.count", ApiIndustry.GetIndustryCount() + " " + ListText(ApiIndustryList()));
	for (local cargo = -1; cargo <= 64; cargo++) {
		local accepting = ApiIndustryList_CargoAccepting(cargo);
		local producing = ApiIndustryList_CargoProducing(cargo);
		if (cargo < 1 || cargo > 62 || !accepting.IsEmpty() || !producing.IsEmpty()) {
			Record(who, "list.industry-cargo " + cargo, ListText(accepting) + " / " + ListText(producing));
		}
	}
	local tiles = BoundaryTiles();
	foreach (industry in ProbedIds(ApiIndustryList())) {
		Record(who, "industry.state " + industry, IndustryState(who.slice(0, 2), industry));
		local text = "";
		local accepts = false;
		for (local cargo = -1; cargo <= 64; cargo++) {
			local accepted = ApiIndustry.IsCargoAccepted(industry, cargo);
			if (accepted != ApiIndustry.CAS_NOT_ACCEPTED) accepts = true;
			text += " " + accepted + "/" + ApiIndustry.GetStockpiledCargo(industry, cargo) + "/" + ApiIndustry.GetLastMonthProduction(industry, cargo) + "/" +
				ApiIndustry.GetLastMonthTransported(industry, cargo) + "/" + ApiIndustry.GetLastMonthTransportedPercentage(industry, cargo);
			if (who.slice(0, 2) != "ai" && cargo >= 0 && cargo < 64) text += "/" + ApiIndustry.GetCargoLastAcceptedDate(industry, cargo);
		}
		/* The latest date of an industry that accepts nothing reads past the original's list. */
		if (who.slice(0, 2) != "ai" && (accepts || !ApiIndustry.IsValidIndustry(industry))) text += " latest " + ApiIndustry.GetCargoLastAcceptedDate(industry, 255);
		Record(who, "industry.cargo " + industry, text);
		text = "";
		local location = ApiIndustry.IsValidIndustry(industry) ? ApiIndustry.GetLocation(industry) : 70;
		foreach (tile in [location, location + 3, 70, 0, -1, size]) {
			text += " " + ApiIndustry.GetDistanceManhattanToTile(industry, tile) + "/" + ApiIndustry.GetDistanceSquareToTile(industry, tile);
		}
		Record(who, "industry.distance " + industry, text);
		tiles.push(location);
		tiles.push(location + 1);
	}
	local text = "";
	foreach (tile in tiles) text += " " + ApiIndustry.GetIndustryID(tile);
	Record(who, "industry.tiles", text);
	ProbeIndustryTypes(who);
	Record(who, "subsidies", SubsidyText());
}

/* What a company may call and the checks refuse before anything changes. */
function IndustryRefusals(who) {
	local size = ApiMap.GetMapSize();
	Command(who, "industry-build-invalid-type", function() { return ApiIndustryType.BuildIndustry(255, 70); });
	Command(who, "industry-prospect-invalid-type", function() { return ApiIndustryType.ProspectIndustry(255); });
	foreach (type, _ in ApiIndustryTypeList()) {
		Command(who, "industry-build-invalid-tile-" + type, function() : (type, size) { return ApiIndustryType.BuildIndustry(type, size); });
	}
}

/* Build an industry of the first type that a site takes. The estimate and the command each
 * draw a layout, so a site may refuse the second: try the next. */
function BuildAnIndustry(who) {
	local tries = 0;
	foreach (type, _ in ApiIndustryTypeList()) {
		if (!ApiIndustryType.CanBuildIndustry(type)) continue;
		for (local tile = ApiMap.GetTileIndex(2, 2); tile < ApiMap.GetMapSize() && tries < 30; tile += 7) {
			local mode = ApiTestMode();
			local fits = ApiIndustryType.BuildIndustry(type, tile);
			mode = null;
			if (!fits) continue;
			tries++;
			local count = ApiIndustry.GetIndustryCount();
			Command(who, "industry-build", function() : (type, tile) { return ApiIndustryType.BuildIndustry(type, tile); });
			Record(who, "industry-built", type + " " + tile + " " + (ApiIndustry.GetIndustryCount() - count) + " " + ApiIndustry.GetIndustryID(tile));
			if (ApiIndustry.GetIndustryCount() != count) return;
		}
	}
}

/* An industry command, then the state of its industry. */
function IndustryCommand(who, name, industry, attempt) {
	Command(who, name, attempt);
	Record(who, "after." + name, IndustryState("gs", industry));
}

/* Every industry and subsidy command of the GameScript, in the pattern of TownCommands. */
function IndustryCommands(who) {
	local ids = ProbedIds(ApiIndustryList());
	local industry = ids[0];
	local free = ids[ids.len() - 2];
	Command(who, "industry-text-invalid", function() : (free) { return ApiIndustry.SetText(free, "text"); });
	Command(who, "industry-text", function() : (industry) { return ApiIndustry.SetText(industry, "A text of the probe that does not fit the plan's bytes"); });
	Command(who, "industry-text-null", function() : (ids) { return ApiIndustry.SetText(ids[1], null); });
	Command(who, "industry-flags-invalid", function() : (free) { return ApiIndustry.SetControlFlags(free, 1); });
	foreach (flags in [5, 0xF2, -1, 0x100, 0]) {
		IndustryCommand(who, "industry-flags-" + flags, industry, function() : (industry, flags) { return ApiIndustry.SetControlFlags(industry, flags); });
	}
	Command(who, "industry-supplier-invalid", function() : (free) { return ApiIndustry.SetExclusiveSupplier(free, 0); });
	Command(who, "industry-consumer-invalid", function() : (free) { return ApiIndustry.SetExclusiveConsumer(free, 0); });
	foreach (company in [0, 14, 0, ApiCompany.COMPANY_INVALID, ApiCompany.COMPANY_SELF]) {
		IndustryCommand(who, "industry-supplier-" + company, industry, function() : (industry, company) { return ApiIndustry.SetExclusiveSupplier(industry, company); });
		IndustryCommand(who, "industry-consumer-" + company, industry, function() : (industry, company) { return ApiIndustry.SetExclusiveConsumer(industry, company); });
	}
	Command(who, "industry-level-invalid", function() : (free) { return ApiIndustry.SetProductionLevel(free, 16, false, null); });
	foreach (args in [[3, false, null], [129, false, null], [0x104, false, null], [4, false, null], [128, true, null], [32, true, "Probe news"]]) {
		IndustryCommand(who, "industry-level-" + args[0], industry, function() : (industry, args) { return ApiIndustry.SetProductionLevel(industry, args[0], args[1], args[2]); });
	}
	IndustryRefusals(who);
	BuildAnIndustry(who);
	local prospected = 0;
	foreach (type, _ in ApiIndustryTypeList()) {
		if (prospected < 4 && ApiIndustryType.CanProspectIndustry(type)) {
			prospected++;
			Command(who, "industry-prospect-" + type, function() : (type) { return ApiIndustryType.ProspectIndustry(type); });
			Record(who, "industry-prospected", ListText(ApiIndustryList()));
		}
	}
	local town = ApiTownList().Begin();
	local towns = ApiSubsidy.SPT_TOWN;
	local industries = ApiSubsidy.SPT_INDUSTRY;
	foreach (name, args in {
			["cargo"] = [255, towns, town, towns, town],
			["from-type"] = [0, 2, town, towns, town],
			["to-type"] = [0, towns, town, ApiSubsidy.SPT_INVALID, town],
			["from-town"] = [0, towns, -1, towns, town],
			["to-town"] = [0, towns, town, towns, -1],
			["from-industry"] = [0, industries, -1, towns, town],
			["to-industry"] = [0, towns, town, industries, -1] }) {
		Command(who, "subsidy-" + name, function() : (args) { return ApiSubsidy.Create(args[0], args[1], args[2], args[3], args[4]); });
	}
	Command(who, "subsidy-industry", function() : (industries, industry, towns, town) { return ApiSubsidy.Create(0, industries, industry, towns, town); });
	Command(who, "subsidy-town", function() : (industries, industry, towns, town) { return ApiSubsidy.Create(0, towns, town + 0x10000, industries, industry); });
	Record(who, "subsidies-created", SubsidyText());
	Record(who, "industry.commands-done", ApiIndustry.GetIndustryCount());
}
