/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file depot_cmd.cpp %Command Handling for depots. */

#include "stdafx.h"
#include "depot_base.h"
#include "rust/depot_ffi.h"

#include "safeguards.h"

static_assert(MAX_LENGTH_DEPOT_NAME_CHARS == 32);

/* The place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _depot_pool_base(PoolType::Normal, openttd_rust_depot_pool());
