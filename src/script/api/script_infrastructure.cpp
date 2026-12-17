/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_infrastructure.cpp Implementation of ScriptInfrastructure. */

#include "../../stdafx.h"
#include "script_infrastructure.hpp"
#include "../../rust/script_infrastructure_ffi.h"

#include "../../safeguards.h"


/* static */ SQInteger ScriptInfrastructure::GetRailPieceCount(ScriptCompany::CompanyID company, ScriptRail::RailType railtype)
{
	return openttd_rust_script_infrastructure_rail_piece_count(&GetRustScriptHostServices(), company, railtype);
}

/* static */ SQInteger ScriptInfrastructure::GetRoadPieceCount(ScriptCompany::CompanyID company, ScriptRoad::RoadType roadtype)
{
	return openttd_rust_script_infrastructure_road_piece_count(&GetRustScriptHostServices(), company, roadtype);
}

/* static */ SQInteger ScriptInfrastructure::GetInfrastructurePieceCount(ScriptCompany::CompanyID company, Infrastructure infra_type)
{
	return openttd_rust_script_infrastructure_piece_count(&GetRustScriptHostServices(), company, infra_type);
}

/* static */ Money ScriptInfrastructure::GetMonthlyRailCosts(ScriptCompany::CompanyID company, ScriptRail::RailType railtype)
{
	return openttd_rust_script_infrastructure_monthly_rail_costs(&GetRustScriptHostServices(), company, railtype);
}

/* static */ Money ScriptInfrastructure::GetMonthlyRoadCosts(ScriptCompany::CompanyID company, ScriptRoad::RoadType roadtype)
{
	return openttd_rust_script_infrastructure_monthly_road_costs(&GetRustScriptHostServices(), company, roadtype);
}

/* static */ Money ScriptInfrastructure::GetMonthlyInfrastructureCosts(ScriptCompany::CompanyID company, Infrastructure infra_type)
{
	return openttd_rust_script_infrastructure_monthly_costs(&GetRustScriptHostServices(), company, infra_type);
}
