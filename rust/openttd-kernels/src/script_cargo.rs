/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query cargoes (`script_cargo.cpp`): the cargo and town effect predicates and
//! the queries of a cargo's specification, income and weight.

use crate::cargo_payment::get_transported_goods_income;
use crate::cargo_type::CargoType;
use crate::cargotype::{
    CargoClass, CargoClasses, TownAcceptanceEffect, cargo_spec_get, is_cargo_in_class,
};
use crate::math::clamp;
use crate::script_host::Services;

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

/// `ScriptCargo::DistributionType`: type of cargo distribution. Its values are those of the
/// game's.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DistributionType(u32);
impl DistributionType {
    /// Invalid distribution type.
    pub const INVALID_DISTRIBUTION_TYPE: Self = Self(0xFFFF);
}

/// `ScriptCargo::IsFreight`: checks whether the give cargo is a freight or not.
pub(crate) fn is_freight(cargo_type: CargoType) -> bool {
    is_valid_cargo(cargo_type) && cargo_spec_get(cargo_type).is_freight()
}

/// `ScriptCargo::GetTownEffect`: get the effect this cargo has on a town.
pub(crate) fn get_town_effect(cargo_type: CargoType) -> TownEffect {
    let effect = if is_valid_cargo(cargo_type) {
        cargo_spec_get(cargo_type).town_acceptance_effect()
    } else {
        TownAcceptanceEffect::TAE_NONE
    };
    TownEffect(i32::from(effect.to_underlying()))
}

/// `Clamp<SQInteger>(value, 0, UINT32_MAX)`, as the callees' `uint`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the clamped value fits"
)]
fn clamp_to_uint(value: i64) -> u32 {
    clamp(value, 0, i64::from(u32::MAX)) as u32
}

/// `Clamp(days_in_transit * 2 / 5, 0, UINT16_MAX)`: the arguments' types differ, so the overload
/// over `int` takes them, and narrows the quotient before it clamps.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the conversion to Clamp's int, then of the clamped value to uint16_t"
)]
fn transit_periods(days_in_transit: i64) -> u16 {
    clamp(
        (days_in_transit.wrapping_mul(2) / 5) as i32,
        0,
        i32::from(u16::MAX),
    ) as u16
}

/// `ScriptCargo::GetCargoIncome`: get the income for transporting a piece of cargo over the
/// given distance within the specified time.
pub(crate) fn get_cargo_income(cargo_type: CargoType, distance: i64, days_in_transit: i64) -> i64 {
    if !is_valid_cargo(cargo_type) {
        return -1;
    }

    get_transported_goods_income(
        1,
        clamp_to_uint(distance),
        transit_periods(days_in_transit),
        cargo_type,
    )
}

/// `ScriptCargo::GetDistributionType`: get the cargo distribution type for a cargo.
pub(crate) fn get_distribution_type(s: &Services, cargo_type: CargoType) -> DistributionType {
    if !is_valid_cargo(cargo_type) {
        return DistributionType::INVALID_DISTRIBUTION_TYPE;
    }
    DistributionType(u32::from(
        s.command
            .shared
            .settings()
            .distribution_type(cargo_type)
            .to_underlying(),
    ))
}

/// `ScriptCargo::GetWeight`: get the weight in tonnes for the given amount of cargo for the
/// specified type.
pub(crate) fn get_weight(cargo_type: CargoType, amount: i64) -> i64 {
    if !is_valid_cargo(cargo_type) {
        return -1;
    }

    cargo_spec_get(cargo_type)
        .weight_of_n_units(clamp_to_uint(amount))
        .cast_signed()
}

/// `ScriptCargo::IsFreight`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_is_freight(cargo_type: u8) -> u8 {
    u8::from(is_freight(CargoType::from_base(cargo_type)))
}

/// `ScriptCargo::GetTownEffect`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_town_effect(cargo_type: u8) -> TownEffect {
    get_town_effect(CargoType::from_base(cargo_type))
}

/// `ScriptCargo::GetCargoIncome`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_income(
    cargo_type: u8,
    distance: i64,
    days_in_transit: i64,
) -> i64 {
    get_cargo_income(CargoType::from_base(cargo_type), distance, days_in_transit)
}

/// `ScriptCargo::GetDistributionType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_distribution_type(
    s: &Services,
    cargo_type: u8,
) -> DistributionType {
    get_distribution_type(s, CargoType::from_base(cargo_type))
}

/// `ScriptCargo::GetWeight`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_cargo_weight(cargo_type: u8, amount: i64) -> i64 {
    get_weight(CargoType::from_base(cargo_type), amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quotient is narrowed to `int` before the clamp (`math_func.hpp`'s
    /// `Clamp(int, int, int)`): one that wraps to a negative number gives no transit time.
    #[test]
    fn the_transit_time_narrows_before_it_clamps() {
        for (days, expected) in [
            (-1, 0),
            (0, 0),
            (5, 2),
            (163_837, 65534),
            (163_838, 65535),
            (5_000_000, 65535),
            // 2^31 and 2^32 + 4 as quotients.
            (5 << 30, 0),
            ((5 << 31) + 10, 4),
        ] {
            assert_eq!(transit_periods(days), expected, "{days}");
        }
    }
}
