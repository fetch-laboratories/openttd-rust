/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 * The group, cargo, company and object type API (#1345): the getters in every role, the cargo
 * monitors of the Game Script, and in the two company roles the commands with the getters after
 * each. No call passes COMPANY_SPECTATOR, which fails an assertion in the original. */

INT64_MAX <- 0x7FFFFFFFFFFFFFFF;
INT64_MIN <- -0x7FFFFFFFFFFFFFFF - 1;

/* Every getter of one group over the engines. */
function GroupText(g, engines) {
	local types = [-1, 0, 1, 2, 3, 4, 255];
	return "" + Num(ApiGroup.IsValidGroup(g)) + Num(ApiGroup.GetAutoReplaceProtection(g)) +
		" name=" + Num(ApiGroup.GetName(g)) +
		" type=" + ApiGroup.GetVehicleType(g) + " parent=" + ApiGroup.GetParent(g) +
		" vehicles=" + EngineSweep(types, function(t) : (g) { return ApiGroup.GetNumVehicles(g, t); }) +
		" engines=" + EngineSweep(engines, function(e) : (g) { return ApiGroup.GetNumEngines(g, e); }) +
		" replacement=" + EngineSweep(engines, function(e) : (g) { return ApiGroup.GetEngineReplacement(g, e); }) +
		" money=" + ApiGroup.GetProfitThisYear(g) + ":" + ApiGroup.GetProfitLastYear(g) +
		" usage=" + ApiGroup.GetCurrentUsage(g) +
		" colours=" + ApiGroup.GetPrimaryColour(g) + ":" + ApiGroup.GetSecondaryColour(g) +
		" " + ApiError.GetLastErrorString();
}

/* The engines of the vehicles the role sees, each once, and two that no vehicle has. */
function VehicleEngines() {
	local seen = {};
	local engines = [-1, 0xFFFF];
	foreach (v, value in ApiVehicleList()) {
		local e = ApiVehicle.GetEngineType(v);
		if (e in seen) continue;
		seen[e] <- true;
		engines.push(e);
	}
	engines.sort();
	return engines;
}

function ProbeGroups(who) {
	local engines = VehicleEngines();
	Record(who, "group.wagon-removal", Num(ApiGroup.HasWagonRemoval()) + " " + ApiError.GetLastErrorString());
	foreach (g in [-1, 0, 1, 2, 3, 4, ApiGroup.GROUP_ALL, ApiGroup.GROUP_DEFAULT, ApiGroup.GROUP_INVALID]) {
		Record(who, "group " + g, GroupText(g, engines));
	}
}

/* Every getter of one company without a quarter. */
function CompanyText(c) {
	return "" + ApiCompany.ResolveCompanyID(c) + " " + ("IsMine" in ApiCompany ? Num(ApiCompany.IsMine(c)) : "none") +
		" name=" + Num(ApiCompany.GetName(c)) + "/" + Num(ApiCompany.GetPresidentName(c)) + ":" + ApiCompany.GetPresidentGender(c) +
		" bank=" + ApiCompany.GetBankBalance(c) + " hq=" + ApiCompany.GetCompanyHQ(c) +
		" renew=" + Num(ApiCompany.GetAutoRenewStatus(c)) + ":" + ApiCompany.GetAutoRenewMonths(c) + ":" + ApiCompany.GetAutoRenewMoney(c);
}

/* The getters of the role's own company. */
function OwnText() {
	local text = "loan=" + ApiCompany.GetLoanAmount() + ":" + ApiCompany.GetMaxLoanAmount() + ":" + ApiCompany.GetLoanInterval() + " liveries";
	for (local scheme = -1; scheme <= 23; scheme++) text += " " + ApiCompany.GetPrimaryLiveryColour(scheme) + ":" + ApiCompany.GetSecondaryLiveryColour(scheme);
	return text + " " + ApiError.GetLastErrorString();
}

function ProbeCompanies(who) {
	local companies = [ApiCompany.COMPANY_SELF];
	for (local c = -1; c <= 15; c++) companies.push(c);
	foreach (c in companies) {
		Record(who, "company " + c, CompanyText(c) + " " + ApiError.GetLastErrorString());
		local text = "";
		for (local q = -1; q <= ApiCompany.EARLIEST_QUARTER + 1; q++) {
			text += " " + ApiCompany.GetQuarterlyIncome(c, q) + ":" + ApiCompany.GetQuarterlyExpenses(c, q) + ":" + ApiCompany.GetQuarterlyCargoDelivered(c, q) + ":" +
				ApiCompany.GetQuarterlyPerformanceRating(c, q) + ":" + ApiCompany.GetQuarterlyCompanyValue(c, q);
		}
		Record(who, "company.quarters " + c, text);
	}
	Record(who, "company.own", OwnText());
}

function ProbeCargoes(who) {
	local numbers = [INT64_MIN, -5, -1, 0, 1, 4, 5, 20, 100, 1000, 163837, 163838, 0x7FFFFFFF, 0xFFFFFFFF, 0x100000005, 5368709120, 10737418250, INT64_MAX];
	for (local cargo = -1; cargo <= 64; cargo++) {
		local c = cargo;
		local classes = "";
		for (local bit = 0; bit < 16; bit++) classes += Num(ApiCargo.HasCargoClass(c, 1 << bit));
		Record(who, "cargo " + c, "" + Num(ApiCargo.IsValidCargo(c)) + Num(ApiCargo.IsFreight(c)) + " " + classes +
			" name=" + Num(ApiCargo.GetName(c)) + ":" + Num(ApiCargo.GetCargoLabel(c)) +
			" effect=" + ApiCargo.GetTownEffect(c) + " distribution=" + ApiCargo.GetDistributionType(c) +
			" weight=" + EngineSweep(numbers, function(n) : (c) { return ApiCargo.GetWeight(c, n); }) +
			" distance=" + EngineSweep(numbers, function(n) : (c) { return ApiCargo.GetCargoIncome(c, n, 30); }) +
			" days=" + EngineSweep(numbers, function(n) : (c) { return ApiCargo.GetCargoIncome(c, 50, n); }));
	}
	Record(who, "cargo.effects", EngineSweep([-1, 0, 1, 2, 3, 4, 5, 6, 256], function(e) { return ApiCargo.IsValidTownEffect(e); }));
	Record(who, "cargo.list all", ListText(ApiCargoList()));
	local text = "";
	foreach (i in ProbedIds(ApiIndustryList())) text += " " + i + "=" + ListText(ApiCargoList_IndustryAccepting(i)) + "/" + ListText(ApiCargoList_IndustryProducing(i));
	Record(who, "cargo.list industry", text);
	text = "";
	for (local st = -1; st <= 24; st++) text += " " + st + "=" + ListText(ApiCargoList_StationAccepting(st));
	Record(who, "cargo.list station", text + " " + ApiError.GetLastErrorString());
}

function ProbeObjectTypes(who) {
	local text = "";
	foreach (type in [-1, 0, 1, 2, 3, 4, 5, 6, 63999, 64000, 65535, 65536]) {
		text += " " + type + "=" + Num(ApiObjectType.IsValidObjectType(type)) + ":" + Num(ApiObjectType.GetName(type)) + ":" + ApiObjectType.GetViews(type) + ":" + ApiError.GetLastErrorString();
	}
	Record(who, "object.types", text);
	local list = ApiObjectTypeList();
	Record(who, "object.list", ListText(list));
	text = "";
	foreach (type, value in list) text += " " + ApiObjectType.GetViews(type) + ":" + ApiObjectType.GetName(type);
	Record(who, "object.views", text);
	text = "";
	foreach (id in [[0, 0], [0, 4], [0, -1], [0, 63999], [0, 64000], [0x4D470305, 0], [0x100000000, 1], [-1, 65536]]) {
		text += " " + ApiObjectType.ResolveNewGRFID(id[0], id[1]) + ":" + ApiError.GetLastErrorString();
	}
	Record(who, "object.resolve", text);
}

/* Only a Game Script has the cargo monitors. Each is kept once, read again and ended. */
function ProbeMonitors(who) {
	local text = "";
	foreach (c in [ApiCompany.COMPANY_INVALID, 0, 14, ApiCompany.COMPANY_SELF]) {
		foreach (cargo in [-1, 0, 1, 63, 64]) {
			foreach (id in [-1, 0, 1, 0xFFFF]) {
				foreach (keep in [true, true, false]) {
					text += " " + ApiCargoMonitor.GetTownDeliveryAmount(c, cargo, id, keep) + ":" + ApiCargoMonitor.GetTownPickupAmount(c, cargo, id, keep) + ":" +
						ApiCargoMonitor.GetIndustryDeliveryAmount(c, cargo, id, keep) + ":" + ApiCargoMonitor.GetIndustryPickupAmount(c, cargo, id, keep);
				}
			}
		}
	}
	/* One monitor is active when all are stopped. */
	text += " " + ApiCargoMonitor.GetTownPickupAmount(0, 0, 0, true);
	ApiCargoMonitor.StopAllMonitoring();
	Record(who, "monitors", text + " " + ApiCargoMonitor.GetTownPickupAmount(0, 0, 0, false) + " " + ApiError.GetLastErrorString());
}

/* The getters of the four classes. */
function ProbeCompanyApi(who) {
	ProbeGroups(who);
	ProbeCompanies(who);
	ProbeCargoes(who);
	ProbeObjectTypes(who);
	if ("ApiCargoMonitor" in getroottable()) ProbeMonitors(who);
}

/* Each command with invalid arguments. A valid group is group, or -1 where the role has none. */
function ProbeCompanyRefusals(who, group, vehicle, engine) {
	local size = ApiMap.GetMapSize();
	Command(who, "group-create-type", function() { return ApiGroup.CreateGroup(4, ApiGroup.GROUP_INVALID) != ApiGroup.GROUP_INVALID; });
	Command(who, "group-create-parent", function() { return ApiGroup.CreateGroup(ApiVehicle.VT_ROAD, 60) != ApiGroup.GROUP_INVALID; });
	foreach (id in [-1, 60, ApiGroup.GROUP_ALL, ApiGroup.GROUP_DEFAULT]) {
		local g = id;
		Command(who, "group-delete-bad " + g, function() : (g) { return ApiGroup.DeleteGroup(g); });
		Command(who, "group-name-bad " + g, function() : (g) { return ApiGroup.SetName(g, "name"); });
		Command(who, "group-parent-bad " + g, function() : (g, group) { return ApiGroup.SetParent(g, group); });
		Command(who, "group-parent-of-bad " + g, function() : (g, group) { return ApiGroup.SetParent(group, g); });
		Command(who, "group-protection-bad " + g, function() : (g) { return ApiGroup.EnableAutoReplaceProtection(g, true); });
		Command(who, "group-colour-bad " + g, function() : (g) { return ApiGroup.SetPrimaryColour(g, 3) || ApiGroup.SetSecondaryColour(g, 3); });
		Command(who, "group-replace-bad " + g, function() : (g) { return ApiGroup.SetAutoReplace(g, 0xFFFF, 0xFFFF); });
		Command(who, "group-stop-bad " + g, function() : (g) { return ApiGroup.StopAutoReplace(g, 0xFFFF); });
		Command(who, "group-move-bad " + g, function() : (g) { return ApiGroup.MoveVehicle(g, 0xFFFFF); });
	}
	Command(who, "group-move-to-none", function() : (vehicle) { return ApiGroup.MoveVehicle(60, vehicle); });
	Command(who, "group-name-null", function() : (group) { return ApiGroup.SetName(group, null); });
	Command(who, "group-name-empty", function() : (group) { return ApiGroup.SetName(group, ""); });
	Command(who, "group-name-long", function() : (group) { return ApiGroup.SetName(group, "A name of thirty-two characters."); });
	Command(who, "group-colour-high", function() : (group) { return ApiGroup.SetPrimaryColour(group, 16); });
	Command(who, "group-replace-same", function() : (group, engine) { return ApiGroup.SetAutoReplace(group, engine, engine); });

	Command(who, "company-name-null", function() { return ApiCompany.SetName(null); });
	Command(who, "company-name-empty", function() { return ApiCompany.SetName(""); });
	Command(who, "company-name-long", function() { return ApiCompany.SetName("A name of thirty-two characters."); });
	Command(who, "company-president-null", function() { return ApiCompany.SetPresidentName(null); });
	Command(who, "company-president-empty", function() { return ApiCompany.SetPresidentName(""); });
	Command(who, "company-president-long", function() { return ApiCompany.SetPresidentName("A name of thirty-two characters."); });
	local own = ApiCompany.GetPresidentGender(ApiCompany.COMPANY_SELF);
	foreach (value in [-1, 2, own]) {
		local gender = value;
		Command(who, "company-gender-bad " + gender, function() : (gender) { return ApiCompany.SetPresidentGender(gender); });
	}
	foreach (value in [INT64_MIN, -10000, -1, 1, 10001, 2000000000, INT64_MAX - INT64_MAX % 10000, INT64_MAX]) {
		local loan = value;
		Command(who, "company-loan-bad " + loan, function() : (loan) { return ApiCompany.SetLoanAmount(loan); });
		if (loan < 0 || loan > 10001) Command(who, "company-minimum-bad " + loan, function() : (loan) { return ApiCompany.SetMinimumLoanAmount(loan); });
	}
	foreach (value in [INT64_MIN, -1, 0x100000000, INT64_MAX]) {
		local money = value;
		Command(who, "company-money-bad " + money, function() : (money) { return ApiCompany.SetAutoRenewMoney(money); });
	}
	foreach (tile in [-1, 0, size]) {
		local t = tile;
		Command(who, "company-hq-bad " + t, function() : (t) { return ApiCompany.BuildCompanyHQ(t); });
		Command(who, "object-tile-bad " + t, function() : (t) { return ApiObjectType.BuildObject(3, 0, t); });
	}
	foreach (value in [-1, 23, 255]) {
		local scheme = value;
		Command(who, "company-livery-bad " + scheme, function() : (scheme) { return ApiCompany.SetPrimaryLiveryColour(scheme, 3) && ApiCompany.SetSecondaryLiveryColour(scheme, 3); });
	}
	Command(who, "company-livery-colour", function() { return ApiCompany.SetPrimaryLiveryColour(ApiCompany.LS_DEFAULT, 16); });
	foreach (value in [[-1, 0], [0, 0], [64000, 0], [3, -1], [3, 1], [3, 256]]) {
		local type = value[0], view = value[1];
		Command(who, "object-bad " + type + ":" + view, function() : (type, view) { return ApiObjectType.BuildObject(type, view, ApiMap.GetTileIndex(1, 1)); });
	}
	if (!("ChangeBankBalance" in ApiCompany)) return;

	/* The deity's calls: the company roles are refused, and so is each invalid argument. */
	foreach (value in [[14, 0, -1], [0, 13, -1], [0, 255, -1], [0, 12, size]]) {
		local c = value[0], type = value[1], t = value[2];
		Command(who, "company-bank-bad " + c + ":" + type + ":" + t, function() : (c, type, t) { return ApiCompany.ChangeBankBalance(c, 1, type, t); });
	}
	foreach (value in [[0, -1], [0, 2000000001], [0, INT64_MIN], [14, 10000], [ApiCompany.COMPANY_INVALID, 10000], [ApiCompany.COMPANY_SELF, 10000]]) {
		local c = value[0], amount = value[1];
		Command(who, "company-max-loan-bad " + c + ":" + amount, function() : (c, amount) { return ApiCompany.SetMaxLoanAmountForCompany(c, amount); });
	}
	Command(who, "company-max-loan-reset-bad", function() { return ApiCompany.ResetMaxLoanAmountForCompany(14); });
}

/* Only the deity sets a company's maximum loan, which company 0's mode then reads. */
function ProbeMaxLoan(who) {
	local seen = function(name) : (who) {
		local mode = ApiCompanyMode(0);
		Record(who, "max-loan." + name, ApiCompany.GetMaxLoanAmount());
		mode = null;
	};
	seen("before");
	foreach (value in [0, 123456, 2000000000]) {
		local amount = value;
		Command(who, "company-max-loan-" + amount, function() : (amount) { return ApiCompany.SetMaxLoanAmountForCompany(0, amount); });
		seen("" + amount);
	}
	Command(who, "company-max-loan-reset", function() { return ApiCompany.ResetMaxLoanAmountForCompany(0); });
	seen("reset");
	Command(who, "company-bank-tile", function() { return ApiCompany.ChangeBankBalance(0, 5, ApiCompany.EXPENSES_OTHER, ApiMap.GetTileIndex(5, 5)); });
	Command(who, "company-bank-take", function() { return ApiCompany.ChangeBankBalance(0, -5, ApiCompany.EXPENSES_OTHER, -1); });
}

/* A command of the company with its getters after. */
function CompanyCommand(who, name, attempt) {
	Command(who, name, attempt);
	Record(who, "after." + name, CompanyText(ApiCompany.COMPANY_SELF) + " " + OwnText());
}

/* A command on the groups with their getters after. */
function GroupCommand(who, name, groups, engines, attempt) {
	Command(who, name, attempt);
	foreach (g in groups) Record(who, "after." + name + " " + g, GroupText(g, engines));
}

/* The first tile an estimate of build takes, or -1. */
function EstimatedSite(build) {
	local mode = ApiTestMode();
	for (local tile = ApiMap.GetTileIndex(1, 1); tile < ApiMap.GetMapSize(); tile++) {
		if (ApiTile.IsBuildable(tile) && build(tile)) return tile;
	}
	return -1;
}

/* Two groups, one below the other, over the probe's first road vehicle, and every command. */
function ProbeGroupCommands(who) {
	local vehicle = -1;
	local list = ApiVehicleList();
	list.Sort(ApiList.SORT_BY_ITEM, true);
	foreach (v, value in list) {
		if (ApiVehicle.GetVehicleType(v) == ApiVehicle.VT_ROAD) {
			vehicle = v;
			break;
		}
	}
	local home = ApiVehicle.GetGroupID(vehicle);
	local engine = ApiVehicle.GetEngineType(vehicle);
	local other = FirstEngine(ApiVehicle.VT_ROAD, true, function(e) : (engine) { return e != engine && ApiEngine.CanRunOnRoad(e, 0) && ApiEngine.GetCargoType(e) == ApiEngine.GetCargoType(engine); });
	Record(who, "group.vehicle", vehicle + " " + home + " " + engine + " " + other);
	local ids = [];
	foreach (name in ["top", "below"]) {
		Command(who, "group-create-" + name, function() : (ids) {
			ids.push(ApiGroup.CreateGroup(ApiVehicle.VT_ROAD, ApiGroup.GROUP_INVALID));
			return ApiGroup.IsValidGroup(ids.top());
		});
	}
	Command(who, "group-create-child", function() : (ids) {
		ids.push(ApiGroup.CreateGroup(ApiVehicle.VT_ROAD, ids[0]));
		return ApiGroup.GetParent(ids.top()) == ids[0];
	});
	local top = ids[0], below = ids[1], child = ids[2];
	local engines = [engine, other];
	local groups = [top, below];
	Command(who, "group-delete-child", function() : (child) { return ApiGroup.DeleteGroup(child); });
	GroupCommand(who, "group-parent", groups, engines, function() : (top, below) { return ApiGroup.SetParent(below, top); });
	Command(who, "group-parent-loop", function() : (top, below) { return ApiGroup.SetParent(top, below); });
	GroupCommand(who, "group-move", groups, engines, function() : (below, vehicle) { return ApiGroup.MoveVehicle(below, vehicle); });
	/* With its mode, two IDs and terminator, a name of 31 characters does not fit a command plan. */
	GroupCommand(who, "group-name", groups, engines, function() : (top) { return ApiGroup.SetName(top, "Thirty-one characters in a name"); });
	Command(who, "group-name-taken", function() : (below) { return ApiGroup.SetName(below, "Thirty-one characters in a name"); });
	GroupCommand(who, "group-protect", groups, engines, function() : (top) { return ApiGroup.EnableAutoReplaceProtection(top, true); });
	GroupCommand(who, "group-unprotect", groups, engines, function() : (top) { return ApiGroup.EnableAutoReplaceProtection(top, false); });
	GroupCommand(who, "group-primary", groups, engines, function() : (top) { return ApiGroup.SetPrimaryColour(top, ApiCompany.COLOUR_PINK); });
	GroupCommand(who, "group-secondary", groups, engines, function() : (below) { return ApiGroup.SetSecondaryColour(below, ApiCompany.COLOUR_WHITE); });
	GroupCommand(who, "group-primary-default", groups, engines, function() : (top) { return ApiGroup.SetPrimaryColour(top, ApiCompany.COLOUR_INVALID); });
	GroupCommand(who, "group-replace", groups, engines, function() : (below, engine, other) { return ApiGroup.SetAutoReplace(below, engine, other); });
	GroupCommand(who, "group-stop", groups, engines, function() : (below, engine) { return ApiGroup.StopAutoReplace(below, engine); });
	GroupCommand(who, "group-replace-all", [ApiGroup.GROUP_ALL], engines, function() : (engine, other) { return ApiGroup.SetAutoReplace(ApiGroup.GROUP_ALL, engine, other); });
	GroupCommand(who, "group-stop-all", [ApiGroup.GROUP_ALL], engines, function() : (engine) { return ApiGroup.StopAutoReplace(ApiGroup.GROUP_ALL, engine); });
	local removal = ApiGroup.HasWagonRemoval();
	foreach (step in [["same", removal], ["changed", !removal], ["restored", removal]]) {
		local value = step[1];
		Command(who, "group-wagon-removal-" + step[0], function() : (value) { return ApiGroup.EnableWagonRemoval(value); });
		Record(who, "after.group-wagon-removal-" + step[0], Num(ApiGroup.HasWagonRemoval()));
	}
	ProbeCompanyRefusals(who, top, vehicle, engine);
	Command(who, "group-move-default", function() : (vehicle) { return ApiGroup.MoveVehicle(ApiGroup.GROUP_DEFAULT, vehicle); });
	Command(who, "group-move-home", function() : (home, vehicle) { return ApiGroup.MoveVehicle(home, vehicle); });
	Command(who, "group-delete-below", function() : (below) { return ApiGroup.DeleteGroup(below); });
	GroupCommand(who, "group-delete-top", groups, engines, function() : (top) { return ApiGroup.DeleteGroup(top); });
}

/* The commands of the four classes, each setting restored for the next role. */
function ProbeCompanyCommands(who) {
	ProbeGroupCommands(who);
	local self = ApiCompany.COMPANY_SELF;
	local name = ApiCompany.GetName(self), president = ApiCompany.GetPresidentName(self);
	CompanyCommand(who, "company-name", function() { return ApiCompany.SetName("Thirty-one characters in a name"); });
	CompanyCommand(who, "company-name-back", function() : (name) { return ApiCompany.SetName(name); });
	CompanyCommand(who, "company-president", function() { return ApiCompany.SetPresidentName("Thirty-one characters in a name"); });
	CompanyCommand(who, "company-president-back", function() : (president) { return ApiCompany.SetPresidentName(president); });
	foreach (part in ["other", "back"]) {
		CompanyCommand(who, "company-gender-" + part, function() : (self) { return ApiCompany.SetPresidentGender(1 - ApiCompany.GetPresidentGender(self)); });
	}

	local loan = ApiCompany.GetLoanAmount();
	CompanyCommand(who, "company-loan-same", function() : (loan) { return ApiCompany.SetLoanAmount(loan); });
	CompanyCommand(who, "company-loan-decrease", function() : (loan) { return ApiCompany.SetLoanAmount(loan - 20000); });
	CompanyCommand(who, "company-loan-minimum", function() : (loan) { return ApiCompany.SetMinimumLoanAmount(loan - 19999); });
	CompanyCommand(who, "company-loan-minimum-same", function() : (loan) { return ApiCompany.SetMinimumLoanAmount(loan - 10000); });
	CompanyCommand(who, "company-loan-increase", function() : (loan) { return ApiCompany.SetLoanAmount(loan); });

	local renew = ApiCompany.GetAutoRenewStatus(self), months = ApiCompany.GetAutoRenewMonths(self), money = ApiCompany.GetAutoRenewMoney(self);
	CompanyCommand(who, "company-renew", function() : (renew) { return ApiCompany.SetAutoRenewStatus(!renew); });
	CompanyCommand(who, "company-renew-back", function() : (renew) { return ApiCompany.SetAutoRenewStatus(renew); });
	foreach (value in [-3, 7, -100000, 100000, INT64_MIN, INT64_MAX, months]) {
		local m = value;
		CompanyCommand(who, "company-months " + m, function() : (m) { return ApiCompany.SetAutoRenewMonths(m); });
	}
	/* From 2^31 up the amount is negative in the command. */
	foreach (value in [0, 123456, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, money]) {
		local m = value;
		CompanyCommand(who, "company-money " + m, function() : (m) { return ApiCompany.SetAutoRenewMoney(m); });
	}

	local primary = ApiCompany.GetPrimaryLiveryColour(ApiCompany.LS_DEFAULT), secondary = ApiCompany.GetSecondaryLiveryColour(ApiCompany.LS_DEFAULT);
	CompanyCommand(who, "company-primary", function() : (primary) { return ApiCompany.SetPrimaryLiveryColour(ApiCompany.LS_DEFAULT, (primary + 1) % 16); });
	CompanyCommand(who, "company-primary-back", function() : (primary) { return ApiCompany.SetPrimaryLiveryColour(ApiCompany.LS_DEFAULT, primary); });
	CompanyCommand(who, "company-secondary", function() : (secondary) { return ApiCompany.SetSecondaryLiveryColour(ApiCompany.LS_DEFAULT, (secondary + 1) % 16); });
	CompanyCommand(who, "company-secondary-back", function() : (secondary) { return ApiCompany.SetSecondaryLiveryColour(ApiCompany.LS_DEFAULT, secondary); });
	CompanyCommand(who, "company-bus-primary", function() { return ApiCompany.SetPrimaryLiveryColour(ApiCompany.LS_BUS, ApiCompany.COLOUR_CREAM); });
	CompanyCommand(who, "company-bus-default", function() { return ApiCompany.SetPrimaryLiveryColour(ApiCompany.LS_BUS, ApiCompany.COLOUR_INVALID); });

	local hq = EstimatedSite(function(tile) { return ApiCompany.BuildCompanyHQ(tile); });
	Record(who, "company.hq-site", hq);
	CompanyCommand(who, "company-hq", function() : (hq) { return ApiCompany.BuildCompanyHQ(hq); });
	/* Type 3 is a purchased tile, the one original object a script may place in a game. */
	local land = EstimatedSite(function(tile) { return ApiObjectType.BuildObject(3, 0, tile); });
	Record(who, "object.site", land);
	Command(who, "object-build", function() : (land) { return ApiObjectType.BuildObject(3, 0, land); });
	Record(who, "company.commands-done", ApiController.GetTick());
}
