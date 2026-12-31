/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file autoreplace_gui.h Functions related to the autoreplace GUIs*/

#ifndef AUTOREPLACE_GUI_H
#define AUTOREPLACE_GUI_H

#include "group_type.h"
#include "vehicle_type.h"
#include "rust/call_ffi.h"

extern "C" void OPENTTD_RUST_CALL openttd_rust_show_replace_group_vehicle_window(uint16_t id_g, VehicleType vehicletype);
/**
 * Show the autoreplace configuration window for a particular group (openttd-gui, autoreplace_gui.rs).
 * @param id_g The group to replace the vehicles for.
 * @param vehicletype The type of vehicles in the group.
 */
inline void ShowReplaceGroupVehicleWindow(GroupID id_g, VehicleType vehicletype) { openttd_rust_show_replace_group_vehicle_window(id_g.base(), vehicletype); }

#endif /* AUTOREPLACE_GUI_H */
