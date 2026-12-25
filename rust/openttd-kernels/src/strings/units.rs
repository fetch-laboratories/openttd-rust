/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The unit systems of `strings.cpp` and the conversions between them.

use super::format_with;
use crate::bitmath_func::gb_u64;
use crate::control_codes::{
    SCC_FORCE, SCC_HEIGHT, SCC_POWER, SCC_POWER_TO_WEIGHT, SCC_UNITS_DAYS_OR_SECONDS,
    SCC_UNITS_MONTHS_OR_MINUTES, SCC_UNITS_YEARS_OR_PERIODS, SCC_VELOCITY, SCC_VOLUME_LONG,
    SCC_VOLUME_SHORT, SCC_WEIGHT_LONG, SCC_WEIGHT_SHORT,
};
use crate::openttd::GameMode;
use crate::services::shared;
use crate::services_assert::native_assert;
use crate::settings_type::SettingAddresses;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_UNITS_DAYS, STR_UNITS_FORCE_IMPERIAL, STR_UNITS_FORCE_METRIC, STR_UNITS_FORCE_SI,
    STR_UNITS_HEIGHT_GAMEUNITS, STR_UNITS_HEIGHT_IMPERIAL, STR_UNITS_HEIGHT_METRIC,
    STR_UNITS_HEIGHT_SI, STR_UNITS_MINUTES, STR_UNITS_MONTHS, STR_UNITS_PERIODS,
    STR_UNITS_POWER_IMPERIAL, STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_IMPERIAL,
    STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_METRIC, STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_SI,
    STR_UNITS_POWER_METRIC, STR_UNITS_POWER_METRIC_TO_WEIGHT_IMPERIAL,
    STR_UNITS_POWER_METRIC_TO_WEIGHT_METRIC, STR_UNITS_POWER_METRIC_TO_WEIGHT_SI,
    STR_UNITS_POWER_SI, STR_UNITS_POWER_SI_TO_WEIGHT_IMPERIAL, STR_UNITS_POWER_SI_TO_WEIGHT_METRIC,
    STR_UNITS_POWER_SI_TO_WEIGHT_SI, STR_UNITS_SECONDS, STR_UNITS_VELOCITY_GAMEUNITS_DAY,
    STR_UNITS_VELOCITY_GAMEUNITS_SEC, STR_UNITS_VELOCITY_IMPERIAL, STR_UNITS_VELOCITY_KNOTS,
    STR_UNITS_VELOCITY_METRIC, STR_UNITS_VELOCITY_SI, STR_UNITS_VOLUME_LONG_IMPERIAL,
    STR_UNITS_VOLUME_LONG_METRIC, STR_UNITS_VOLUME_LONG_SI, STR_UNITS_VOLUME_SHORT_IMPERIAL,
    STR_UNITS_VOLUME_SHORT_METRIC, STR_UNITS_VOLUME_SHORT_SI, STR_UNITS_WEIGHT_LONG_IMPERIAL,
    STR_UNITS_WEIGHT_LONG_METRIC, STR_UNITS_WEIGHT_LONG_SI, STR_UNITS_WEIGHT_SHORT_IMPERIAL,
    STR_UNITS_WEIGHT_SHORT_METRIC, STR_UNITS_WEIGHT_SHORT_SI, STR_UNITS_YEARS,
};
use crate::timer_game_economy::using_wallclock_units;
use crate::vehicle_type::VehicleType;

/// `(int64_t)value`: truncation, and what x86-64 gives for a value outside the range, which C++
/// leaves undefined.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's cast of a double to int64_t"
)]
fn to_int64(value: f64) -> i64 {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    if (-LIMIT..LIMIT).contains(&value) {
        value as i64
    } else {
        i64::MIN
    }
}

/// `UnitConversion`: helper for unit conversion.
#[derive(Clone, Copy)]
pub(super) struct UnitConversion {
    /// Amount to multiply or divide upon conversion.
    factor: f64,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the original's conversion of an int64_t to double"
)]
impl UnitConversion {
    /// `ToDisplay`: convert value from `OpenTTD`'s internal unit into the displayed value. `round`
    /// says whether to round the value or not.
    pub(super) fn to_display(self, input: i64, round: bool) -> i64 {
        let value = input as f64 * self.factor;
        to_int64(if round { value.round() } else { value })
    }

    /// `FromDisplay`: convert the displayed value back into a value of `OpenTTD`'s internal unit,
    /// rounded, and divided by `divider`. No caller of the original turns the rounding off.
    fn internal_from_display(self, input: i64, divider: i64) -> i64 {
        to_int64((input as f64 / self.factor / divider as f64).round())
    }
}

/// `Units`: information about a specific unit system.
#[derive(Clone, Copy)]
struct Units {
    /// Conversion
    c: UnitConversion,
    /// String for the unit
    s: StringID,
    /// Number of decimal places embedded in the value. For example, 1 if the value is in tenths,
    /// and 3 if the value is in thousandths.
    decimal_places: u32,
}

/// `UnitsLong`: information about a specific unit system with a long variant.
#[derive(Clone, Copy)]
pub(super) struct UnitsLong {
    /// Conversion
    pub(super) c: UnitConversion,
    /// String for the short variant of the unit
    s: StringID,
    /// String for the long variant of the unit
    l: StringID,
    /// Number of decimal places embedded in the value. For example, 1 if the value is in tenths,
    /// and 3 if the value is in thousandths.
    decimal_places: u32,
}

/// A row of [`Units`].
const fn unit(factor: f64, s: StringID, decimal_places: u32) -> Units {
    Units {
        c: UnitConversion { factor },
        s,
        decimal_places,
    }
}

/// A row of [`UnitsLong`].
const fn unit_long(factor: f64, s: StringID, l: StringID, decimal_places: u32) -> UnitsLong {
    UnitsLong {
        c: UnitConversion { factor },
        s,
        l,
        decimal_places,
    }
}

/// `_units_velocity_calendar`: unit conversions for velocity.
const UNITS_VELOCITY_CALENDAR: [Units; 5] = [
    unit(1.0, STR_UNITS_VELOCITY_IMPERIAL, 0),
    unit(1.609_344, STR_UNITS_VELOCITY_METRIC, 0),
    unit(0.447_04, STR_UNITS_VELOCITY_SI, 0),
    unit(0.578_125, STR_UNITS_VELOCITY_GAMEUNITS_DAY, 1),
    unit(0.868_976, STR_UNITS_VELOCITY_KNOTS, 0),
];

/// `_units_velocity_realtime`: unit conversions for velocity.
const UNITS_VELOCITY_REALTIME: [Units; 5] = [
    unit(1.0, STR_UNITS_VELOCITY_IMPERIAL, 0),
    unit(1.609_344, STR_UNITS_VELOCITY_METRIC, 0),
    unit(0.447_04, STR_UNITS_VELOCITY_SI, 0),
    unit(0.289_352, STR_UNITS_VELOCITY_GAMEUNITS_SEC, 1),
    unit(0.868_976, STR_UNITS_VELOCITY_KNOTS, 0),
];

/// `_units_power`: unit conversions for power.
const UNITS_POWER: [Units; 3] = [
    unit(1.0, STR_UNITS_POWER_IMPERIAL, 0),
    unit(1.013_87, STR_UNITS_POWER_METRIC, 0),
    unit(0.745_699, STR_UNITS_POWER_SI, 0),
];

/// `_units_power_to_weight`: unit conversions for power to weight.
const UNITS_POWER_TO_WEIGHT: [Units; 9] = [
    unit(0.907_185, STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_IMPERIAL, 1),
    unit(1.0, STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_METRIC, 1),
    unit(1.0, STR_UNITS_POWER_IMPERIAL_TO_WEIGHT_SI, 1),
    unit(0.919_768, STR_UNITS_POWER_METRIC_TO_WEIGHT_IMPERIAL, 1),
    unit(1.013_87, STR_UNITS_POWER_METRIC_TO_WEIGHT_METRIC, 1),
    unit(1.013_87, STR_UNITS_POWER_METRIC_TO_WEIGHT_SI, 1),
    unit(0.676_487, STR_UNITS_POWER_SI_TO_WEIGHT_IMPERIAL, 1),
    unit(0.745_699, STR_UNITS_POWER_SI_TO_WEIGHT_METRIC, 1),
    unit(0.745_699, STR_UNITS_POWER_SI_TO_WEIGHT_SI, 1),
];

/// `_units_weight`: unit conversions for weight.
const UNITS_WEIGHT: [UnitsLong; 3] = [
    unit_long(
        1.102_311,
        STR_UNITS_WEIGHT_SHORT_IMPERIAL,
        STR_UNITS_WEIGHT_LONG_IMPERIAL,
        0,
    ),
    unit_long(
        1.0,
        STR_UNITS_WEIGHT_SHORT_METRIC,
        STR_UNITS_WEIGHT_LONG_METRIC,
        0,
    ),
    unit_long(
        1_000.0,
        STR_UNITS_WEIGHT_SHORT_SI,
        STR_UNITS_WEIGHT_LONG_SI,
        0,
    ),
];

/// `_units_volume`: unit conversions for volume.
const UNITS_VOLUME: [UnitsLong; 3] = [
    unit_long(
        264.172,
        STR_UNITS_VOLUME_SHORT_IMPERIAL,
        STR_UNITS_VOLUME_LONG_IMPERIAL,
        0,
    ),
    unit_long(
        1_000.0,
        STR_UNITS_VOLUME_SHORT_METRIC,
        STR_UNITS_VOLUME_LONG_METRIC,
        0,
    ),
    unit_long(1.0, STR_UNITS_VOLUME_SHORT_SI, STR_UNITS_VOLUME_LONG_SI, 0),
];

/// `_units_force`: unit conversions for force.
const UNITS_FORCE: [Units; 3] = [
    unit(0.224_809, STR_UNITS_FORCE_IMPERIAL, 0),
    unit(0.101_972, STR_UNITS_FORCE_METRIC, 0),
    unit(0.001, STR_UNITS_FORCE_SI, 0),
];

/// `_units_height`: unit conversions for height.
const UNITS_HEIGHT: [Units; 4] = [
    unit(3.0, STR_UNITS_HEIGHT_IMPERIAL, 0), // "Wrong" conversion factor for more nicer GUI values
    unit(1.0, STR_UNITS_HEIGHT_METRIC, 0),
    unit(1.0, STR_UNITS_HEIGHT_SI, 0),
    unit(0.02, STR_UNITS_HEIGHT_GAMEUNITS, 0),
];

/// `_units_time_days_or_seconds`: unit conversions for time in calendar days or wallclock seconds.
const UNITS_TIME_DAYS_OR_SECONDS: [Units; 2] = [
    unit(1.0, STR_UNITS_DAYS, 0),
    unit(2.0, STR_UNITS_SECONDS, 0),
];

/// `_units_time_months_or_minutes`: unit conversions for time in calendar months or wallclock minutes.
const UNITS_TIME_MONTHS_OR_MINUTES: [Units; 2] = [
    unit(1.0, STR_UNITS_MONTHS, 0),
    unit(1.0, STR_UNITS_MINUTES, 0),
];

/// `_units_time_years_or_periods`: unit conversions for time in calendar years or economic periods.
const UNITS_TIME_YEARS_OR_PERIODS: [Units; 2] = [
    unit(1.0, STR_UNITS_YEARS, 0),
    unit(1.0, STR_UNITS_PERIODS, 0),
];

/// `_units_time_years_or_minutes`: unit conversions for time in calendar years or wallclock minutes.
const UNITS_TIME_YEARS_OR_MINUTES: [Units; 2] = [
    unit(1.0, STR_UNITS_YEARS, 0),
    unit(12.0, STR_UNITS_MINUTES, 0),
];

/// The vehicle type `PackVelocity` keeps above the speed.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's GB of 8 bits, cast to VehicleType"
)]
fn packed_vehicle_type(arg: u64) -> VehicleType {
    VehicleType::from_underlying(gb_u64(arg, 56, 8) as u8)
}

/// `GetVelocityUnits`: get the correct velocity units depending on the vehicle type and whether
/// we're using real-time units.
fn get_velocity_units(r#type: VehicleType) -> Units {
    let shared = shared();
    let settings = shared.settings();
    let setting = usize::from(
        if r#type == VehicleType::VEH_SHIP || r#type == VehicleType::VEH_AIRCRAFT {
            settings.units_velocity_nautical()
        } else {
            settings.units_velocity()
        },
    );

    native_assert!(setting < UNITS_VELOCITY_CALENDAR.len());
    native_assert!(setting < UNITS_VELOCITY_REALTIME.len());

    if using_wallclock_units(shared.clock(), false) {
        return UNITS_VELOCITY_REALTIME[setting];
    }

    UNITS_VELOCITY_CALENDAR[setting]
}

/// `ConvertSpeedToDisplaySpeed`: convert the given (internal) speed to the display speed.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the int64_t result to uint"
)]
fn convert_speed_to_display_speed(speed: u32, r#type: VehicleType) -> u32 {
    /* For historical reasons we don't want to mess with the
     * conversion for speed. So, don't round it and keep the
     * original conversion factors instead of the real ones. */
    get_velocity_units(r#type)
        .c
        .to_display(i64::from(speed), false) as u32
}

/// `ConvertDisplaySpeedToSpeed`: convert the given display speed to the (internal) speed.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the int64_t result to uint"
)]
fn convert_display_speed_to_speed(speed: u32, r#type: VehicleType) -> u32 {
    get_velocity_units(r#type)
        .c
        .internal_from_display(i64::from(speed), 1) as u32
}

/// `ConvertKmhishSpeedToDisplaySpeed`: convert the given km/h-ish speed to the display speed.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the int64_t result to uint"
)]
fn convert_kmhish_speed_to_display_speed(speed: u32, r#type: VehicleType) -> u32 {
    (get_velocity_units(r#type)
        .c
        .to_display(i64::from(speed.wrapping_mul(10)), false)
        / 16) as u32
}

/// `ConvertDisplaySpeedToKmhishSpeed`: convert the given display speed to the km/h-ish speed.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the int64_t result to uint"
)]
fn convert_display_speed_to_kmhish_speed(speed: u32, r#type: VehicleType) -> u32 {
    get_velocity_units(r#type)
        .c
        .internal_from_display(i64::from(speed.wrapping_mul(16)), 10) as u32
}

/// `_units_weight[_settings_game.locale.units_weight]`.
pub(super) fn units_weight(settings: &SettingAddresses) -> UnitsLong {
    UNITS_WEIGHT[usize::from(settings.units_weight())]
}

/// `_units_volume[_settings_game.locale.units_volume]`.
pub(super) fn units_volume(settings: &SettingAddresses) -> UnitsLong {
    UNITS_VOLUME[usize::from(settings.units_volume())]
}

impl Units {
    /// `FormatString(builder, GetStringPtr(x.s), MakeParameters(x.c.ToDisplay(value),
    /// x.decimal_places))`.
    fn format(self, builder: &mut Vec<u8>, value: i64) {
        format_unit(
            builder,
            self.s,
            self.c.to_display(value, true),
            self.decimal_places,
        );
    }
}

impl UnitsLong {
    /// As [`Units::format`], with the short variant.
    fn format_short(self, builder: &mut Vec<u8>, value: i64) {
        unit(self.c.factor, self.s, self.decimal_places).format(builder, value);
    }

    /// As [`Units::format`], with the long variant.
    pub(super) fn format_long(self, builder: &mut Vec<u8>, value: i64) {
        unit(self.c.factor, self.l, self.decimal_places).format(builder, value);
    }
}

/// `FormatString(builder, GetStringPtr(string), MakeParameters(value, decimal_places))`.
fn format_unit(builder: &mut Vec<u8>, string: StringID, value: i64, decimal_places: u32) {
    format_with(
        builder,
        string,
        [
            Integer(value.cast_unsigned()),
            Integer(u64::from(decimal_places)),
        ],
        0,
    );
}

/// The codes of `FormatString` that print `arg` in a unit of the settings.
pub(super) fn format_units(builder: &mut Vec<u8>, b: u32, arg: i64) {
    let shared = shared();
    let settings = shared.settings();
    match b {
        // {FORCE}
        SCC_FORCE => {
            let setting = usize::from(settings.units_force());
            native_assert!(setting < UNITS_FORCE.len());
            UNITS_FORCE[setting].format(builder, arg);
        }

        // {HEIGHT}
        SCC_HEIGHT => {
            let setting = usize::from(settings.units_height());
            native_assert!(setting < UNITS_HEIGHT.len());
            UNITS_HEIGHT[setting].format(builder, arg);
        }

        // {POWER}
        SCC_POWER => {
            let setting = usize::from(settings.units_power());
            native_assert!(setting < UNITS_POWER.len());
            UNITS_POWER[setting].format(builder, arg);
        }

        // {POWER_TO_WEIGHT}
        SCC_POWER_TO_WEIGHT => {
            let setting =
                usize::from(settings.units_power()) * 3 + usize::from(settings.units_weight());
            native_assert!(setting < UNITS_POWER_TO_WEIGHT.len());
            UNITS_POWER_TO_WEIGHT[setting].format(builder, arg);
        }

        // {VELOCITY}
        SCC_VELOCITY => {
            let arg = arg.cast_unsigned();
            /* Unpack vehicle type from packed argument to get desired units. */
            let vt = packed_vehicle_type(arg);
            let x = get_velocity_units(vt);
            // `GB` gives a `uint`, which cuts the 56 bits.
            let speed = convert_kmhish_speed_to_display_speed(gb_u64(arg, 0, 56), vt);
            format_unit(builder, x.s, i64::from(speed), x.decimal_places);
        }

        // {VOLUME_SHORT}, {VOLUME_LONG}
        SCC_VOLUME_SHORT | SCC_VOLUME_LONG => {
            native_assert!(usize::from(settings.units_volume()) < UNITS_VOLUME.len());
            let x = units_volume(settings);
            if b == SCC_VOLUME_SHORT {
                x.format_short(builder, arg);
            } else {
                x.format_long(builder, arg);
            }
        }

        // {WEIGHT_SHORT}, {WEIGHT_LONG}
        SCC_WEIGHT_SHORT | SCC_WEIGHT_LONG => {
            native_assert!(usize::from(settings.units_weight()) < UNITS_WEIGHT.len());
            let x = units_weight(settings);
            if b == SCC_WEIGHT_SHORT {
                x.format_short(builder, arg);
            } else {
                x.format_long(builder, arg);
            }
        }

        _ => {
            let newgame = crate::session::game_mode() == GameMode::GM_MENU;
            let realtime = usize::from(using_wallclock_units(shared.clock(), newgame));
            let units = match b {
                // {UNITS_DAYS_OR_SECONDS}
                SCC_UNITS_DAYS_OR_SECONDS => UNITS_TIME_DAYS_OR_SECONDS,
                // {UNITS_MONTHS_OR_MINUTES}
                SCC_UNITS_MONTHS_OR_MINUTES => UNITS_TIME_MONTHS_OR_MINUTES,
                // {UNITS_YEARS_OR_PERIODS}
                SCC_UNITS_YEARS_OR_PERIODS => UNITS_TIME_YEARS_OR_PERIODS,
                // {UNITS_YEARS_OR_MINUTES}
                _ => UNITS_TIME_YEARS_OR_MINUTES,
            };
            units[realtime].format(builder, arg);
        }
    }
}

/// `ConvertSpeedToDisplaySpeed` for C++.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_convert_speed_to_display_speed(speed: u32, r#type: u8) -> u32 {
    convert_speed_to_display_speed(speed, VehicleType::from_underlying(r#type))
}

/// `ConvertDisplaySpeedToSpeed` for C++.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_convert_display_speed_to_speed(speed: u32, r#type: u8) -> u32 {
    convert_display_speed_to_speed(speed, VehicleType::from_underlying(r#type))
}

/// `ConvertKmhishSpeedToDisplaySpeed` for C++.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_convert_kmhish_speed_to_display_speed(
    speed: u32,
    r#type: u8,
) -> u32 {
    convert_kmhish_speed_to_display_speed(speed, VehicleType::from_underlying(r#type))
}

/// `ConvertDisplaySpeedToKmhishSpeed` for C++.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_convert_display_speed_to_kmhish_speed(
    speed: u32,
    r#type: u8,
) -> u32 {
    convert_display_speed_to_kmhish_speed(speed, VehicleType::from_underlying(r#type))
}
