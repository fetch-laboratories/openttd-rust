/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file object_base.h Base for all objects. */

#ifndef OBJECT_BASE_H
#define OBJECT_BASE_H

#include "object_type.h"
#include "object_map.h"
#include "tilearea_type.h"
#include "town_type.h"
#include "timer/timer_game_calendar.h"
#include "rust/object_ffi.h"
#include "rust/pool.hpp"
#include "abi-record-object_base.h"
/* Object, an object such as transmitter on the map, is defined in Rust (object_base.rs). */

/** The pool with all objects: Rust's, read in place. */
inline const RustPoolView<Object, ObjectID> _object_pool{openttd_rust_object_pool()};

/**
 * Get the object associated with a tile (Object::GetByTile).
 * @param tile The tile to fetch the object for.
 * @return The object.
 */
inline Object *GetObjectByTile(TileIndex tile) { return _object_pool.Get(GetObjectIndex(tile).base()); }

#endif /* OBJECT_BASE_H */
