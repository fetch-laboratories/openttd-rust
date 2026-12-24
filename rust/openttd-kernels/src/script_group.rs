/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to put vehicles into groups (`script_group.cpp`): the group queries and the
//! preconditions of the command wrappers.
//!
//! Each entry resolves its group once, through [`get_valid_group`]: the original's repeated
//! `IsValidGroup` calls have no write between them. A group a lookup returns is live, and the
//! caller holds the game-state mutex.
//!
//! The script's own company (`ScriptObject::GetCompany`) decides every body here, never
//! `_current_company`.

use crate::autoreplace_func::engine_replacement_for_company;
use crate::company::CompanyRef;
use crate::engine_type::EngineID;
use crate::fleet::transactions::CmdSetAutoReplace;
use crate::fleet::{
    CmdAddVehicleGroup, CmdAlterGroup, CmdCreateGroup, CmdDeleteGroup, CmdSetGroupFlag,
    CmdSetGroupLivery, get_group_num_engines, get_group_num_vehicle,
};
use crate::gfx_type::Colours as GameColours;
use crate::group::{GroupFlag, GroupRef};
use crate::group_cmd::AlterGroupMode;
use crate::group_type::{GroupID, MAX_LENGTH_GROUP_NAME_CHARS};
use crate::livery::{Livery, LiveryFlag};
use crate::overflowsafe_type::add_i64;
use crate::raw_field::read_field;
use crate::script_company::Colours;
use crate::script_engine;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
    enforce_precondition_custom_error, enforce_precondition_encoded_text,
};
use crate::script_host::{self, Services};
use crate::script_object::{COMMAND_PLAN_CAPACITY, CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::script_vehicle::{VehicleType, game_vehicle_type, is_primary_vehicle};
use crate::services::ByteSpan;
use crate::settings_table::CmdChangeCompanySetting;
use crate::signs_cmd::utf8_string_length;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleID;
use crate::vehiclelist::VehicleListIdentifier;

/// `ScriptGroup::GROUP_ALL`: all vehicles are in this group.
const GROUP_ALL: GroupID = GroupID::ALL_GROUP;
/// `ScriptGroup::GROUP_DEFAULT`: vehicles not put in any other group are in this one.
const GROUP_DEFAULT: GroupID = GroupID::DEFAULT_GROUP;

/// `ScriptGroup::IsValidGroup`: the group when it is valid, for the queries that read it. No
/// group belongs to a deity, which gets none without an error.
fn get_valid_group(shared: &crate::services::Services, group_id: GroupID) -> Option<GroupRef> {
    if !enforce_deity_or_company_mode_valid(shared) {
        return None;
    }
    GroupRef::get_if_valid(group_id).filter(|g| g.owner() == script_host::get_company())
}

/// `ScriptGroup::IsValidGroup`: checks whether the given group is valid.
pub(crate) fn is_valid_group(shared: &crate::services::Services, group_id: GroupID) -> bool {
    get_valid_group(shared, group_id).is_some()
}

/// `IsValidGroup(group_id) || group_id == GROUP_DEFAULT || group_id == GROUP_ALL`.
fn is_group_or_special(s: &Services, group_id: GroupID) -> bool {
    is_valid_group(s.command.shared, group_id) || group_id == GROUP_DEFAULT || group_id == GROUP_ALL
}

/// `ScriptGroup::CreateGroup`: create a new group. The parent is the command's to check.
pub(crate) fn create_group(
    s: &Services,
    vehicle_type: VehicleType,
    parent_group_id: GroupID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }

    plan.write_with_callback(&CmdCreateGroup {
        vt: game_vehicle_type(vehicle_type),
        parent_group: parent_group_id,
    });
    true
}

/// `ScriptGroup::DeleteGroup`: delete the given group. When the deletion succeeds all vehicles
/// in the given group will move to the `GROUP_DEFAULT`.
pub(crate) fn delete_group(s: &Services, group_id: GroupID, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_group(s.command.shared, group_id)) {
        return false;
    }

    plan.write(&CmdDeleteGroup { group_id });
    true
}

/// `ScriptGroup::GetVehicleType`: get the vehicle type of a group.
pub(crate) fn get_vehicle_type(s: &Services, group_id: GroupID) -> VehicleType {
    get_valid_group(s.command.shared, group_id).map_or(VehicleType::VT_INVALID, vehicle_type_of)
}

/// `(ScriptVehicle::VehicleType)g->vehicle_type`.
fn vehicle_type_of(g: GroupRef) -> VehicleType {
    VehicleType::from_underlying(u32::from(g.vehicle_type().to_underlying()))
}

/// `ScriptGroup::SetName`: set the name of a group.
pub(crate) fn set_name(
    s: &Services,
    group_id: GroupID,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_company_mode_valid(s.command.shared) {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_group(s.command.shared, group_id)) {
        return Ok(false);
    }
    if !enforce_precondition(!name.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_encoded_text(&text) {
        return Ok(false);
    }
    if !enforce_precondition_custom_error(
        utf8_string_length(s.command.shared, ByteSpan::of(&text)) < MAX_LENGTH_GROUP_NAME_CHARS,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(false);
    }

    plan.write(&CmdAlterGroup {
        mode: AlterGroupMode::Rename,
        group_id,
        parent_id: GroupID::Invalid,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `ScriptGroup::SetParent`: set parent group of a group.
pub(crate) fn set_parent(
    s: &Services,
    group_id: GroupID,
    parent_group_id: GroupID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_group(s.command.shared, group_id)) {
        return false;
    }
    if !enforce_precondition(is_valid_group(s.command.shared, parent_group_id)) {
        return false;
    }

    plan.write(&CmdAlterGroup {
        mode: AlterGroupMode::SetParent,
        group_id,
        parent_id: parent_group_id,
        text: &[],
    });
    true
}

/// `EnforcePrecondition(..., IsValidGroup(group_id))` of a query: the group, or a failed
/// precondition.
fn enforce_valid_group(s: &Services, group_id: GroupID) -> Option<GroupRef> {
    let g = get_valid_group(s.command.shared, group_id);
    enforce_precondition(g.is_some());
    g
}

/// `ScriptGroup::GetParent`: get parent group of a group.
pub(crate) fn get_parent(s: &Services, group_id: GroupID) -> GroupID {
    enforce_valid_group(s, group_id).map_or(GroupID::Invalid, GroupRef::parent)
}

/// `ScriptGroup::EnableAutoReplaceProtection`: enable or disable autoreplace protected. If the
/// protection is enabled, global autoreplace won't affect vehicles in this group.
pub(crate) fn enable_auto_replace_protection(
    s: &Services,
    group_id: GroupID,
    enable: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_group(s.command.shared, group_id)) {
        return false;
    }

    plan.write(&CmdSetGroupFlag {
        group_id,
        flag: GroupFlag::ReplaceProtection,
        value: enable,
        recursive: false,
    });
    true
}

/// `ScriptGroup::GetAutoReplaceProtection`: get the autoreplace protection status.
pub(crate) fn get_auto_replace_protection(s: &Services, group_id: GroupID) -> bool {
    get_valid_group(s.command.shared, group_id)
        .is_some_and(|g| g.flags().test(GroupFlag::ReplaceProtection))
}

/// `ScriptGroup::GetNumEngines`: get the number of engines in a given group.
pub(crate) fn get_num_engines(s: &Services, group_id: GroupID, engine_id: EngineID) -> i64 {
    if !enforce_company_mode_valid(s.command.shared) {
        return -1;
    }
    if !script_engine::is_valid_engine(s, engine_id) {
        return -1;
    }
    match get_valid_group(s.command.shared, group_id) {
        None if group_id != GROUP_DEFAULT && group_id != GROUP_ALL => return -1,
        Some(g) if script_engine::get_vehicle_type(s, engine_id) != vehicle_type_of(g) => {
            return -1;
        }
        _ => {}
    }

    i64::from(get_group_num_engines(
        script_host::company_services(s).identity.groups,
        script_host::get_company(),
        group_id,
        engine_id,
    ))
}

/// `ScriptGroup::GetNumVehicles`: get the total number of vehicles in a given group and its
/// sub-groups. A valid group's own type counts, not the argument.
pub(crate) fn get_num_vehicles(s: &Services, group_id: GroupID, vehicle_type: VehicleType) -> i64 {
    if !enforce_company_mode_valid(s.command.shared) {
        return -1;
    }
    let r#type = match get_valid_group(s.command.shared, group_id) {
        Some(g) => g.vehicle_type(),
        None if group_id != GROUP_DEFAULT && group_id != GROUP_ALL => return -1,
        // `VT_RAIL` is the unsigned enumeration's zero, so only the upper bound can fail.
        None if vehicle_type.to_underlying() > VehicleType::VT_AIR.to_underlying() => return -1,
        None => game_vehicle_type(vehicle_type),
    };

    i64::from(get_group_num_vehicle(
        script_host::company_services(s).identity.groups,
        script_host::get_company(),
        group_id,
        r#type,
    ))
}

/// `ScriptGroup::MoveVehicle`: move a vehicle to a group.
pub(crate) fn move_vehicle(
    s: &Services,
    group_id: GroupID,
    vehicle_id: VehicleID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(
        is_valid_group(s.command.shared, group_id) || group_id == GROUP_DEFAULT,
    ) {
        return false;
    }
    if !enforce_precondition(is_primary_vehicle(s, vehicle_id)) {
        return false;
    }

    plan.write(&CmdAddVehicleGroup {
        group_id,
        veh_id: vehicle_id,
        add_shared: false,
        vli: VehicleListIdentifier::default(),
    });
    true
}

/// `Company::Get(ScriptObject::GetCompany())`, whose company the mode check found.
fn own_company(s: &Services) -> CompanyRef {
    CompanyRef::get(s.command.shared, script_host::get_company())
}

/// What [`enable_wagon_removal`] leaves its native wrapper to do.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WagonRemovalPlan(u8);
impl WagonRemovalPlan {
    /// The company mode is not valid: the body set the error.
    pub const REFUSED: Self = Self(0);
    /// `CMD_CHANGE_COMPANY_SETTING`.
    pub const CHANGE_SETTING: Self = Self(1);
    /// The setting has the value already: true without a command.
    pub const NOTHING_TO_DO: Self = Self(2);
}

/// `ScriptGroup::EnableWagonRemoval`: enable or disable the removal of wagons when a (part of
/// a) vehicle is (auto)replaced with a longer variant (longer wagons or longer engines).
pub(crate) fn enable_wagon_removal(
    s: &Services,
    enable_removal: bool,
    plan: &mut CommandPlan,
) -> WagonRemovalPlan {
    const NAME: &[u8] = b"company.renew_keep_length";
    /* The native wrapper decodes the plan's inline bytes alone: the name, its terminator and
     * the value fit there. */
    const { assert!(NAME.len() + 1 + size_of::<i32>() <= COMMAND_PLAN_CAPACITY) };

    if !enforce_company_mode_valid(s.command.shared) {
        return WagonRemovalPlan::REFUSED;
    }
    if has_wagon_removal(s) == enable_removal {
        return WagonRemovalPlan::NOTHING_TO_DO;
    }

    plan.write(&CmdChangeCompanySetting {
        name: NAME,
        value: i32::from(enable_removal),
    });
    WagonRemovalPlan::CHANGE_SETTING
}

/// `ScriptGroup::HasWagonRemoval`: get the current status of wagon removal.
pub(crate) fn has_wagon_removal(s: &Services) -> bool {
    enforce_company_mode_valid(s.command.shared) && own_company(s).renew_keep_length()
}

/// `ScriptGroup::SetAutoReplace`: start replacing all vehicles with a specified engine with
/// another engine.
pub(crate) fn set_auto_replace(
    s: &Services,
    group_id: GroupID,
    engine_id_old: EngineID,
    engine_id_new: EngineID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_group_or_special(s, group_id)) {
        return false;
    }
    if !enforce_precondition(script_engine::is_buildable(s, engine_id_new)) {
        return false;
    }

    plan.write(&CmdSetAutoReplace {
        id_g: group_id,
        old_engine_type: engine_id_old,
        new_engine_type: engine_id_new,
        when_old: false,
    });
    true
}

/// `ScriptGroup::GetEngineReplacement`: get the `EngineID` the given `EngineID` is replaced
/// with.
pub(crate) fn get_engine_replacement(
    s: &Services,
    group_id: GroupID,
    engine_id: EngineID,
) -> EngineID {
    if !enforce_company_mode_valid(s.command.shared) {
        return EngineID::Invalid;
    }
    if !is_group_or_special(s, group_id) {
        return EngineID::Invalid;
    }

    engine_replacement_for_company(own_company(s), engine_id, group_id, None)
}

/// `ScriptGroup::StopAutoReplace`: stop replacing a certain engine in the specified group.
pub(crate) fn stop_auto_replace(
    s: &Services,
    group_id: GroupID,
    engine_id: EngineID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_group_or_special(s, group_id)) {
        return false;
    }

    plan.write(&CmdSetAutoReplace {
        id_g: group_id,
        old_engine_type: engine_id,
        new_engine_type: EngineID::Invalid,
        when_old: false,
    });
    true
}

/// The primary vehicles of the group itself, without its sub-groups, in pool order.
fn primary_vehicles(s: &Services, group_id: GroupID) -> impl Iterator<Item = VehicleRef> + '_ {
    crate::vehicle_base::vehicles(s.command.shared)
        .filter(move |v| v.group_id() == group_id && v.is_primary_vehicle())
}

/// `ScriptGroup::GetProfitThisYear`: get the current profit of a group.
pub(crate) fn get_profit_this_year(s: &Services, group_id: GroupID) -> i64 {
    if !is_valid_group(s.command.shared, group_id) {
        return -1;
    }

    let mut profit = 0;
    for v in primary_vehicles(s, group_id) {
        add_i64(&mut profit, v.get_display_profit_this_year());
    }

    profit
}

/// `ScriptGroup::GetProfitLastYear`: get the profit of last year of a group.
pub(crate) fn get_profit_last_year(s: &Services, group_id: GroupID) -> i64 {
    get_valid_group(s.command.shared, group_id).map_or(-1, |g| g.statistics().profit_last_year())
}

/// `ScriptGroup::GetCurrentUsage`: get the current vehicle usage of a group.
#[expect(
    clippy::cast_sign_loss,
    reason = "`occupancy += v->trip_occupancy` converts the int8_t to the sum's uint32_t"
)]
pub(crate) fn get_current_usage(s: &Services, group_id: GroupID) -> i64 {
    if !is_valid_group(s.command.shared, group_id) {
        return -1;
    }

    let mut occupancy = 0_u32;
    let mut vehicle_count = 0_u32;

    for v in primary_vehicles(s, group_id) {
        occupancy = occupancy.wrapping_add(v.trip_occupancy() as u32);
        vehicle_count += 1;
    }

    if vehicle_count == 0 {
        return -1;
    }

    i64::from(occupancy / vehicle_count)
}

/// `ScriptGroup::SetPrimaryColour` with `primary`, `ScriptGroup::SetSecondaryColour` without:
/// set a colour of the vehicles in the group.
fn set_colour(
    s: &Services,
    group_id: GroupID,
    primary: bool,
    colour: Colours,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_group(s.command.shared, group_id)) {
        return false;
    }

    plan.write(&CmdSetGroupLivery {
        group_id,
        primary,
        colour: colour.game_colours(),
    });
    true
}

/// `colour` of the group's livery when its flag is `in_use`, or `COLOUR_INVALID`.
#[expect(unsafe_code, reason = "field-sized loads of the live group's livery")]
fn livery_colour(
    s: &Services,
    group_id: GroupID,
    in_use: LiveryFlag,
    colour: impl FnOnce(*const Livery) -> GameColours,
) -> Colours {
    enforce_valid_group(s, group_id)
        .map(|g| g.livery().cast_const())
        .filter(|&livery| read_field!(livery, in_use).test(in_use))
        .map_or(Colours::COLOUR_INVALID, |livery| {
            Colours::from_game(colour(livery))
        })
}

/// `ScriptGroup::GetPrimaryColour`: get primary colour of a group.
#[expect(unsafe_code, reason = "a field-sized load of the live group's livery")]
pub(crate) fn get_primary_colour(s: &Services, group_id: GroupID) -> Colours {
    livery_colour(s, group_id, LiveryFlag::Primary, |livery| {
        read_field!(livery, colour1)
    })
}

/// `ScriptGroup::GetSecondaryColour`: get secondary colour of a group.
#[expect(unsafe_code, reason = "a field-sized load of the live group's livery")]
pub(crate) fn get_secondary_colour(s: &Services, group_id: GroupID) -> Colours {
    livery_colour(s, group_id, LiveryFlag::Secondary, |livery| {
        read_field!(livery, colour2)
    })
}

/// [`is_valid_group`] for the native `ScriptGroup::IsValidGroup` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_is_valid_group(s: &Services, group_id: u16) -> u8 {
    u8::from(is_valid_group(
        s.command.shared,
        GroupID::from_base(group_id),
    ))
}

/// `ScriptGroup::CreateGroup`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_create(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_type: VehicleType,
    parent_group_id: u16,
) -> u8 {
    u8::from(create_group(
        s,
        vehicle_type,
        GroupID::from_base(parent_group_id),
        plan,
    ))
}

/// `ScriptGroup::DeleteGroup`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_delete(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
) -> u8 {
    u8::from(delete_group(s, GroupID::from_base(group_id), plan))
}

/// `ScriptGroup::GetVehicleType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_vehicle_type(
    s: &Services,
    group_id: u16,
) -> VehicleType {
    get_vehicle_type(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::SetName`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_set_name(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    name: &TextInput,
) -> u8 {
    let result = set_name(s, GroupID::from_base(group_id), name, plan);
    plan.status(result).base()
}

/// `ScriptGroup::SetParent`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_set_parent(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    parent_group_id: u16,
) -> u8 {
    u8::from(set_parent(
        s,
        GroupID::from_base(group_id),
        GroupID::from_base(parent_group_id),
        plan,
    ))
}

/// `ScriptGroup::GetParent`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_parent(s: &Services, group_id: u16) -> u16 {
    get_parent(s, GroupID::from_base(group_id)).base()
}

/// `ScriptGroup::EnableAutoReplaceProtection`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_enable_auto_replace_protection(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    enable: bool,
) -> u8 {
    u8::from(enable_auto_replace_protection(
        s,
        GroupID::from_base(group_id),
        enable,
        plan,
    ))
}

/// `ScriptGroup::GetAutoReplaceProtection`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_auto_replace_protection(
    s: &Services,
    group_id: u16,
) -> u8 {
    u8::from(get_auto_replace_protection(s, GroupID::from_base(group_id)))
}

/// `ScriptGroup::GetNumEngines`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_num_engines(
    s: &Services,
    group_id: u16,
    engine_id: u16,
) -> i64 {
    get_num_engines(
        s,
        GroupID::from_base(group_id),
        EngineID::from_base(engine_id),
    )
}

/// `ScriptGroup::GetNumVehicles`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_num_vehicles(
    s: &Services,
    group_id: u16,
    vehicle_type: VehicleType,
) -> i64 {
    get_num_vehicles(s, GroupID::from_base(group_id), vehicle_type)
}

/// `ScriptGroup::MoveVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_move_vehicle(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    vehicle_id: u32,
) -> u8 {
    u8::from(move_vehicle(
        s,
        GroupID::from_base(group_id),
        VehicleID::from_base(vehicle_id),
        plan,
    ))
}

/// `ScriptGroup::EnableWagonRemoval`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_enable_wagon_removal(
    plan: &mut CommandPlan,
    s: &Services,
    enable: bool,
) -> u8 {
    enable_wagon_removal(s, enable, plan).0
}

/// `ScriptGroup::HasWagonRemoval`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_has_wagon_removal(s: &Services) -> u8 {
    u8::from(has_wagon_removal(s))
}

/// `ScriptGroup::SetAutoReplace`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_set_auto_replace(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    engine_id_old: u16,
    engine_id_new: u16,
) -> u8 {
    u8::from(set_auto_replace(
        s,
        GroupID::from_base(group_id),
        EngineID::from_base(engine_id_old),
        EngineID::from_base(engine_id_new),
        plan,
    ))
}

/// `ScriptGroup::GetEngineReplacement`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_engine_replacement(
    s: &Services,
    group_id: u16,
    engine_id: u16,
) -> u16 {
    get_engine_replacement(
        s,
        GroupID::from_base(group_id),
        EngineID::from_base(engine_id),
    )
    .base()
}

/// `ScriptGroup::StopAutoReplace`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_stop_auto_replace(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    engine_id: u16,
) -> u8 {
    u8::from(stop_auto_replace(
        s,
        GroupID::from_base(group_id),
        EngineID::from_base(engine_id),
        plan,
    ))
}

/// `ScriptGroup::GetProfitThisYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_profit_this_year(s: &Services, group_id: u16) -> i64 {
    get_profit_this_year(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::GetProfitLastYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_profit_last_year(s: &Services, group_id: u16) -> i64 {
    get_profit_last_year(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::GetCurrentUsage`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_current_usage(s: &Services, group_id: u16) -> i64 {
    get_current_usage(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::GetPrimaryColour`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_primary_colour(s: &Services, group_id: u16) -> Colours {
    get_primary_colour(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::GetSecondaryColour`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_secondary_colour(
    s: &Services,
    group_id: u16,
) -> Colours {
    get_secondary_colour(s, GroupID::from_base(group_id))
}

/// `ScriptGroup::SetPrimaryColour`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_set_primary_colour(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    colour: Colours,
) -> u8 {
    u8::from(set_colour(
        s,
        GroupID::from_base(group_id),
        true,
        colour,
        plan,
    ))
}

/// `ScriptGroup::SetSecondaryColour`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_set_secondary_colour(
    plan: &mut CommandPlan,
    s: &Services,
    group_id: u16,
    colour: Colours,
) -> u8 {
    u8::from(set_colour(
        s,
        GroupID::from_base(group_id),
        false,
        colour,
        plan,
    ))
}

#[cfg(test)]
mod tests;
