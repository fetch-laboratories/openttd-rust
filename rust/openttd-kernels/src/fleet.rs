/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `group_cmd.cpp` and `autoreplace.cpp`: the group commands, the group statistics and the
//! engine renewal lists, with the record of the C++ shell `EngineRenew`. The groups and the
//! statistics are the records of `group.rs`, under its contract.
//!
//! Lifetime contract: every renewal record a handle names is a live allocation of the
//! serialized game state, and every service table lives for the process. C++ reads a renewal in
//! place, so Rust reads and writes its fields one at a time and holds no reference into it
//! across a call. A handle stays valid until its record is deleted; no body uses one after the
//! deletion.

use crate::autoreplace_base::EngineRenewID;
use crate::command_func::cmd_error;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::debug::debug;
use crate::engine_type::EngineID;
use crate::gfx_type::Colours;
use crate::group::{
    GroupFlag, GroupRef, GroupStatistics, GroupStatisticsRef, is_all_group_id, is_default_group_id,
};
use crate::group_cmd::AlterGroupMode;
use crate::group_type::{GroupID, MAX_LENGTH_GROUP_NAME_CHARS};
use crate::livery::{Livery, LiveryFlag, LiveryFlags, LiveryScheme};
use crate::raw_field::{read_field, write_field};
use crate::services::{CommandCost, Cost};
use crate::services_assert::native_assert;
use crate::sprites::PAL_NONE;
use crate::table::strings::STR_ERROR_GROUP_CAN_T_SET_PARENT_RECURSION;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::is_ground_vehicle;
use crate::vehicle_func::{VEHICLE_PROFIT_MIN_AGE, is_company_buildable_vehicle_type};
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data, set_window_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::ptr::NonNull;

pub(crate) mod pending;
#[cfg(test)]
mod tests;
pub(crate) mod transactions;

crate::abi::shared_records! {
    fn abi_record;
    /// The Rust owner of an `EngineRenew`; the company owns the list head independently.
    #[derive(Clone, Copy)]
    "FleetRenewFields" ["fleet"] => pub struct Renew {
        /// The native shell, which binds this record.
        pub shell: *mut OpenTTDEngineRenew => "EngineRenew *",
        /// `EngineRenew::index`, written once by the shell's constructor.
        pub index: EngineRenewID => "EngineRenewID",
        pub from: u16 => "EngineID",
        pub to: u16 => "EngineID",
        /// The next renewal of the company's list, or null; between `ERNW`'s load and its
        /// `FixPointers` it holds the saved reference number.
        pub next: EngineRenewList => "FleetRenewFields *",
        pub group_id: u16 => "GroupID",
        pub replace_when_old: bool,
    }
}

impl Default for Renew {
    /// The original's member initialisers, with no shell and the invalid index.
    fn default() -> Self {
        Self {
            shell: std::ptr::null_mut(),
            index: EngineRenewID::Invalid,
            from: EngineID::Invalid.base(),
            to: EngineID::Invalid.base(),
            next: std::ptr::null_mut(),
            group_id: GroupID::Invalid.base(),
            replace_when_old: false,
        }
    }
}

/// The C++ `EngineRenew` shell, opaque to Rust.
#[repr(C)]
pub struct OpenTTDEngineRenew {
    _opaque: [u8; 0],
}

/// `EngineRenewList`: the renewal at the head of a renewal list, or null.
pub type EngineRenewList = *mut Renew;

/// A live `EngineRenew *`, as its record.
#[derive(Clone, Copy)]
pub(crate) struct EngineRenewRef(NonNull<Renew>);

impl EngineRenewRef {
    /// The renewal a list link names, or `None` for null.
    pub(crate) fn of(renew: EngineRenewList) -> Option<Self> {
        NonNull::new(renew).map(Self)
    }
    /// The renewal's record.
    pub(crate) const fn as_ptr(self) -> *mut Renew {
        self.0.as_ptr()
    }
    /// The renewal's native shell.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    fn shell(self) -> *mut OpenTTDEngineRenew {
        read_field!(self.as_ptr(), shell)
    }
    /// `EngineRenew::index`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn index(self) -> EngineRenewID {
        read_field!(self.as_ptr(), index)
    }
    /// `EngineRenew::from`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn from(self) -> EngineID {
        EngineID::from_base(read_field!(self.as_ptr(), from))
    }
    /// Store `EngineRenew::from`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    fn set_from(self, from: EngineID) {
        write_field!(self.as_ptr(), from, from.base());
    }
    /// `EngineRenew::to`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn to(self) -> EngineID {
        EngineID::from_base(read_field!(self.as_ptr(), to))
    }
    /// Store `EngineRenew::to`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    fn set_to(self, to: EngineID) {
        write_field!(self.as_ptr(), to, to.base());
    }
    /// `EngineRenew::next`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn next(self) -> EngineRenewList {
        read_field!(self.as_ptr(), next)
    }
    /// Store `EngineRenew::next`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    fn set_next(self, next: EngineRenewList) {
        write_field!(self.as_ptr(), next, next);
    }
    /// `EngineRenew::group_id`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn group_id(self) -> GroupID {
        GroupID::from_base(read_field!(self.as_ptr(), group_id))
    }
    /// Store `EngineRenew::group_id`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn set_group_id(self, group_id: GroupID) {
        write_field!(self.as_ptr(), group_id, group_id.base());
    }
    /// `EngineRenew::replace_when_old`: do replacement only when vehicle is old.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    pub(crate) fn replace_when_old(self) -> bool {
        read_field!(self.as_ptr(), replace_when_old)
    }
    /// Store `EngineRenew::replace_when_old`.
    #[expect(unsafe_code, reason = "field-sized access to a live renewal owner")]
    fn set_replace_when_old(self, value: bool) {
        write_field!(self.as_ptr(), replace_when_old, value);
    }
}

/// The group table: the pool operations of `Group` and `EngineRenew`, `GroupStatistics::Get`,
/// the `Vehicle` members still stored in the C++ shell, and the tables the bodies reach.
#[repr(C)]
pub struct GroupServices {
    // Tables.
    /// The vehicle selection table, resolved on use: its initialiser reaches this table.
    pub(crate) selection: extern "C" fn() -> *const crate::vehicle_transactions::SelectionServices,
    /// The shared table.
    pub(crate) shared: *const crate::services::Services,
    /// The base vehicle table.
    pub(crate) vehicles: &'static VehicleServices,

    // `EngineRenew` pool.
    /// `delete er` of a renewal shell.
    pub(crate) renew_delete: extern "C" fn(*mut OpenTTDEngineRenew),
    /// `new EngineRenew()`: the new renewal's record, which the caller fills.
    pub(crate) renew_new: extern "C" fn() -> *mut Renew,
    /// `new (EngineRenewID(index)) EngineRenew()` at a free index below the pool's maximum.
    pub(crate) renew_new_at: extern "C" fn(EngineRenewID) -> *mut Renew,
    /// `&_enginerenew_pool.descriptor`: the renewal pool's descriptor, Rust's own record.
    pub(crate) renew_pool: *const *const crate::pool::PoolDescriptor,

    // `Vehicle` members.
    /// `Vehicle::IsEngineCountable()`.
    pub(crate) is_engine_countable: extern "C" fn(VehicleRef) -> bool,
}

impl GroupServices {
    /// The shared table.
    #[expect(unsafe_code, reason = "reads a process-lifetime service table")]
    pub(crate) fn shared(&self) -> &'static crate::services::Services {
        // SAFETY: The module's table contract.
        unsafe { &*self.shared }
    }
    /// The vehicle selection table.
    #[expect(unsafe_code, reason = "reads a process-lifetime service table")]
    fn selection(&self) -> &'static crate::vehicle_transactions::SelectionServices {
        // SAFETY: The module's table contract.
        unsafe { &*(self.selection)() }
    }
    /// The station command table, which names the command and cost tables.
    #[expect(unsafe_code, reason = "reads a process-lifetime service table")]
    pub(crate) fn station_commands(&self) -> &'static crate::station_cmd::CommandServicesTable {
        // SAFETY: The module's table contract.
        unsafe { &*(self.shared().station_commands)() }
    }
    /// The company table.
    #[expect(unsafe_code, reason = "reads a process-lifetime service table")]
    fn company(&self) -> &'static crate::company::Services {
        // SAFETY: The module's table contract: the station command table names the command
        // table, whose getter returns the company table.
        unsafe { &*((*self.station_commands().command).company)() }
    }
    /// The company identity table: the company pool and `Company` members.
    pub(crate) fn identity(&self) -> &'static crate::company_identity::Services {
        self.company().identity
    }
    /// The orders table, for the shared order chains, `Vehicle::GetIfValid` and the backups.
    fn orders(&self) -> &'static crate::orders::Leaves {
        self.vehicles.orders()
    }
    /// The native `CommandCost` at `out`, written through the shared cost services.
    #[expect(unsafe_code, reason = "reads the process-lifetime cost table")]
    fn cost(&self, out: *mut CommandCost) -> Cost<'static> {
        // SAFETY: The module's table contract.
        Cost(out, unsafe { &*self.station_commands().cost })
    }
    /// `_current_company`.
    pub(crate) fn current_company(&self) -> CompanyID {
        CompanyID::from_base((self.shared().current_company)())
    }
    /// `Utf8StringLength(text)`.
    fn utf8_length(&self, text: &[u8]) -> usize {
        (self.shared().utf8_length)(text.as_ptr(), text.len())
    }
    /// `Engine::Get(engine)`.
    pub(crate) fn engine(&self, engine: EngineID) -> crate::vehicle::EngineRef {
        let capabilities = self.vehicles.newgrf().capabilities;
        crate::engine_capabilities::get(capabilities, engine)
    }
}

/// The record of a live native vehicle shell, for callers that hold shells.
#[expect(unsafe_code, reason = "wraps a live vehicle shell record")]
pub(crate) fn record(w: &GroupServices, v: *mut ()) -> VehicleRef {
    // SAFETY: Every caller passes a live shell of the serialized game state.
    unsafe { VehicleRef::from_shell(v.cast(), w.vehicles) }
}

/// `Vehicle::Iterate()`, walked over the shared table's `vehicle_next`; each step reads the
/// next vehicle after the loop body.
fn vehicles(w: &GroupServices) -> impl Iterator<Item = VehicleRef> + '_ {
    let shared = w.shared();
    let newgrf = w.vehicles.newgrf();
    let mut from = 0_u32;
    std::iter::from_fn(move || {
        let v = (shared.vehicle_next)(from)?;
        from = v.index(newgrf).base().wrapping_add(1);
        Some(v)
    })
}

/// `VehicleListIdentifier(VL_GROUP_LIST, vtype, company).ToWindowNumber()`'s identifier.
fn group_list(vtype: VehicleType, company: CompanyID) -> VehicleListIdentifier {
    VehicleListIdentifier {
        r#type: VehicleListType::VL_GROUP_LIST,
        vtype,
        company,
        index: 0,
    }
}

/// `&c->livery[LS_DEFAULT]`.
fn default_livery(c: CompanyRef) -> *mut Livery {
    c.livery(LiveryScheme::LS_DEFAULT)
}

/// `UpdateGroupChildren`: update children list for each group.
pub(crate) fn update_group_children() {
    for g in GroupRef::iterate() {
        if g.parent() == GroupID::Invalid {
            continue;
        }
        let pg = GroupRef::get_if_valid(g.parent());
        match pg {
            Some(pg) if pg.owner() == g.owner() && pg.vehicle_type() == g.vehicle_type() => {
                pg.insert_child(g.index());
            }
            _ => {
                /* Due to a bug, groups which should have been deleted could be left with an invalid parent.
                 * Keep the group but clear the invalid parent so that the game is recoverable. */
                debug!(
                    misc,
                    2,
                    "Group {} has invalid parent {}",
                    g.index().base(),
                    g.parent().base()
                );
                g.set_parent(GroupID::Invalid);
            }
        }
    }
}

/// `GroupStatistics::Get(company, id_g, type)`: returns the statistics for a specific group.
pub(crate) fn group_statistics_get(
    w: &GroupServices,
    company: CompanyID,
    id_g: GroupID,
    r#type: VehicleType,
) -> GroupStatisticsRef {
    if let Some(g) = GroupRef::get_if_valid(id_g) {
        native_assert!(g.owner() == company);
        native_assert!(g.vehicle_type() == r#type);
        return g.statistics();
    }

    if is_default_group_id(id_g) {
        return CompanyRef::get(w.shared(), company).group_default(r#type);
    }
    if is_all_group_id(id_g) {
        return CompanyRef::get(w.shared(), company).group_all(r#type);
    }

    crate::services_assert::not_reached()
}

/// `GroupStatistics::Get(const Vehicle *v)`: returns the statistic for the group of a vehicle.
pub(crate) fn group_statistics_get_vehicle(w: &GroupServices, v: VehicleRef) -> GroupStatisticsRef {
    group_statistics_get(w, v.owner(), v.group_id(), v.r#type())
}

/// `GroupStatistics::GetAllGroup`: returns the statistic for the `ALL_GROUP` of a vehicle type.
pub(crate) fn group_statistics_get_all_group(
    w: &GroupServices,
    v: VehicleRef,
) -> GroupStatisticsRef {
    group_statistics_get(w, v.owner(), GroupID::ALL_GROUP, v.r#type())
}

/// `GroupStatistics::UpdateAfterLoad`: update all caches after loading a game, changing
/// `NewGRF`, etc.
pub(crate) fn update_after_load(w: &GroupServices) {
    let company = w.company();
    /* Set up the engine count for all companies */
    crate::company_identity::companies(company.identity, |c| {
        for r#type in VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END) {
            c.group_all(r#type).clear();
            c.group_default(r#type).clear();
        }
        true
    });

    /* Recalculate */
    for g in GroupRef::iterate() {
        g.statistics().clear();
    }

    for v in vehicles(w) {
        if !v.is_engine_countable(w) {
            continue;
        }

        count_engine(w, v, 1);
        if v.is_primary_vehicle() {
            count_vehicle(w, v, 1);
        }
    }

    let identity = company.identity;
    crate::company_identity::companies(identity, |c| {
        update_autoreplace(w, c.index());
        true
    });
}

/// `GroupStatistics::CountVehicle`: update `num_vehicle` when adding or removing a vehicle.
/// `delta` is +1 to add, -1 to remove.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`uint16_t += int` converts the sum to `uint16_t`, as the original's counts"
)]
pub(crate) fn count_vehicle(w: &GroupServices, v: VehicleRef, delta: i32) {
    native_assert!(delta == 1 || delta == -1);

    let stats_all = group_statistics_get_all_group(w, v);
    let stats = group_statistics_get_vehicle(w, v);

    // `Money * int` and `Money += Money` saturate as `OverflowSafeInt64` does.
    let profit = v
        .get_display_profit_last_year()
        .saturating_mul(i64::from(delta));
    stats_all.set_num_vehicle(stats_all.num_vehicle().wrapping_add(delta as u16));
    stats_all.set_profit_last_year(stats_all.profit_last_year().saturating_add(profit));
    stats.set_num_vehicle(stats.num_vehicle().wrapping_add(delta as u16));
    stats.set_profit_last_year(stats.profit_last_year().saturating_add(profit));

    if v.economy_age() > VEHICLE_PROFIT_MIN_AGE {
        stats_all
            .set_num_vehicle_min_age(stats_all.num_vehicle_min_age().wrapping_add(delta as u16));
        stats_all.set_profit_last_year_min_age(
            stats_all.profit_last_year_min_age().saturating_add(profit),
        );
        stats.set_num_vehicle_min_age(stats.num_vehicle_min_age().wrapping_add(delta as u16));
        stats.set_profit_last_year_min_age(stats.profit_last_year_min_age().saturating_add(profit));
    }
}

/// `GroupStatistics::CountEngine`: update `num_engines` when adding/removing an engine.
/// `delta` is +1 to add, -1 to remove.
pub(crate) fn count_engine(w: &GroupServices, v: VehicleRef, delta: i32) {
    native_assert!(delta == 1 || delta == -1);
    group_statistics_get_all_group(w, v).add_num_engines(v.engine_type(), delta);
    group_statistics_get_vehicle(w, v).add_num_engines(v.engine_type(), delta);
}

/// `GroupStatistics::AddProfitLastYear`: add a vehicle's last year profit to the profit sum of
/// its group.
pub(crate) fn add_profit_last_year(w: &GroupServices, v: VehicleRef) {
    let stats_all = group_statistics_get_all_group(w, v);
    let stats = group_statistics_get_vehicle(w, v);

    let profit = v.get_display_profit_last_year();
    stats_all.set_profit_last_year(stats_all.profit_last_year().saturating_add(profit));
    stats.set_profit_last_year(stats.profit_last_year().saturating_add(profit));
}

/// `GroupStatistics::VehicleReachedMinAge`: add a vehicle to the profit sum of its group.
pub(crate) fn vehicle_reached_min_age(w: &GroupServices, v: VehicleRef) {
    let stats_all = group_statistics_get_all_group(w, v);
    let stats = group_statistics_get_vehicle(w, v);

    let profit = v.get_display_profit_last_year();
    stats_all.set_num_vehicle_min_age(stats_all.num_vehicle_min_age().wrapping_add(1));
    stats_all
        .set_profit_last_year_min_age(stats_all.profit_last_year_min_age().saturating_add(profit));
    stats.set_num_vehicle_min_age(stats.num_vehicle_min_age().wrapping_add(1));
    stats.set_profit_last_year_min_age(stats.profit_last_year_min_age().saturating_add(profit));
}

/// `GroupStatistics::UpdateProfits`: recompute the profits for all groups.
pub(crate) fn update_profits(w: &GroupServices) {
    let company = w.company();
    /* Set up the engine count for all companies */
    crate::company_identity::companies(company.identity, |c| {
        for r#type in VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END) {
            c.group_all(r#type).clear_profits();
            c.group_default(r#type).clear_profits();
        }
        true
    });

    /* Recalculate */
    for g in GroupRef::iterate() {
        g.statistics().clear_profits();
    }

    for v in vehicles(w) {
        if v.is_primary_vehicle() {
            add_profit_last_year(w, v);
            if v.economy_age() > VEHICLE_PROFIT_MIN_AGE {
                vehicle_reached_min_age(w, v);
            }
        }
    }
}

/// `GroupStatistics::UpdateAutoreplace`: update `autoreplace_defined` and
/// `autoreplace_finished` of all statistics of a company.
#[expect(unsafe_code, reason = "the company's live renewal list slot")]
pub(crate) fn update_autoreplace(w: &GroupServices, company: CompanyID) {
    let tables = w.company();
    /* Set up the engine count for all companies */
    let c = CompanyRef::get(tables, company);
    for r#type in VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END) {
        c.group_all(r#type).clear_autoreplace();
        c.group_default(r#type).clear_autoreplace();
    }

    /* Recalculate */
    for g in GroupRef::iterate() {
        if g.owner() != company {
            continue;
        }
        g.statistics().clear_autoreplace();
    }

    // SAFETY: The company's live renewal list slot; one pointer-sized load.
    let mut erl = unsafe { c.renewal_head().read() };
    while let Some(er) = EngineRenewRef::of(erl) {
        let (from, group_id) = (er.from(), er.group_id());
        let e = w.engine(from);
        let stats = group_statistics_get(w, company, group_id, e.r#type());
        if !stats.autoreplace_defined() {
            stats.set_autoreplace_defined(true);
            stats.set_autoreplace_finished(true);
        }
        if get_group_num_engines(w, company, group_id, from) > 0 {
            stats.set_autoreplace_finished(false);
        }
        erl = er.next();
    }
}

/// `UpdateNumEngineGroup`: update the num engines of a group ID. Decrease the old one and
/// increase the new one.
/// @note called in `SetTrainGroupID` and `UpdateTrainGroupID`
fn update_num_engine_group(w: &GroupServices, v: VehicleRef, old_g: GroupID, new_g: GroupID) {
    if old_g != new_g {
        /* Decrease the num engines in the old group */
        group_statistics_get(w, v.owner(), old_g, v.r#type()).add_num_engines(v.engine_type(), -1);

        /* Increase the num engines in the new group */
        group_statistics_get(w, v.owner(), new_g, v.r#type()).add_num_engines(v.engine_type(), 1);
    }
}

/// `GetParentLivery`: the livery a group inherits, its parent's or its company's default.
pub(crate) fn get_parent_livery(w: &GroupServices, g: GroupRef) -> *mut Livery {
    if g.parent() == GroupID::Invalid {
        return default_livery(CompanyRef::get(w.identity(), g.owner()));
    }

    let pg = GroupRef::get(g.parent());
    pg.livery()
}

/// `PropagateChildLivery`: propagate a livery change to a group's children, and optionally
/// update cached vehicle colourmaps. `reset_cache` resets the colourmap of vehicles in this
/// group.
#[expect(
    unsafe_code,
    reason = "the module's lifetime contract: field-sized livery accesses"
)]
fn propagate_child_livery(w: &GroupServices, g: GroupRef, reset_cache: bool) {
    if reset_cache {
        /* Company colour data is indirectly cached. */
        for v in vehicles(w) {
            if v.group_id() == g.index() && (!is_ground_vehicle(v.r#type()) || v.is_front_engine())
            {
                let mut u = Some(v);
                while let Some(part) = u {
                    part.set_colourmap(PAL_NONE);
                    crate::newgrf_vehicle::invalidate_newgrf_cache(part);
                    u = part.next();
                }
            }
        }
    }

    let livery = g.livery();
    for childgroup in g.children() {
        let cg = GroupRef::get(childgroup);
        let child = cg.livery();
        if !read_field!(child, in_use).test(LiveryFlag::Primary) {
            write_field!(child, colour1, read_field!(livery, colour1));
        }
        if !read_field!(child, in_use).test(LiveryFlag::Secondary) {
            write_field!(child, colour2, read_field!(livery, colour2));
        }
        propagate_child_livery(w, cg, reset_cache);
    }
}

/// `UpdateCompanyGroupLiveries`: update group liveries for a company. This is called when the
/// `LS_DEFAULT` scheme is changed, to update groups with colours set to default.
#[expect(
    unsafe_code,
    reason = "the module's lifetime contract: field-sized livery accesses"
)]
pub(crate) fn update_company_group_liveries(w: &GroupServices, c: CompanyRef) {
    let index = c.index();
    let default = default_livery(c);
    for g in GroupRef::iterate() {
        if g.owner() == index && g.parent() == GroupID::Invalid {
            let livery = g.livery();
            if !read_field!(livery, in_use).test(LiveryFlag::Primary) {
                write_field!(livery, colour1, read_field!(default, colour1));
            }
            if !read_field!(livery, in_use).test(LiveryFlag::Secondary) {
                write_field!(livery, colour2, read_field!(default, colour2));
            }
            propagate_child_livery(w, g, false);
        }
    }
}

/// `CmdCreateGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdCreateGroup {
    /// Vehicle type.
    pub(crate) vt: VehicleType,
    /// Parent group ID.
    pub(crate) parent_group: GroupID,
}

/// `CmdCreateGroup`: create a new vehicle group. The cost of this operation or an error is
/// written to `cost`; returns the new group's ID, or `GroupID::Invalid`.
#[expect(
    unsafe_code,
    reason = "the module's lifetime contract: field-sized livery accesses"
)]
pub(crate) fn cmd_create_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdCreateGroup,
) -> GroupID {
    let CmdCreateGroup { vt, parent_group } = args;
    if !is_company_buildable_vehicle_type(vt) {
        cmd_error(cost);
        return GroupID::Invalid;
    }

    if !GroupRef::can_allocate_item() {
        cmd_error(cost);
        return GroupID::Invalid;
    }

    let current_company = w.current_company();
    let pg = GroupRef::get_if_valid(parent_group);
    if let Some(pg) = pg {
        if pg.owner() != current_company {
            cmd_error(cost);
            return GroupID::Invalid;
        }
        if pg.vehicle_type() != vt {
            cmd_error(cost);
            return GroupID::Invalid;
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        let g = GroupRef::allocate(w.shared(), current_company, vt);

        let c = CompanyRef::get(w.company(), g.owner());
        let freegroups = c.freegroups();
        g.set_number(freegroups.use_id(freegroups.next_id()));
        let livery = g.livery();
        if let Some(pg) = pg {
            g.set_parent(pg.index());
            let parent = pg.livery();
            write_field!(livery, colour1, read_field!(parent, colour1));
            write_field!(livery, colour2, read_field!(parent, colour2));
            g.set_flags(pg.flags());
            pg.insert_child(g.index());
        } else {
            let default = default_livery(c);
            write_field!(livery, colour1, read_field!(default, colour1));
            write_field!(livery, colour2, read_field!(default, colour2));
            if c.renew_keep_length() {
                let mut group_flags = g.flags();
                group_flags.set(GroupFlag::ReplaceWagonRemoval);
                g.set_flags(group_flags);
            }
        }

        invalidate_window_data(
            get_window_class_for_vehicle_type(vt),
            group_list(vt, current_company).to_window_number(),
            0,
            false,
        );
        invalidate_window_data(
            WindowClass::WC_COMPANY_COLOUR,
            WindowNumber::from(g.owner()),
            i32::from(g.vehicle_type().to_underlying()),
            false,
        );

        return g.index();
    }

    GroupID::Invalid
}

/// `CmdDeleteGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdDeleteGroup {
    /// Index of group.
    pub(crate) group_id: GroupID,
}

/// `CmdDeleteGroup`: add all vehicles in the given group to the default group and then
/// deletes the group. The cost of this operation or an error is written to `cost`.
#[expect(unsafe_code, reason = "the company's live renewal list slot")]
pub(crate) fn cmd_delete_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdDeleteGroup,
) {
    let CmdDeleteGroup { group_id } = args;
    let current_company = w.current_company();
    let Some(g) = GroupRef::get_if_valid(group_id).filter(|g| g.owner() == current_company) else {
        return cmd_error(cost);
    };

    let shared = w.shared();
    /* Remove all vehicles from the group */
    crate::command::command_do_discard(shared, flags, |cost, flags| {
        cmd_remove_all_vehicles_group(w, cost, flags, CmdRemoveAllVehiclesGroup { group_id });
    });

    /* Delete sub-groups, using a copy to avoid invalid iteration. */
    let children = g.children_copy();
    for childgroup in children {
        crate::command::command_do_discard(shared, flags, |cost, flags| {
            cmd_delete_group(
                w,
                cost,
                flags,
                CmdDeleteGroup {
                    group_id: childgroup,
                },
            );
        });
    }

    if flags.test(DoCommandFlag::Execute) {
        /* Update backupped orders if needed */
        crate::orders::order_backup_clear_group(g.index());

        if g.owner() < MAX_COMPANIES {
            let c = CompanyRef::get(w.company(), g.owner());

            /* If we set an autoreplace for the group we delete, remove it. */
            for er in crate::autoreplace_base::iterate(w) {
                if er.group_id() == g.index() {
                    // `RemoveEngineReplacementForCompany(c, ...)` is
                    // `RemoveEngineReplacement(&c->engine_renew_list, ...)`, whose result is
                    // discarded.
                    let erl = c.renewal_head();
                    // SAFETY: `with_cost` constructs and destroys the native result around the
                    // call.
                    unsafe {
                        crate::command::with_cost(&*w.station_commands().cost, |cost| {
                            remove_engine_replacement(w, cost, erl, er.from(), g.index(), flags);
                        });
                    }
                }
            }

            c.freegroups().release_id(g.number());
        }

        if g.parent() != GroupID::Invalid {
            let pg = GroupRef::get(g.parent());
            pg.erase_child(g.index());
        }

        let vt = g.vehicle_type();

        /* Delete the Replace Vehicle Windows */
        close_window_by_id(
            WindowClass::WC_REPLACE_VEHICLE,
            WindowNumber::from(g.vehicle_type()),
            true,
            0,
        );
        g.delete();

        invalidate_window_data(
            get_window_class_for_vehicle_type(vt),
            group_list(vt, current_company).to_window_number(),
            0,
            false,
        );
        invalidate_window_data(
            WindowClass::WC_COMPANY_COLOUR,
            WindowNumber::from(current_company),
            i32::from(vt.to_underlying()),
            false,
        );
    }
}

/// `CmdAlterGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdAlterGroup<'a> {
    /// Operation to perform.
    pub(crate) mode: AlterGroupMode,
    /// Group ID.
    pub(crate) group_id: GroupID,
    /// Parent group index.
    pub(crate) parent_id: GroupID,
    /// The new name or an empty string when resetting to the default.
    pub(crate) text: &'a [u8],
}

/// `CmdAlterGroup`: alter a group. The cost of this operation or an error is written to
/// `cost`.
#[expect(
    unsafe_code,
    reason = "the module's lifetime contract: field-sized livery accesses"
)]
pub(crate) fn cmd_alter_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdAlterGroup<'_>,
) {
    let CmdAlterGroup {
        mode,
        group_id,
        parent_id,
        text,
    } = args;
    let current_company = w.current_company();
    let Some(g) = GroupRef::get_if_valid(group_id).filter(|g| g.owner() == current_company) else {
        return cmd_error(cost);
    };

    if mode == AlterGroupMode::Rename {
        /* Rename group */
        let reset = text.is_empty();

        if !reset && w.utf8_length(text) >= MAX_LENGTH_GROUP_NAME_CHARS {
            return cmd_error(cost);
        }

        if flags.test(DoCommandFlag::Execute) {
            /* Assign the new one */
            if reset {
                g.set_name(&[]);
            } else {
                g.set_name(text);
            }
        }
    } else if mode == AlterGroupMode::SetParent {
        /* Do nothing if the parent group isn't actually changed. */
        if g.parent() == parent_id {
            return;
        }

        /* Set group parent */
        let pg = GroupRef::get_if_valid(parent_id);

        if let Some(pg) = pg {
            if pg.owner() != current_company {
                return cmd_error(cost);
            }
            if pg.vehicle_type() != g.vehicle_type() {
                return cmd_error(cost);
            }

            /* Ensure request parent isn't child of group.
             * This is the only place that infinite loops are prevented. */
            if group_is_in_group(pg.index(), g.index()) {
                return cost.error(STR_ERROR_GROUP_CAN_T_SET_PARENT_RECURSION);
            }
        }

        if flags.test(DoCommandFlag::Execute) {
            if g.parent() != GroupID::Invalid {
                GroupRef::get(g.parent()).erase_child(g.index());
            }
            g.set_parent(pg.map_or(GroupID::Invalid, GroupRef::index));
            if g.parent() != GroupID::Invalid {
                GroupRef::get(g.parent()).insert_child(g.index());
            }

            update_autoreplace(w, g.owner());

            let livery = g.livery();
            if !read_field!(livery, in_use).all(
                LiveryFlags::from_element(LiveryFlag::Primary)
                    | LiveryFlags::from_element(LiveryFlag::Secondary),
            ) {
                /* Update livery with new parent's colours if either colour is default. */
                let parent = get_parent_livery(w, g);
                if !read_field!(livery, in_use).test(LiveryFlag::Primary) {
                    write_field!(livery, colour1, read_field!(parent, colour1));
                }
                if !read_field!(livery, in_use).test(LiveryFlag::Secondary) {
                    write_field!(livery, colour2, read_field!(parent, colour2));
                }

                propagate_child_livery(w, g, true);
                (w.shared().screen_dirty)();
            }
        }
    } else {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        invalidate_window_data(
            WindowClass::WC_REPLACE_VEHICLE,
            WindowNumber::from(g.vehicle_type()),
            1,
            false,
        );
        invalidate_window_data(
            get_window_class_for_vehicle_type(g.vehicle_type()),
            group_list(g.vehicle_type(), current_company).to_window_number(),
            0,
            false,
        );
        invalidate_window_data(
            WindowClass::WC_COMPANY_COLOUR,
            WindowNumber::from(g.owner()),
            i32::from(g.vehicle_type().to_underlying()),
            false,
        );
        invalidate_window_classes_data(WindowClass::WC_VEHICLE_VIEW, 0, false);
        invalidate_window_classes_data(WindowClass::WC_VEHICLE_DETAILS, 0, false);
    }
}

/// `AddVehicleToGroup`: do add a vehicle to a group.
fn add_vehicle_to_group(w: &GroupServices, v: VehicleRef, new_g: GroupID) {
    count_vehicle(w, v, -1);

    match v.r#type() {
        VehicleType::VEH_TRAIN => set_train_group_id(w, v, new_g),

        VehicleType::VEH_ROAD | VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {
            if v.is_engine_countable(w) {
                update_num_engine_group(w, v, v.group_id(), new_g);
            }
            v.set_group_id(new_g);
            let mut u = Some(v);
            while let Some(part) = u {
                part.set_colourmap(PAL_NONE);
                crate::newgrf_vehicle::invalidate_newgrf_cache(part);
                (w.vehicles.base_viewport)(part);
                u = part.next();
            }
        }
        _ => crate::services_assert::not_reached(),
    }

    let index = v.index(w.vehicles.newgrf());
    invalidate_window_data(
        WindowClass::WC_VEHICLE_VIEW,
        WindowNumber::from(index),
        0,
        false,
    );
    invalidate_window_data(
        WindowClass::WC_VEHICLE_DETAILS,
        WindowNumber::from(index),
        0,
        false,
    );

    count_vehicle(w, v, 1);
}

/// `CmdAddVehicleGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdAddVehicleGroup {
    /// Index of group.
    pub(crate) group_id: GroupID,
    /// Vehicle to add to a group.
    pub(crate) veh_id: VehicleID,
    /// Add shared vehicles as well.
    pub(crate) add_shared: bool,
    /// The vehicle list to add when `veh_id` is invalid.
    pub(crate) vli: VehicleListIdentifier,
}

/// `CmdAddVehicleGroup`: add a vehicle to a group. The cost of this operation or an error is
/// written to `cost`; returns the group the vehicles were added to, or `GroupID::Invalid`.
pub(crate) fn cmd_add_vehicle_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdAddVehicleGroup,
) -> GroupID {
    let CmdAddVehicleGroup {
        group_id,
        veh_id,
        add_shared,
        vli,
    } = args;
    let mut new_g = group_id;
    if !GroupRef::is_valid_id(new_g)
        && !is_default_group_id(new_g)
        && new_g != GroupID::NEW_GROUP
    {
        cmd_error(cost);
        return GroupID::Invalid;
    }

    let orders = w.orders();
    let mut list: Vec<VehicleRef> = Vec::new();
    if veh_id == VehicleID::Invalid && vli.valid() {
        // `GenerateVehicleSortList(&list, vli)`, which empties the new list first.
        let generated =
            crate::vehicle_transactions::generate_list(w.selection(), vli, |v| list.push(v));
        if !generated || list.is_empty() {
            cmd_error(cost);
            return GroupID::Invalid;
        }
    } else {
        let Some(v) = crate::orders::vehicle_get_if_valid(veh_id, orders) else {
            cmd_error(cost);
            return GroupID::Invalid;
        };
        list.push(v);
    }

    let current_company = w.current_company();
    let vtype = list[0].r#type();
    for v in &list {
        if v.owner() != current_company || !v.is_primary_vehicle() {
            cmd_error(cost);
            return GroupID::Invalid;
        }
    }

    if GroupRef::is_valid_id(new_g) {
        let g = GroupRef::get(new_g);
        if g.owner() != current_company || g.vehicle_type() != vtype {
            cmd_error(cost);
            return GroupID::Invalid;
        }
    }

    if new_g == GroupID::NEW_GROUP {
        /* Create new group. */
        let new_group_id = cmd_create_group(
            w,
            cost,
            flags,
            CmdCreateGroup {
                vt: vtype,
                parent_group: GroupID::Invalid,
            },
        );
        if cost.failed() {
            return new_group_id;
        }

        new_g = new_group_id;
    }

    if flags.test(DoCommandFlag::Execute) {
        let newgrf = w.vehicles.newgrf();
        let pool = orders.scheduler().pool();
        for vc in &list {
            /* VehicleList is const but we need to modify the vehicle. */
            // `Vehicle::Get` of a listed vehicle: its slot holds it, as the original's
            // dereference of the result requires.
            let Some(v) = crate::vehicle_base::get_asserted(&pool, vc.index(newgrf)) else {
                crate::services_assert::not_reached()
            };
            add_vehicle_to_group(w, v, new_g);

            if add_shared {
                /* Add vehicles in the shared order list as well. */
                let mut v2 = crate::orders::first_shared(v, orders);
                while let Some(u) = v2 {
                    if u.group_id() != new_g {
                        add_vehicle_to_group(w, u, new_g);
                    }
                    v2 = crate::orders::next_shared(u, orders);
                }
            }

            set_window_dirty(WindowClass::WC_VEHICLE_DEPOT, WindowNumber::from(v.tile()));
        }

        update_autoreplace(w, current_company);

        /* Update the Replace Vehicle Windows */
        set_window_dirty(WindowClass::WC_REPLACE_VEHICLE, WindowNumber::from(vtype));
        invalidate_window_data(
            get_window_class_for_vehicle_type(vtype),
            group_list(vtype, current_company).to_window_number(),
            0,
            false,
        );
    }

    new_g
}

/// `CmdAddSharedVehicleGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdAddSharedVehicleGroup {
    /// Index of group.
    pub(crate) id_g: GroupID,
    /// Type of vehicles.
    pub(crate) r#type: VehicleType,
}

/// `CmdAddSharedVehicleGroup`: add all shared vehicles of all vehicles from a group. The cost
/// of this operation or an error is written to `cost`.
pub(crate) fn cmd_add_shared_vehicle_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdAddSharedVehicleGroup,
) {
    let CmdAddSharedVehicleGroup { id_g, r#type } = args;
    if !GroupRef::is_valid_id(id_g) || !is_company_buildable_vehicle_type(r#type) {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        let orders = w.orders();
        let newgrf = w.vehicles.newgrf();
        let shared = w.shared();
        /* Find the first front engine which belong to the group id_g
         * then add all shared vehicles of this front engine to the group id_g */
        for v in vehicles(w) {
            if v.r#type() == r#type && v.is_primary_vehicle() {
                if v.group_id() != id_g {
                    continue;
                }

                /* For each shared vehicles add it to the group */
                let mut v2 = crate::orders::first_shared(v, orders);
                while let Some(u) = v2 {
                    if u.group_id() != id_g {
                        let veh_id = u.index(newgrf);
                        crate::command::command_do_discard(shared, flags, |cost, flags| {
                            cmd_add_vehicle_group(
                                w,
                                cost,
                                flags,
                                CmdAddVehicleGroup {
                                    group_id: id_g,
                                    veh_id,
                                    add_shared: false,
                                    vli: VehicleListIdentifier::default(),
                                },
                            );
                        });
                    }
                    v2 = crate::orders::next_shared(u, orders);
                }
            }
        }

        invalidate_window_data(
            get_window_class_for_vehicle_type(r#type),
            group_list(r#type, w.current_company()).to_window_number(),
            0,
            false,
        );
    }
}

/// `CmdRemoveAllVehiclesGroup`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveAllVehiclesGroup {
    /// Index of group.
    pub(crate) group_id: GroupID,
}

/// `CmdRemoveAllVehiclesGroup`: remove all vehicles from a group. The cost of this operation or
/// an error is written to `cost`.
pub(crate) fn cmd_remove_all_vehicles_group(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdRemoveAllVehiclesGroup,
) {
    let CmdRemoveAllVehiclesGroup { group_id } = args;
    let g = GroupRef::get_if_valid(group_id);

    let current_company = w.current_company();
    let Some(g) = g.filter(|g| g.owner() == current_company) else {
        return cmd_error(cost);
    };

    if flags.test(DoCommandFlag::Execute) {
        let newgrf = w.vehicles.newgrf();
        let shared = w.shared();
        /* Find each Vehicle that belongs to the group old_g and add it to the default group */
        for v in vehicles(w) {
            if v.is_primary_vehicle() {
                if v.group_id() != group_id {
                    continue;
                }

                /* Add The Vehicle to the default group */
                let veh_id = v.index(newgrf);
                crate::command::command_do_discard(shared, flags, |cost, flags| {
                    cmd_add_vehicle_group(
                        w,
                        cost,
                        flags,
                        CmdAddVehicleGroup {
                            group_id: GroupID::DEFAULT_GROUP,
                            veh_id,
                            add_shared: false,
                            vli: VehicleListIdentifier::default(),
                        },
                    );
                });
            }
        }

        invalidate_window_data(
            get_window_class_for_vehicle_type(g.vehicle_type()),
            group_list(g.vehicle_type(), current_company).to_window_number(),
            0,
            false,
        );
    }
}

/// `CmdSetGroupLivery`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGroupLivery {
    /// Group ID.
    pub(crate) group_id: GroupID,
    /// Set primary instead of secondary colour.
    pub(crate) primary: bool,
    /// Colour.
    pub(crate) colour: Colours,
}

/// `CmdSetGroupLivery`: set the livery for a vehicle group. The cost of this operation or an
/// error is written to `cost`.
#[expect(
    unsafe_code,
    reason = "the module's lifetime contract: field-sized livery accesses"
)]
pub(crate) fn cmd_set_group_livery(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdSetGroupLivery,
) {
    let CmdSetGroupLivery {
        group_id,
        primary,
        mut colour,
    } = args;
    let g = GroupRef::get_if_valid(group_id);

    let current_company = w.current_company();
    let Some(g) = g.filter(|g| g.owner() == current_company) else {
        return cmd_error(cost);
    };

    if colour >= Colours::COLOUR_END && colour != Colours::INVALID_COLOUR {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        let livery = g.livery();
        let mut in_use = read_field!(livery, in_use);
        if primary {
            in_use.set_to(LiveryFlag::Primary, colour != Colours::INVALID_COLOUR);
            write_field!(livery, in_use, in_use);
            if colour == Colours::INVALID_COLOUR {
                colour = read_field!(get_parent_livery(w, g), colour1);
            }
            write_field!(livery, colour1, colour);
        } else {
            in_use.set_to(LiveryFlag::Secondary, colour != Colours::INVALID_COLOUR);
            write_field!(livery, in_use, in_use);
            if colour == Colours::INVALID_COLOUR {
                colour = read_field!(get_parent_livery(w, g), colour2);
            }
            write_field!(livery, colour2, colour);
        }

        propagate_child_livery(w, g, true);
        (w.shared().screen_dirty)();
    }
}

/// `SetGroupFlag`: set group flag for a group and its sub-groups. `set` sets or clears the
/// flag.
fn set_group_flag(w: &GroupServices, g: GroupRef, flag: GroupFlag, set: bool, children: bool) {
    let mut flags = g.flags();
    if set {
        flags.set(flag);
    } else {
        flags.reset(flag);
    }
    g.set_flags(flags);

    if !children {
        return;
    }

    for childgroup in g.children() {
        set_group_flag(w, GroupRef::get(childgroup), flag, set, true);
    }
}

/// `CmdSetGroupFlag`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdSetGroupFlag {
    /// Index of group array.
    pub(crate) group_id: GroupID,
    /// Flag to set, by value not bit.
    pub(crate) flag: GroupFlag,
    /// Value to set the flag to.
    pub(crate) value: bool,
    /// To apply to sub-groups.
    pub(crate) recursive: bool,
}

/// `CmdSetGroupFlag`: (un)set group flag from a group. The cost of this operation or an error
/// is written to `cost`.
pub(crate) fn cmd_set_group_flag(
    w: &GroupServices,
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdSetGroupFlag,
) {
    let CmdSetGroupFlag {
        group_id,
        flag,
        value,
        recursive,
    } = args;
    let current_company = w.current_company();
    let Some(g) = GroupRef::get_if_valid(group_id).filter(|g| g.owner() == current_company) else {
        return cmd_error(cost);
    };

    if flag != GroupFlag::ReplaceProtection && flag != GroupFlag::ReplaceWagonRemoval {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        set_group_flag(w, g, flag, value, recursive);

        set_window_dirty(
            get_window_class_for_vehicle_type(g.vehicle_type()),
            group_list(g.vehicle_type(), current_company).to_window_number(),
        );
        invalidate_window_data(
            WindowClass::WC_REPLACE_VEHICLE,
            WindowNumber::from(g.vehicle_type()),
            0,
            false,
        );
    }
}

/// `SetTrainGroupID`: affect the group ID of a train to `new_g`. `v` is the first vehicle of
/// the chain.
/// @note called in `CmdAddVehicleGroup` and `CmdMoveRailVehicle`
pub(crate) fn set_train_group_id(w: &GroupServices, v: VehicleRef, new_g: GroupID) {
    if !GroupRef::is_valid_id(new_g) && !is_default_group_id(new_g) {
        return;
    }

    native_assert!(v.is_front_engine() || is_default_group_id(new_g));

    let mut u = Some(v);
    while let Some(part) = u {
        if part.is_engine_countable(w) {
            update_num_engine_group(w, part, part.group_id(), new_g);
        }

        part.set_group_id(new_g);
        part.set_colourmap(PAL_NONE);
        crate::newgrf_vehicle::invalidate_newgrf_cache(part);
        (w.vehicles.base_viewport)(part);
        u = part.next();
    }

    /* Update the Replace Vehicle Windows */
    update_autoreplace(w, v.owner());
    set_window_dirty(
        WindowClass::WC_REPLACE_VEHICLE,
        WindowNumber::from(VehicleType::VEH_TRAIN),
    );
}

/// `UpdateTrainGroupID`: recalculates the group ID of a train. Should be called each time a
/// vehicle is added to/removed from the chain. `v` is the first vehicle of the chain.
/// @note this needs to be called too for 'wagon chains' (in the depot, without an engine)
/// @note Called in `CmdBuildRailVehicle`, `CmdBuildRailWagon`, `CmdMoveRailVehicle`,
/// `CmdSellRailWagon`
pub(crate) fn update_train_group_id(w: &GroupServices, v: VehicleRef) {
    native_assert!(v.is_front_engine() || crate::ground_vehicle::is_free_wagon(v.subtype()));

    let new_g = if v.is_front_engine() {
        v.group_id()
    } else {
        GroupID::DEFAULT_GROUP
    };
    let mut u = Some(v);
    while let Some(part) = u {
        if part.is_engine_countable(w) {
            update_num_engine_group(w, part, part.group_id(), new_g);
        }

        part.set_group_id(new_g);
        part.set_colourmap(PAL_NONE);
        crate::newgrf_vehicle::invalidate_newgrf_cache(part);
        u = part.next();
    }

    /* Update the Replace Vehicle Windows */
    update_autoreplace(w, v.owner());
    set_window_dirty(
        WindowClass::WC_REPLACE_VEHICLE,
        WindowNumber::from(VehicleType::VEH_TRAIN),
    );
}

/// `GetGroupNumEngines`: get the number of engines with engine ID `id_e` in the group with
/// group ID `id_g` and its sub-groups; `company` is the company the group belongs to.
pub(crate) fn get_group_num_engines(
    w: &GroupServices,
    company: CompanyID,
    id_g: GroupID,
    id_e: EngineID,
) -> u32 {
    let mut count = 0_u32;

    if let Some(g) = GroupRef::get_if_valid(id_g) {
        for childgroup in g.children() {
            count = count.wrapping_add(get_group_num_engines(w, company, childgroup, id_e));
        }
    }

    count.wrapping_add(u32::from(
        group_statistics_get(w, company, id_g, w.engine(id_e).r#type()).get_num_engines(id_e),
    ))
}

/// `GetGroupNumVehicle`: get the number of vehicles in the group with group ID `id_g` and its
/// sub-groups; `company` is the company the group belongs to and `type` its vehicle type.
pub(crate) fn get_group_num_vehicle(
    w: &GroupServices,
    company: CompanyID,
    id_g: GroupID,
    r#type: VehicleType,
) -> u32 {
    let mut count = 0_u32;

    if let Some(g) = GroupRef::get_if_valid(id_g) {
        for childgroup in g.children() {
            count = count.wrapping_add(get_group_num_vehicle(w, company, childgroup, r#type));
        }
    }

    count.wrapping_add(u32::from(
        group_statistics_get(w, company, id_g, r#type).num_vehicle(),
    ))
}

/// `GetGroupNumVehicleMinAge`: get the number of vehicles above profit minimum age in the
/// group with group ID `id_g` and its sub-groups.
pub(crate) fn get_group_num_vehicle_min_age(
    w: &GroupServices,
    company: CompanyID,
    id_g: GroupID,
    r#type: VehicleType,
) -> u32 {
    let mut count = 0_u32;

    if let Some(g) = GroupRef::get_if_valid(id_g) {
        for childgroup in g.children() {
            count = count.wrapping_add(get_group_num_vehicle_min_age(
                w, company, childgroup, r#type,
            ));
        }
    }

    count.wrapping_add(u32::from(
        group_statistics_get(w, company, id_g, r#type).num_vehicle_min_age(),
    ))
}

/// `GetGroupProfitLastYearMinAge`: get last year's profit of vehicles above minimum age for
/// the group with group ID `id_g` and its sub-groups.
pub(crate) fn get_group_profit_last_year_min_age(
    w: &GroupServices,
    company: CompanyID,
    id_g: GroupID,
    r#type: VehicleType,
) -> i64 {
    let mut sum = 0_i64;

    if let Some(g) = GroupRef::get_if_valid(id_g) {
        for childgroup in g.children() {
            sum = sum.saturating_add(get_group_profit_last_year_min_age(
                w, company, childgroup, r#type,
            ));
        }
    }

    sum.saturating_add(group_statistics_get(w, company, id_g, r#type).profit_last_year_min_age())
}

/// `RemoveAllGroupsForCompany`.
pub(crate) fn remove_all_groups_for_company(company: CompanyID) {
    for g in GroupRef::iterate() {
        if company == g.owner() {
            g.delete();
        }
    }
}

/// `GroupIsInGroup`: test whether `search` is `group` or one of its descendants, walking from
/// `search` up its parents towards `group`.
pub(crate) fn group_is_in_group(mut search: GroupID, group: GroupID) -> bool {
    if !GroupRef::is_valid_id(search) {
        return search == group;
    }

    loop {
        if search == group {
            return true;
        }
        search = GroupRef::get(search).parent();
        if search == GroupID::Invalid {
            break;
        }
    }

    false
}

/// `GetEngineReplacement`: retrieves the `EngineRenew` that specifies the replacement of the
/// given engine type from the given renewlist.
fn get_engine_replacement(
    erl: EngineRenewList,
    engine: EngineID,
    group: GroupID,
) -> Option<EngineRenewRef> {
    let mut er = erl;

    while let Some(r) = EngineRenewRef::of(er) {
        if r.from() == engine && group_is_in_group(group, r.group_id()) {
            return Some(r);
        }
        er = r.next();
    }
    None
}

/// `RemoveAllEngineReplacement`: remove all engine replacement settings for the company.
/// `erl` is the renewlist for a given company, which is empty on return.
#[expect(unsafe_code, reason = "the company's live renewal list slot")]
pub(crate) fn remove_all_engine_replacement(w: &GroupServices, erl: *mut EngineRenewList) {
    // SAFETY: The caller's live list slot; one pointer-sized load.
    let mut er = unsafe { erl.read() };

    while let Some(r) = EngineRenewRef::of(er) {
        let next = r.next();
        (w.renew_delete)(r.shell());
        er = next;
    }
    // SAFETY: As above; one pointer-sized store.
    unsafe { erl.write(std::ptr::null_mut()) }; // Empty list
}

/// `EngineReplacement`: retrieve the engine replacement in a given renewlist for an original
/// engine type. `replace_when_old` is set to whether the replacement should be done when old.
/// Returns the engine type to replace with, or `EngineID::Invalid` if no replacement is in the
/// list.
pub(crate) fn engine_replacement(
    erl: EngineRenewList,
    engine: EngineID,
    group: GroupID,
    replace_when_old: Option<&mut bool>,
) -> EngineID {
    let mut er = get_engine_replacement(erl, engine, group);
    if er.is_none()
        && (group == GroupID::DEFAULT_GROUP
            || (GroupRef::is_valid_id(group)
                && !GroupRef::get(group)
                    .flags()
                    .test(GroupFlag::ReplaceProtection)))
    {
        /* We didn't find anything useful in the vehicle's own group so we will try ALL_GROUP */
        er = get_engine_replacement(erl, engine, GroupID::ALL_GROUP);
    }
    if let Some(replace_when_old) = replace_when_old {
        *replace_when_old = match er {
            /* Not replacing */
            None => false,
            /* When replacing with same model, only ever do it when old */
            Some(er) if er.to() == engine => true,
            /* Use player setting */
            Some(er) => er.replace_when_old(),
        };
    }
    er.map_or(EngineID::Invalid, EngineRenewRef::to)
}

/// The rule `AddEngineReplacement` adds: the members of the `EngineRenew` it writes.
#[derive(Clone, Copy)]
pub(crate) struct EngineRenewRule {
    /// The original engine type.
    pub(crate) old_engine: EngineID,
    /// The replacement engine type.
    pub(crate) new_engine: EngineID,
    /// The group related to this replacement.
    pub(crate) group: GroupID,
    /// Replace when old or always?
    pub(crate) replace_when_old: bool,
}

/// `AddEngineReplacement`: add an engine replacement to the given renewlist. `flags` are the
/// calling command flags; an error is written to `cost`.
#[expect(unsafe_code, reason = "the company's live renewal list slot")]
pub(crate) fn add_engine_replacement(
    w: &GroupServices,
    cost: Cost<'_>,
    erl: *mut EngineRenewList,
    rule: EngineRenewRule,
    flags: DoCommandFlags,
) {
    let EngineRenewRule {
        old_engine,
        new_engine,
        group,
        replace_when_old,
    } = rule;
    /* Check if the old vehicle is already in the list */
    // SAFETY: The caller's live list slot; one pointer-sized load.
    if let Some(er) = get_engine_replacement(unsafe { erl.read() }, old_engine, group) {
        if flags.test(DoCommandFlag::Execute) {
            er.set_to(new_engine);
            er.set_replace_when_old(replace_when_old);
        }
        return;
    }

    if !crate::autoreplace_base::can_allocate_item(w) {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        /* Insert before the first element */
        let er = EngineRenewRef::of((w.renew_new)()).expect("`new EngineRenew` returns a renewal");
        er.set_from(old_engine);
        er.set_to(new_engine);
        // SAFETY: As above.
        er.set_next(unsafe { erl.read() });
        er.set_group_id(group);
        er.set_replace_when_old(replace_when_old);
        // SAFETY: As above; one pointer-sized store.
        unsafe { erl.write(er.as_ptr()) };
    }
}

/// `RemoveEngineReplacement`: remove an engine replacement from a given renewlist. `engine` is
/// the original engine type and `group` the group related to this replacement; `flags` are the
/// calling command flags and an error is written to `cost`.
#[expect(unsafe_code, reason = "the company's live renewal list slot")]
pub(crate) fn remove_engine_replacement(
    w: &GroupServices,
    cost: Cost<'_>,
    erl: *mut EngineRenewList,
    engine: EngineID,
    group: GroupID,
    flags: DoCommandFlags,
) {
    // SAFETY: The caller's live list slot; one pointer-sized load.
    let mut er = unsafe { erl.read() };
    let mut prev: Option<EngineRenewRef> = None;

    while let Some(r) = EngineRenewRef::of(er) {
        if r.from() == engine && r.group_id() == group {
            if flags.test(DoCommandFlag::Execute) {
                if let Some(prev) = prev {
                    /* Cut this element out */
                    prev.set_next(r.next());
                } else {
                    // First element
                    /* The second becomes the new first element */
                    // SAFETY: As above; one pointer-sized store.
                    unsafe { erl.write(r.next()) };
                }
                (w.renew_delete)(r.shell());
            }
            return;
        }
        prev = Some(r);
        er = r.next();
    }

    cmd_error(cost);
}

// The C++ shells' owner lifecycles and member operations.

/// Create an `EngineRenew`'s record, with the members' initialisers; the shell's constructor
/// writes `shell` and `index` and binds it.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_renew_create() -> *mut Renew {
    Box::into_raw(Box::default())
}
/// Release an `EngineRenew` owner after the shell's accesses end.
///
/// # Safety
/// `p` is a live result of `openttd_rust_fleet_renew_create`, destroyed once.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fleet_renew_destroy(p: *mut Renew) {
    // SAFETY: This function's contract.
    unsafe { drop(Box::from_raw(p)) }
}
/// `GroupStatistics::Get`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_statistics_get(
    w: &'static GroupServices,
    company: u8,
    id_g: u16,
    r#type: u8,
) -> *const GroupStatistics {
    group_statistics_get(
        w,
        CompanyID::from_base(company),
        GroupID::from_base(id_g),
        VehicleType::from_underlying(r#type),
    )
    .0
}
/// `GroupStatistics::GetNumEngines` of live statistics.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_engine_count(
    stats: *const GroupStatistics,
    engine: u16,
) -> u16 {
    GroupStatisticsRef(stats.cast_mut()).get_num_engines(EngineID::from_base(engine))
}
// The bodies' C++ callers.

/// `UpdateGroupChildren`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_update_children() {
    update_group_children();
}
/// `GroupStatistics::CountVehicle` of the vehicle shell `v`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_count_vehicle(
    w: &'static GroupServices,
    v: *mut (),
    delta: i32,
) {
    count_vehicle(w, record(w, v), delta);
}
/// `GroupStatistics::CountEngine` of the vehicle shell `v`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_count_engine(
    w: &'static GroupServices,
    v: *mut (),
    delta: i32,
) {
    count_engine(w, record(w, v), delta);
}
/// `GroupStatistics::UpdateAfterLoad`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_update_afterload(w: &'static GroupServices) {
    update_after_load(w);
}
/// `GroupStatistics::UpdateProfits`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_update_profits(w: &'static GroupServices) {
    update_profits(w);
}
/// `GroupStatistics::UpdateAutoreplace`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_update_autoreplace(w: &'static GroupServices, company: u8) {
    update_autoreplace(w, CompanyID::from_base(company));
}
/// `CmdCreateGroup`, writing its cost to `out`; the tuple's `GroupID`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_create_group(
    w: &'static GroupServices,
    flags: u16,
    vt: u8,
    parent_group: u16,
    out: *mut CommandCost,
) -> u16 {
    cmd_create_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdCreateGroup {
            vt: VehicleType::from_underlying(vt),
            parent_group: GroupID::from_base(parent_group),
        },
    )
    .base()
}
/// `CmdDeleteGroup`, writing its cost to `out`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_delete_group(
    w: &'static GroupServices,
    flags: u16,
    group_id: u16,
    out: *mut CommandCost,
) {
    cmd_delete_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdDeleteGroup {
            group_id: GroupID::from_base(group_id),
        },
    );
}
/// `CmdAlterGroup`, writing its cost to `out`.
///
/// # Safety
/// `text` is readable for its size.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and reads a live text span"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fleet_alter_group(
    w: &'static GroupServices,
    flags: u16,
    mode: u8,
    group_id: u16,
    parent_id: u16,
    text: crate::services::ByteSpan,
    out: *mut CommandCost,
) {
    cmd_alter_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdAlterGroup {
            mode: AlterGroupMode::from_underlying(mode),
            group_id: GroupID::from_base(group_id),
            parent_id: GroupID::from_base(parent_id),
            // SAFETY: This function's contract; the input span is live for this call.
            text: unsafe { text.bytes() },
        },
    );
}
/// `CmdAddVehicleGroup`, writing its cost to `out`; the tuple's `GroupID`. The identifier
/// crosses as its four members.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_add_vehicle_group(
    w: &'static GroupServices,
    flags: u16,
    group_id: u16,
    veh_id: u32,
    add_shared: bool,
    r#type: u8,
    vtype: u8,
    company: u8,
    index: u32,
    out: *mut CommandCost,
) -> u16 {
    cmd_add_vehicle_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdAddVehicleGroup {
            group_id: GroupID::from_base(group_id),
            veh_id: VehicleID::from_base(veh_id),
            add_shared,
            vli: VehicleListIdentifier {
                r#type: VehicleListType::from_underlying(r#type),
                vtype: VehicleType::from_underlying(vtype),
                company: CompanyID::from_base(company),
                index,
            },
        },
    )
    .base()
}
/// `CmdAddSharedVehicleGroup`, writing its cost to `out`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_add_shared_group(
    w: &'static GroupServices,
    flags: u16,
    id_g: u16,
    r#type: u8,
    out: *mut CommandCost,
) {
    cmd_add_shared_vehicle_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdAddSharedVehicleGroup {
            id_g: GroupID::from_base(id_g),
            r#type: VehicleType::from_underlying(r#type),
        },
    );
}
/// `CmdRemoveAllVehiclesGroup`, writing its cost to `out`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_remove_vehicles_group(
    w: &'static GroupServices,
    flags: u16,
    group_id: u16,
    out: *mut CommandCost,
) {
    cmd_remove_all_vehicles_group(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdRemoveAllVehiclesGroup {
            group_id: GroupID::from_base(group_id),
        },
    );
}
/// `CmdSetGroupLivery`, writing its cost to `out`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_set_livery(
    w: &'static GroupServices,
    flags: u16,
    group_id: u16,
    primary: bool,
    colour: u8,
    out: *mut CommandCost,
) {
    cmd_set_group_livery(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdSetGroupLivery {
            group_id: GroupID::from_base(group_id),
            primary,
            colour: Colours::from_underlying(colour),
        },
    );
}
/// `CmdSetGroupFlag`, writing its cost to `out`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_flag_command(
    w: &'static GroupServices,
    flags: u16,
    group_id: u16,
    flag: u8,
    value: bool,
    recursive: bool,
    out: *mut CommandCost,
) {
    cmd_set_group_flag(
        w,
        w.cost(out),
        DoCommandFlags::from_base(flags),
        CmdSetGroupFlag {
            group_id: GroupID::from_base(group_id),
            flag: GroupFlag::from_underlying(flag),
            value,
            recursive,
        },
    );
}
/// `GetGroupNumEngines`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_sum_engines(
    w: &'static GroupServices,
    company: u8,
    id_g: u16,
    id_e: u16,
) -> u32 {
    get_group_num_engines(
        w,
        CompanyID::from_base(company),
        GroupID::from_base(id_g),
        EngineID::from_base(id_e),
    )
}
/// `GetGroupNumVehicle`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_sum_vehicles(
    w: &'static GroupServices,
    company: u8,
    id_g: u16,
    r#type: u8,
) -> u32 {
    get_group_num_vehicle(
        w,
        CompanyID::from_base(company),
        GroupID::from_base(id_g),
        VehicleType::from_underlying(r#type),
    )
}
/// `GetGroupNumVehicleMinAge`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_sum_min_age(
    w: &'static GroupServices,
    company: u8,
    id_g: u16,
    r#type: u8,
) -> u32 {
    get_group_num_vehicle_min_age(
        w,
        CompanyID::from_base(company),
        GroupID::from_base(id_g),
        VehicleType::from_underlying(r#type),
    )
}
/// `GetGroupProfitLastYearMinAge`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_sum_profit(
    w: &'static GroupServices,
    company: u8,
    id_g: u16,
    r#type: u8,
) -> i64 {
    get_group_profit_last_year_min_age(
        w,
        CompanyID::from_base(company),
        GroupID::from_base(id_g),
        VehicleType::from_underlying(r#type),
    )
}
/// `GroupIsInGroup`.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fleet_contains_abi(search: u16, group: u16) -> u8 {
    u8::from(group_is_in_group(
        GroupID::from_base(search),
        GroupID::from_base(group),
    ))
}
/// `EngineReplacement`; a null `replace_when_old` is not written.
///
/// # Safety
/// `erl` is a live renewal list and a non-null `replace_when_old` is writable.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and borrows the caller's flag"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fleet_replacement(
    erl: EngineRenewList,
    engine: u16,
    group: u16,
    replace_when_old: *mut bool,
) -> u16 {
    engine_replacement(
        erl,
        EngineID::from_base(engine),
        GroupID::from_base(group),
        // SAFETY: This function's contract; the caller's local is borrowed for the call.
        unsafe { replace_when_old.as_mut() },
    )
    .base()
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDFleetGroupServices" ["fleet"] => GroupServices {
        selection,
        shared,
        vehicles,
        renew_delete,
        renew_new,
        renew_new_at,
        renew_pool,
        is_engine_countable,
    };
}
