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

TextColour GetDrawStringCompanyColour(CompanyID company);
/**
 * Draw the icon of a company.
 * @param c Company that needs its icon drawn.
 * @param x Horizontal coordinate of the icon.
 * @param y Vertical coordinate of the icon.
 */
inline void DrawCompanyIcon(CompanyID c, int x, int y) { openttd_rust_draw_company_icon(c.base(), x, y); }

void ShowCompanyLiveryWindow(CompanyID company, GroupID group);
void ShowCompanyStations(CompanyID company);
void ShowCompanyFinances(CompanyID company);
void ShowCompany(CompanyID company);

void InvalidateCompanyWindows(CompanyID cid);
inline void CloseCompanyWindows(CompanyID company) { openttd_rust_close_company_windows(company.base()); }
void DirtyCompanyInfrastructureWindows(CompanyID company);

#endif /* COMPANY_GUI_H */
