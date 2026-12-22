/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file autoreplace_base.h Base class for autoreplaces/autorenews. */

#ifndef AUTOREPLACE_BASE_H
#define AUTOREPLACE_BASE_H

#include "core/pool_type.hpp"
#include "rust/pool.hpp"
#include "autoreplace_type.h"
#include "engine_type.h"
#include "group_type.h"

struct EngineRenew;
using EngineRenewID = PoolID<uint16_t, struct EngineRenewIDTag, 64000, 0xFFFF>;

/**
 * Memory pool for engine renew elements. DO NOT USE outside of engine.c. Is
 * placed here so the only exception to this rule, the saveload code, can use
 * it.
 */
using EngineRenewPool = RustPool<EngineRenew, EngineRenewID, 16>;
extern EngineRenewPool _enginerenew_pool;

/**
 * Struct to store engine replacements. DO NOT USE outside of engine.c. Is
 * placed here so the only exception to this rule, the saveload code, can use
 * it.
 */
#include "rust/fleet_owner.hpp"
#include "abi-record-fleet.h"
struct EngineRenew : EngineRenewPool::PoolItem<&_enginerenew_pool> {
	EngineRenew() : record(_enginerenew_pool, this->index.base(), this, openttd_rust_fleet_renew_create()) { this->record->index = this->index; }
	FleetRenewFields &Record() { return *this->record; }
	const FleetRenewFields &Record() const { return *this->record; }

private:
	RustPoolRecord<EngineRenewPool, EngineRenew, FleetRenewFields, &openttd_rust_fleet_renew_destroy> record; ///< The record, bound at #index.
};

#endif /* AUTOREPLACE_BASE_H */
