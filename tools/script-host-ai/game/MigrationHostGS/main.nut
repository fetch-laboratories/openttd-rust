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
	function Record(name, value) {
		this.Log("wrappers " + name + ": " + value + " " + GSError.GetLastError());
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

		/* The goal, story, league and sign wrappers run in Rust. */
		this.phase = "wrappers";
		local company = this.companies[0];
		local plain = GSText(GSText.STR_HOST_PLAIN);
		local town = towns.Begin();
		local industry = industries.Begin();
		local long = "a text long enough to leave the plan's own bytes";
		local global_page = GSStoryPage.New(GSCompany.COMPANY_INVALID, plain);
		local company_page = GSStoryPage.New(company, null);
		this.Record("story new", global_page + " " + company_page + " " + GSStoryPage.New(9, plain));
		local goals = [
			["none", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_NONE, 0],
			["bad none", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_NONE, 1],
			["tile", company, "tile goal", GSGoal.GT_TILE, tile],
			["bad tile", company, "tile goal", GSGoal.GT_TILE, -1],
			["industry", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_INDUSTRY, industry],
			["bad industry", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_INDUSTRY, 65535],
			["town", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_TOWN, town],
			["bad town", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_TOWN, 65535],
			["company", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_COMPANY, company],
			["bad company", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_COMPANY, 9],
			["global page", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_STORY_PAGE, global_page],
			["company page", company, plain, GSGoal.GT_STORY_PAGE, company_page],
			["bad company page", GSCompany.COMPANY_INVALID, plain, GSGoal.GT_STORY_PAGE, company_page],
			["bad type", GSCompany.COMPANY_INVALID, plain, 7, 0],
			["null", GSCompany.COMPANY_INVALID, null, GSGoal.GT_NONE, 0],
			["invalid company", 9, plain, GSGoal.GT_NONE, 0],
		];
		local ids = {};
		foreach (item in goals) {
			ids[item[0]] <- GSGoal.New(item[1], item[2], item[3], item[4]);
			this.Record("goal new " + item[0], ids[item[0]]);
		}
		{
			local mode = GSCompanyMode(company);
			this.Record("goal new company mode", GSGoal.New(GSCompany.COMPANY_INVALID, plain, GSGoal.GT_NONE, 0));
		}
		local goal = ids["none"];
		local company_goal = ids["tile"];
		this.Record("goal valid", GSGoal.IsValidGoal(goal) + " " + GSGoal.IsValidGoal(65000) + " " + GSGoal.IsValidGoalDestination(company, GSGoal.GT_STORY_PAGE, company_page));
		this.Record("goal destination", GSGoal.SetDestination(goal, GSGoal.GT_TOWN, town) + " " + GSGoal.SetDestination(company_goal, GSGoal.GT_STORY_PAGE, global_page));
		this.Record("goal destination refused", GSGoal.SetDestination(65000, GSGoal.GT_NONE, 0) + " " + GSGoal.SetDestination(goal, GSGoal.GT_TILE, -1));
		this.Record("goal text", GSGoal.SetText(goal, "goal text") + " " + GSGoal.SetText(goal, null) + " " + GSGoal.SetText(65000, plain));
		this.Record("goal progress", GSGoal.SetProgress(goal, "half") + " " + GSGoal.SetProgress(company_goal, null) + " " + GSGoal.SetProgress(65000, null));
		this.Record("goal completed", GSGoal.SetCompleted(goal, true) + " " + GSGoal.IsCompleted(goal) + " " + GSGoal.IsCompleted(company_goal) + " " + GSGoal.IsCompleted(65000));
		local questions = [
			["accepted", 1, GSGoal.QT_QUESTION, GSGoal.BUTTON_OK | GSGoal.BUTTON_CANCEL],
			["no button", 2, GSGoal.QT_QUESTION, 0],
			["information", 3, GSGoal.QT_INFORMATION, 0],
			["four buttons", 4, GSGoal.QT_WARNING, GSGoal.BUTTON_OK | GSGoal.BUTTON_YES | GSGoal.BUTTON_NO | GSGoal.BUTTON_CANCEL],
			["mask", 5, GSGoal.QT_ERROR, 1 << 18],
			["type", 6, 4, GSGoal.BUTTON_OK],
			["uniqueid", 65536, GSGoal.QT_QUESTION, GSGoal.BUTTON_OK],
		];
		foreach (item in questions) {
			this.Record("goal question " + item[0], GSGoal.Question(item[1], GSCompany.COMPANY_INVALID, long, item[2], item[3]));
		}
		this.Record("goal question company", GSGoal.Question(7, company, plain, GSGoal.QT_QUESTION, GSGoal.BUTTON_YES) + " " + GSGoal.Question(8, 9, plain, GSGoal.QT_QUESTION, GSGoal.BUTTON_YES) + " " + GSGoal.Question(9, GSCompany.COMPANY_INVALID, null, GSGoal.QT_QUESTION, GSGoal.BUTTON_YES));
		this.Record("goal question client", GSGoal.QuestionClient(10, 1, plain, GSGoal.QT_QUESTION, GSGoal.BUTTON_OK));
		this.Record("goal remove", GSGoal.Remove(ids["industry"]) + " " + GSGoal.Remove(ids["industry"]) + " " + GSGoal.Remove(65000));
		this.Record("goal close", GSGoal.CloseQuestion(1) + " " + GSGoal.CloseQuestion(3) + " " + GSGoal.CloseQuestion(65536));

		local push = GSStoryPage.MakePushButtonReference(GSStoryPage.SPBC_RED, GSStoryPage.SPBF_FLOAT_LEFT);
		local elements = [
			["text", global_page, GSStoryPage.SPET_TEXT, 0, plain],
			["location", global_page, GSStoryPage.SPET_LOCATION, tile, "location"],
			["goal", global_page, GSStoryPage.SPET_GOAL, goal, null],
			["push", global_page, GSStoryPage.SPET_BUTTON_PUSH, push, "push"],
			["tile", company_page, GSStoryPage.SPET_BUTTON_TILE, GSStoryPage.MakeTileButtonReference(GSStoryPage.SPBC_YELLOW, 0, GSStoryPage.SPBC_BUOY), "tile"],
			["vehicle", company_page, GSStoryPage.SPET_BUTTON_VEHICLE, GSStoryPage.MakeVehicleButtonReference(GSStoryPage.SPBC_PINK, 0, GSStoryPage.SPBC_HQ, GSVehicle.VT_ROAD), long],
			["company goal", company_page, GSStoryPage.SPET_GOAL, company_goal, null],
			["bad page", 65000, GSStoryPage.SPET_TEXT, 0, plain],
			["bad type", global_page, 6, 0, plain],
			["null text", global_page, GSStoryPage.SPET_TEXT, 0, null],
			["bad tile", global_page, GSStoryPage.SPET_LOCATION, -1, plain],
			["bad goal", global_page, GSStoryPage.SPET_GOAL, 65000, null],
			["global company goal", global_page, GSStoryPage.SPET_GOAL, company_goal, null],
		];
		local element_ids = {};
		foreach (item in elements) {
			element_ids[item[0]] <- GSStoryPage.NewElement(item[1], item[2], item[3], item[4]);
			this.Record("story element " + item[0], element_ids[item[0]]);
		}
		local updates = [
			["text", 0, "updated"],
			["location", tile + 1, plain],
			["goal", company_goal, null],
			["push", push, long],
			["tile", GSStoryPage.MakeTileButtonReference(GSStoryPage.SPBC_RED, GSStoryPage.SPBF_FLOAT_RIGHT, GSStoryPage.SPBC_HQ), "tile"],
			["vehicle", GSStoryPage.MakeVehicleButtonReference(GSStoryPage.SPBC_YELLOW, GSStoryPage.SPBF_FLOAT_LEFT, GSStoryPage.SPBC_BUOY, GSVehicle.VT_RAIL), "vehicle"],
			["stale goal", ids["industry"], null],
			["company goal", goal, null],
			["null text", 0, null],
			["bad tile", -1, plain],
		];
		foreach (item in updates) {
			local element = item[0] == "null text" ? element_ids["text"] : item[0] == "bad tile" ? element_ids["location"] : item[0] == "stale goal" ? element_ids["goal"] : element_ids[item[0]];
			this.Record("story update " + item[0], GSStoryPage.UpdateElement(element, item[1], item[2]));
		}
		this.Record("story update bad element", GSStoryPage.UpdateElement(65000, 0, plain));
		this.Record("story sort", GSStoryPage.GetPageSortValue(company_page) + " " + GSStoryPage.GetPageSortValue(65000) + " " + GSStoryPage.GetPageElementSortValue(element_ids["push"]) + " " + GSStoryPage.GetPageElementSortValue(65000));
		this.Record("story title", GSStoryPage.SetTitle(global_page, long) + " " + GSStoryPage.SetTitle(company_page, null) + " " + GSStoryPage.SetTitle(65000, plain));
		this.Record("story company", GSStoryPage.GetCompany(global_page) + " " + GSStoryPage.GetCompany(company_page) + " " + GSStoryPage.GetCompany(65000));
		this.Record("story date", GSStoryPage.SetDate(company_page, GSDate.GetDate(1990, 2, 3)) + " " + GSStoryPage.GetDate(company_page) + " " + GSStoryPage.SetDate(65000, 0) + " " + GSStoryPage.GetDate(65000));
		this.Record("story show", GSStoryPage.Show(global_page) + " " + GSStoryPage.Show(65000));
		local lists = "";
		foreach (page, value in GSStoryPageList(company)) lists += " " + page + "=" + value;
		lists += " |";
		foreach (page, value in GSStoryPageList(GSCompany.COMPANY_INVALID)) lists += " " + page + "=" + value;
		lists += " |";
		foreach (element, value in GSStoryPageElementList(company_page)) lists += " " + element + "=" + value;
		lists += " | " + GSStoryPageElementList(65000).Count();
		this.Record("story lists", lists);
		{
			local mode = GSCompanyMode(company);
			this.Record("story company mode", GSStoryPage.GetDate(company_page) + " " + GSStoryPage.Remove(company_page) + " " + GSStoryPage.RemoveElement(element_ids["text"]));
		}
		this.Record("story remove", GSStoryPage.RemoveElement(element_ids["text"]) + " " + GSStoryPage.RemoveElement(element_ids["text"]) + " " + GSStoryPage.Remove(company_page) + " " + GSStoryPage.Remove(company_page));

		local table = GSLeagueTable.New("league", "header", "footer");
		this.Record("league new", table + " " + GSLeagueTable.New(plain, null, null) + " " + GSLeagueTable.New(long, long, long) + " " + GSLeagueTable.New(null, plain, plain));
		local rows = [
			["accepted", table, 0x123456789, company, "row", "score", GSLeagueTable.LINK_COMPANY, company],
			["negative", table, -0x123456789, GSCompany.COMPANY_INVALID, long, long, GSLeagueTable.LINK_TILE, tile],
			["bad table", 200, 1, GSCompany.COMPANY_INVALID, "row", "score", GSLeagueTable.LINK_NONE, 0],
			["bad company", table, 1, 9, "row", "score", GSLeagueTable.LINK_NONE, 0],
			["null text", table, 1, GSCompany.COMPANY_INVALID, null, "score", GSLeagueTable.LINK_NONE, 0],
			["null score", table, 1, GSCompany.COMPANY_INVALID, "row", null, GSLeagueTable.LINK_NONE, 0],
			["bad link", table, 1, GSCompany.COMPANY_INVALID, "row", "score", GSLeagueTable.LINK_TILE, -1],
		];
		local row_ids = {};
		foreach (item in rows) {
			row_ids[item[0]] <- GSLeagueTable.NewElement(item[1], item[2], item[3], item[4], item[5], item[6], item[7]);
			this.Record("league element " + item[0], row_ids[item[0]]);
		}
		local row = row_ids["accepted"];
		this.Record("league data", GSLeagueTable.UpdateElementData(row, GSCompany.COMPANY_INVALID, "data", GSLeagueTable.LINK_TOWN, town) + " " + GSLeagueTable.UpdateElementData(row, 9, "data", GSLeagueTable.LINK_NONE, 0) + " " + GSLeagueTable.UpdateElementData(row, company, null, GSLeagueTable.LINK_NONE, 0) + " " + GSLeagueTable.UpdateElementData(65000, company, plain, GSLeagueTable.LINK_NONE, 0));
		this.Record("league score", GSLeagueTable.UpdateElementScore(row, 0x7123456789A, "big") + " " + GSLeagueTable.UpdateElementScore(row_ids["negative"], -0x7123456789A, long) + " " + GSLeagueTable.UpdateElementScore(row, 1, null) + " " + GSLeagueTable.UpdateElementScore(65000, 1, plain));
		this.Record("league valid", GSLeagueTable.IsValidLeagueTable(table) + " " + GSLeagueTable.IsValidLeagueTable(200) + " " + GSLeagueTable.IsValidLeagueTableElement(row) + " " + GSLeagueTable.IsValidLeagueTableElement(65000));
		this.Record("league remove", GSLeagueTable.RemoveElement(row) + " " + GSLeagueTable.RemoveElement(row) + " " + GSLeagueTable.IsValidLeagueTableElement(row));

		local sign = GSSign.BuildSign(tile, "sign");
		this.Record("sign build", sign + " " + GSSign.BuildSign(-1, "sign") + " " + GSSign.BuildSign(tile, null) + " " + GSSign.BuildSign(tile, "") + " " + GSSign.BuildSign(tile, "0123456789012345678901234567890123"));
		this.Record("sign name", GSSign.SetName(sign, GSText(GSText.STR_HOST_RAW, "renamed")) + " " + GSSign.GetName(sign));
		this.Record("sign name long", GSSign.SetName(sign, "01234567890123456789012345678901"));
		this.Record("sign name short", GSSign.SetName(sign, "0123456789012345678901234567890"));
		this.Record("sign name null", GSSign.SetName(sign, null));
		this.Record("sign name empty", GSSign.SetName(sign, ""));
		this.Record("sign location", GSSign.GetLocation(sign) + " " + GSSign.GetOwner(sign) + " " + GSSign.GetLocation(65000) + " " + GSSign.GetOwner(65000));
		local company_sign;
		{
			local mode = GSCompanyMode(company);
			company_sign = GSSign.BuildSign(tile, "company sign");
			this.Record("sign company", company_sign + " " + GSSign.IsValidSign(company_sign) + " " + GSSign.IsValidSign(sign) + " " + GSSign.GetOwner(company_sign));
		}
		local other = GSCompany.COMPANY_INVALID;
		foreach (c in this.companies) {
			if (c != company && GSCompany.ResolveCompanyID(c) != GSCompany.COMPANY_INVALID) other = c;
		}
		{
			local mode = GSCompanyMode(other);
			this.Record("sign other company", other + " " + GSCompanyMode.IsValid() + " " + GSSign.IsValidSign(company_sign) + " " + GSSign.GetOwner(company_sign) + " " + GSSign.SetName(company_sign, "x") + " " + GSSign.RemoveSign(company_sign));
		}
		this.Record("sign deity", GSSign.IsValidSign(company_sign) + " " + GSSign.GetOwner(company_sign) + " " + GSSign.SetName(company_sign, "x") + " " + GSSign.RemoveSign(company_sign));
		{
			local mode = GSCompanyMode(GSCompany.COMPANY_INVALID);
			this.Record("sign invalid mode", GSSign.IsValidSign(sign) + " " + GSSign.RemoveSign(sign));
		}
		this.Record("sign remove", GSSign.RemoveSign(sign) + " " + GSSign.RemoveSign(sign) + " " + GSSignList().Count());

		this.phase = "idle";
		while (this.GetTick() < 2600) { this.Sleep(100); this.Events(); }

		/* Break pauses the instance and the game with developer tools enabled. */
		this.phase = "break";
		this.Log("break " + this.GetOpsTillSuspend());
		GSController.Break("host");
		this.Log("after break");
	}
}
