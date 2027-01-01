/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file depot_base.h Base for all depots (except hangars) */

#ifndef DEPOT_BASE_H
#define DEPOT_BASE_H

#include "depot_map.h"
#include "timer/timer_game_calendar.h"
#include "rust/depot_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/pool.hpp"
#include "abi-record-depot_base.h"
/* Depot, a rail, road or ship depot, is defined in Rust (depot_base.rs). */

/** All our depots tucked away in a pool: Rust's, read in place. */
inline const RustPoolView<Depot, DepotID> _depot_pool{openttd_rust_depot_pool()};

#endif /* DEPOT_BASE_H */
