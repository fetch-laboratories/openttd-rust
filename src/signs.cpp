/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signs.cpp Handling of signs. */

#include "stdafx.h"
#include "landscape.h"
#include "company_func.h"
#include "signs_base.h"
#include "signs_func.h"
#include "strings_func.h"
#include "viewport_kdtree.h"

#include "table/strings.h"

#include "safeguards.h"

/* The place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _sign_pool_base(PoolType::Normal, openttd_rust_sign_pool());

/** Destroy a sign and free its slot. */
void DeleteSign(Sign *si) { openttd_rust_sign_delete(si, &GetRustSignServices()); }

/**
 * Update the coordinate of one sign
 * @param si The sign.
 */
void UpdateSignVirtCoord(Sign *si)
{
	Point pt = RemapCoords(si->x, si->y, si->z);

	if (si->sign.kdtree_valid) _viewport_sign_kdtree.Remove(ViewportSignKdtreeItem::MakeSign(si->index));

	si->sign.UpdatePosition(pt.x, pt.y - 6 * ZOOM_BASE, GetString(STR_WHITE_SIGN, si->index));

	_viewport_sign_kdtree.Insert(ViewportSignKdtreeItem::MakeSign(si->index));
}

/** Update the coordinates of all signs */
void UpdateAllSignVirtCoords()
{
	for (Sign *si : _sign_pool.Iterate()) {
		UpdateSignVirtCoord(si);
	}
}

/**
 * Check if the current company can rename or move a given sign.
 * @param *si The sign in question.
 * @return true if the sign can be renamed or moved, else false.
 */
bool CompanyCanEditSign(const Sign *si)
{
	return openttd_rust_company_can_edit_sign(&GetRustSignServices(), si);
}
