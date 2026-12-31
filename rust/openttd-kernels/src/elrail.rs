/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Electrified rail (`elrail_func.h`) and the `disable_elrails` setting of `elrail.cpp`, whose
//! drawing of the wires and pylons is [`draw`]'s.
//!
//! The setting's entries run under the game-state mutex over live engines, trains and companies, and
//! allocate or delete none.

pub(crate) mod draw;

use crate::company::CompanyRef;
use crate::engine_capabilities::iterate_type;
use crate::rail::{RailTypeFlag, get_company_rail_types, get_rail_type_info};
use crate::rail_type::{RailType, RailTypes};
use crate::session::Services;
use crate::settings_type::settings_game;
use crate::train::{CCF_TRACK, Handle, VehicleRailFlag, consist_changed};
use crate::transparency::{TransparencyOption, is_invisibility_set};
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::vehicles_of;
use crate::vehicle_type::VehicleType;

/// `HasRailCatenary`: test if a rail type has catenary.
pub(crate) fn has_rail_catenary(rt: RailType) -> bool {
    get_rail_type_info(rt).flags().test(RailTypeFlag::Catenary)
}

/// `HasRailCatenaryDrawn`: test if we should draw rail catenary.
pub(crate) fn has_rail_catenary_drawn(rt: RailType) -> bool {
    has_rail_catenary(rt)
        && !is_invisibility_set(TransparencyOption::TO_CATENARY)
        && !settings_game().vehicle.disable_elrails.get()
}

/// `SettingsDisableElrail`: the `disable_elrails` setting's callback.
#[expect(unsafe_code, reason = "the process-lifetime scheduler table C++ binds")]
pub(crate) fn settings_disable_elrail(s: &Services, new_value: i32) {
    let disable = new_value != 0;
    // SAFETY: The tables of a calendar day name the process-lifetime scheduler table.
    let scheduler = unsafe { &*(s.vehicle_calendar_tables)().scheduler };
    update_disable_elrail_setting_state(s, scheduler, disable, true);
}

/// `UpdateDisableElrailSettingState`.
pub(crate) fn update_disable_elrail_setting_state(
    s: &Services,
    scheduler: &SchedulerServices,
    disable: bool,
    update_vehicles: bool,
) {
    let shared = s.shared();
    let trains = || vehicles_of(shared, Some(VehicleType::VEH_TRAIN)).map(Handle::from_vehicle);

    /* walk through all train engines */
    for e in iterate_type(s.engines().capabilities, VehicleType::VEH_TRAIN) {
        let rv_info = e.rail_veh_info();
        /* update railtype of engines intended to use elrail */
        let intended = rv_info.intended_railtypes();
        if intended.test(RailType::RAILTYPE_ELECTRIC) {
            rv_info.set_railtypes(
                rv_info
                    .railtypes()
                    .set(RailType::RAILTYPE_ELECTRIC, !disable)
                    .set(
                        RailType::RAILTYPE_RAIL,
                        disable || intended.test(RailType::RAILTYPE_RAIL),
                    ),
            );
        }
    }

    /* when disabling elrails, make sure that all existing trains can run on
     *  normal rail too */
    if disable {
        for t in trains() {
            if t.railtypes().test(RailType::RAILTYPE_ELECTRIC) {
                /* this railroad vehicle is now compatible only with elrail,
                 *  so add there also normal rail compatibility */
                let rail = RailTypes::from_element(RailType::RAILTYPE_RAIL);
                t.set_compatible_railtypes(t.compatible_railtypes().with(rail));
                t.set_railtypes(
                    t.railtypes()
                        .set(RailType::RAILTYPE_ELECTRIC, false)
                        .with(rail),
                );
                t.set_flags(t.flags().set(VehicleRailFlag::AllowedOnNormalRail));
            }
        }
    }

    /* Fix the total power and acceleration for trains */
    if update_vehicles {
        for t in trains() {
            /* power and acceleration is cached only for front engines */
            if t.is_front_engine() {
                consist_changed(scheduler.train(), shared, t, CCF_TRACK);
            }
        }
    }

    let types = crate::type_availability::services(shared);
    for c in CompanyRef::iterate(shared) {
        c.set_avail_railtypes(get_company_rail_types(types, c.index(), true));
    }

    /* This resets the _last_built_railtype, which will be invalid for electric
     * rails. It may have unintended consequences if that function is ever
     * extended, though. */
    crate::window::installed::reinit_gui_after_toggle_elrail(disable);
}

#[cfg(test)]
mod tests;
