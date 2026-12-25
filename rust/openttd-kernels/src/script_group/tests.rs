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
use crate::script_object::{packed, planned};
use crate::script_vehicle::tests::with_vehicles;
use crate::settings_type::SettingAddresses;
use crate::test_kit::leak;
use crate::vehicle_type::VehicleType as GameVehicleType;
use crate::vehiclelist::VehicleListType;

/// `GetCurrentUsage` divides the wrapping `uint32_t` sum of the primary vehicles' signed
/// occupancies: a wagon of the group and a vehicle of another group do not count, and a group
/// without a primary vehicle has no usage.
#[test]
fn the_usage_is_the_mean_of_the_primary_vehicles() {
    with_vehicles(&SettingAddresses::NULL, |s| {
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

/// Each command's arguments pack in the order of its `CMD_*` parameters and in the size its plan
/// counts on.
#[test]
fn the_group_commands_pack_their_parameters_in_order() {
    let group_id = GroupID::from_base(0x0102);
    let parent = GroupID::from_base(0x0304);
    assert_eq!(
        packed(&CmdCreateGroup {
            vt: GameVehicleType::VEH_SHIP,
            parent_group: parent,
        }),
        [2, 4, 3]
    );
    assert_eq!(packed(&CmdDeleteGroup { group_id }), [2, 1]);
    assert_eq!(
        planned(&CmdAlterGroup {
            mode: AlterGroupMode::SetParent,
            group_id,
            parent_id: parent,
            text: b"ab",
        }),
        [1, 2, 1, 4, 3, b'a', b'b', 0]
    );
    // The longest name moves the arguments to the plan's spill vector, all of them.
    let long = planned(&CmdAlterGroup {
        mode: AlterGroupMode::Rename,
        group_id,
        parent_id: parent,
        text: &[b'n'; MAX_LENGTH_GROUP_NAME_CHARS - 1],
    });
    assert_eq!(long.len(), 5 + MAX_LENGTH_GROUP_NAME_CHARS);
    assert_eq!(long[..6], [0, 2, 1, 4, 3, b'n']);
    assert_eq!(
        packed(&CmdAddVehicleGroup {
            group_id,
            veh_id: VehicleID::from_base(0x0001_0203),
            add_shared: true,
            vli: VehicleListIdentifier {
                r#type: VehicleListType::VL_DEPOT_LIST,
                vtype: GameVehicleType::VEH_SHIP,
                company: CompanyID::from_base(9),
                index: 11,
            },
        }),
        [2, 1, 3, 2, 1, 0, 1, 3, 2, 9, 11, 0, 0, 0]
    );
    assert_eq!(
        packed(&CmdSetGroupFlag {
            group_id,
            flag: GroupFlag::ReplaceWagonRemoval,
            value: true,
            recursive: false,
        }),
        [2, 1, 1, 1, 0]
    );
    assert_eq!(
        packed(&CmdSetGroupLivery {
            group_id,
            primary: true,
            colour: GameColours::COLOUR_WHITE,
        }),
        [2, 1, 1, 15]
    );
    assert_eq!(
        packed(&CmdSetAutoReplace {
            id_g: group_id,
            old_engine_type: EngineID::from_base(0x0506),
            new_engine_type: EngineID::from_base(0x0708),
            when_old: true,
        }),
        [2, 1, 6, 5, 8, 7, 1]
    );
    assert_eq!(
        planned(&CmdChangeCompanySetting {
            name: &b"ab"[..],
            value: -2,
        }),
        [b'a', b'b', 0, 0xFE, 0xFF, 0xFF, 0xFF]
    );
}
