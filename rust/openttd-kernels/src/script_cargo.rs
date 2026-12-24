/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query cargoes (`script_cargo.cpp`): the cargo and town effect
//! predicates the script API bodies call.

use crate::cargo_type::CargoType;
use crate::cargotype::{
    CargoClass, CargoClasses, TownAcceptanceEffect, cargo_spec_get, is_cargo_in_class,
};

/// `ScriptCargo::CC_PASSENGERS`: passengers. Cargoes of this class appear at bus stops, cargoes
/// not of this class at truck stops.
pub(crate) const CC_PASSENGERS: CargoClasses = CargoClasses::from_element(CargoClass::Passengers);

/// `ScriptCargo::TownEffect`: the effects a cargo can have on a town. Its values are those of
/// `TownAcceptanceEffect`, and a script may pass any integer.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownEffect(i32);
crate::enum_type::impl_underlying!(TownEffect, i32; to_underlying);

/// `ScriptCargo::IsValidCargo`: checks whether the given cargo type is valid.
pub(crate) fn is_valid_cargo(cargo_type: CargoType) -> bool {
    cargo_type < CargoType::NUM_CARGO && cargo_spec_get(cargo_type).is_valid()
}

/// [`is_valid_cargo`] for the native `ScriptCargo::IsValidCargo` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_is_valid_cargo(cargo_type: u8) -> u8 {
    u8::from(is_valid_cargo(CargoType::from_base(cargo_type)))
}

/// `ScriptCargo::HasCargoClass`: check if a cargo is in a cargo class.
pub(crate) fn has_cargo_class(cargo_type: CargoType, cargo_class: CargoClasses) -> bool {
    if !is_valid_cargo(cargo_type) {
        return false;
    }
    is_cargo_in_class(cargo_type, cargo_class)
}

/// [`has_cargo_class`] for the native `ScriptCargo::HasCargoClass` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_has_cargo_class(
    cargo_type: u8,
    cargo_class: u16,
) -> u8 {
    u8::from(has_cargo_class(
        CargoType::from_base(cargo_type),
        CargoClasses::from_base(cargo_class),
    ))
}

/// `ScriptCargo::IsValidTownEffect`: checks whether the given town effect type is valid.
pub(crate) fn is_valid_town_effect(towneffect_type: TownEffect) -> bool {
    towneffect_type.to_underlying() >= i32::from(TownAcceptanceEffect::TAE_BEGIN.to_underlying())
        && towneffect_type.to_underlying()
            < i32::from(TownAcceptanceEffect::TAE_END.to_underlying())
}

/// [`is_valid_town_effect`] for the native `ScriptCargo::IsValidTownEffect` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_is_valid_town_effect(
    towneffect_type: TownEffect,
) -> u8 {
    u8::from(is_valid_town_effect(towneffect_type))
}
