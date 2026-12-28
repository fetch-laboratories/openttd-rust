/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
ApiCompanyMode <- GSCompanyMode;
ApiError <- GSError;
ApiIndustryType <- GSIndustryType;
ApiIndustryTypeList <- GSIndustryTypeList;
require("probe.nut");
require("industries.nut");

class MigrationInfraGS extends GSController {
	function Start() {
		/* Let the AI company start before company-mode probes. */
		this.Sleep(10);
		ProbeIndustryTypes("gs.deity");
		local company = GSCompanyMode(0);
		ProbeIndustryTypes("gs.company");
		company = null;
		company = GSCompanyMode(14);
		ProbeIndustryTypes("gs.invalid");
		company = null;
		Record("gs", "policy1", "done");
		while (true) this.Sleep(100);
	}
}
