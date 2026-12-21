/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build vehicles (`script_vehicle.hpp`): the vehicle types the
//! bridge and tunnel bodies take.

/// `ScriptVehicle::VehicleType`: the type of a vehicle available in the game. Trams for
/// example are road vehicles, as maglev is a rail vehicle.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleType(u32);
crate::enum_type::impl_underlying!(VehicleType, u32; to_underlying);
impl VehicleType {
    /// Rail type vehicle.
    pub const VT_RAIL: Self = Self(0);
    /// Road type vehicle (bus / truck).
    pub const VT_ROAD: Self = Self(1);
    /// Water type vehicle.
    pub const VT_WATER: Self = Self(2);
    /// Air type vehicle.
    pub const VT_AIR: Self = Self(3);
    /// Invalid vehicle type.
    pub const VT_INVALID: Self = Self(0xFF);
}
