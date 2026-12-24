/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build airports (`script_airport.hpp`): the plane types the engine
//! queries return.

/// `ScriptAirport::PlaneType`: the types of planes, over the enum's signed `int`. These values
/// represent part of the in-game values, which are not defined in an enum: an aircraft
/// engine's `subtype`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneType(i32);
crate::enum_type::impl_underlying!(PlaneType, i32; from_underlying);
impl PlaneType {
    /// An invalid `PlaneType`.
    pub const PT_INVALID: Self = Self(-1);
}
