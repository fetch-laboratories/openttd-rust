/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class MigrationHostGS extends GSController {
	phase = "constructed";
	loaded = "none";
	companies = [];
	function Log(text) {
		print("HOST gs " + GSController.GetTick() + " " + text);
	}
	function Save() {
		this.Log("save " + this.phase);
		/* One value of each kind the save stream stores, nested and as a list instance. */
		local list = GSList();
		list.AddItem(3, 30);
		list.AddItem(1, 10);
		return { phase = this.phase, tick = GSController.GetTick(), items = [1, "two", [3], ""], flag = true, none = null, nested = { depth = 2 }, list = list };
	}
	function Load(version, data) {
		this.loaded = data.phase + "@" + data.tick;
		print("HOST gs load " + version + " " + this.loaded);
		local list = "";
		foreach (item, value in data.list) list += " " + item + "=" + value;
		print("HOST gs load data items=" + data.items[0] + "," + data.items[1] + "," + data.items[2][0] + ",[" + data.items[3] + "]" + " flag=" + data.flag + " none=" + (("none" in data) && data.none == null) + " nested=" + data.nested.depth + " list=" + list);
	}
	function Events() {
		local text = "";
		while (GSEventController.IsEventWaiting()) {
			local event = GSEventController.GetNextEvent();
			text += " " + event.GetEventType();
			if (event.GetEventType() == GSEvent.ET_COMPANY_NEW) {
				local company = GSEventCompanyNew.Convert(event).GetCompanyID();
				this.companies.append(company);
				text += ":" + company;
			}
		}
		this.Log("events" + text);
	}
	function Start() {
		this.Log("start loaded=" + this.loaded + " ops=" + this.GetOpsTillSuspend());
		this.Events();
		if (this.loaded != "none") {
			while (true) { this.Sleep(50); this.Log("idle " + this.phase); this.Events(); }
		}
		/* World generation runs every command as an immediate callback; the AIs start after it. */
		this.phase = "generation";
		while (this.companies.len() == 0) { this.Sleep(1); this.Events(); }
		this.phase = "typed";
		local tile = GSMap.GetTileIndex(6, 6);
		local goal = GSGoal.New(GSCompany.COMPANY_INVALID, "goal", GSGoal.GT_NONE, 0);
		local page = GSStoryPage.New(GSCompany.COMPANY_INVALID, "page");
		local element = GSStoryPage.NewElement(page, GSStoryPage.SPET_TEXT, 0, "element");
		local table = GSLeagueTable.New("table", "header", "footer");
		local row = GSLeagueTable.NewElement(table, 5, GSCompany.COMPANY_INVALID, "row", "score", GSLeagueTable.LINK_NONE, 0);
		this.Log("typed " + goal + " " + page + " " + element + " " + table + " " + row);

		/* Asynchronous commands return in the same tick and charge opcodes. */
		this.phase = "async";
		{
			local async = GSAsyncMode(true);
			local tick = this.GetTick();
			local sign = GSSign.BuildSign(tile, "async");
			this.Log("async " + sign + " " + (this.GetTick() - tick) + " " + GSSign.IsValidSign(sign));
			{
				local sync = GSAsyncMode(false);
				tick = this.GetTick();
				sign = GSSign.BuildSign(tile, "sync");
				this.Log("sync " + sign + " " + (this.GetTick() - tick));
			}
		}
		{
			local test = GSTestMode();
			this.Log("test " + GSSign.BuildSign(tile, "test") + " " + GSError.GetLastError());
		}

		/* Company mode switches the acting company and restores the deity. */
		this.phase = "company";
		{
			local sign;
			{
				local mode = GSCompanyMode(this.companies[0]);
				sign = GSSign.BuildSign(tile, "company");
				this.Log("company " + sign + " " + GSSign.GetOwner(sign) + " " + GSCompany.ResolveCompanyID(GSCompany.COMPANY_SELF));
			}
			sign = GSSign.BuildSign(tile, "deity");
			this.Log("deity " + sign + " " + GSSign.GetOwner(sign));
		}
		{
			local mode = GSCompanyMode(GSCompany.COMPANY_INVALID);
			this.Log("invalid " + GSSign.BuildSign(tile, "invalid") + " " + GSError.GetLastError());
		}
		this.Log("restored " + GSSign.BuildSign(tile, "restored"));

		/* Script texts, news, viewport scrolls, story buttons and order rules run in Rust. */
		this.phase = "text";
		local texts = [
			GSText(GSText.STR_HOST_PLAIN),
			GSText(GSText.STR_HOST_RAW, "raw"),
			GSText(GSText.STR_HOST_CARGO, 0, 5, 1234),
			GSText(GSText.STR_HOST_NESTED, GSText(GSText.STR_HOST_INNER, -7)),
		];
		foreach (i, text in texts) {
			this.Log("text sign " + i + " " + GSSign.GetName(GSSign.BuildSign(tile, text)));
		}
		local towns = GSTownList();
		local industries = GSIndustryList();
		local news = [
			["none", GSNews.NR_NONE, 0],
			["tile", GSNews.NR_TILE, tile],
			["town", GSNews.NR_TOWN, towns.Begin()],
			["industry", GSNews.NR_INDUSTRY, industries.Begin()],
			["bad tile", GSNews.NR_TILE, -1],
			["bad station", GSNews.NR_STATION, 0],
			["bad industry", GSNews.NR_INDUSTRY, 65535],
			["bad town", GSNews.NR_TOWN, 65535],
		];
		foreach (item in news) {
			this.Log("text news " + item[0] + " " + GSNews.Create(GSNews.NT_GENERAL, texts[3], GSCompany.COMPANY_INVALID, item[1], item[2]) + " " + GSError.GetLastError());
		}
		this.Log("text news raw " + GSNews.Create(GSNews.NT_ECONOMY, "raw news", this.companies[0], GSNews.NR_NONE, 0) + " " + GSError.GetLastError());
		this.Log("text news type " + GSNews.Create(GSNews.NT_ACCIDENT, texts[0], GSCompany.COMPANY_INVALID, GSNews.NR_NONE, 0) + " " + GSError.GetLastError());
		this.Log("text news null " + GSNews.Create(GSNews.NT_GENERAL, null, GSCompany.COMPANY_INVALID, GSNews.NR_NONE, 0) + " " + GSError.GetLastError());
		{
			local mode = GSCompanyMode(this.companies[0]);
			this.Log("text news company " + GSNews.Create(GSNews.NT_GENERAL, texts[0], GSCompany.COMPANY_INVALID, GSNews.NR_NONE, 0) + " " + GSError.GetLastError());
		}
		this.Log("text scroll everyone " + GSViewport.ScrollEveryoneTo(tile) + " " + GSError.GetLastError());
		this.Log("text scroll company " + GSViewport.ScrollCompanyClientsTo(this.companies[0], tile) + " " + GSError.GetLastError());
		this.Log("text scroll client " + GSViewport.ScrollClientTo(1, tile) + " " + GSError.GetLastError());
		this.Log("text button push " + GSStoryPage.MakePushButtonReference(GSStoryPage.SPBC_RED, GSStoryPage.SPBF_FLOAT_LEFT));
		this.Log("text button tile " + GSStoryPage.MakeTileButtonReference(GSStoryPage.SPBC_YELLOW, GSStoryPage.SPBF_FLOAT_RIGHT, GSStoryPage.SPBC_BUOY));
		this.Log("text button vehicle " + GSStoryPage.MakeVehicleButtonReference(GSStoryPage.SPBC_PINK, 0, GSStoryPage.SPBC_HQ, GSVehicle.VT_ROAD));
		this.Log("text button refused " + GSStoryPage.MakePushButtonReference(16, 0) + " " + GSStoryPage.MakePushButtonReference(0, 3) + " " + GSStoryPage.MakeTileButtonReference(0, 0, 200) + " " + GSStoryPage.MakeVehicleButtonReference(0, 0, 0, 7) + " " + GSError.GetLastError());
		this.Log("text order flags " + GSOrder.AreOrderFlagsValid(tile, GSOrder.OF_NONE) + " " + GSOrder.AreOrderFlagsValid(tile, GSOrder.OF_GOTO_NEAREST_DEPOT) + " " + GSOrder.AreOrderFlagsValid(-1, GSOrder.OF_NON_STOP_INTERMEDIATE));
		local conditions = "";
		for (local condition = GSOrder.OC_LOAD_PERCENTAGE; condition <= 8; condition++) {
			for (local compare = GSOrder.CF_EQUALS; compare <= GSOrder.CF_IS_FALSE; compare++) {
				conditions += GSOrder.IsValidConditionalOrder(condition, compare) ? "1" : "0";
			}
		}
		this.Log("text order conditions " + conditions);

		this.phase = "idle";
		while (this.GetTick() < 2600) { this.Sleep(100); this.Events(); }

		/* Break pauses the instance and the game with developer tools enabled. */
		this.phase = "break";
		this.Log("break " + this.GetOpsTillSuspend());
		GSController.Break("host");
		this.Log("after break");
	}
}
