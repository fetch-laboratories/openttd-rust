/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signs_cmd.cpp Handling of sign related commands. */

#include "stdafx.h"
#include "landscape.h"
#include "company_func.h"
#include "signs_base.h"
#include "signs_func.h"
#include "command_func.h"
#include "tilehighlight_func.h"
#include "viewport_kdtree.h"
#include "window_func.h"
#include "string_func.h"
#include "signs_cmd.h"
#include "rust/command_cost_services.h"
#include "rust/services_ffi.h"
#include "rust/string_services.h"

#include "abi-table-signs.h"
#include "table/strings.h"

#include "safeguards.h"

static_assert(MAX_LENGTH_SIGN_NAME_CHARS == 32);

const OpenTTDSignServices &GetRustSignServices() noexcept
{
	static const OpenTTDSignServices services{
		.costs = &GetRustCommandCostServices(),
		.delete_rename_sign_window = [](uint16_t id) noexcept { DeleteRenameSignWindow(SignID(id)); },
		.kdtree_remove = [](uint16_t id) noexcept { _viewport_sign_kdtree.Remove(ViewportSignKdtreeItem::MakeSign(SignID(id))); },
		.mark_dirty = [](Sign *si) noexcept { si->sign.MarkDirty(); },
		.shared = &GetRustSharedServices(),
		.update_virt_coord = [](Sign *si) noexcept { UpdateSignVirtCoord(si); },
	};
	return services;
}

/**
 * Callback function that is called after a sign is placed
 * @param result of the operation
 * @param new_sign ID of the placed sign.
 */
void CcPlaceSign(Commands, const CommandCost &result, SignID new_sign)
{
	if (result.Failed()) return;

	ShowRenameSignWindow(_sign_pool.Get(new_sign.base()));
	ResetObjectToPlace();
}

/**
 *
 * PlaceProc function, called when someone pressed the button if the
 *  sign-tool is selected
 * @param tile on which to place the sign
 */
void PlaceProc_Sign(TileIndex tile)
{
	Command<CMD_PLACE_SIGN>::Post(STR_ERROR_CAN_T_PLACE_SIGN_HERE, CcPlaceSign, tile, {});
}
