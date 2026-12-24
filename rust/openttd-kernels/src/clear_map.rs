/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Readers and writers of `clear_map.h` over the audited map access.
//! `None` routes to the original typed native accessor (including failed assertions).
use crate::company_type::Owner;
use crate::direction_type::DiagDirection;
use crate::industry_type::IndustryID;
use crate::map_func::{TileFields, TileTypeAccess, World};
use crate::services_assert::{native_assert, native_check};
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;
/// `IsSnowTile`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_snow_tile(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(is_snow_tile_from_fields(
        &m.require_type(t, TileType::MP_CLEAR)?,
    ))
}
/// `IsSnowTile` over fields already checked as `MP_CLEAR`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_snow_tile_from_fields(fields: &TileFields<'_>) -> bool {
    fields.m3() & 16 != 0
}
/// `GetClearGround`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_clear_ground(m: &TileTypeAccess, t: TileIndex) -> Option<ClearGround> {
    Some(get_clear_ground_from_fields(
        &m.require_type(t, TileType::MP_CLEAR)?,
    ))
}
/// `IsClearGround`: whether the clear tile has the given ground type.
#[inline]
pub(crate) fn is_clear_ground(m: &TileTypeAccess, t: TileIndex, ct: ClearGround) -> Option<bool> {
    Some(is_clear_ground_from_fields(
        &m.require_type(t, TileType::MP_CLEAR)?,
        ct,
    ))
}
/// `IsClearGround` over fields already checked as `MP_CLEAR`.
#[inline]
pub(crate) fn is_clear_ground_from_fields(fields: &TileFields<'_>, ct: ClearGround) -> bool {
    get_clear_ground_from_fields(fields) == ct
}
/// `GetClearGround` over fields already checked as `MP_CLEAR`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_clear_ground_from_fields(fields: &TileFields<'_>) -> ClearGround {
    ClearGround((fields.m5() >> 2) & 7)
}
/// `GetClearDensity`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_clear_density(m: &TileTypeAccess, t: TileIndex) -> Option<u8> {
    Some(get_clear_density_from_fields(
        &m.require_type(t, TileType::MP_CLEAR)?,
    ))
}
/// `GetClearDensity` over fields already checked as `MP_CLEAR`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_clear_density_from_fields(fields: &TileFields<'_>) -> u8 {
    fields.m5() & 3
}
/// `GetClearCounter`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_clear_counter(m: &TileTypeAccess, t: TileIndex) -> Option<u8> {
    Some(get_clear_counter_from_fields(
        &m.require_type(t, TileType::MP_CLEAR)?,
    ))
}
/// `GetClearCounter` over fields already checked as `MP_CLEAR`.
#[inline]
pub(crate) fn get_clear_counter_from_fields(fields: &TileFields<'_>) -> u8 {
    crate::bitmath_func::gb_u8(fields.m5(), 5, 3)
}
/// `AddClearDensity`: increment the density of a non-field clear tile.
pub(crate) fn add_clear_density(m: &TileTypeAccess, t: TileIndex, d: i32) -> Option<()> {
    let fields = m.require_type(t, TileType::MP_CLEAR)?; // XXX incomplete
    add_clear_density_from_fields(m, t, &fields, d)
}
/// `AddClearDensity`'s store over fields already checked as `MP_CLEAR`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`t.m5() += d` stores the int sum back into the original uint8_t m5"
)]
#[inline]
pub(crate) fn add_clear_density_from_fields(
    m: &TileTypeAccess,
    t: TileIndex,
    fields: &TileFields<'_>,
    d: i32,
) -> Option<()> {
    m.set_m5(t, i32::from(fields.m5()).wrapping_add(d) as u8)
}
/// `AddClearCounter`: increments the counter used to advance to the next clear density/field
/// type.
pub(crate) fn add_clear_counter(m: &TileTypeAccess, t: TileIndex, c: i32) -> Option<()> {
    let fields = m.require_type(t, TileType::MP_CLEAR)?; // XXX incomplete
    add_clear_counter_from_fields(m, t, &fields, c)
}
/// `AddClearCounter`'s store over fields already checked as `MP_CLEAR`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`t.m5() += c << 5` stores the int sum back into the original uint8_t m5"
)]
#[inline]
pub(crate) fn add_clear_counter_from_fields(
    m: &TileTypeAccess,
    t: TileIndex,
    fields: &TileFields<'_>,
    c: i32,
) -> Option<()> {
    m.set_m5(t, i32::from(fields.m5()).wrapping_add(c << 5) as u8)
}
/// `SetClearGroundDensity`: sets ground type and density in one go, also sets the counter to 0.
pub(crate) fn set_clear_ground_density(
    m: &TileTypeAccess,
    t: TileIndex,
    r#type: ClearGround,
    density: u32,
) -> Option<()> {
    let fields = m.require_type(t, TileType::MP_CLEAR)?; // XXX incomplete
    set_clear_ground_density_from_fields(m, t, &fields, r#type, density)
}
/// `SetClearGroundDensity`'s store over fields already checked as `MP_CLEAR`; the fields are
/// the proof and are not read.
#[allow(
    clippy::cast_possible_truncation,
    reason = "`t.m5() = 0 << 5 | type << 2 | density` stores into the original uint8_t m5"
)]
#[inline]
pub(crate) fn set_clear_ground_density_from_fields(
    m: &TileTypeAccess,
    t: TileIndex,
    _fields: &TileFields<'_>,
    r#type: ClearGround,
    density: u32,
) -> Option<()> {
    m.set_m5(t, (u32::from(r#type.0) << 2 | density) as u8)
}
/// The fields of a tile, checked as `IsClearGround(t, CLEAR_FIELDS)` when asserting.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn require_field(m: &TileTypeAccess, t: TileIndex) -> Option<TileFields<'_>> {
    let fields = if m.assertions() {
        let fields = m.require_type(t, TileType::MP_CLEAR)?;
        native_check!(in m, get_clear_ground_from_fields(&fields) == ClearGround::CLEAR_FIELDS)?;
        fields
    } else {
        m.fields(t)?
    };
    Some(fields)
}
/// `GetFieldType`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_field_type(fields: &TileFields<'_>) -> u32 {
    u32::from(fields.m3() & 15)
}
/// `GetIndustryIndexOfField`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_industry_index_of_field(fields: &TileFields<'_>) -> IndustryID {
    IndustryID::from_base(fields.m2())
}
/// `GetFence`; the caller supplies its non-returning failure operation.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_fence(
    fields: &TileFields<'_>,
    side: DiagDirection,
    not_reached: impl FnOnce(),
) -> u32 {
    u32::from(match side {
        DiagDirection::DIAGDIR_SE => (fields.m4() >> 2) & 7,
        DiagDirection::DIAGDIR_SW => fields.m4() >> 5,
        DiagDirection::DIAGDIR_NE => fields.m3() >> 5,
        DiagDirection::DIAGDIR_NW => (fields.m6() >> 2) & 7,
        _ => {
            not_reached();
            std::process::abort()
        }
    })
}

impl World<'_> {
    /// `SetIndustryIndexOfField`: set the industry (farm) that made the field.
    /// Requires `IsClearGround(t, CLEAR_FIELDS)`.
    pub(crate) fn set_industry_index_of_field(&self, t: TileIndex, i: IndustryID) {
        native_assert!(self.assertions() => self.asserted(move |m| is_clear_ground(m, t, ClearGround::CLEAR_FIELDS)));
        let _ = self.types.set_m2(t, i.base());
    }
    /// `SetFence`: sets the type of fence (and whether there is one) for the given border.
    /// Requires `IsClearGround(t, CLEAR_FIELDS)`.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "SB<uint8_t> stores the promoted result of SetFence's uint h"
    )]
    pub(crate) fn set_fence(&self, t: TileIndex, side: DiagDirection, h: u32) {
        native_assert!(self.assertions() => self.asserted(move |m| is_clear_ground(m, t, ClearGround::CLEAR_FIELDS)));
        let m = &self.types;
        match side {
            DiagDirection::DIAGDIR_SE => {
                let mut m4 = u32::from(Self::byte(m.m4(t)));
                crate::bitmath_func::sb(&mut m4, 2, 3, h);
                let _ = m.set_m4(t, m4 as u8);
            }
            DiagDirection::DIAGDIR_SW => {
                let mut m4 = u32::from(Self::byte(m.m4(t)));
                crate::bitmath_func::sb(&mut m4, 5, 3, h);
                let _ = m.set_m4(t, m4 as u8);
            }
            DiagDirection::DIAGDIR_NE => {
                let mut m3 = u32::from(Self::byte(m.m3(t)));
                crate::bitmath_func::sb(&mut m3, 5, 3, h);
                let _ = m.set_m3(t, m3 as u8);
            }
            DiagDirection::DIAGDIR_NW => {
                let mut m6 = u32::from(Self::byte(m.m6(t)));
                crate::bitmath_func::sb(&mut m6, 2, 3, h);
                let _ = m.set_m6(t, m6 as u8);
            }
            _ => crate::services_assert::not_reached(),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "each writer stores the original's promoted value back into its uint8_t field"
)]
impl World<'_> {
    /// `SetClearDensity`: set the density of a non-field clear tile.
    #[inline]
    fn set_clear_density(&self, t: TileIndex, d: u32) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_CLEAR));
        let mut m5 = u32::from(Self::byte(self.types.m5(t)));
        crate::bitmath_func::sb(&mut m5, 0, 2, d);
        let _ = self.types.set_m5(t, m5 as u8);
    }
    /// `SetClearCounter`: sets the counter used to advance to the next clear density/field
    /// type.
    #[inline]
    pub(crate) fn set_clear_counter(&self, t: TileIndex, c: u32) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_CLEAR)); // XXX incomplete
        let mut m5 = u32::from(Self::byte(self.types.m5(t)));
        crate::bitmath_func::sb(&mut m5, 5, 3, c);
        let _ = self.types.set_m5(t, m5 as u8);
    }
    /// `SetFieldType`: set the field type (production stage) of the field. Requires
    /// `GetClearGround(t) == CLEAR_FIELDS`.
    #[inline]
    pub(crate) fn set_field_type(&self, t: TileIndex, f: u32) {
        native_assert!(self.assertions() => self.asserted(move |m| get_clear_ground(m, t)) == ClearGround::CLEAR_FIELDS); // XXX incomplete
        let mut m3 = u32::from(Self::byte(self.types.m3(t)));
        crate::bitmath_func::sb(&mut m3, 0, 4, f);
        let _ = self.types.set_m3(t, m3 as u8);
    }
    /// `MakeClear`: make a clear tile of the given ground and density of the
    /// grass/snow/desert etc.
    pub(crate) fn make_clear(&self, t: TileIndex, g: ClearGround, density: u32) {
        self.set_tile_type(t, TileType::MP_CLEAR);
        let m = &self.types;
        let _ = m.set_m1(t, 0);
        self.set_tile_owner(t, Owner::OWNER_NONE);
        let _ = (m.set_m2(t, 0), m.set_m3(t, 0), m.set_m4(t, 0));
        self.asserted(move |m| set_clear_ground_density(m, t, g, density)); // Sets m5
        let _ = (m.set_m6(t, 0), m.set_m7(t, 0), m.set_m8(t, 0));
    }
    /// `MakeField`: make a (farm) field tile of the given 'growth' level, belonging to the
    /// given industry.
    pub(crate) fn make_field(&self, t: TileIndex, field_type: u32, industry: IndustryID) {
        self.set_tile_type(t, TileType::MP_CLEAR);
        let m = &self.types;
        let _ = m.set_m1(t, 0);
        self.set_tile_owner(t, Owner::OWNER_NONE);
        let _ = (
            m.set_m2(t, industry.base()),
            m.set_m3(t, field_type as u8),
            m.set_m4(t, 0),
        );
        self.asserted(move |m| set_clear_ground_density(m, t, ClearGround::CLEAR_FIELDS, 3));
        let mut m6 = Self::byte(m.m6(t));
        crate::bitmath_func::sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }
    /// `MakeSnow`: make a snow tile of the given density. Requires `!IsSnowTile(t)`.
    pub(crate) fn make_snow(&self, t: TileIndex, density: u32) {
        native_assert!(self.assertions() => !self.asserted(move |m| is_snow_tile(m, t)));
        let mut m3 = Self::byte(self.types.m3(t));
        crate::bitmath_func::set_bit8(&mut m3, 4);
        let _ = self.types.set_m3(t, m3);
        if self.asserted(move |m| get_clear_ground(m, t)) == ClearGround::CLEAR_FIELDS {
            self.asserted(move |m| {
                set_clear_ground_density(m, t, ClearGround::CLEAR_GRASS, density)
            });
        } else {
            self.set_clear_density(t, density);
        }
    }
    /// `ClearSnow`: clear the snow from a tile and return it to its previous type. Requires
    /// `IsSnowTile(t)`.
    pub(crate) fn clear_snow(&self, t: TileIndex) {
        native_assert!(self.assertions() => self.asserted(move |m| is_snow_tile(m, t)));
        let mut m3 = Self::byte(self.types.m3(t));
        crate::bitmath_func::clr_bit8(&mut m3, 4);
        let _ = self.types.set_m3(t, m3);
        self.set_clear_density(t, 3);
    }
}

/// One clear tile's reads and writes in `TileLoop_Clear` (`clear_cmd.cpp`), with its
/// `assert(IsTileType(t, MP_CLEAR))` checked once.
///
/// The proof is `require_type(tile, MP_CLEAR)` on the world's own reader, which must carry no
/// native handler: the probe then fires no assertion and loads only the type byte, so taking it
/// early is unobservable. `Some` means the build does not assert, or the tile is in range and
/// is `MP_CLEAR`; either way none of the accessors' type assertions could fire, and each method
/// is one field-sized load or store at its observation point. `None` proves nothing: each
/// method then calls the asserting accessor, so the native handler sees every assertion the
/// original makes, in its order.
///
/// The window runs from the probe, taken after `AmbientSoundEffect`, to the body's last read
/// through the proof. Inside it no call writes the tile's type: `TileLoopClearDesert`'s
/// `GetTropicZone` and neighbour reads and `TileLoopClearAlps`'s `GetTileZ` and `GetSnowLine`
/// only read; `Random` advances the shared random state and touches no map field; `MakeSnow`,
/// `ClearSnow`, `AddClearDensity`, `AddClearCounter`, `SetClearCounter`,
/// `SetClearGroundDensity`, `SetFence` and `SetFieldType` write only `m3`, `m4`, `m5` or `m6`;
/// `MarkTileDirtyByTile` writes no map field. `MakeClear` on the orphaned
/// field path stores the type again and ends the window: no read goes through the proof after
/// it, and the `MarkTileDirtyByTile` that follows reads `TileHeight` natively, not through it.
#[derive(Clone, Copy)]
pub(crate) struct ClearTile<'w> {
    world: &'w World<'w>,
    tile: TileIndex,
    fields: Option<TileFields<'w>>,
}
impl<'w> ClearTile<'w> {
    /// Probe `tile` once. `world.types` carries no native handler.
    #[inline]
    pub(crate) fn new(world: &'w World<'w>, tile: TileIndex) -> Self {
        Self {
            world,
            tile,
            fields: world.types.require_type(tile, TileType::MP_CLEAR),
        }
    }
    /// The tile.
    #[inline]
    pub(crate) fn tile(self) -> TileIndex {
        self.tile
    }
    /// `IsSnowTile`.
    #[inline]
    pub(crate) fn is_snow_tile(self) -> bool {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => is_snow_tile_from_fields(&fields),
            None => asserted(world, move |m| is_snow_tile(m, tile)),
        }
    }
    /// `GetClearGround`.
    #[inline]
    pub(crate) fn get_clear_ground(self) -> ClearGround {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => get_clear_ground_from_fields(&fields),
            None => asserted(world, move |m| get_clear_ground(m, tile)),
        }
    }
    /// `IsClearGround`.
    #[inline]
    pub(crate) fn is_clear_ground(self, ct: ClearGround) -> bool {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => is_clear_ground_from_fields(&fields, ct),
            None => asserted(world, move |m| is_clear_ground(m, tile, ct)),
        }
    }
    /// `GetClearDensity`.
    #[inline]
    pub(crate) fn get_clear_density(self) -> u8 {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => get_clear_density_from_fields(&fields),
            None => asserted(world, move |m| get_clear_density(m, tile)),
        }
    }
    /// `GetClearCounter`.
    #[inline]
    pub(crate) fn get_clear_counter(self) -> u8 {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => get_clear_counter_from_fields(&fields),
            None => asserted(world, move |m| get_clear_counter(m, tile)),
        }
    }
    /// `AddClearDensity`.
    #[inline]
    pub(crate) fn add_clear_density(self, d: i32) {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => add_clear_density_from_fields(&world.types, tile, &fields, d)
                .expect("live map scalar"),
            None => asserted(world, move |m| add_clear_density(m, tile, d)),
        }
    }
    /// `AddClearCounter`.
    #[inline]
    pub(crate) fn add_clear_counter(self, c: i32) {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => add_clear_counter_from_fields(&world.types, tile, &fields, c)
                .expect("live map scalar"),
            None => asserted(world, move |m| add_clear_counter(m, tile, c)),
        }
    }
    /// `SetClearGroundDensity`.
    #[inline]
    pub(crate) fn set_clear_ground_density(self, r#type: ClearGround, density: u32) {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => {
                set_clear_ground_density_from_fields(&world.types, tile, &fields, r#type, density)
                    .expect("live map scalar");
            }
            None => asserted(world, move |m| {
                set_clear_ground_density(m, tile, r#type, density)
            }),
        }
    }
    /// The field proof, taken where `UpdateFences` asserts
    /// `IsTileType(tile, MP_CLEAR) && IsClearGround(tile, CLEAR_FIELDS)` and again after each
    /// write to `m5`: present when the clear proof holds and either the build does not assert
    /// or the ground read from it is `CLEAR_FIELDS`, so none of the field accessors'
    /// `GetClearGround(t) == CLEAR_FIELDS` assertions could fire.
    #[inline]
    pub(crate) fn field(self) -> FieldTile<'w> {
        let Self {
            world,
            tile,
            fields,
        } = self;
        FieldTile {
            world,
            tile,
            fields: fields.filter(|fields| {
                !world.types.assertions()
                    || is_clear_ground_from_fields(fields, ClearGround::CLEAR_FIELDS)
            }),
        }
    }
}

/// A field tile's reads under [`ClearTile::field`]'s proof. The proof ends at a write to the
/// tile's type or `m5`; `SetFence` stores only `m3`, `m4` or `m6` fence bits.
#[derive(Clone, Copy)]
pub(crate) struct FieldTile<'w> {
    world: &'w World<'w>,
    tile: TileIndex,
    fields: Option<TileFields<'w>>,
}
impl FieldTile<'_> {
    /// The tile.
    #[inline]
    pub(crate) fn tile(self) -> TileIndex {
        self.tile
    }
    /// Whether the proof is present.
    #[inline]
    pub(crate) fn is_proven(self) -> bool {
        self.fields.is_some()
    }
    /// `GetFence`.
    #[inline]
    pub(crate) fn get_fence(self, side: DiagDirection) -> u32 {
        let Self {
            world,
            tile,
            fields,
        } = self;
        let not_reached = || crate::services_assert::not_reached();
        match fields {
            Some(fields) => get_fence(&fields, side, not_reached),
            None => asserted(world, move |m| {
                Some(get_fence(&require_field(m, tile)?, side, not_reached))
            }),
        }
    }
    /// `GetFieldType`.
    #[inline]
    pub(crate) fn get_field_type(self) -> u32 {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => get_field_type(&fields),
            None => asserted(world, move |m| {
                Some(get_field_type(&require_field(m, tile)?))
            }),
        }
    }
    /// `GetIndustryIndexOfField`.
    #[inline]
    pub(crate) fn get_industry_index_of_field(self) -> IndustryID {
        let Self {
            world,
            tile,
            fields,
        } = self;
        match fields {
            Some(fields) => get_industry_index_of_field(&fields),
            None => asserted(world, move |m| {
                Some(get_industry_index_of_field(&require_field(m, tile)?))
            }),
        }
    }
}

/// `World::asserted` for a failed proof, kept out of line so each proof's methods stay a
/// two-arm match.
#[cold]
#[inline(never)]
fn asserted<T>(
    world: &World<'_>,
    read: impl Fn(&TileTypeAccess) -> Option<T> + Copy + 'static,
) -> T {
    world.asserted(read)
}

/// Native `ClearGround` representation; every byte pattern is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClearGround(u8);
crate::enum_type::impl_underlying!(ClearGround, u8);

impl ClearGround {
    /// 0-3
    pub const CLEAR_GRASS: Self = Self(0);
    /// 3
    pub const CLEAR_ROUGH: Self = Self(1);
    /// 3
    pub const CLEAR_ROCKS: Self = Self(2);
    /// 3
    pub const CLEAR_FIELDS: Self = Self(3);
    /// 0-3 (Not stored in map.)
    pub const CLEAR_SNOW: Self = Self(4);
    /// 1,3
    pub const CLEAR_DESERT: Self = Self(5);
}
