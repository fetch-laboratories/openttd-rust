/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `object_map.h`: map accessors for object tiles, over the map read in place.
#![forbid(unsafe_code)]

use crate::bitmath_func::sb_u8;
use crate::company_type::Owner;
use crate::map_func::World;
use crate::object_base::ObjectRef;
use crate::object_type::{ObjectID, ObjectType};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::water_map::WaterClass;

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

#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeObject splits the 24-bit index over m2 and m5"
)]
impl World<'_> {
    /// `GetObjectRandomBits`: get the random bits of this tile. Requires
    /// `IsTileType(t, MP_OBJECT)`.
    #[inline]
    pub(crate) fn get_object_random_bits(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_OBJECT));
        Self::byte(self.types.m3(t))
    }

    /// `MakeObject`: make an object tile of the given owner, object index, water class and
    /// random data to store on the tile.
    pub(crate) fn make_object(
        &self,
        t: TileIndex,
        o: Owner,
        index: ObjectID,
        wc: WaterClass,
        random: u8,
    ) {
        self.set_tile_type(t, TileType::MP_OBJECT);
        self.set_tile_owner(t, o);
        self.set_water_class(t, wc);
        let m = &self.types;
        let _ = (
            m.set_m2(t, index.base() as u16),
            m.set_m3(t, random),
            m.set_m4(t, 0),
            m.set_m5(t, (index.base() >> 16) as u8),
        );
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }
}
