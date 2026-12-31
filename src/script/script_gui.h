/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

 /** @file script_gui.hpp %Window for configuring the scripts  */

#ifndef SCRIPT_GUI_HPP
#define SCRIPT_GUI_HPP

#include "../company_type.h"
#include "../textfile_gui.h"
#include "../textfile_type.h"

struct Window;

void ShowScriptListWindow(CompanyID slot, bool show_all);
Window *ShowScriptDebugWindow(CompanyID show_company = CompanyID::Invalid(), bool new_window = false);
void ShowScriptSettingsWindow(CompanyID slot);
/**
 * Open the Script version of the textfile window (openttd-gui, script_gui.rs).
 * @param parent The window that the new one belongs to.
 * @param file_type The type of textfile to display.
 * @param slot The slot the Script is using.
 */
inline void ShowScriptTextfileWindow(OpenTTDWindow *parent, TextfileType file_type, CompanyID slot) { openttd_rust_show_script_textfile_window(parent, file_type, slot.base()); }
void ShowScriptDebugWindowIfScriptError();
void InitializeScriptGui();

#endif /* SCRIPT_GUI_HPP */
