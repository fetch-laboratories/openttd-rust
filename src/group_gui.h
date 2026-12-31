/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file group_gui.h Functions/definitions that have something to do with groups. */

#ifndef GROUP_GUI_H
#define GROUP_GUI_H

#include "company_type.h"
#include "group.h"
#include "sortlist_type.h"
#include "vehicle_type.h"
#include "rust/vehicle_gui_ffi.h"
#include "rust/vehicle_services.h"

/**
 * Show the group window for the given vehicle.
 * @param v The vehicle to show the window for.
 */
inline void ShowCompanyGroupForVehicle(const Vehicle *v) { openttd_rust_show_company_group_for_vehicle(RustVehicle(v)); }

struct GUIGroupListItem {
	const Group *group;
	uint8_t indent; ///< Display indentation level.
	uint16_t level_mask; ///< Bitmask of indentation continuation.

	constexpr GUIGroupListItem(const Group *group, uint8_t indent) : group(group), indent(indent), level_mask(0) {}
};

using GUIGroupList = GUIList<GUIGroupListItem>;

/**
 * Build GUI group list, a sorted hierarchical list of groups for owner and vehicle type.
 * @param dst Destination list, owned by the caller and empty.
 * @param fold Whether to handle group folding/hiding.
 * @param owner Owner of groups.
 * @param veh_type Vehicle type of groups.
 */
inline void BuildGuiGroupList(GUIGroupList &dst, bool fold, Owner owner, VehicleType veh_type)
{
	openttd_rust_build_gui_group_list(&dst, fold, owner.base(), veh_type,
			[](void *list, const Group *group, uint8_t indent) noexcept { static_cast<GUIGroupList *>(list)->emplace_back(group, indent); },
			[](const void *list, size_t place) noexcept -> uint8_t { return (*static_cast<const GUIGroupList *>(list))[place].indent; },
			[](void *list, size_t place, uint16_t level_mask) noexcept { (*static_cast<GUIGroupList *>(list))[place].level_mask = level_mask; });
}

#endif /* GROUP_GUI_H */
