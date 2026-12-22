/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `object_map.h`: map accessors for object tiles, over the map read in place.
#![forbid(unsafe_code)]

use crate::map_func::World;
use crate::object_base::ObjectRef;
use crate::object_type::{ObjectID, ObjectType};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};

/// `GetObjectType`: gets the `ObjectType` of the given object tile.
pub(crate) fn get_object_type(map: &World<'_>, t: TileIndex) -> ObjectType {
    native_assert!(map.is_tile_type(t, TileType::MP_OBJECT));
    ObjectRef::get_by_tile(map, t).r#type()
}

/// `IsObjectType`: check whether the object on a tile is of a specific type. `t` is an object
/// tile.
pub(crate) fn is_object_type(map: &World<'_>, t: TileIndex, r#type: ObjectType) -> bool {
    get_object_type(map, t) == r#type
}

/// `IsObjectTypeTile`: check whether a tile is a object tile of a specific type.
pub(crate) fn is_object_type_tile(map: &World<'_>, t: TileIndex, r#type: ObjectType) -> bool {
    map.is_tile_type(t, TileType::MP_OBJECT) && get_object_type(map, t) == r#type
}

/// `GetObjectIndex`: get the index of which object this tile is attached to. `t` is an object
/// tile.
pub(crate) fn get_object_index(map: &World<'_>, t: TileIndex) -> ObjectID {
    native_assert!(map.is_tile_type(t, TileType::MP_OBJECT));
    ObjectID::from_base(
        u32::from(World::word(map.types.m2(t))) | u32::from(World::byte(map.types.m5(t))) << 16,
    )
}
