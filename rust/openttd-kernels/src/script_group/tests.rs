/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptGroup` where no scenario shows it: the usage of vehicles with different occupancies,
//! and the packed arguments of the group commands. Expectations are `script_group.cpp`'s and
//! those of `group_cmd.h`, `autoreplace_cmd.h` and `settings_cmd.h`.

use super::*;
use crate::company_type::CompanyID;
use crate::group::fixture::TestGroups;
use crate::script_object::test_support::COMPANY;
use crate::script_vehicle::tests::with_vehicles;
use crate::test_kit::leak;
use crate::vehicle_type::VehicleType as GameVehicleType;

/// `GetCurrentUsage` divides the wrapping `uint32_t` sum of the primary vehicles' signed
/// occupancies: a wagon of the group and a vehicle of another group do not count, and a group
/// without a primary vehicle has no usage.
#[test]
fn the_usage_is_the_mean_of_the_primary_vehicles() {
    with_vehicles(|s| {
        let shared = leak(crate::services::Services {
            vehicle_pool: crate::orders::tests::vehicle_pool(),
            ..*s.command.shared
        });
        let s = &Services {
            command: leak(crate::services::CommandServices {
                shared,
                ..*s.command
            }),
        };
        let groups = TestGroups::new();
        let [counted, negative, wagons, foreign] =
            [COMPANY, COMPANY, COMPANY, CompanyID::from_base(1)].map(|owner| {
                groups
                    .add(|g| {
                        g.owner = owner;
                        g.vehicle_type = GameVehicleType::VEH_TRAIN;
                    })
                    .index()
            });
        for (index, group, occupancy, primary) in [
            (1, counted, 10, true),
            (2, counted, 100, false),
            (3, counted, 25, true),
            (4, negative, -1, true),
            (5, negative, 0, true),
            (6, wagons, 50, false),
            (7, foreign, 50, true),
        ] {
            let v = crate::orders::tests::vehicle(index, GameVehicleType::VEH_TRAIN);
            v.set_group_id(group);
            v.set_trip_occupancy(occupancy);
            if !primary {
                v.set_subtype(0);
            }
        }

        assert_eq!(get_current_usage(s, counted), 17);
        assert_eq!(get_current_usage(s, negative), i64::from(u32::MAX / 2));
        assert_eq!(get_current_usage(s, wagons), -1);
        assert_eq!(get_current_usage(s, foreign), -1);
    });
}
