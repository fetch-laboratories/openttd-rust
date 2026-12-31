/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_spritegroup.cpp Handling of primarily NewGRF action 2. */

#include "stdafx.h"
#include "debug.h"
#include "newgrf_spritegroup.h"
#include "core/pool_type.hpp"
#include "rust/newgrf_spritegroup_ffi.h"
#include "rust/newgrf_storage_ffi.h"

#include "safeguards.h"

/** The sprite-group pool's place in PoolBase's registration, for PoolBase::Clean; its storage and policy are Rust's (newgrf_spritegroup.rs). */
struct SpriteGroupPool final : PoolBase {
	SpriteGroupPool() : PoolBase(PoolType::Data) {}
	void CleanPool() override { openttd_rust_spritegroup_pool_clean(); }
};
static SpriteGroupPool _spritegroup_pool;

