require("parameters.nut");
require("water-check.nut");
class MigrationIndustries extends AIController {
	function Start();
}
function MigrationIndustries::Start()
{
	AIController.SetCommandDelay(1);
	if (INDUSTRY_MODE == "lumber") {
		local found = false;
		foreach (industry, value in AIIndustryList()) {
			if (AIIndustry.GetIndustryType(industry) == 25) found = true;
		}
		if (!found) {
			AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
			for (local tile = 0; tile < AIMap.GetMapSize(); tile++) {
				if (AITile.GetTerrainType(tile) != AITile.TERRAIN_RAINFOREST) continue;
				if (AIIndustryType.BuildIndustry(25, tile)) {
					print("INDUSTRY-LUMBER built " + tile);
					found = true;
					break;
				}
			}
		}
		print("INDUSTRY-LUMBER ready " + found);
	} else if (INDUSTRY_MODE == "prospect-failures") {
		AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
		local cost = AIIndustryType.GetConstructionCost(0);
		local before_count = AIIndustryList().Count();
		local ok = AIIndustryType.CanProspectIndustry(0) && cost > 0;
		{
			local test = AITestMode();
			local money_before = AICompany.GetBankBalance(AICompany.COMPANY_SELF);
			ok = ok && AIIndustryType.ProspectIndustry(0);
			ok = ok && AICompany.GetBankBalance(AICompany.COMPANY_SELF) == money_before;
		}
		for (local i = 0; i < 2; i++) {
			local money_before = AICompany.GetBankBalance(AICompany.COMPANY_SELF);
			local res = AIIndustryType.ProspectIndustry(0);
			local spent = money_before - AICompany.GetBankBalance(AICompany.COMPANY_SELF);
			print("INDUSTRY-PROSPECT call " + i + " ok=" + res + " spent=" + spent + " cost=" + cost);
			ok = ok && res && spent == cost && AIIndustryList().Count() == before_count;
		}
		print("INDUSTRY-PROSPECT ready " + ok);
	} else {
		AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
		IndustryWaterCheck();
	}
	while (true) this.Sleep(10000);
}
