/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiError <- AIError;
ApiIndustryType <- AIIndustryType;
ApiIndustryTypeList <- AIIndustryTypeList;
require("probe.nut");
require("industries.nut");

class MigrationInfra extends AIController {
	function Start() {
		ProbeIndustryTypes("ai");
		Record("ai", "policy1", "done");
		while (true) this.Sleep(100);
	}
}
