/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_gui.h GUIs related to networking. */

#ifndef NETWORK_GUI_H
#define NETWORK_GUI_H

#include "../company_type.h"
#include "../timer/timer_game_calendar.h"
#include "../economy_type.h"
#include "../window_type.h"
#include "network_type.h"

extern "C" void openttd_rust_show_network_game_window() noexcept;

void ShowNetworkChatQueryWindow(DestType type, int dest);
inline void ShowNetworkGameWindow() { openttd_rust_show_network_game_window(); }
void ShowClientList();
void ShowNetworkAskSurvey();
void ShowSurveyResultTextfileWindow(Window *parent);

#endif /* NETWORK_GUI_H */
