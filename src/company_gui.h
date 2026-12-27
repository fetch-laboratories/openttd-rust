/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file company_gui.h GUI Functions related to companies. */

#ifndef COMPANY_GUI_H
#define COMPANY_GUI_H

#include "company_type.h"
#include "group.h"
#include "gfx_type.h"
#include "rust/window_func_ffi.h"

extern "C" TextColour OPENTTD_RUST_CALL openttd_rust_get_draw_string_company_colour(uint8_t company);
/** The face of `company_func.rs`, for the network code. */
inline TextColour GetDrawStringCompanyColour(CompanyID company) { return openttd_rust_get_draw_string_company_colour(company.base()); }
void DrawCompanyIcon(CompanyID c, int x, int y);

void ShowCompanyLiveryWindow(CompanyID company, GroupID group);
void ShowCompanyStations(CompanyID company);
void ShowCompanyFinances(CompanyID company);
void ShowCompany(CompanyID company);

inline void CloseCompanyWindows(CompanyID company) { openttd_rust_close_company_windows(company.base()); }
void DirtyCompanyInfrastructureWindows(CompanyID company);

#endif /* COMPANY_GUI_H */
