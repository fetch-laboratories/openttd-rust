/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signs.cpp Handling of signs. */

#include "stdafx.h"
#include "signs_base.h"

#include "safeguards.h"

/* The place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _sign_pool_base(PoolType::Normal, openttd_rust_sign_pool());

/** Destroy a sign and free its slot. */
void DeleteSign(Sign *si) { openttd_rust_sign_delete(si); }
