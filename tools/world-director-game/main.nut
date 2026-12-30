/* OpenTTD-Rust migration evidence, licensed under GPLv2.
 *
 * Does what only a game script may: money, subsidies, goals, story pages, league tables,
 * town and industry control. It keeps counting what companies deliver, and its state has
 * to survive a save. Works report like those of WorldTycoon. */
class WorldDirector extends GSController {
	month = 0;
	table = null;     ///< League table.
	elements = {};  ///< Company -> its element.
	goals = {};     ///< Company -> its goal.
	page = null;      ///< Story page.
	progress = null;  ///< The page's element that changes.
	delivered = {}; ///< Company -> cargo counted so far.

	function Work(name, body) {
		try {
			/* Not `body.call(this)`: a script cannot wait for a command inside a native call.
			 * Work that found nothing to do returns "skipped", which keeps no promise. */
			local done = body();
			print("WORLD " + name + (done == "skipped" ? " skipped" : " ok"));
		} catch (error) {
			print("WORLD " + name + " failed: " + error + " (" + GSError.GetLastErrorString() + ")");
		}
	}

	function Must(what, ok) {
		if (!ok) throw what;
		return ok;
	}

	function Companies() {
		local found = [];
		for (local c = GSCompany.COMPANY_FIRST; c <= GSCompany.COMPANY_LAST; c++) {
			if (GSCompany.ResolveCompanyID(c) != GSCompany.COMPANY_INVALID) found.append(c);
		}
		return found;
	}

	function Passengers() {
		foreach (cargo, unused in GSCargoList()) if (GSCargo.GetTownEffect(cargo) == GSCargo.TE_PASSENGERS) return cargo;
		return GSCargoList().Begin();
	}

	/* What `make` makes, or what it made before a save that came before its number was kept. No one
	 * else makes any, so that is the one that is not among the known ones. */
	function Made(valid, known, make) {
		for (local id = 0; id < 64; id++) {
			if (!valid(id)) continue;
			local kept = false;
			foreach (other in known) kept = kept || other == id;
			if (!kept) return id;
		}
		return make();
	}

	/* A save can fall between any two commands. The game that is loaded from it starts here again,
	 * and goes on with what the save interrupted. */
	function Start() {
		if (this.progress == null) {
			this.Work("league", function() {
				this.table = this.Made(function(id) { return GSLeagueTable.IsValidLeagueTable(id); }, [],
						function() { return GSLeagueTable.New("Deliveries", "Cargo a company delivered to towns", "Counted by the director"); });
				this.Must("table", GSLeagueTable.IsValidLeagueTable(this.table));
			});
			this.Work("story", function() {
				local valid = function(id) { return GSStoryPage.IsValidStoryPageElement(id); };
				this.page = this.Made(function(id) { return GSStoryPage.IsValidStoryPage(id); }, [], function() { return GSStoryPage.New(GSCompany.COMPANY_INVALID, "The story so far"); });
				this.Must("page", GSStoryPage.IsValidStoryPage(this.page));
				local text = this.Made(valid, [], function() { return GSStoryPage.NewElement(this.page, GSStoryPage.SPET_TEXT, 0, "It began."); });
				this.Must("text", valid(text));
				local town = GSTownList().Begin();
				local place = this.Made(valid, [text], function() : (town) { return GSStoryPage.NewElement(this.page, GSStoryPage.SPET_LOCATION, GSTown.GetLocation(town), "Here."); });
				this.Must("place", valid(place));
				this.progress = this.Made(valid, [text, place], function() { return GSStoryPage.NewElement(this.page, GSStoryPage.SPET_TEXT, 0, "Month 0"); });
			});
			/* Give starting AIs a day to found their company so they are welcomed immediately instead of waiting a month. */
			this.Sleep(74);
		}
		while (true) {
			while (GSEventController.IsEventWaiting()) {
				print("WORLD game-event-" + GSEventController.GetNextEvent().GetEventType() + " ok");
			}
			this.Month();
			this.month++;
			this.Sleep(74 * 30);
		}
	}

	function Month() {
		local passengers = this.Passengers();
		foreach (c in this.Companies()) {
			if (!(c in this.delivered)) {
				this.Work("welcome", function() : (c) {
					this.Must("max loan", GSCompany.SetMaxLoanAmountForCompany(c, 50000000));
					this.Must("gift", GSCompany.ChangeBankBalance(c, 1000000000, GSCompany.EXPENSES_OTHER, GSMap.TILE_INVALID));
					if (!(c in this.goals)) {
						this.goals[c] <- this.Made(function(id) { return GSGoal.IsValidGoal(id); }, this.goals, function() : (c) { return GSGoal.New(c, "Deliver 1000 passengers", GSGoal.GT_COMPANY, c); });
					}
					this.Must("goal", GSGoal.IsValidGoal(this.goals[c]));
					if (!(c in this.elements)) {
						this.elements[c] <- this.Made(function(id) { return GSLeagueTable.IsValidLeagueTableElement(id); }, this.elements,
								function() : (c) { return GSLeagueTable.NewElement(this.table, 0, c, "Company " + c, "0", GSLeagueTable.LINK_COMPANY, c); });
					}
					this.Must("element", GSLeagueTable.IsValidLeagueTableElement(this.elements[c]));
				});
				this.delivered[c] <- 0;
			}
			/* Keep companies solvent under high NewGRF infrastructure maintenance without disabling upkeep. */
			for (local topup = 0; topup < 25 && GSCompany.GetBankBalance(c) < 20000000000; topup++) {
				if (!GSCompany.ChangeBankBalance(c, 1000000000, GSCompany.EXPENSES_OTHER, GSMap.TILE_INVALID)) break;
			}
			this.Work("count", function() : (c, passengers) {
				foreach (town, unused in GSTownList()) {
					local amount = GSCargoMonitor.GetTownDeliveryAmount(c, passengers, town, true);
					if (amount > 0) this.delivered[c] += amount;
				}
				local total = this.delivered[c];
				this.Must("score", GSLeagueTable.UpdateElementScore(this.elements[c], total, total.tostring()));
				this.Must("progress", GSGoal.SetProgress(this.goals[c], total.tostring()));
				if (total >= 1000 && !GSGoal.IsCompleted(this.goals[c])) {
					this.Must("completed", GSGoal.SetCompleted(this.goals[c], true));
					print("WORLD goal-reached ok");
				}
			});
		}
		this.Work("page", function() {
			this.Must("page", GSStoryPage.UpdateElement(this.progress, 0, "Month " + this.month));
			this.Must("date", GSStoryPage.SetDate(this.page, GSDate.GetCurrentDate()));
		});
		local works = [["subsidy", this.Subsidy], ["towns", this.Towns], ["industries", this.Industries], ["news", this.News],
				["town", this.Town], ["engines", this.Engines]];
		local work = works[this.month % works.len()];
		this.Work(work[0], work[1]);
	}

	/* A subsidy between two towns that a company already connects, when one does. */
	function Subsidy() {
		local passengers = this.Passengers(), offered = 0;
		local towns = GSTownList();
		towns.Valuate(function(t, c) { return GSTown.GetLastMonthTransportedPercentage(t, c); }, passengers);
		towns.Sort(GSList.SORT_BY_VALUE, false);
		towns.KeepTop(4);
		foreach (from, unused in towns) foreach (to, unused in towns) {
			if (from == to) continue;
			if (GSSubsidy.Create(passengers, GSSubsidy.SPT_TOWN, from, GSSubsidy.SPT_TOWN, to)) offered++;
		}
		this.Must("offer", offered > 0);
	}

	function Towns() {
		local list = GSTownList(), i = 0;
		foreach (town, unused in list) {
			switch (i++ % 4) {
				case 0: this.Must("growth", GSTown.SetGrowthRate(town, 20)); break;
				case 1: this.Must("no growth", GSTown.SetGrowthRate(town, GSTown.TOWN_GROWTH_NONE)); break;
				case 2: this.Must("normal growth", GSTown.SetGrowthRate(town, GSTown.TOWN_GROWTH_NORMAL)); break;
				case 3: this.Must("goal", GSTown.SetCargoGoal(town, GSCargo.TE_PASSENGERS, 10 * i)); break;
			}
			if (i == 12) break;
		}
		local town = list.Begin();
		this.Must("text", GSTown.SetText(town, "The director watches."));
		this.Must("expand", GSTown.ExpandTown(town, 5));
		foreach (c in this.Companies()) this.Must("rating", GSTown.ChangeRating(town, c, 100));
	}

	function Industries() {
		local list = GSIndustryList(), i = 0;
		foreach (industry, unused in list) {
			switch (i++ % 4) {
				case 0:
					/* The original asserts that no smooth economy sets a level. */
					if (GSGameSettings.GetValue("economy.type") == 0) this.Must("level", GSIndustry.SetProductionLevel(industry, 64, true, "Overtime"));
					break;
				case 1: this.Must("flags", GSIndustry.SetControlFlags(industry, GSIndustry.INDCTL_NO_CLOSURE | GSIndustry.INDCTL_NO_PRODUCTION_DECREASE)); break;
				case 2: this.Must("supplier", GSIndustry.SetExclusiveSupplier(industry, this.Companies()[0])); break;
				case 3: this.Must("text", GSIndustry.SetText(industry, "Watched too.")); break;
			}
			if (i == 12) break;
		}
		this.Must("industries", i > 0);
	}

	function News() {
		this.Must("news", GSNews.Create(GSNews.NT_GENERAL, "Month " + this.month, GSCompany.COMPANY_INVALID, GSNews.NR_NONE, 0));
		this.Must("town news", GSNews.Create(GSNews.NT_ECONOMY, "A town", GSCompany.COMPANY_INVALID, GSNews.NR_TOWN, GSTownList().Begin()));
	}

	function Town() {
		local name = "Directorville " + this.month;
		local founded = false;
		foreach (town, unused in GSTownList()) {
			if (GSTown.GetName(town) == name) return; // The save came after it.
			founded = founded || GSTown.GetName(town).find("Directorville ") == 0;
		}
		for (local tile = GSMap.GetMapSizeX() * 9 + 9; tile < GSMap.GetMapSize(); tile += 1009) {
			if (!GSMap.IsValidTile(tile) || !GSTile.IsBuildable(tile)) continue;
			if (GSTown.FoundTown(tile, GSTown.TOWN_SIZE_SMALL, false, GSTown.ROAD_LAYOUT_2x2, name)) return;
		}
		/* Ten years of towns fill the map; a world that never took one is a fault. */
		this.Must("no place", founded);
		return "skipped";
	}

	function Engines() {
		local company = this.Companies()[0];
		local engine = -1;
		foreach (e, unused in GSEngineList(GSVehicle.VT_ROAD)) {
			if (GSEngine.IsValidEngine(e)) { engine = e; break; }
		}
		this.Must("engine", engine != -1);
		this.Must("disable", GSEngine.DisableForCompany(engine, company));
		this.Must("enable", GSEngine.EnableForCompany(engine, company));
	}

	function Save() {
		return { month = this.month, table = this.table, elements = this.elements, goals = this.goals,
			page = this.page, progress = this.progress, delivered = this.delivered };
	}

	function Load(version, data) {
		foreach (key, value in data) this[key] = value;
		print("WORLD loaded ok");
	}
}
