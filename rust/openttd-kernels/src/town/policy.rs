/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Remaining town policies over canonical owners and shared native operations.
use super::Town;
use crate::cargotype::{CargoSpec, CargoSpecRef, TownAcceptanceEffect, TownProductionEffect};
use crate::company_type::CompanyID;
use crate::economy_func::scale_by_cargo_scale;
use crate::error::{WarningLevel, show_error_message};
use crate::road_type::RoadTramType;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::{
    STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL,
    STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL_EXPLANATION,
    STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET,
    STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET_EXPLANATION,
};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::{cargo_registry, services::Services};

/// Update the maximum amount of monthly passengers and mail for a town, based on its
/// population (`UpdateTownMaxPass`).
pub(crate) fn update_town_max_pass(owner: *mut Town) {
    for (effect, shift) in [
        (TownProductionEffect::TPE_PASSENGERS, 3),
        (TownProductionEffect::TPE_MAIL, 4),
    ] {
        let town_production_cargoes = cargo_registry::town_production_cargoes(effect);
        let mut i = 0;
        while i < town_production_cargoes.len() {
            let population = unsafe { super::population(owner) };
            let production = scale_by_cargo_scale(population >> shift, true);
            if production != 0 {
                let cargo = town_production_cargoes.get(i).index();
                // GetOrCreateCargoSupplied can relocate the vector; no borrow spans scaling.
                let entry = unsafe { super::supplied_entry(owner, cargo) };
                // SAFETY: The live row just found or inserted; no insertion since.
                unsafe {
                    (*entry).history[usize::from(crate::history_type::LAST_MONTH)].production =
                        production;
                }
            }
            i += 1;
        }
    }
}
/// Get the calendar date of the earliest town-buildable road type
/// (`GetTownRoadTypeFirstIntroductionDate`).
/// Return the introduction date of the earliest road type, or `INT32_MAX` if none is available.
fn get_town_road_type_first_introduction_date() -> CalendarDate {
    let mut best = CalendarDate::from_base(i32::MAX);
    for rt in crate::road::get_mask_for_road_tram_type(RoadTramType::RTT_ROAD).iter() {
        let rti = crate::road::get_road_type_info(rt);
        // Town can't build this road type.
        if !rti.flags().test(crate::road::RoadTypeFlag::TownBuild) {
            continue;
        }
        if rti.introduction_date() >= best {
            continue;
        }
        best = rti.introduction_date();
    }
    best
}
/// Check if towns are able to build road (`CheckTownRoadTypes`).
/// Return true iff the towns are currently able to build road.
pub(crate) fn check_town_road_types() -> bool {
    let min_date = get_town_road_type_first_introduction_date();
    if min_date <= crate::timer_game_common::calendar_date() {
        return true;
    }
    if min_date < CalendarDate::from_base(i32::MAX) {
        show_error_message(
            &get_encoded_string(STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET, &[]),
            &get_encoded_string(
                STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET_EXPLANATION,
                // `StringParameter` stores the date's `int32_t` base as `uint64_t`.
                &[StringParameterData::Integer(
                    i64::from(min_date.base()).cast_unsigned(),
                )],
            ),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    } else {
        show_error_message(
            &get_encoded_string(STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL, &[]),
            &get_encoded_string(
                STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL_EXPLANATION,
                &[],
            ),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }
    false
}

/// Get the cost for removing this house (`HouseSpec::GetRemovalCost`).
/// Return the cost adjusted for inflation, etc.; `Money` multiplication saturates.
pub(crate) fn get_removal_cost(factor: u8) -> i64 {
    crate::company::price(crate::economy_type::Price::PR_CLEAR_HOUSE)
        .saturating_mul(i64::from(factor))
        >> 8
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_radius_group(
    owner: *const Town,
    s: *const Services,
    tile: u32,
) -> u8 {
    unsafe { super::get_town_radius_group(owner, TileIndex::from_base(tile), (&*s).map()) }
        .to_underlying()
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_first_cargo(effect: u8) -> *const CargoSpec {
    cargo_registry::find_first_cargo_with_town_acceptance_effect(
        TownAcceptanceEffect::from_underlying(effect),
    )
    .map_or(std::ptr::null(), CargoSpecRef::as_ptr)
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_climate_mask(landscape: u8) -> u16 {
    crate::house::get_climate_mask_for_landscape(
        crate::landscape_type::LandscapeType::from_underlying(landscape),
    )
    .base()
}

#[cfg(test)]
mod tests {
    use crate::news_func::testing::{Param, encoded, error_message, take};
    use crate::road_type::RoadType;
    use crate::table::strings::{
        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL,
        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL_EXPLANATION,
        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET,
        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET_EXPLANATION,
    };
    use crate::timer_game_calendar::CalendarDate;
    /// `CheckTownRoadTypes`: a road type introduced later shows "not yet" with the date as the
    /// detail's one parameter; none at all (`INT32_MAX`) shows "not at all" without parameters.
    #[test]
    fn check_town_road_types_shows_the_original_messages() {
        crate::type_registry::reset_types();
        let introduce = |date| {
            crate::type_registry::roadtypes(RoadType::ROADTYPE_ROAD)
                .set_introduction_date(CalendarDate::from_base(date));
        };
        take();
        // Later than any date of the test clock.
        introduce(i32::MAX - 1);
        let later = super::check_town_road_types();
        introduce(i32::MAX);
        let never = super::check_town_road_types();
        assert!(!later && !never);
        assert_eq!(
            take(),
            [
                error_message(
                    encoded(STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET.base(), &[]),
                    encoded(
                        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_YET_EXPLANATION.base(),
                        &[Param::N(0x7FFF_FFFE)]
                    ),
                    3
                ),
                error_message(
                    encoded(STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL.base(), &[]),
                    encoded(
                        STR_ERROR_NO_TOWN_ROADTYPES_AVAILABLE_AT_ALL_EXPLANATION.base(),
                        &[]
                    ),
                    3
                ),
            ]
        );
    }
}
